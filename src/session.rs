use std::collections::HashMap;
use std::{
    io,
    path::Path,
    sync::{Arc, Mutex},
};

use anyhow::{Context, Result};
use grammers_session::types::{
    ChannelState, DcOption, PeerId, PeerInfo, UpdateState, UpdatesState,
};
use grammers_session::{BoxFuture, Session, SessionData};
use hermes_tdata::{Account, TDesktop};
use serde::{Deserialize, Serialize};
use tokio_postgres::Client;

use crate::db::{connect_db, migrate};

pub async fn import_sessions(desktops: &[TDesktop], db: &mut Client) -> Result<u64> {
    let transaction = db.transaction().await?;
    let mut imported = 0;
    for account in desktops.iter().flat_map(TDesktop::accounts) {
        imported += import_account(&transaction, account, false).await?;
    }
    transaction.commit().await?;
    Ok(imported)
}

pub(crate) async fn import_account(
    db: &impl tokio_postgres::GenericClient,
    account: &Account,
    restore_deleted: bool,
) -> Result<u64> {
    let profile = account_profile(account.user_id());
    insert_session(
        db,
        profile.as_bytes(),
        account.to_grammers_session_data(),
        restore_deleted,
    )
    .await
}

// A NUL byte keeps Telegram account keys separate from filesystem profile paths.
pub(crate) const ACCOUNT_PROFILE_PREFIX: &str = "tdata\0";
// Exclusive upper bound for an index scan over the prefix above.
pub(crate) const ACCOUNT_PROFILE_END: &[u8] = b"tdata\x01";

pub(crate) fn account_profile(user_id: i64) -> String {
    format!("{ACCOUNT_PROFILE_PREFIX}{user_id}")
}

async fn insert_session(
    db: &impl tokio_postgres::GenericClient,
    profile: &[u8],
    data: SessionData,
    restore_deleted: bool,
) -> Result<u64> {
    let state = serde_json::to_string(&State::from(data))?;
    Ok(db
        .execute(
            include_str!("../sql/sessions/insert.sql"),
            &[&profile, &state, &restore_deleted],
        )
        .await?)
}

#[derive(Clone, Serialize, Deserialize)]
struct State {
    home_dc: i32,
    dc_options: HashMap<i32, DcOption>,
    owner: Option<PeerInfo>,
    updates: UpdatesState,
}

impl From<SessionData> for State {
    fn from(data: SessionData) -> Self {
        Self {
            home_dc: data.home_dc,
            dc_options: data.dc_options,
            owner: None,
            updates: data.updates_state,
        }
    }
}

type SessionError = io::Error;

pub struct SharedSession {
    db: Arc<Client>,
    profile: Vec<u8>,
    state: Mutex<(i64, State)>,
    writer: tokio::sync::Mutex<()>,
    // shortcut: peers other than the owner are a runtime cache; persist separately if needed.
    peers: Mutex<HashMap<PeerId, PeerInfo>>,
}

pub async fn init_session(profile: &Path, database_url: &str) -> Result<()> {
    SharedSession::open(profile, database_url, true).await?;
    Ok(())
}

impl SharedSession {
    pub async fn open(profile: &Path, database_url: &str, create: bool) -> Result<Self> {
        let profile = profile
            .canonicalize()
            .context("resolving session profile")?;
        let mut db = connect_db(database_url).await?;
        if create {
            migrate(&mut db).await?;
        }
        Self::open_profile(
            Arc::new(db),
            profile.as_os_str().as_encoded_bytes().to_vec(),
            create,
        )
        .await
    }

    pub async fn open_account(database_url: &str, user_id: i64) -> Result<Self> {
        Self::open_account_on(Arc::new(connect_db(database_url).await?), user_id).await
    }

    pub(crate) async fn open_account_on(db: Arc<Client>, user_id: i64) -> Result<Self> {
        Self::open_profile(db, account_profile(user_id).into_bytes(), false).await
    }

    async fn open_profile(db: Arc<Client>, profile: Vec<u8>, create: bool) -> Result<Self> {
        if create {
            insert_session(db.as_ref(), &profile, SessionData::default(), false).await?;
        }
        let row = db
            .query_opt(include_str!("../sql/sessions/get.sql"), &[&profile])
            .await?
            .context("no session for this profile; initialize it first")?;
        Ok(Self {
            db,
            profile,
            state: Mutex::new((row.try_get(0)?, serde_json::from_str(row.try_get(1)?)?)),
            writer: tokio::sync::Mutex::new(()),
            peers: Mutex::new(HashMap::new()),
        })
    }

    async fn update(&self, edit: impl FnOnce(&mut State) + Send) -> Result<(), SessionError> {
        let _writer = self.writer.lock().await;
        let (revision, mut state) = lock(&self.state)?.clone();
        edit(&mut state);
        let serialized = serde_json::to_string(&state).map_err(io::Error::other)?;
        let changed = self
            .db
            .execute(
                include_str!("../sql/sessions/update.sql"),
                &[&serialized, &self.profile, &revision],
            )
            .await
            .map_err(io::Error::other)?;
        if changed != 1 {
            return Err(io::Error::other(
                "session changed by another process; reopen it",
            ));
        }
        *lock(&self.state)? = (revision + 1, state);
        Ok(())
    }
}

fn lock<T>(mutex: &Mutex<T>) -> io::Result<std::sync::MutexGuard<'_, T>> {
    mutex
        .lock()
        .map_err(|_| io::Error::other("session lock poisoned"))
}

impl Session for SharedSession {
    type Error = SessionError;

    fn home_dc_id(&self) -> Result<i32, SessionError> {
        Ok(lock(&self.state)?.1.home_dc)
    }

