use std::io::{self, Write};
use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result, bail, ensure};
use grammers_client::{Client, SignInError, peer::Peer};
use grammers_mtsender::SenderPool;
use grammers_session::storages::SqliteSession;

use crate::session::session_path;

pub(super) async fn connect(profile: &Path, api_id: i32, is_login: bool) -> Result<Client> {
    let session = SqliteSession::open(session_path(profile, is_login)?).await?;
    let SenderPool { runner, handle, .. } = SenderPool::new(Arc::new(session), api_id);
    let client = Client::new(handle);
    tokio::spawn(runner.run());
    Ok(client)
}

pub(super) async fn login(client: &Client) -> Result<()> {
    if !client.is_authorized().await? {
        let api_hash = rpassword::prompt_password("Telegram API hash: ")?;
        eprint!("Номер телефона (+...): ");
        io::stderr().flush()?;
        let mut phone = String::new();
        io::stdin().read_line(&mut phone)?;
        let token = client
            .request_login_code(phone.trim(), api_hash.trim())
            .await?;
        let code = rpassword::prompt_password("Код Telegram: ")?;
        match client.sign_in(&token, code.trim()).await {
            Ok(_) => (),
            Err(SignInError::PasswordRequired(token)) => {
                let password = rpassword::prompt_password("Пароль 2FA: ")?;
                client.check_password(token, password).await?;
            }
            Err(err) => return Err(err.into()),
        }
    }
    println!(
        "Authorized as Telegram user {}",
        client.get_me().await?.id()
    );
    Ok(())
}

pub(super) async fn post_or_list_groups(
    client: &Client,
    post: Option<(i64, String)>,
) -> Result<()> {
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
