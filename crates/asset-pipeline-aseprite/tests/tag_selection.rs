use std::{fs, path::Path};

use aseprite::{AsepriteFile, ColorMode, LoopDirection, Pixels};
use asset_pipeline_aseprite::{AtlasOptions, export_atlas_with_options};
use resvg::tiny_skia::Pixmap;
use serde_json::{Value, json};

fn write_sprite(path: &Path, tags: &[&str]) -> anyhow::Result<()> {
    let mut ase = AsepriteFile::new(1, 1, ColorMode::Rgba);
    let layer = ase.add_layer("color");
    ase.add_frame(75);
    ase.add_frame(160);
    let red = Pixels::new(vec![255, 0, 0, 255], 1, 1, ColorMode::Rgba)?;
    ase.set_cel(layer, 0, red, 0, 0)?;
    ase.set_linked_cel(layer, 1, 0)?;

    for name in tags {
        ase.add_tag_with(name, 1..=1, LoopDirection::Reverse, 3)?;
    }

    ase.write_to(fs::File::create(path)?)?;
    Ok(())
}

#[test]
fn selects_one_tag_per_input_and_resolves_links_outside_it() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let png = dir.path().join("atlas.png");
    let json = dir.path().join("atlas.json");
    let hero = dir.path().join("hero.ase");
    let rival = dir.path().join("rival.aseprite");
    write_sprite(&hero, &["Run", "run", "run"])?;
    write_sprite(&rival, &["idle", "Run"])?;

    let options = AtlasOptions {
        tag: Some("Run".into()),
        ..Default::default()
    };
    let report = export_atlas_with_options(&[hero, rival], &png, &json, &options)?;
    assert!(report.warnings.is_empty());

    let atlas: Value = serde_json::from_slice(&fs::read(json)?)?;
    let image = Pixmap::load_png(png)?;
    assert_eq!(
        atlas["animations"],
        json!({
            "hero-Run": ["hero-Run-0"],
            "rival-Run": ["rival-Run-0"]
        })
    );
    assert_eq!(atlas["frames"].as_object().unwrap().len(), 2);
    assert_eq!(atlas["playback"].as_object().unwrap().len(), 2);

    for key in ["hero-Run", "rival-Run"] {
        assert_eq!(
            atlas["playback"][key],
            json!({"direction": "reverse", "repeat": 3})
        );
        let frame = &atlas["frames"][format!("{key}-0")];
        assert_eq!(frame["duration"], 160);
        let x = frame["x"].as_u64().unwrap() as u32;
        let y = frame["y"].as_u64().unwrap() as u32;
        assert_eq!(image.pixel(x, y).unwrap().red(), 255);
    }

    Ok(())
}

#[test]
fn missing_or_ambiguous_tag_in_later_input_preserves_outputs() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let png = dir.path().join("atlas.png");
    let json = dir.path().join("atlas.json");
    fs::write(&png, "old png")?;
    fs::write(&json, "old json")?;

    let files = [dir.path().join("hero.ase"), dir.path().join("rival.ase")];
    write_sprite(&files[0], &["Run"])?;
    let options = AtlasOptions {
        tag: Some("Run".into()),
        ..Default::default()
    };

    for tags in [&[][..], &["run"], &["Run", "Run"]] {
        write_sprite(&files[1], tags)?;
        let error = export_atlas_with_options(&files, &png, &json, &options).unwrap_err();
        assert!(error.to_string().contains("rival.ase"));
        assert!(error.to_string().contains("Run"));
        assert_eq!(fs::read(&png)?, b"old png");
        assert_eq!(fs::read(&json)?, b"old json");
    }

    Ok(())
}
