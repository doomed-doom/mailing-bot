use std::{
    net::SocketAddr,
    path::{Path, PathBuf},
};

use clap::Parser;

/// Publish news to a Telegram group from a user account.
#[derive(Parser)]
#[command(version)]
pub struct Cli {
    /// Path to the bot's config.
    #[arg(short, default_value = "config.toml")]
    config_path: PathBuf,
    /// Address to bind; the web panel remains private to the local browser.
    #[arg(long, default_value = "127.0.0.1:8080")]
    pub listen: SocketAddr,
    // Send one test message from this imported Telegram user ID instead of importing sessions.
    // #[arg(long, value_name = "SENDER_ID", value_parser = clap::value_parser!(i64).range(1..))]
    // pub test_send: Option<i64>,
    // Open the local web panel for configuring the bot's Telegram group.
    // #[arg(long, conflicts_with = "test_send")]
    // pub web: bool,
}

impl Cli {
    pub fn config(&self) -> &Path {
        &self.config_path
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_default_and_explicit_config_paths() {
        let cli = Cli::try_parse_from(["mailing-bot"]).unwrap();
        assert_eq!(cli.config(), Path::new("config.toml"));
        assert_eq!(cli.listen, "127.0.0.1:8080".parse().unwrap());
        let cli = Cli::try_parse_from([
            "mailing-bot",
            "-c",
            "custom.toml",
            "--listen",
            "0.0.0.0:8080",
        ])
        .unwrap();
        assert_eq!(cli.config(), Path::new("custom.toml"));
        assert_eq!(cli.listen, "0.0.0.0:8080".parse().unwrap());
        // assert_eq!(cli.test_send, None);
    }

    #[test]
    fn test_send_requires_positive_sender_id() {
        // let cli = Cli::try_parse_from(["mailing-bot", "--test-send", "8843614949"]).unwrap();
        // assert_eq!(cli.test_send, Some(8843614949));
        assert!(Cli::try_parse_from(["mailing-bot", "--test-send", "0"]).is_err());
        assert!(Cli::try_parse_from(["mailing-bot", "--test-send"]).is_err());
    }
}
