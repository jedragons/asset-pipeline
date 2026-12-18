use std::path::PathBuf;

use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    Config {
        /// Config key to set
        key: String,

        /// Value for given key
        value: String,
    },

    Build {
        /// Path to Resources directory
        #[arg(long, short)]
        input: Option<PathBuf>,

        /// Path to generated assets directory
        #[arg(long, short)]
        output: Option<PathBuf>,
    },
}

#[cfg(test)]
mod tests {
    use clap::{Parser, error::ErrorKind};

    use super::{Cli, Command};

    #[test]
    fn missing_command_shows_help_and_fails() {
        let error = Cli::try_parse_from(["asset-pipeline"]).unwrap_err();

        assert_eq!(
            error.kind(),
            ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand
        );
        assert_ne!(error.exit_code(), 0);
    }

    #[test]
    fn watch_is_rejected() {
        let error = Cli::try_parse_from(["asset-pipeline", "watch"]).unwrap_err();

        assert_eq!(error.kind(), ErrorKind::InvalidSubcommand);
    }

    #[test]
    fn build_accepts_configured_paths() {
        let cli = Cli::try_parse_from(["asset-pipeline", "build"]).unwrap();

        assert!(matches!(
            cli.command,
            Command::Build {
                input: None,
                output: None
            }
        ));
    }
}
