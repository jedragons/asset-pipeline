use std::{fs, path::Path};

use anyhow::Context as _;
use asset_pipeline_core::{Report, validate_paths};

use crate::svg::{read_square_svg, render_svgs_square, render_svgs_square_scaled};

mod svg;

const ANDROID_DENSITIES: &[(&str, f32)] = &[
    ("mdpi", 1.0),
    ("hdpi", 1.5),
    ("xhdpi", 2.0),
    ("xxhdpi", 3.0),
    ("xxxhdpi", 4.0),
];

const ADAPTIVE_ICON_DP: f32 = 108.0;
const LEGACY_ICON_DP: f32 = 48.0;
const SAFE_SCALE: f32 = 0.55;

/// Write adaptive and legacy launcher resources directly into an Android res directory.
pub fn export_android(
    background: &Path,
    foreground: &Path,
    res_dir: &Path,
) -> anyhow::Result<Report> {
    let inputs = vec![background.to_owned(), foreground.to_owned()];
    let mut outputs = Vec::new();

    for (density, _) in ANDROID_DENSITIES {
        let directory = res_dir.join(format!("mipmap-{density}"));
        outputs.push(directory.join("ic_launcher_background.png"));
        outputs.push(directory.join("ic_launcher_foreground.png"));
        outputs.push(directory.join("ic_launcher.png"));
    }

    let anydpi_dir = res_dir.join("mipmap-anydpi-v26");
    let adaptive = anydpi_dir.join("ic_launcher.xml");
    let round = anydpi_dir.join("ic_launcher_round.xml");
    outputs.extend([adaptive.clone(), round.clone()]);
    validate_paths(&inputs, &outputs)?;

    let background = read_square_svg(background)?;
    let foreground = read_square_svg(foreground)?;

    let (icon_sets, _) = outputs.as_chunks::<3>();

    for ((density, scale), [background_png, foreground_png, legacy_png]) in
        ANDROID_DENSITIES.iter().zip(icon_sets)
    {
        let directory = res_dir.join(format!("mipmap-{density}"));
        fs::create_dir_all(&directory)
            .with_context(|| format!("Creating directory {directory:?}"))?;

        let adaptive_px = (ADAPTIVE_ICON_DP * scale).round() as u32;
        render_svgs_square(adaptive_px, &[&background])?
            .save_png(background_png)
            .with_context(|| format!("Writing icon {background_png:?}"))?;
        render_svgs_square_scaled(adaptive_px, &[(&foreground, SAFE_SCALE)])?
            .save_png(foreground_png)
            .with_context(|| format!("Writing icon {foreground_png:?}"))?;

        let legacy_px = (LEGACY_ICON_DP * scale).round() as u32;
        render_svgs_square(legacy_px, &[&background, &foreground])?
            .save_png(legacy_png)
            .with_context(|| format!("Writing icon {legacy_png:?}"))?;
    }

    fs::create_dir_all(&anydpi_dir)
        .with_context(|| format!("Creating directory {anydpi_dir:?}"))?;
    let adaptive_icon_xml = r#"<?xml version="1.0" encoding="utf-8"?>
<adaptive-icon xmlns:android="http://schemas.android.com/apk/res/android">
    <background android:drawable="@mipmap/ic_launcher_background"/>
    <foreground android:drawable="@mipmap/ic_launcher_foreground"/>
</adaptive-icon>
"#;
    fs::write(&adaptive, adaptive_icon_xml).with_context(|| format!("Writing {adaptive:?}"))?;
    fs::write(&round, adaptive_icon_xml).with_context(|| format!("Writing {round:?}"))?;

    Ok(Report {
        inputs,
        outputs,
        warnings: Vec::new(),
    })
}

const IOS_ICON_PX: u32 = 1024;

/// Write the icon and Contents.json directly into an iOS app icon set.
pub fn export_ios(
    background: &Path,
    foreground: &Path,
    app_icon_set: &Path,
) -> anyhow::Result<Report> {
    let inputs = vec![background.to_owned(), foreground.to_owned()];
    let output_png = app_icon_set.join("icon-1024.png");
    let output_json = app_icon_set.join("Contents.json");
    let outputs = vec![output_png.clone(), output_json.clone()];
    validate_paths(&inputs, &outputs)?;

    let background = read_square_svg(background)?;
    let foreground = read_square_svg(foreground)?;

    fs::create_dir_all(app_icon_set)
        .with_context(|| format!("Creating directory {app_icon_set:?}"))?;
    render_svgs_square(IOS_ICON_PX, &[&background, &foreground])?
        .save_png(&output_png)
        .with_context(|| format!("Writing {output_png:?}"))?;

    let contents_json = r#"{
  "images" : [
    {
      "filename" : "icon-1024.png",
      "idiom" : "universal",
      "platform" : "ios",
      "size" : "1024x1024"
    }
  ],
  "info" : {
    "author" : "xcode",
    "version" : 1
  }
}
"#;
    fs::write(&output_json, contents_json).with_context(|| format!("Writing {output_json:?}"))?;

    Ok(Report {
        inputs,
        outputs,
        warnings: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{export_android, export_ios};

    #[test]
    fn detects_conflicts_even_in_the_last_generated_file() {
        let background = Path::new("background.svg");
        let output = Path::new("icons");

        let android = output.join("mipmap-anydpi-v26/ic_launcher_round.xml");
        let error = export_android(background, &android, output).unwrap_err();

        assert!(error.to_string().contains("conflicts"));

        let ios = output.join("Contents.json");
        let error = export_ios(background, &ios, output).unwrap_err();

        assert!(error.to_string().contains("conflicts"));
    }
}
