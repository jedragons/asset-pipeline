use std::path::PathBuf;

use asset_pipeline::{aseprite, icons};
use clap::{Args, Parser, Subcommand};

#[derive(Debug, Parser)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Export Aseprite sprites.
    #[command(subcommand)]
    Aseprite(Aseprite),

    /// Generate launcher icons from two square SVGs.
    #[command(subcommand)]
    Icons(Icons),
}

#[derive(Debug, Subcommand)]
enum Aseprite {
    /// Pack one or more .ase or .aseprite files into a single atlas.
    Atlas {
        #[arg(required = true)]
        files: Vec<PathBuf>,

        #[arg(long)]
        png: PathBuf,

        #[arg(long)]
        json: PathBuf,
    },
}

#[derive(Debug, Subcommand)]
enum Icons {
    /// Write launcher icons into an Android res directory.
    Android(IconPaths),

    /// Write an icon and Contents.json into an iOS AppIcon.appiconset directory.
    Ios(IconPaths),
}

#[derive(Debug, Args)]
struct IconPaths {
    #[arg(long)]
    background: PathBuf,

    #[arg(long)]
    foreground: PathBuf,

    #[arg(long)]
    output: PathBuf,
}

fn main() -> anyhow::Result<()> {
    let report = match Cli::parse().command {
        Command::Aseprite(Aseprite::Atlas { files, png, json }) => {
            aseprite::export_atlas(&files, &png, &json)?
        }
        Command::Icons(Icons::Android(paths)) => {
            icons::export_android(&paths.background, &paths.foreground, &paths.output)?
        }
        Command::Icons(Icons::Ios(paths)) => {
            icons::export_ios(&paths.background, &paths.foreground, &paths.output)?
        }
    };

    for warning in report.warnings {
        eprintln!("WARNING: {warning}");
    }

    for output in report.outputs {
        println!("{}", output.display());
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use clap::{Parser, error::ErrorKind};

    use super::Cli;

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
    fn removed_commands_are_rejected() {
        for command in ["build", "config", "watch"] {
            let error = Cli::try_parse_from(["asset-pipeline", command]).unwrap_err();

            assert_eq!(error.kind(), ErrorKind::InvalidSubcommand);
        }
    }
}
