use std::{
    fs::{self, File},
    io::{Read, Seek, SeekFrom},
    path::Path,
};

use anyhow::{Context as _, bail, ensure};
use asset_pipeline_core::{Report, publish, validate_paths};

use crate::run_export;

/// Render settings for one song. Defaults to one pass at 44,100 Hz.
#[derive(Debug, Clone)]
pub struct AudioOptions {
    pub sample_rate: u32,
    /// OGG target in kbps, defaulting to 192. Leave unset for WAV.
    pub bitrate_kbps: Option<u32>,
    /// Source channel bits, starting with channel zero. None uses FamiStudio's mix.
    /// Match bits to your project. Selecting only absent channels can yield silence.
    pub channel_mask: Option<u32>,
    /// Number of plays, including the first pass.
    pub loops: u32,
}

impl Default for AudioOptions {
    fn default() -> Self {
        Self {
            sample_rate: 44_100,
            bitrate_kbps: None,
            channel_mask: None,
            loops: 1,
        }
    }
}

/// Render one zero-based project song to a WAV or OGG, selected by file extension.
/// Use [`crate::inspect`] to discover song indices.
pub fn export_song(
    project: &Path,
    song: usize,
    output: &Path,
    options: &AudioOptions,
) -> anyhow::Result<Report> {
    render(project, song, output, None, options)
}

/// Export the looping section to `output` and the one-time intro to `intro`.
///
/// Both paths must use the same format. The song needs a loop point after the
/// start. `options.loops` applies only to the loop. The report lists the loop first.
pub fn export_song_with_intro(
    project: &Path,
    song: usize,
    output: &Path,
    intro: &Path,
    options: &AudioOptions,
) -> anyhow::Result<Report> {
    render(project, song, output, Some(intro), options)
}

fn render(
    project: &Path,
    song: usize,
    output: &Path,
    intro: Option<&Path>,
    options: &AudioOptions,
) -> anyhow::Result<Report> {
    let inputs = vec![project.to_owned()];
    let mut outputs = vec![output.to_owned()];
    if let Some(path) = intro {
        outputs.push(path.to_owned());
    }

    validate_paths(&inputs, &outputs)?;

    let format = match output.extension() {
        Some(ext) if ext.eq_ignore_ascii_case("wav") => "wav",
        Some(ext) if ext.eq_ignore_ascii_case("ogg") => "ogg",
        _ => bail!("Expected a .wav or .ogg output, got {output:?}"),
    };
    let mut args = arguments(format, song, options)?;
    if let Some(path) = intro {
        ensure!(
            path.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case(format)),
            "Intro {path:?} must use the same .{format} format as {output:?}"
        );
        args.push(format!("-{format}-export-separate-intro"));
    }

    publish(&outputs, |staged| {
        let directory = staged[0].parent().context("Missing staging directory")?;
        let audio = run_export(
            project,
            directory,
            &format!("{format}-export"),
            &format!("song.{format}"),
            &args,
        )?;
        check_audio(&audio, format, options.sample_rate).context("Checking FamiStudio audio")?;

        if let Some(path) = intro {
            stage_intro(directory, &staged[1], format, options.sample_rate)
                .with_context(|| format!("Staging intro for {path:?}"))?;
        }

        fs::rename(audio, &staged[0]).context("Staging rendered song")
    })
    .with_context(|| format!("Exporting song {song} from {project:?} to {output:?}"))?;

    Ok(Report {
        inputs,
        outputs,
        warnings: Vec::new(),
    })
}

fn stage_intro(directory: &Path, staged: &Path, format: &str, rate: u32) -> anyhow::Result<()> {
    let source = directory.join(format!("song_Intro.{format}"));
    ensure!(
        source.symlink_metadata().is_ok_and(|meta| meta.is_file()),
        "FamiStudio produced no intro. Set a loop point after the start or export without a separate intro"
    );
    check_audio(&source, format, rate)?;

    // The intro destination may be on another filesystem.
    fs::copy(source, staged)?;
    Ok(())
}

fn arguments(format: &str, song: usize, options: &AudioOptions) -> anyhow::Result<Vec<String>> {
    ensure!(
        i32::try_from(song).is_ok(),
        "Song index {song} is too large"
    );
    ensure!(
        options.loops > 0 && i32::try_from(options.loops).is_ok(),
        "Expected a positive 32-bit loop count"
    );
    ensure!(
        matches!(options.sample_rate, 44100 | 48000)
            || (format == "wav" && matches!(options.sample_rate, 11025 | 22050)),
        "Unsupported {format} sample rate {} Hz",
        options.sample_rate
    );

    let mut args = vec![
        format!("-export-songs:{song}"),
        format!("-{format}-export-rate:{}", options.sample_rate),
        format!("-{format}-export-loop:{}", options.loops),
    ];

    if format == "ogg" {
        let bitrate = options.bitrate_kbps.unwrap_or(192);
        ensure!(
            matches!(bitrate, 96 | 112 | 128 | 160 | 192 | 224 | 256),
            "Unsupported OGG bitrate {bitrate} kbps"
        );
        args.push(format!("-ogg-export-bitrate:{bitrate}"));
    } else {
        ensure!(
            options.bitrate_kbps.is_none(),
            "Bitrate applies only to OGG"
        );
    }

    if let Some(mask) = options.channel_mask {
        ensure!(mask != 0, "Select at least one source channel");
        args.push(format!("-{format}-export-channels:{mask:x}"));
    }

    Ok(args)
}

