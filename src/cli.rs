use std::path::{Path, PathBuf};

use clap::{Args, Parser, Subcommand};

/// Publish news to a Telegram group from a user account.
#[derive(Parser)]
#[command(version)]
pub(super) struct Cli {
    #[command(subcommand)]
    pub(super) command: Command,
}

#[derive(Subcommand)]
pub(super) enum Command {
    /// Sign in and save the session for this profile.
    Login(Profile),
    /// List this account's groups and their IDs.
    Groups(Profile),
    /// Read one UTF-8 message from stdin and publish it to the configured group.
    Post(Profile),
}

impl Command {
    pub(super) fn profile(&self) -> &Path {
        match self {
            Self::Login(args) | Self::Groups(args) | Self::Post(args) => &args.profile,
        }
    }
}

#[derive(Args)]
pub(super) struct Profile {
    /// Path to the account's TOML profile.
    #[arg(default_value = "config.toml")]
    profile: PathBuf,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_keeps_the_default_and_positional_profile() {
        let cli = Cli::try_parse_from(["mailing-bot", "groups"]).unwrap();
        assert!(matches!(cli.command, Command::Groups(_)));
        assert_eq!(cli.command.profile(), Path::new("config.toml"));
        let cli = Cli::try_parse_from(["mailing-bot", "post", "alice.toml"]).unwrap();
        assert!(matches!(cli.command, Command::Post(_)));
        assert_eq!(cli.command.profile(), Path::new("alice.toml"));
        assert!(Cli::try_parse_from(["mailing-bot", "login", "alice.toml", "extra"]).is_err());
    }
}
