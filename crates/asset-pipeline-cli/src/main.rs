use std::{ops::RangeInclusive, path::PathBuf};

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

    /// Inspect FamiStudio projects and export songs.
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

        /// Show one layer or group by exact name or full path (e.g. Face/Eyes).
        #[arg(long, value_name = "NAME")]
        layer: Option<String>,

        /// Inclusive zero-based frames within --tag, or the full timeline as one animation.
        #[arg(long, value_name = "FROM,TO", value_parser = parse_frame_range)]
        frame_range: Option<RangeInclusive<usize>>,

        #[arg(long)]
        png: PathBuf,

        #[arg(long)]
        json: PathBuf,
    },
}

fn parse_frame_range(value: &str) -> Result<RangeInclusive<usize>, &'static str> {
    let error = "expected two zero-based frame numbers FROM,TO";
    let (from, to) = value.split_once(',').ok_or(error)?;
    if !from
        .bytes()
        .chain(to.bytes())
        .all(|byte| byte.is_ascii_digit())
    {
        return Err(error);
    }

    let from = from.parse::<usize>().map_err(|_| error)?;
    let to = to.parse::<usize>().map_err(|_| error)?;
    if from > to {
        return Err("FROM must not exceed TO");
    }

    Ok(from..=to)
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

    /// Render one song to a .wav or .ogg file.
    Export {
        project: PathBuf,

        /// Zero-based index from famistudio inspect.
        #[arg(long)]
        song: usize,

        /// Full song, or the looping section when --intro is given.
        #[arg(long)]
        output: PathBuf,

        /// Separate intro path in the same format. Requires a loop point after the start.
        #[arg(long)]
        intro: Option<PathBuf>,

        /// Sample rate in Hz.
        #[arg(long, default_value_t = 44100)]
        sample_rate: u32,

        /// Target OGG bitrate in kbps (default 192).
        #[arg(long)]
        bitrate: Option<u32>,

        /// Hexadecimal source channel mask, for example 0xff.
        #[arg(long, value_parser = parse_channels)]
        channels: Option<u32>,

        /// Number of plays, including the first pass. A separate intro plays once.
        #[arg(long, default_value_t = 1)]
        loops: u32,
    },
}

fn parse_channels(value: &str) -> Result<u32, std::num::ParseIntError> {
    let mask = value
        .strip_prefix("0x")
        .or_else(|| value.strip_prefix("0X"))
        .unwrap_or(value);
    u32::from_str_radix(mask, 16)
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
            layer,
            frame_range,
        }) => aseprite::export_atlas_with_options(
            &files,
            &png,
            &json,
            &aseprite::AtlasOptions {
                tag,
                layer,
                frame_range,
            },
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
        Command::FamiStudio(FamiStudio::Export {
            project,
            song,
            output,
            intro,
            sample_rate,
            bitrate,
            channels,
            loops,
        }) => {
            let options = famistudio::AudioOptions {
                sample_rate,
                bitrate_kbps: bitrate,
                channel_mask: channels,
                loops,
            };
            match intro {
                Some(path) => {
                    famistudio::export_song_with_intro(&project, song, &output, &path, &options)?
                }
                None => famistudio::export_song(&project, song, &output, &options)?,
            }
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
    fn frame_range_requires_two_ordered_indices() {
        assert_eq!(super::parse_frame_range("0,0"), Ok(0..=0));
        assert_eq!(super::parse_frame_range("2,5"), Ok(2..=5));

        for invalid in ["1", "1,", ",2", "-1,2", "2,1", "1,2,3", "a,b"] {
            assert!(super::parse_frame_range(invalid).is_err());
        }
    }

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
    fn famistudio_export_parses_hex_channels_and_defaults() {
        let cli = Cli::try_parse_from([
            "asset-pipeline",
            "famistudio",
            "export",
            "game.fms",
            "--song",
            "0",
            "--output",
            "theme.ogg",
            "--intro",
            "intro.ogg",
            "--channels",
            "0x1f",
        ])
        .unwrap();

        let Command::FamiStudio(super::FamiStudio::Export {
            song,
            intro,
            channels,
            sample_rate,
            bitrate,
            loops,
            ..
        }) = cli.command
        else {
            panic!("Expected famistudio export");
        };
        assert_eq!(song, 0);
        assert_eq!(intro.as_deref(), Some(std::path::Path::new("intro.ogg")));
        assert_eq!(channels, Some(31));
        assert_eq!((sample_rate, bitrate, loops), (44100, None, 1));
    }

    #[test]
    fn removed_commands_are_rejected() {
        for command in ["build", "config", "watch"] {
            let error = Cli::try_parse_from(["asset-pipeline", command]).unwrap_err();

            assert_eq!(error.kind(), ErrorKind::InvalidSubcommand);
        }
    }
}
