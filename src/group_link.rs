use std::{sync::Arc, time::Duration};

use anyhow::{Context, Result, bail, ensure};
use grammers_client::{
    Client, InvocationError, SenderPool,
    client::{ClientConfiguration, NoRetries},
    peer::{Group, Peer},
    tl::{
        enums::{Chat, ChatInvite, Updates, messages::ChatInviteJoinResult},
        functions::messages::{CheckChatInvite, ImportChatInvite},
    },
};
use serde::Serialize;

use crate::{session::SharedSession, telegram::verified_user};

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum GroupLink<'a> {
    Public(&'a str),
    Invite(&'a str),
}

impl<'a> GroupLink<'a> {
    pub(crate) fn parse(text: &'a str) -> Option<Self> {
        let text = text.trim();
        let text = text
            .strip_prefix("https://")
            .or_else(|| text.strip_prefix("http://"))
            .unwrap_or(text);
        let path = text
            .strip_prefix("t.me/")
            .or_else(|| text.strip_prefix("telegram.me/"))?;
        let path = path.split(['?', '#']).next()?.trim_end_matches('/');
        if let Some(hash) = path
            .strip_prefix('+')
            .or_else(|| path.strip_prefix("joinchat/"))
        {
            return (!hash.is_empty()
                && hash.len() <= 128
                && hash
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-')))
            .then_some(Self::Invite(hash));
        }
        ((4..=32).contains(&path.len())
            && path.as_bytes()[0].is_ascii_alphabetic()
            && path.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_'))
        .then_some(Self::Public(path))
    }
}

#[derive(Debug, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub(crate) enum GroupAccess {
    Member {
        chat_id: String,
        title: String,
    },
    CanJoin {
        title: String,
        approval_required: bool,
    },
    Pending,
}

pub(crate) async fn group_access(
    session: SharedSession,
    api_id: i32,
    id: i64,
    link: GroupLink<'_>,
    join: bool,
) -> Result<GroupAccess> {
    let SenderPool { runner, handle, .. } = SenderPool::new(Arc::new(session), api_id);
    let client = Client::with_configuration(
        handle,
        ClientConfiguration {
            retry_policy: Box::new(NoRetries),
            ..Default::default()
        },
    );
    let check = async {
        verified_user(&client, id).await?;
        let access = match link {
            GroupLink::Public(username) => match_public(&client, username, join).await,
            GroupLink::Invite(hash) => match_invite(&client, hash, join).await,
        }?;
        Ok(access)
    };
    tokio::select! {
        result = tokio::time::timeout(Duration::from_secs(20), check) => result.context("Telegram не ответил вовремя. Проверь ссылку ещё раз, чтобы узнать статус.")?,
        _ = runner.run() => bail!("Связь с Telegram прервалась. Проверь ссылку ещё раз, чтобы узнать статус."),
    }
}

fn from_peer(peer: Peer) -> Result<Group> {
    match peer {
        Peer::Group(group) => Ok(group),
        _ => bail!("Ссылка ведёт не на группу Telegram."),
    }
}

pub(crate) fn is_member(group: &Group) -> bool {
    match &group.raw {
        Chat::Chat(chat) => !chat.left && !chat.deactivated && chat.migrated_to.is_none(),
        Chat::Channel(channel) => !channel.left,
        _ => false,
    }
}

fn member(group: &Group) -> Result<GroupAccess> {
    let chat_id = group
        .id()
        .bot_api_dialog_id()
        .context("Не удалось определить ID группы.")?;
    Ok(GroupAccess::Member {
        chat_id: chat_id.to_string(),
        title: group.title().unwrap_or("Группа Telegram").into(),
    })
}

async fn public_group(client: &Client, username: &str) -> Result<Group> {
    from_peer(
        client
            .resolve_username(username)
            .await
            .map_err(link_error)?
            .context("Публичная группа не найдена.")?,
    )
}

async fn match_public(client: &Client, username: &str, join: bool) -> Result<GroupAccess> {
    let group = public_group(client, username).await?;
    if is_member(&group) {
        return member(&group);
    }
    let Chat::Channel(channel) = &group.raw else {
        bail!("Эта группа недоступна для вступления.")
    };
    if !join {
        return Ok(GroupAccess::CanJoin {
            title: channel.title.clone(),
            approval_required: channel.join_request,
        });
    }
    let peer = group
        .to_ref()
        .await
        .map_err(anyhow::Error::from_boxed)
        .context("Не удалось проверить доступ к группе.")?
        .context("Telegram не вернул данные для вступления.")?;
    match client.join_chat(peer).await {
        Ok(Some(Peer::Group(joined))) if is_member(&joined) => return member(&joined),
        Ok(_) => (),
        Err(error) if error.is("INVITE_REQUEST_SENT") => return Ok(GroupAccess::Pending),
        Err(error) if error.is("USER_ALREADY_PARTICIPANT") => (),
        Err(error) => return Err(link_error(error)),
    }
    let joined = public_group(client, username).await?;
    ensure!(
        is_member(&joined),
        "Telegram не подтвердил вступление. Проверь ссылку ещё раз."
    );
    member(&joined)
}

async fn match_invite(client: &Client, hash: &str, join: bool) -> Result<GroupAccess> {
    let invite = client
        .invoke(&CheckChatInvite { hash: hash.into() })
        .await
        .map_err(link_error)?;
    let (title, approval_required) = match invite {
        ChatInvite::Already(invite) => {
            return member(&from_peer(Peer::from_raw(client, invite.chat))?);
        }
        ChatInvite::Invite(invite) => {
            ensure!(
                !invite.broadcast && (!invite.channel || invite.megagroup),
                "Ссылка ведёт не на группу Telegram."
            );
            ensure!(
                invite.subscription_pricing.is_none(),
                "Вступление по платным ссылкам не поддерживается."
            );
            (invite.title, invite.request_needed)
        }
        ChatInvite::Peek(invite) => {
            let group = from_peer(Peer::from_raw(client, invite.chat))?;
            let approval = matches!(&group.raw, Chat::Channel(channel) if channel.join_request);
            (group.title().unwrap_or("Группа Telegram").into(), approval)
        }
    };
    if !join {
        return Ok(GroupAccess::CanJoin {
            title,
            approval_required,
        });
    }
    match client.invoke(&ImportChatInvite { hash: hash.into() }).await {
        Ok(ChatInviteJoinResult::Ok(result)) => {
            // Single-use invites may expire immediately after a successful join.
            let chats = match result.updates {
                Updates::Updates(updates) => updates.chats,
                Updates::Combined(updates) => updates.chats,
                _ => Vec::new(),
            };
            let mut matching = chats.into_iter().filter_map(|chat| {
                let Peer::Group(group) = Peer::from_raw(client, chat) else {
                    return None;
                };
                (is_member(&group) && group.title() == Some(title.as_str())).then_some(group)
            });
            if let Some(joined) = matching.next()
                && matching.next().is_none()
            {
                return member(&joined);
            }
        }
        Ok(_) => (),
        Err(error) if error.is("INVITE_REQUEST_SENT") => return Ok(GroupAccess::Pending),
        Err(error) if error.is("USER_ALREADY_PARTICIPANT") => (),
        Err(error) => return Err(link_error(error)),
    }
    match client
        .invoke(&CheckChatInvite { hash: hash.into() })
        .await
        .map_err(link_error)?
    {
        ChatInvite::Already(invite) => member(&from_peer(Peer::from_raw(client, invite.chat))?),
        _ => bail!("Telegram не подтвердил вступление. Проверь ссылку ещё раз."),
    }
}

fn link_error(error: InvocationError) -> anyhow::Error {
    let message = if error.is("INVITE_HASH_EXPIRED")
        || error.is("INVITE_HASH_INVALID")
        || error.is("USERNAME_INVALID")
        || error.is("USERNAME_NOT_OCCUPIED")
    {
        "Ссылка недействительна или срок её действия истёк."
    } else if error.is("FLOOD_WAIT") || error.is("FLOOD_PREMIUM_WAIT") {
        "Telegram ограничил запросы. Подожди перед повторной проверкой."
    } else if error.is("CHANNELS_TOO_MUCH") {
        "Аккаунт достиг лимита групп и каналов Telegram."
    } else if error.is("USER_BANNED_IN_CHANNEL") || error.is("CHANNEL_PRIVATE") {
        "Telegram не разрешает этому аккаунту вступить в группу."
    } else {
        "Telegram не подтвердил действие. Проверь, что у аккаунта есть доступ по этой ссылке."
    };
    anyhow::anyhow!(message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_public_and_invite_links_only_on_telegram_hosts() {
        assert_eq!(
            GroupLink::parse("https://t.me/team_room?x=1"),
            Some(GroupLink::Public("team_room"))
        );
        assert_eq!(
            GroupLink::parse("t.me/+Ab_c-1"),
            Some(GroupLink::Invite("Ab_c-1"))
        );
        assert_eq!(
            GroupLink::parse("https://telegram.me/joinchat/Secret_2"),
            Some(GroupLink::Invite("Secret_2"))
        );
        for link in [
            "https://t.me.example.org/team_room",
            "https://t.me/team_room/123",
            "https://t.me/c/123/45",
            "https://t.me/+",
            "https://t.me/+bad%2Fhash",
            "https://t.me@other.example/team_room",
        ] {
            assert_eq!(GroupLink::parse(link), None);
        }
    }
}
