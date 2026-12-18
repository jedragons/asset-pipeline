use std::path::PathBuf;

use asset_pipeline::{aseprite, blender, famistudio, glsl, icons};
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

    /// Export Blender objects.
    #[command(subcommand)]
    Blender(Blender),

    /// Inspect FamiStudio projects.
    #[command(name = "famistudio", subcommand)]
    FamiStudio(FamiStudio),

    /// Generate launcher icons from two square SVGs.
    #[command(subcommand)]
    Icons(Icons),

    /// Process GLSL shaders.
    #[command(subcommand)]
    Glsl(Glsl),
}

#[derive(Debug, Subcommand)]
enum Aseprite {
    /// Pack one or more .ase or .aseprite files into a single atlas.
    Atlas {
        #[arg(required = true)]
        files: Vec<PathBuf>,

        /// Export only this exact, case-sensitive tag from every input.
        #[arg(long, value_name = "NAME")]
        tag: Option<String>,

        #[arg(long)]
        png: PathBuf,

        #[arg(long)]
        json: PathBuf,
    },
}

#[derive(Debug, Subcommand)]
enum Blender {
    /// Export one named mesh from a self-contained Blender file as a static GLB.
    Glb {
        blend: PathBuf,

        #[arg(long)]
        object: String,

        #[arg(long)]
        output: PathBuf,
    },
}

#[derive(Debug, Subcommand)]
enum FamiStudio {
    /// Print project, song and instrument metadata as JSON.
    Inspect { project: PathBuf },
}

#[derive(Debug, Subcommand)]
enum Icons {
    /// Write launcher icons into an Android res directory.
    Android(IconPaths),

    /// Write an icon and Contents.json into an iOS AppIcon.appiconset directory.
    Ios(IconPaths),
}

#[derive(Debug, Subcommand)]
enum Glsl {
    /// Resolve quoted includes and validate the resulting shader with glslangValidator.
    Validate {
        source: PathBuf,

        #[arg(long, value_parser = shader_stage, value_name = "vertex|fragment")]
        stage: glsl::ShaderStage,

        /// Define NAME as 1 or supply NAME=VALUE. Repeat for more definitions.
        #[arg(long = "define", value_name = "NAME[=VALUE]")]
        defines: Vec<String>,

        /// Write the validated GLSL here.
        #[arg(long)]
        output: PathBuf,

        /// Write a Make-style dependency file for Baursak.
        #[arg(long)]
        depfile: Option<PathBuf>,
    },
}

fn shader_stage(value: &str) -> Result<glsl::ShaderStage, String> {
    match value {
        "vertex" => Ok(glsl::ShaderStage::Vertex),
        "fragment" => Ok(glsl::ShaderStage::Fragment),
        _ => Err("expected vertex or fragment".into()),
    }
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
        Command::Aseprite(Aseprite::Atlas {
            files,
            png,
            json,
            tag,
        }) => aseprite::export_atlas_with_options(
            &files,
            &png,
            &json,
            &aseprite::AtlasOptions { tag },
        )?,
        Command::Blender(Blender::Glb {
            blend,
            object,
            output,
        }) => blender::export_glb(&blend, &object, &output)?,
        Command::Glsl(Glsl::Validate {
            source,
            stage,
            defines,
            output,
            depfile,
        }) => glsl::validate(
            &source,
            &output,
            &glsl::ValidateOptions {
                stage,
                defines,
                depfile,
            },
        )?,
        Command::Icons(Icons::Android(paths)) => {
            icons::export_android(&paths.background, &paths.foreground, &paths.output)?
        }
        Command::Icons(Icons::Ios(paths)) => {
            icons::export_ios(&paths.background, &paths.foreground, &paths.output)?
        }
        Command::FamiStudio(FamiStudio::Inspect { project }) => {
            let metadata = famistudio::inspect(&project)?;
            println!("{}", serde_json::to_string_pretty(&metadata)?);
            return Ok(());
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

    use super::{Blender, Cli, Command};

    #[test]
    fn blender_glb_keeps_the_exact_object_name() {
        let cli = Cli::try_parse_from([
            "asset-pipeline",
            "blender",
            "glb",
            "star-skiff.blend",
            "--object",
            "Kestrel • 07",
            "--output",
            "ship.glb",
        ])
        .unwrap();

        let Command::Blender(Blender::Glb { object, .. }) = cli.command else {
            panic!("Expected blender glb");
        };

        assert_eq!(object, "Kestrel • 07");
    }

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
    fn famistudio_inspect_accepts_a_project_path() {
        let cli = Cli::try_parse_from([
            "asset-pipeline",
            "famistudio",
            "inspect",
            "Demo Songs/Nice.fms",
        ])
        .unwrap();

        let Command::FamiStudio(super::FamiStudio::Inspect { project }) = cli.command else {
            panic!("Expected famistudio inspect");
        };
        assert_eq!(project, std::path::Path::new("Demo Songs/Nice.fms"));
    }

    #[test]
    fn removed_commands_are_rejected() {
        for command in ["build", "config", "watch"] {
            let error = Cli::try_parse_from(["asset-pipeline", command]).unwrap_err();

            assert_eq!(error.kind(), ErrorKind::InvalidSubcommand);
        }
    }
}
