use std::fs;

use aseprite::{AsepriteFile, ColorMode, LayerOptions, LoopDirection, Pixels};
use asset_pipeline_aseprite::{AtlasOptions, export_atlas_with_options};
use resvg::tiny_skia::Pixmap;

#[test]
fn selects_hidden_layers_and_groups_without_revealing_hidden_children() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let sprite = dir.path().join("hero.ase");
    let png = dir.path().join("atlas.png");
    let json = dir.path().join("atlas.json");

    let hidden = || LayerOptions {
        visible: false,
        ..Default::default()
    };
    let mut ase = AsepriteFile::new(1, 1, ColorMode::Rgba);
    let root = ase.add_layer("Eyes");
    let body = ase.add_group_with("Body", hidden());
    let face = ase.add_group_in_with("Face", body, hidden());
    let skin = ase.add_layer_in("Skin", face);
    let eyes = ase.add_layer_in_with("Eyes", face, hidden());

    ase.add_frame(75);
    ase.add_frame(160);
    ase.add_tag("Idle", 0..=0, LoopDirection::Forward)?;
    ase.add_tag("Run", 1..=1, LoopDirection::Forward)?;

    for (layer, value) in [(root, 10), (skin, 20), (eyes, 30)] {
        let pixels = Pixels::new(vec![value, 0, 0, 255], 1, 1, ColorMode::Rgba)?;
        ase.set_cel(layer, 0, pixels, 0, 0)?;
        ase.set_linked_cel(layer, 1, 0)?;
    }
    ase.write_to(fs::File::create(&sprite)?)?;

    for (layer, expected) in [("/Eyes", 10), ("Face", 20), ("Body/Face/Eyes", 30)] {
        let options = AtlasOptions {
            tag: Some("Run".into()),
            layer: Some(layer.into()),
            ..Default::default()
        };
        export_atlas_with_options(std::slice::from_ref(&sprite), &png, &json, &options)?;

        let image = Pixmap::load_png(&png)?;
        assert_eq!(image.pixel(0, 0).unwrap().red(), expected);
        let atlas: serde_json::Value = serde_json::from_slice(&fs::read(&json)?)?;
        assert_eq!(atlas["frames"].as_object().unwrap().len(), 1);
        assert_eq!(atlas["frames"]["hero-Run-0"]["duration"], 160);
    }

    Ok(())
}

#[test]
fn rejects_missing_and_ambiguous_layers_before_publication() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let files = [dir.path().join("hero.ase"), dir.path().join("other.ase")];
    let png = dir.path().join("atlas.png");
    let json = dir.path().join("atlas.json");
    fs::write(&png, "old png")?;
    fs::write(&json, "old json")?;

    for (file, names) in files.iter().zip([["Eyes", "Hat"], ["Eyes", "Eyes"]]) {
        let mut ase = AsepriteFile::new(1, 1, ColorMode::Rgba);
        let face = ase.add_group("Face");
        for name in names {
            ase.add_layer_in(name, face);
        }
        ase.add_frame(75);
        ase.write_to(fs::File::create(file)?)?;
    }

    for layer in ["Eyes", "Face/Eyes", "Hat"] {
        let options = AtlasOptions {
            layer: Some(layer.into()),
            ..Default::default()
        };
        let error = export_atlas_with_options(&files, &png, &json, &options).unwrap_err();
        assert!(error.to_string().contains("other.ase"));
        assert!(error.to_string().contains(layer));
        assert_eq!(fs::read(&png)?, b"old png");
        assert_eq!(fs::read(&json)?, b"old json");
    }

    Ok(())
}
