use std::{fs, path::Path};

use aseprite::{AsepriteFile, ColorMode, LoopDirection, Pixels};
use asset_pipeline_aseprite::{AtlasOptions, export_atlas_with_options};
use resvg::tiny_skia::Pixmap;
use serde_json::{Value, json};

fn write_sprite(path: &Path) -> anyhow::Result<()> {
    let mut ase = AsepriteFile::new(1, 1, ColorMode::Rgba);
    let layer = ase.add_layer("Body");
    for duration in [75, 120, 160, 210] {
        ase.add_frame(duration);
    }

    let red = Pixels::new(vec![255, 0, 0, 255], 1, 1, ColorMode::Rgba)?;
    ase.set_cel(layer, 0, red, 0, 0)?;
    ase.set_linked_cel(layer, 3, 0)?;
    ase.add_tag("Idle", 0..=0, LoopDirection::Forward)?;
    ase.add_tag_with("Run", 2..=3, LoopDirection::Reverse, 4)?;
    ase.write_to(fs::File::create(path)?)?;
    Ok(())
}

#[test]
fn timeline_ranges_include_gaps_and_tag_ranges_keep_original_offsets() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let files = [dir.path().join("hero.ase")];
    let png = dir.path().join("atlas.png");
    let json = dir.path().join("atlas.json");
    write_sprite(&files[0])?;

    let options = AtlasOptions {
        frame_range: Some(1..=2),
        ..Default::default()
    };
    export_atlas_with_options(&files, &png, &json, &options)?;

    let atlas: Value = serde_json::from_slice(&fs::read(&json)?)?;
    assert_eq!(atlas["animations"], json!({"hero": ["hero-1", "hero-2"]}));
    assert!(atlas.get("playback").is_none());
    assert_eq!(atlas["frames"]["hero-1"]["duration"], 120);
    assert_eq!(atlas["frames"]["hero-2"]["duration"], 160);

    let options = AtlasOptions {
        tag: Some("Run".into()),
        layer: Some("Body".into()),
        frame_range: Some(1..=1),
    };
    export_atlas_with_options(&files, &png, &json, &options)?;

    let atlas: Value = serde_json::from_slice(&fs::read(json)?)?;
    assert_eq!(atlas["animations"], json!({"hero-Run": ["hero-Run-1"]}));
    assert_eq!(
        atlas["playback"]["hero-Run"],
        json!({"direction":"reverse", "repeat":4})
    );
    assert_eq!(atlas["frames"]["hero-Run-1"]["duration"], 210);
    assert_eq!(Pixmap::load_png(png)?.pixel(0, 0).unwrap().red(), 255);
    Ok(())
}

#[test]
fn invalid_ranges_leave_previous_outputs_untouched() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let files = [dir.path().join("hero.ase")];
    let png = dir.path().join("atlas.png");
    let json = dir.path().join("atlas.json");
    write_sprite(&files[0])?;
    fs::write(&png, "old png")?;
    fs::write(&json, "old json")?;

    for (tag, start, end) in [
        (None, 2, 1),
        (None, 0, 4),
        (Some("Run"), 0, 2),
        (Some("Idle"), 0, usize::MAX),
    ] {
        let options = AtlasOptions {
            tag: tag.map(str::to_owned),
            frame_range: Some(start..=end),
            ..Default::default()
        };
        let error = export_atlas_with_options(&files, &png, &json, &options).unwrap_err();
        assert!(error.to_string().contains("hero.ase"));
        assert!(error.to_string().contains(&format!("{start}..={end}")));
        assert_eq!(fs::read(&png)?, b"old png");
        assert_eq!(fs::read(&json)?, b"old json");
    }

    Ok(())
}
