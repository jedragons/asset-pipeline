use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};

use anyhow::Context as _;

use crate::assets::atlas::Atlas;

pub struct SpriteGroup {
    name: OsString,
    files: Vec<PathBuf>,
}

pub fn discover_sprite_groups(input: &Path) -> anyhow::Result<Vec<SpriteGroup>> {
    let sprites_dir = input.join("sprites");
    let entries = fs::read_dir(&sprites_dir)
        .with_context(|| format!("Reading sprites directory {sprites_dir:?}"))?;
    let mut sprite_groups = Vec::new();

    for entry in entries {
        let path = entry
            .with_context(|| format!("Reading an entry in {sprites_dir:?}"))?
            .path();

        if !path.is_dir() {
            println!("WARNING: `{path:?}` is not a directory");
        }

        let entries = path
            .read_dir()
            .with_context(|| format!("Reading entry {path:?}"))?;
        let mut files = Vec::new();

        for entry in entries {
            let file = entry
                .with_context(|| format!("Reading an entry in {path:?}"))?
                .path();
            files.push(file.canonicalize().unwrap_or(file));
        }

        if files.is_empty() {
            continue;
        }

        sprite_groups.push(SpriteGroup {
            name: path.file_name().unwrap_or_default().to_owned(),
            files,
        });
    }

    Ok(sprite_groups)
}

pub fn build_atlases(groups: &[SpriteGroup], output: &Path) -> anyhow::Result<()> {
    for group in groups {
        let output = output.join("sprites").join(&group.name);
        let json = output.with_extension("json");
        let png = output.with_extension("png");
        let json = json.canonicalize().unwrap_or(json);
        let png = png.canonicalize().unwrap_or(png);

        let atlas = Atlas::from_files(&group.files)
            .with_context(|| format!("Loading atlas for sprite group {:?}", group.name))?;

        if let Some(parent) = json.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("Creating atlas output directory {parent:?}"))?;
        }

        atlas.save(&json, &png)?;

        println!("TASK: generated atlas image {png:?}");
        println!("TASK: generated atlas metadata {json:?}");
    }

    Ok(())
}
