use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use grammers_client::{
    Client, InvocationError,
    client::{ClientConfiguration, NoRetries},
    peer::Peer,
    tl::types::InputPeerSelf,
};
use grammers_mtsender::SenderPool;
use grammers_session::types::PeerRef;

use crate::{RuntimeConfig, group_link::is_member, session::SharedSession};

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
        result = tokio::time::timeout(Duration::from_secs(12), verified_user(&client, user_id)) => result??,
        _ = runner.run() => bail!("Telegram connection closed"),
    };
    Ok(user)
}

pub(crate) async fn verified_user(
    client: &Client,
    user_id: i64,
) -> Result<grammers_client::peer::User> {
    let user = client.get_me().await.map_err(|error| {
        anyhow::anyhow!("Не удалось подтвердить сессию: {}", telegram_error(&error))
    })?;
    ensure!(
        user.id().bare_id() == Some(user_id),
        "Сессия принадлежит другому аккаунту."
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

pub(crate) async fn send_chat_message(
    session: SharedSession,
    api_id: i32,
    user_id: i64,
    chat_id: i64,
    text: &str,
) -> Result<i32> {
    let SenderPool { runner, handle, .. } = SenderPool::new(Arc::new(session), api_id);
    let client = Client::with_configuration(
        handle,
        ClientConfiguration {
            retry_policy: Box::new(NoRetries),
            ..Default::default()
        },
    );
    let send = async {
        let peer = tokio::time::timeout(
            Duration::from_secs(20),
            chat_for_sender(&client, user_id, chat_id),
        )
        .await
        .context(
            "Не удалось подтвердить получателя за отведённое время. Сообщение не отправлено.",
        )??;
        let message = tokio::time::timeout(
            Duration::from_secs(15),
            client.send_message(peer, text),
        )
        .await
        .context(
            "Telegram не ответил на запрос отправки за 15 секунд. Проверь чат перед повтором.",
        )?
        .map_err(send_error)?;
        ensure!(
            message.id() > 0,
            "Telegram не вернул ID сообщения. Проверь чат перед повтором."
        );
        Ok(message.id())
    };
    tokio::select! {
        biased;
        result = send => result,
        _ = runner.run() => bail!("Связь с Telegram прервалась. Проверь чат перед повтором."),
    }
}

fn send_error(error: InvocationError) -> anyhow::Error {
    let reminder = match &error {
        InvocationError::Rpc(rpc) if (400..500).contains(&rpc.code) => "",
        _ => " Проверь чат перед повтором.",
    };
    anyhow::anyhow!(
        "Не удалось отправить сообщение: {}.{reminder}",
        telegram_error(&error)
    )
}

fn telegram_error(error: &InvocationError) -> String {
    let rpc = match error {
        InvocationError::Rpc(rpc) => rpc,
        InvocationError::Io(error) => return format!("сбой соединения с Telegram ({error})"),
        InvocationError::Transport(error) => {
            return format!("ошибка транспорта Telegram ({error})");
        }
        InvocationError::Session(_) => return "сбой чтения или записи сессии".into(),
        InvocationError::Deserialize(_) => return "не удалось разобрать ответ Telegram".into(),
        InvocationError::Dropped => return "запрос к Telegram отменён".into(),
        InvocationError::InvalidDc => return "неизвестный дата-центр Telegram".into(),
        InvocationError::Authentication(_) => {
            return "не удалось авторизоваться в дата-центре Telegram".into();
        }
    };
    let reason = match rpc.name.as_str() {
        "CHAT_WRITE_FORBIDDEN" | "CHAT_SEND_PLAIN_FORBIDDEN" | "CHAT_SEND_MESSAGES_FORBIDDEN" => {
            "аккаунту нельзя отправлять текст в этот чат"
        }
        "USER_BANNED_IN_CHANNEL" => "аккаунт заблокирован в этом чате",
        "CHANNEL_PRIVATE" | "PEER_ID_INVALID" => "выбранный чат недоступен этому аккаунту",
        "USER_IS_BLOCKED" | "YOU_BLOCKED_USER" => "личные сообщения недоступны из-за блокировки",
        "AUTH_KEY_UNREGISTERED" | "AUTH_KEY_DUPLICATED" | "SESSION_REVOKED" | "SESSION_EXPIRED" => {
            "Telegram больше не принимает сессию аккаунта"
        }
        "FLOOD_WAIT" | "FLOOD_PREMIUM_WAIT" | "SLOWMODE_WAIT" => {
            let wait = rpc.value.map_or_else(
                || "подождать".into(),
                |seconds| format!("подождать {seconds} с"),
            );
            return format!("Telegram требует {wait} ({rpc})");
        }
        _ => "Telegram вернул ошибку",
    };
    format!("{reason} ({rpc})")
}

async fn chat_for_sender(client: &Client, user_id: i64, chat_id: i64) -> Result<PeerRef> {
    let user = verified_user(client, user_id).await?;
    if chat_id == user_id {
        // Use the verified account ID, so grammers can decode short send responses.
        return Ok(user
            .to_ref()
            .await
            .map_err(anyhow::Error::from_boxed)?
            .unwrap_or_else(|| user.id().to_ambient_ref()));
    }
    let mut dialogs = client.iter_dialogs();
    while let Some(dialog) = dialogs.next().await.map_err(|error| {
        anyhow::anyhow!(
            "Не удалось загрузить список диалогов: {}",
            telegram_error(&error)
        )
    })? {
        let peer = dialog.peer();
        if matches!(peer, Peer::Group(_) | Peer::User(_))
            && peer.id().bot_api_dialog_id() == Some(chat_id)
        {
            if let Peer::Group(group) = peer {
                ensure!(
                    is_member(group),
                    "Этот аккаунт ещё не состоит в группе. Сначала вступи по ссылке."
                );
            }
            return peer
                .to_ref()
                .await
                .map_err(anyhow::Error::from_boxed)
                .context("Не удалось проверить доступ к чату.")?
                .context("У аккаунта нет доступа к выбранному чату.");
        }
    }
    ensure!(
        chat_id >= 0,
        "Группа {chat_id} не найдена в диалогах воркера. Проверь ID. Если этот аккаунт ещё не в группе, вставь её ссылку t.me в «ID чата Telegram» и нажми «Проверить ссылку»."
    );
    bail!(
        "Чат {chat_id} не найден в диалогах этого аккаунта. Проверь ID получателя и наличие диалога."
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use grammers_mtsender::RpcError;

    #[test]
    fn send_errors_explain_telegram_rejections_and_uncertain_delivery() {
        let rpc = |code, name: &str, value| {
            InvocationError::Rpc(RpcError {
                code,
                name: name.into(),
                value,
                caused_by: None,
            })
        };
        let forbidden = send_error(rpc(403, "CHAT_WRITE_FORBIDDEN", None)).to_string();
        assert!(forbidden.contains("аккаунту нельзя отправлять текст"));
        assert!(forbidden.contains("403: CHAT_WRITE_FORBIDDEN"));
        let wait = send_error(rpc(420, "FLOOD_WAIT", Some(31))).to_string();
        assert!(wait.contains("подождать 31 с"));
        assert!(
            send_error(rpc(400, "NEW_TELEGRAM_ERROR", None))
                .to_string()
                .contains("NEW_TELEGRAM_ERROR")
        );
        let network = send_error(InvocationError::Io(
            std::io::ErrorKind::ConnectionReset.into(),
        ))
        .to_string();
        assert!(network.contains("сбой соединения"));
        assert!(network.contains("Проверь чат перед повтором"));
    }
}
