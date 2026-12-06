use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use grammers_client::{
    Client,
    client::{ClientConfiguration, NoRetries},
    peer::Peer,
    tl::types::InputPeerSelf,
};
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
        let message =
            tokio::time::timeout(Duration::from_secs(15), client.send_message(peer, text))
                .await
                .context("Telegram не подтвердил отправку. Проверь чат перед повтором.")?
                .context("Ошибка отправки Telegram. Проверь чат перед повтором.")?;
        ensure!(
            message.id() > 0,
            "Telegram не вернул ID сообщения. Проверь чат перед повтором."
        );
        Ok(message.id())
    };
    tokio::select! {
        result = send => result,
        _ = runner.run() => bail!("Связь с Telegram прервалась. Проверь чат перед повтором."),
    }
}

async fn chat_for_sender(client: &Client, user_id: i64, chat_id: i64) -> Result<PeerRef> {
    let user = client
        .get_me()
        .await
        .context("Не удалось подтвердить сессию в Telegram.")?;
    ensure!(
        user.id().bare_id() == Some(user_id),
        "Сессия принадлежит другому аккаунту. Сообщение не отправлено."
    );
    if chat_id == user_id {
        // Use the verified account ID, so grammers can decode short send responses.
        return Ok(user
            .to_ref()
            .await
            .map_err(anyhow::Error::from_boxed)?
            .unwrap_or_else(|| user.id().to_ambient_ref()));
    }
    let mut dialogs = client.iter_dialogs();
    while let Some(dialog) = dialogs
        .next()
        .await
        .context("Не удалось загрузить список диалогов Telegram.")?
    {
        let peer = dialog.peer();
        if matches!(peer, Peer::Group(_) | Peer::User(_))
            && peer.id().bot_api_dialog_id() == Some(chat_id)
        {
            return peer
                .to_ref()
                .await
                .map_err(anyhow::Error::from_boxed)
                .context("Не удалось проверить доступ к чату.")?
                .context("У аккаунта нет доступа к выбранному чату.");
        }
    }
    bail!("Чат не найден в диалогах этого аккаунта.")
}
