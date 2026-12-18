use std::{fs, path::Path};

use anyhow::Context as _;

use crate::{
    assets::svg::{read_square_svg, render_svgs_square, render_svgs_square_scaled},
    platforms::common::{SpriteGroup, build_atlases},
};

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

pub fn build(input: &Path, output: &Path, sprite_groups: &[SpriteGroup]) -> anyhow::Result<()> {
    let android = output.join("android");
    let res = android.join("res");

    build_atlases(sprite_groups, &android.join("assets"))?;
    write_values(&res.join("values").join("strings.xml"))?;
    build_icons(input, &res)?;

    Ok(())
}

fn write_values(output: &Path) -> anyhow::Result<()> {
    let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<resources>
    <string name="app_name">Alienwave</string>
</resources>"#;

    if let Some(values_dir) = output.parent() {
        fs::create_dir_all(values_dir)
            .with_context(|| format!("Creating directory {values_dir:?}"))?;
    }

    fs::write(output, xml).with_context(|| format!("Writing Android values {output:?}"))?;
    println!("TASK: generated Android values {output:?}");

    Ok(())
}

fn build_icons(input: &Path, res: &Path) -> anyhow::Result<()> {
    let art = input.join("art");
    let icon_bg = read_square_svg(art.join("icon-background.svg"))?;
    let icon_fg = read_square_svg(art.join("icon-foreground.svg"))?;

    let anydpi_dir = res.join("mipmap-anydpi-v26");
    let anydpi_ic = anydpi_dir.join("ic_launcher.xml");
    let anydpi_ic_round = anydpi_dir.join("ic_launcher_round.xml");

    for (density, scale) in ANDROID_DENSITIES {
        let mipmap_dir = res.join(format!("mipmap-{density}"));
        let ic_bg = mipmap_dir.join("ic_launcher_background.png");
        let ic_fg = mipmap_dir.join("ic_launcher_foreground.png");
        let ic = mipmap_dir.join("ic_launcher.png");

        fs::create_dir_all(&mipmap_dir)
            .with_context(|| format!("Creating directory {mipmap_dir:?}"))?;

        let adaptive_px = (ADAPTIVE_ICON_DP * scale).round() as u32;
        render_svgs_square(adaptive_px, &[&icon_bg])?
            .save_png(&ic_bg)
            .with_context(|| format!("Writing icon {ic_bg:?}"))?;
        render_svgs_square_scaled(adaptive_px, &[(&icon_fg, SAFE_SCALE)])?
            .save_png(&ic_fg)
            .with_context(|| format!("Writing icon {ic_fg:?}"))?;

        let legacy_px = (LEGACY_ICON_DP * scale).round() as u32;
        render_svgs_square(legacy_px, &[&icon_bg, &icon_fg])?
            .save_png(&ic)
            .with_context(|| format!("Writing icon {ic:?}"))?;

        println!("TASK: generated Android icon {ic_bg:?}");
        println!("TASK: generated Android icon {ic_fg:?}");
        println!("TASK: generated Android icon {ic:?}");
    }

    fs::create_dir_all(&anydpi_dir)
        .with_context(|| format!("Creating directory {anydpi_dir:?}"))?;
    let adaptive_icon_xml = r#"<?xml version="1.0" encoding="utf-8"?>
<adaptive-icon xmlns:android="http://schemas.android.com/apk/res/android">
    <background android:drawable="@mipmap/ic_launcher_background"/>
    <foreground android:drawable="@mipmap/ic_launcher_foreground"/>
</adaptive-icon>
"#;
    fs::write(&anydpi_ic, adaptive_icon_xml).with_context(|| format!("Writing {anydpi_ic:?}"))?;
    fs::write(&anydpi_ic_round, adaptive_icon_xml)
        .with_context(|| format!("Writing {anydpi_ic_round:?}"))?;

    println!("TASK: generated Android XML icon {anydpi_ic:?}");
    println!("TASK: generated Android XML round icon {anydpi_ic_round:?}");

    Ok(())
}
