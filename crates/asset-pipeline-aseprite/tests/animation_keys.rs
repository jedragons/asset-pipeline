use std::{fs, path::Path};

use aseprite::{AsepriteFile, ColorMode, LoopDirection};
use asset_pipeline_aseprite::export_atlas;

fn write_sprite(path: &Path, tags: &[&str]) -> anyhow::Result<()> {
    let mut ase = AsepriteFile::new(1, 1, ColorMode::Rgba);
    ase.add_layer("layer");
    ase.add_frame(100);

    for tag in tags {
        ase.add_tag(tag, 0..=0, LoopDirection::Forward)?;
    }

    ase.write_to(fs::File::create(path)?)?;
    Ok(())
}

#[test]
fn rejects_duplicate_keys_without_replacing_existing_outputs() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let png = dir.path().join("atlas.png");
    let json = dir.path().join("atlas.json");
    fs::write(&png, "old png")?;
    fs::write(&json, "old json")?;

    let hero = dir.path().join("hero.ase");
    let other = dir.path().join("hero.aseprite");
    let run = dir.path().join("hero-run.ase");
    write_sprite(&hero, &[])?;
    write_sprite(&other, &[])?;
    write_sprite(&run, &[])?;

    let check = |files: &[std::path::PathBuf], key: &str| {
        let error = export_atlas(files, &png, &json).unwrap_err().to_string();
        assert!(error.contains(&format!("Duplicate animation key {key:?}")));
        for path in files {
            assert!(error.contains(&format!("{path:?}")));
        }
    };

    check(&[hero.clone(), other], "hero");
    check(&[hero.clone(), hero.clone()], "hero");

    write_sprite(&hero, &["run"])?;
    check(&[run, hero.clone()], "hero-run");

    write_sprite(&hero, &["run", "run"])?;
    check(&[hero], "hero-run");

    assert_eq!(fs::read(png)?, b"old png");
    assert_eq!(fs::read(json)?, b"old json");
    Ok(())
}

#[test]
fn allows_same_stem_with_distinct_tags() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let first = dir.path().join("hero.ase");
    let second = dir.path().join("hero.aseprite");
    write_sprite(&first, &["idle"])?;
    write_sprite(&second, &["run"])?;

    let json = dir.path().join("atlas.json");
    export_atlas(&[first, second], &dir.path().join("atlas.png"), &json)?;

    let atlas: serde_json::Value = serde_json::from_slice(&fs::read(json)?)?;
    assert_eq!(atlas["animations"]["hero-idle"][0], "hero-idle-0");
    assert_eq!(atlas["animations"]["hero-run"][0], "hero-run-0");
    Ok(())
}
