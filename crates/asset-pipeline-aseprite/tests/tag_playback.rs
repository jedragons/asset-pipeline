use std::fs;

use aseprite::{AsepriteFile, ColorMode, LoopDirection};
use asset_pipeline_aseprite::export_atlas;
use serde_json::{Value, json};

#[test]
fn preserves_tag_playback_without_reordering_or_repeating_frames() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let sprite = dir.path().join("hero.ase");
    let png = dir.path().join("atlas.png");
    let json = dir.path().join("atlas.json");

    let mut ase = AsepriteFile::new(1, 1, ColorMode::Rgba);
    ase.add_layer("layer");
    ase.add_frame(75);
    ase.add_frame(160);
    ase.write_to(fs::File::create(&sprite)?)?;

    export_atlas(std::slice::from_ref(&sprite), &png, &json)?;
    let plain: Value = serde_json::from_slice(&fs::read(&json)?)?;
    assert!(plain.get("playback").is_none());

    ase.add_tag("idle", 0..=0, LoopDirection::Forward)?;
    ase.add_tag_with("back", 0..=1, LoopDirection::Reverse, 1)?;
    ase.add_tag_with("jump", 0..=1, LoopDirection::PingPong, 3)?;
    ase.add_tag_with("wave", 0..=1, LoopDirection::PingPongReverse, 7)?;
    ase.write_to(fs::File::create(&sprite)?)?;

    export_atlas(&[sprite], &png, &json)?;
    let atlas: Value = serde_json::from_slice(&fs::read(json)?)?;

    assert_eq!(
        atlas["playback"],
        json!({
            "hero-idle": { "direction": "forward", "repeat": 0 },
            "hero-back": { "direction": "reverse", "repeat": 1 },
            "hero-jump": { "direction": "pingpong", "repeat": 3 },
            "hero-wave": { "direction": "pingpong_reverse", "repeat": 7 }
        })
    );
    assert_eq!(
        atlas["animations"]["hero-wave"],
        json!(["hero-wave-0", "hero-wave-1"])
    );
    assert_eq!(atlas["frames"]["hero-wave-0"]["duration"], 75);
    assert_eq!(atlas["frames"]["hero-wave-1"]["duration"], 160);
    Ok(())
}

#[test]
fn invalid_tag_ranges_preserve_previous_outputs() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let sprite = dir.path().join("hero.ase");
    let png = dir.path().join("atlas.png");
    let json = dir.path().join("atlas.json");
    fs::write(&png, "previous image")?;
    fs::write(&json, "previous metadata")?;

    for (first, last) in [(1, 0), (0, 2)] {
        let mut ase = AsepriteFile::new(1, 1, ColorMode::Rgba);
        ase.add_layer("layer");
        // Construct the tag first so the writer accepts a range beyond the last frame.
        ase.add_tag("run", first..=last, LoopDirection::Forward)?;
        ase.add_frame(75);
        ase.add_frame(160);
        ase.write_to(fs::File::create(&sprite)?)?;

        let error = export_atlas(std::slice::from_ref(&sprite), &png, &json).unwrap_err();
        let message = error.to_string();

        assert!(message.contains("hero.ase"));
        assert!(message.contains("run"));
        assert!(message.contains(&format!("{first}..={last}")));
    }

    assert_eq!(fs::read(png)?, b"previous image");
    assert_eq!(fs::read(json)?, b"previous metadata");
    Ok(())
}
