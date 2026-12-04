mod cli;
mod config;
mod news;
mod session;
mod telegram;

use std::io::{self, IsTerminal};

use anyhow::{Context, Result, ensure};
use clap::Parser;

use cli::{Cli, Command};
use config::Config;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let command = Cli::parse().command;
    let profile = command.profile();
    let config = Config::load(profile)?;

    let is_login = matches!(command, Command::Login(_));
    let post = if matches!(command, Command::Post(_)) {
        let group = config
            .group_id
            .context("set group_id in the TOML profile")?;
        ensure!(!io::stdin().is_terminal(), "pipe the news text to stdin");
        Some((group, news::read_news(io::stdin().lock())?))
    } else {
        None
    };
    ensure!(
        !is_login || io::stdin().is_terminal(),
        "run login in a terminal"
    );

    let client = telegram::connect(profile, config.api_id, is_login).await?;
    if is_login {
        telegram::login(&client).await
    } else {
        telegram::post_or_list_groups(&client, post).await
    }
}
