use std::io::{self, Write};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use grammers_client::{Client, SignInError, peer::Peer, tl::types::InputPeerSelf};
use grammers_mtsender::SenderPool;
use grammers_session::types::PeerRef;

use crate::{RuntimeConfig, session::SharedSession};

pub async fn send_test_message(runtime: &RuntimeConfig, sender_id: i64) -> Result<()> {
    let session = SharedSession::open_account(&runtime.database_url, sender_id)
        .await
        .context("opening imported sender session; run the import first")?;
    let client = start_client(session, runtime.api_id);
    let me = client
        .get_me()
        .await
        .context("identifying the Telegram session")?;
    let actual_id = me.id().bare_id().context("missing Telegram user ID")?;
    ensure!(
        actual_id == sender_id,
        "stored session belongs to Telegram user {actual_id}, not {sender_id}; nothing sent"
    );

    let text = "Test";
    let message = client
        .send_message(InputPeerSelf {}, text)
        .await
        .context("sending test message to Saved Messages")?;
    let id = message.id();
    ensure!(
        id > 0,
        "Telegram did not return a message ID; check Saved Messages before retrying"
    );

    // Telegram returns the real user ID on readback; grammers filters by that peer ID.
    let peer = PeerRef {
        id: me.id(),
        auth: Default::default(),
    };
    let messages = client.get_messages_by_id(peer, &[id]).await.with_context(|| {
        format!("send returned message {id}, but readback failed; check Saved Messages before retrying")
    })?;
    ensure!(
        matches!(messages.as_slice(), [Some(saved)] if saved.text() == text),
        "send returned message {id}, but it was not found in Saved Messages for {actual_id}; check before retrying"
    );
    println!("Verified message {id} in Saved Messages for Telegram user {actual_id}");
    Ok(())
}

pub async fn connect(profile: &Path, runtime: &RuntimeConfig, is_login: bool) -> Result<Client> {
    let session = SharedSession::open(profile, &runtime.database_url, is_login).await?;
    Ok(start_client(session, runtime.api_id))
}

pub(crate) async fn account_user(
    session: SharedSession,
    api_id: i32,
    user_id: i64,
) -> Result<grammers_client::peer::User> {
    let SenderPool { runner, handle, .. } = SenderPool::new(Arc::new(session), api_id);
    let client = Client::new(handle);
    let user = tokio::select! {
        result = tokio::time::timeout(Duration::from_secs(12), client.get_me()) => result??,
        _ = runner.run() => bail!("Telegram connection closed"),
    };
    ensure!(
        user.id().bare_id() == Some(user_id),
        "Telegram user ID does not match the worker"
    );
    Ok(user)
}

fn start_client(session: SharedSession, api_id: i32) -> Client {
    let SenderPool { runner, handle, .. } = SenderPool::new(Arc::new(session), api_id);
    tokio::spawn(runner.run());
    Client::new(handle)
}

// pub async fn login(client: &Client) -> Result<()> {
//     if !client.is_authorized().await? {
//         let api_hash = rpassword::prompt_password("Telegram API hash: ")?;
//         eprint!("Номер телефона (+...): ");
//         io::stderr().flush()?;
//         let mut phone = String::new();
//         io::stdin().read_line(&mut phone)?;
//         let token = client
//             .request_login_code(phone.trim(), api_hash.trim())
//             .await?;
//         let code = rpassword::prompt_password("Код Telegram: ")?;
//         match client.sign_in(&token, code.trim()).await {
//             Ok(_) => (),
//             Err(SignInError::PasswordRequired(token)) => {
//                 let password = rpassword::prompt_password("Пароль 2FA: ")?;
//                 client.check_password(token, password).await?;
//             }
//             Err(err) => return Err(err.into()),
//         }
//     }
//     println!(
//         "Authorized as Telegram user {}",
//         client.get_me().await?.id()
//     );
//     Ok(())
// }

pub async fn post_or_list_groups(client: &Client, post: Option<(i64, String)>) -> Result<()> {
    ensure!(
        client.is_authorized().await?,
        "session is not authorized; run login"
    );

    // shortcut: scan dialogs once per command; cache the peer if this becomes a worker.
    let mut dialogs = client.iter_dialogs();
    while let Some(dialog) = dialogs.next().await? {
        let peer = dialog.peer();
        if !matches!(peer, Peer::Group(_)) {
            continue;
        }
        let Some(id) = peer.id().bot_api_dialog_id() else {
            continue;
        };
        match &post {
            Some((group, text)) if *group == id => {
                let peer = peer
                    .to_ref()
                    .await
                    .map_err(anyhow::Error::from_boxed)?
                    .context("group is not accessible")?;
                let message = client
                    .send_message(peer, text.as_str())
                    .await
                    .context("sending news")?;
                println!("Posted message {} to group {id}", message.id());
                return Ok(());
            }
            Some(_) => (),
            None => println!("{id}\t{:?}", peer.name().unwrap_or_default()),
        }
    }
    if let Some((id, _)) = post {
        bail!("group {id} not found in this account's dialogs; run groups");
    }
    Ok(())
}