// Check the PCM and Vorbis containers emitted by FamiStudio before publication.
fn check_audio(path: &Path, format: &str, rate: u32) -> anyhow::Result<()> {
    let mut file = File::open(path)?;
    let size = file.metadata()?.len();
    let mut header = [0; 44];
    file.read_exact(&mut header)?;

    if format == "wav" {
        let riff = u32::from_le_bytes(header[4..8].try_into()?);
        let data = u32::from_le_bytes(header[40..44].try_into()?);
        ensure!(
            &header[..4] == b"RIFF"
                && &header[8..16] == b"WAVEfmt "
                && &header[20..22] == b"\x01\x00"
                && matches!(header[22..24], [1 | 2, 0])
                && header[24..28] == rate.to_le_bytes()
                && &header[36..40] == b"data"
                && data > 0
                && data.is_multiple_of(2 * u32::from(header[22]))
                && size == u64::from(riff) + 8
                && size == u64::from(data) + 44,
            "Invalid or incomplete WAV output"
        );
    } else {
        ensure!(
            &header[..6] == b"OggS\x00\x02"
                && header[26] == 1
                && &header[28..35] == b"\x01vorbis"
                && header[39] > 0
                && header[40..44] == rate.to_le_bytes(),
            "Invalid Vorbis identification header"
        );

        // Follow each page's segment lengths to a complete end-of-stream page.
        file.rewind()?;
        loop {
            let mut page = [0; 27];
            file.read_exact(&mut page)?;
            ensure!(&page[..4] == b"OggS", "Invalid OGG page");
            let mut segments = [0; 255];
            let lengths = &mut segments[..usize::from(page[26])];
            file.read_exact(lengths)?;
            let bytes = lengths.iter().map(|&len| i64::from(len)).sum();
            let end = file.seek(SeekFrom::Current(bytes))?;

            if page[5] & 4 != 0 {
                ensure!(end == size && bytes > 0, "Invalid final OGG page");
                break;
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // One 16-bit mono sample at 44,100 Hz.
    const WAV: &[u8] = b"RIFF&\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0D\xac\0\0\x88X\x01\0\x02\0\x10\0data\x02\0\0\0\0\0";

    #[test]
    fn split_requires_distinct_paths_with_the_same_format() {
        let options = AudioOptions::default();
        let export = |intro: &str| {
            export_song_with_intro(
                Path::new("music.fms"),
                0,
                Path::new("loop.wav"),
                Path::new(intro),
                &options,
            )
            .unwrap_err()
            .to_string()
        };

        assert!(export("loop.wav").contains("conflicts"));
        assert!(export("intro.ogg").contains("same .wav format"));
    }

    #[test]
    fn stages_only_a_complete_intro() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let source = directory.path().join("song_Intro.wav");
        let staged = directory.path().join("staged");
        let stage = || stage_intro(directory.path(), &staged, "wav", 44100);

        assert!(stage().unwrap_err().to_string().contains("loop point"));
        fs::write(&source, &WAV[..44])?;
        assert!(stage().is_err());
        assert!(!staged.exists());

        fs::write(&source, WAV)?;
        stage()?;
        assert_eq!(fs::read(staged)?, WAV);
        Ok(())
    }

    #[test]
    fn renders_one_song_with_format_specific_options() {
        let options = AudioOptions::default();
        assert_eq!(
            arguments("ogg", 2, &options).unwrap(),
            [
                "-export-songs:2",
                "-ogg-export-rate:44100",
                "-ogg-export-loop:1",
                "-ogg-export-bitrate:192",
            ]
        );

        let options = AudioOptions {
            channel_mask: Some(0xff),
            sample_rate: 22050,
            loops: 2,
            ..options
        };
        assert_eq!(
            arguments("wav", 0, &options).unwrap(),
            [
                "-export-songs:0",
                "-wav-export-rate:22050",
                "-wav-export-loop:2",
                "-wav-export-channels:ff",
            ]
        );
        assert!(arguments("ogg", 0, &options).is_err());
    }

    #[test]
    fn rejects_options_that_famistudio_would_ignore() {
        let mut options = AudioOptions {
            bitrate_kbps: Some(192),
            ..Default::default()
        };
        assert!(arguments("wav", 1, &options).is_err());
        options.bitrate_kbps = Some(999);
        assert!(arguments("ogg", 1, &options).is_err());

        let mut options = AudioOptions {
            channel_mask: Some(0),
            ..Default::default()
        };
        assert!(arguments("wav", 1, &options).is_err());
        options.channel_mask = None;
        options.loops = 0;
        assert!(arguments("wav", 1, &options).is_err());
    }

    #[test]
    fn rejects_truncated_audio_even_when_the_tool_succeeds() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("song");

        fs::write(&file, WAV).unwrap();
        check_audio(&file, "wav", 44100).unwrap();

        fs::write(&file, &WAV[..44]).unwrap();
        assert!(check_audio(&file, "wav", 44100).is_err());

        // A Vorbis identification page with no end-of-stream page.
        let mut ogg = [0; 58];
        ogg[..6].copy_from_slice(b"OggS\x00\x02");
        ogg[26..35].copy_from_slice(b"\x01\x1e\x01vorbis");
        ogg[39] = 1;
        ogg[40..44].copy_from_slice(&44100u32.to_le_bytes());
        fs::write(&file, ogg).unwrap();
        assert!(check_audio(&file, "ogg", 44100).is_err());
    }
}
