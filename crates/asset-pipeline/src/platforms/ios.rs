use std::{fs, path::Path};

use anyhow::Context as _;

use crate::assets::svg::{read_square_svg, render_svgs_square};

const IOS_ICON_PX: u32 = 1024;

pub fn build(input: &Path, output: &Path) -> anyhow::Result<()> {
    let art = input.join("art");
    let icon_bg = read_square_svg(art.join("icon-background.svg"))?;
    let icon_fg = read_square_svg(art.join("icon-foreground.svg"))?;

    let app_icons = output
        .join("ios")
        .join("Assets.xcassets")
        .join("AppIcon.appiconset");
    let output_png = app_icons.join("icon-1024.png");
    let output_json = app_icons.join("Contents.json");

    fs::create_dir_all(&app_icons).with_context(|| format!("Creating directory {app_icons:?}"))?;
    render_svgs_square(IOS_ICON_PX, &[&icon_bg, &icon_fg])?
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

    println!("TASK: generated iOS icon {output_png:?}");
    println!("TASK: generated iOS icon description {output_json:?}");

    Ok(())
}
