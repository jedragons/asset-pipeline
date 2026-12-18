use std::{
    collections::BTreeMap,
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context as _, bail, ensure};
use serde::Serialize;

mod audio;

pub use audio::{AudioOptions, export_song, export_song_with_intro};

/// Metadata in the order exported by FamiStudio.
#[derive(Debug, Serialize)]
pub struct Project {
    pub name: Option<String>,
    pub songs: Vec<Song>,
    pub instruments: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct Song {
    /// Zero-based project index used by FamiStudio's `-export-songs` option.
    pub index: usize,
    pub name: String,
    pub length_patterns: usize,
    /// Zero-based pattern position. None means playback stops at the end.
    pub loop_point: Option<usize>,
}

/// Inspect a .fms project without rendering audio.
///
/// Set `FAMISTUDIO` to an executable path or put `FamiStudio` on PATH.
pub fn inspect(project: &Path) -> anyhow::Result<Project> {
    let directory = tempfile::tempdir().context("Creating temporary directory for FamiStudio")?;
    let output = run_export(
        project,
        directory.path(),
        "famistudio-txt-export",
        "project.txt",
        &[],
    )
    .with_context(|| format!("Inspecting FamiStudio project {project:?}"))?;
    let text = fs::read_to_string(output)
        .with_context(|| format!("Reading FamiStudio text export for {project:?}"))?;
    parse(&text).with_context(|| format!("Parsing FamiStudio metadata for {project:?}"))
}

fn run_export(
    project: &Path,
    directory: &Path,
    command: &str,
    filename: &str,
    options: &[String],
) -> anyhow::Result<PathBuf> {
    ensure!(
        project
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("fms")),
        "Expected a .fms file, got {project:?}"
    );

    let source = fs::canonicalize(project)?;
    let executable = env::var_os("FAMISTUDIO")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("FamiStudio"));
    let executable = if executable.components().count() > 1 {
        std::path::absolute(executable)?
    } else {
        executable
    };

    let result = Command::new(&executable)
        .current_dir(directory)
        .arg(source)
        .args([command, filename])
        .args(options)
        .output()
        .with_context(|| format!("Starting {executable:?} (set FAMISTUDIO or check PATH)"))?;

    // FamiStudio 4.5.5 can report an input error on stdout and still exit zero.
    let output = directory.join(filename);
    if !result.status.success() || !output.symlink_metadata().is_ok_and(|meta| meta.is_file()) {
        let stdout = String::from_utf8_lossy(&result.stdout);
        let stderr = String::from_utf8_lossy(&result.stderr);
        let diagnostics = format!("{stdout}\n{stderr}");
        let reason = if result.status.success() {
            "no output file produced".to_owned()
        } else {
            result.status.to_string()
        };
        bail!(
            "FamiStudio {command} failed ({reason}) {}",
            diagnostics.trim()
        );
    }

    Ok(output)
}

fn parse(text: &str) -> anyhow::Result<Project> {
    let mut lines = text.trim_start_matches('\u{feff}').lines();
    let header = lines
        .next()
        .and_then(|line| line.strip_prefix("Project "))
        .context("Missing FamiStudio project header")?;

    let mut project = Project {
        name: attributes(header)?.remove("Name"),
        songs: Vec::new(),
        instruments: Vec::new(),
    };

    for line in lines {
        let line = line.trim_start();
        if let Some(fields) = line.strip_prefix("Instrument ") {
            let name = attributes(fields)?
                .remove("Name")
                .context("Missing instrument name")?;
            project.instruments.push(name);
        } else if let Some(fields) = line.strip_prefix("Song ") {
            let song = parse_song(fields, project.songs.len())?;
            project.songs.push(song);
        }
    }

    ensure!(
        !project.songs.is_empty(),
        "No songs in FamiStudio text export"
    );
    Ok(project)
}

fn parse_song(fields: &str, index: usize) -> anyhow::Result<Song> {
    let mut fields = attributes(fields)?;
    let name = fields.remove("Name").context("Missing song name")?;
    let length_patterns: usize = fields
        .get("Length")
        .context("Missing song length")?
        .parse()
        .with_context(|| format!("Invalid length for song {name:?}"))?;

    let point = fields.get("LoopPoint").context("Missing song loop point")?;
    let loop_point = if point == "-1" {
        None
    } else {
        let point = point
            .parse()
            .with_context(|| format!("Invalid loop point for song {name:?}"))?;
        Some(point)
    };

    ensure!(
        length_patterns > 0 && loop_point.is_none_or(|point| point < length_patterns),
        "Invalid length or loop point for song {name:?}"
    );

    Ok(Song {
        index,
        name,
        length_patterns,
        loop_point,
    })
}

// Attribute values escape quotes by doubling them. Backslashes are literal.
fn attributes(mut text: &str) -> anyhow::Result<BTreeMap<&str, String>> {
    let mut fields = BTreeMap::new();

    while !text.is_empty() {
        let (key, mut rest) = text
            .split_once("=\"")
            .context("Expected a quoted FamiStudio attribute")?;
        let mut value = String::new();

        loop {
            let (part, tail) = rest
                .split_once('"')
                .context("Unterminated FamiStudio attribute")?;
            value.push_str(part);

            if let Some(more) = tail.strip_prefix('"') {
                value.push('"');
                rest = more;
            } else {
                text = tail.trim_start();
                break;
            }
        }

        fields.insert(key, value);
    }

    Ok(fields)
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn keeps_song_order_repeated_names_and_loop_positions() -> anyhow::Result<()> {
        let project = parse(
            r#"Project Version="4.5.5" Name="Demo"
    Song Name="Title" Length="3" LoopPoint="-1"
    Song Name="Battle" LoopPoint="0" Length="8"
    Song Name="Title" PatternLength="16" Length="4" LoopPoint="2"
"#,
        )?;

        assert_eq!(project.name.as_deref(), Some("Demo"));
        let songs: Vec<_> = project
            .songs
            .iter()
            .map(|song| {
                (
                    song.index,
                    song.name.as_str(),
                    song.length_patterns,
                    song.loop_point,
                )
            })
            .collect();
        assert_eq!(
            songs,
            [
                (0, "Title", 3, None),
                (1, "Battle", 8, Some(0)),
                (2, "Title", 4, Some(2))
            ]
        );
        Ok(())
    }

    #[test]
    fn handles_unnamed_projects_quotes_and_literal_backslashes() -> anyhow::Result<()> {
        let project = parse(
            r#"Project Version="4.5.5"
    Instrument Name="NicolAR ""Guitar"" 01" Color="abc123"
    Instrument Name="saw \"
    Song Name="曲 • 07" Length="1" LoopPoint="0"
        Channel Type="Square1"
            Pattern Name="Intro"
"#,
        )?;

        assert!(project.name.is_none());
        assert_eq!(project.instruments, ["NicolAR \"Guitar\" 01", "saw \\"]);
        assert_eq!(project.songs[0].name, "曲 • 07");
        Ok(())
    }

    #[test]
    fn rejects_incomplete_or_invalid_metadata() {
        for text in [
            "",
            "Project Name=\"empty\"",
            "Project Name=\"unterminated",
            "Project Name=\"x\"\nSong Name=\"intro\" Length=\"2\"",
            "Project Name=\"x\"\nSong Name=\"intro\" Length=\"2\" LoopPoint=\"2\"",
        ] {
            assert!(parse(text).is_err(), "{text}");
        }
    }
}