    fn set_home_dc_id(&self, dc_id: i32) -> BoxFuture<'_, Result<(), SessionError>> {
        Box::pin(self.update(move |state| state.home_dc = dc_id))
    }

    fn dc_option(&self, dc_id: i32) -> Result<Option<DcOption>, SessionError> {
        Ok(lock(&self.state)?.1.dc_options.get(&dc_id).cloned())
    }

    fn set_dc_option(&self, dc_option: &DcOption) -> BoxFuture<'_, Result<(), SessionError>> {
        let option = dc_option.clone();
        Box::pin(self.update(move |state| {
            state.dc_options.insert(option.id, option);
        }))
    }

    fn peer(&self, peer: PeerId) -> BoxFuture<'_, Result<Option<PeerInfo>, SessionError>> {
        Box::pin(async move {
            let state = lock(&self.state)?;
            if peer == PeerId::self_user() || state.1.owner.as_ref().is_some_and(|p| p.id() == peer)
            {
                return Ok(state.1.owner.clone());
            }
            Ok(lock(&self.peers)?.get(&peer).cloned())
        })
    }

    fn cache_peer(&self, peer: &PeerInfo) -> BoxFuture<'_, Result<(), SessionError>> {
        let peer = peer.clone();
        Box::pin(async move {
            if matches!(
                peer,
                PeerInfo::User {
                    is_self: Some(true),
                    ..
                }
            ) {
                self.update(move |state| {
                    if let Some(owner) = &mut state.owner
                        && owner.extend_info(&peer)
                    {
                        return;
                    }
                    state.owner = Some(peer);
                })
                .await?;
            } else {
                lock(&self.peers)?
                    .entry(peer.id())
                    .and_modify(|previous| {
                        previous.extend_info(&peer);
                    })
                    .or_insert(peer);
            }
            Ok(())
        })
    }

    fn updates_state(&self) -> BoxFuture<'_, Result<UpdatesState, SessionError>> {
        Box::pin(async { Ok(lock(&self.state)?.1.updates.clone()) })
    }

    fn set_update_state(&self, update: UpdateState) -> BoxFuture<'_, Result<(), SessionError>> {
        Box::pin(self.update(move |state| match update {
            UpdateState::All(updates) => state.updates = updates,
            UpdateState::Primary { pts, date, seq } => {
                state.updates.pts = pts;
                state.updates.date = date;
                state.updates.seq = seq;
            }
            UpdateState::Secondary { qts } => state.updates.qts = qts,
            UpdateState::Channel { id, pts } => {
                state.updates.channels.retain(|channel| channel.id != id);
                state.updates.channels.push(ChannelState { id, pts });
            }
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "requires PostgreSQL and DATABASE_URL"]
    async fn profiles_persist_separately_and_stale_writes_fail() {
        let url = crate::RuntimeConfig::required_env("DATABASE_URL").unwrap();
        let mut db = connect_db(&url).await.unwrap();
        migrate(&mut db).await.unwrap();
        migrate(&mut db).await.unwrap();
        let db = Arc::new(db);
        db.batch_execute(include_str!("../sql/tests/temp_sessions.sql"))
            .await
            .unwrap();
        let mut data = SessionData::default();
        data.dc_options.get_mut(&data.home_dc).unwrap().auth_key = Some([42; 256]);
        let imported_dc = data.home_dc;
        assert_eq!(
            insert_session(db.as_ref(), b"tdata\0", data, false)
                .await
                .unwrap(),
            1
        );
        assert_eq!(
            insert_session(db.as_ref(), b"tdata\0", SessionData::default(), false)
                .await
                .unwrap(),
            0
        );
        let imported = SharedSession::open_profile(db.clone(), b"tdata\0".to_vec(), false)
            .await
            .unwrap();
        assert!(imported.dc_option(imported_dc).unwrap().unwrap().auth_key == Some([42; 256]));
        let profile: &[u8] = b"tdata\0";
        assert_eq!(
            db.execute(include_str!("../sql/workers/delete.sql"), &[&profile])
                .await
                .unwrap(),
            1
        );
        assert_eq!(
            insert_session(db.as_ref(), profile, SessionData::default(), false)
                .await
                .unwrap(),
            0
        );
        assert_eq!(
            insert_session(db.as_ref(), profile, SessionData::default(), true)
                .await
                .unwrap(),
            1
        );
        let alice = SharedSession::open_profile(db.clone(), b"alice".to_vec(), true)
            .await
            .unwrap();
        let bob = SharedSession::open_profile(db.clone(), b"bob".to_vec(), true)
            .await
            .unwrap();
        let stale_alice = SharedSession::open_profile(db.clone(), b"alice".to_vec(), false)
            .await
            .unwrap();
        alice.set_home_dc_id(2).await.unwrap();
        bob.set_home_dc_id(3).await.unwrap();
        let owner = PeerInfo::User {
            id: 123,
            auth: None,
            bot: Some(false),
            is_self: Some(true),
        };
        alice.cache_peer(&owner).await.unwrap();
        assert!(stale_alice.set_home_dc_id(5).await.is_err());
        let alice = SharedSession::open_profile(db.clone(), b"alice".to_vec(), false)
            .await
            .unwrap();
        let bob = SharedSession::open_profile(db, b"bob".to_vec(), false)
            .await
            .unwrap();
        assert_eq!(alice.home_dc_id().unwrap(), 2);
        assert_eq!(alice.peer(PeerId::self_user()).await.unwrap(), Some(owner));
        assert_eq!(bob.home_dc_id().unwrap(), 3);
        assert_eq!(bob.peer(PeerId::self_user()).await.unwrap(), None);
    }
}
