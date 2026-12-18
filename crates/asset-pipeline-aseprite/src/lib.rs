use std::{
    collections::BTreeMap,
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context as _, bail};
use aseprite::{AsepriteFile, Tag};
use asset_pipeline_core::{Report, validate_paths};
use resvg::{
    tiny_skia::{self, PixmapPaint},
    usvg::Transform,
};
use serde::{Deserialize, Serialize};

struct Sprite {
    pixmap: tiny_skia::Pixmap,
    name: String,
    duration: u32,
}

/// Pack the supplied files in one PNG atlas with JSON frame metadata.
pub fn export_atlas(files: &[PathBuf], png: &Path, json: &Path) -> anyhow::Result<Report> {
    if files.is_empty() {
        bail!("An atlas requires at least one Aseprite file");
    }

    for path in files {
        if path.extension() != Some(OsStr::new("ase"))
            && path.extension() != Some(OsStr::new("aseprite"))
        {
            bail!("Expected an .ase or .aseprite file, got {path:?}");
        }
    }

    let outputs = vec![png.to_owned(), json.to_owned()];
    validate_paths(files, &outputs)?;

    let mut sprites = Vec::new();
    let mut animations = BTreeMap::new();
    let mut warnings = Vec::new();

    for path in files {
        let file_name = path.file_stem().unwrap_or_default().to_string_lossy();
        let file = fs::File::open(path).with_context(|| format!("Opening sprite {path:?}"))?;
        let ase = AsepriteFile::from_reader(file)
            .with_context(|| format!("Parsing Aseprite file {path:?}"))?;

        ase_read_sprites(
            ase,
            &file_name,
            &mut sprites,
            &mut animations,
            &mut warnings,
        )
        .with_context(|| format!("Rendering sprite {path:?}"))?;
    }

    let (atlas_size, sprites, frames) = pack_atlas(sprites);
    let mut image = tiny_skia::Pixmap::new(atlas_size, atlas_size).unwrap();

    for sprite in &sprites {
        let frame = &frames[&sprite.name];

        image.draw_pixmap(
            frame.x as i32,
            frame.y as i32,
            sprite.pixmap.as_ref(),
            &PixmapPaint::default(),
            Transform::default(),
            None,
        );
    }

    for output in &outputs {
        if let Some(parent) = output.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("Creating atlas output directory {parent:?}"))?;
        }
    }

    image
        .save_png(png)
        .with_context(|| format!("Saving atlas PNG to {png:?}"))?;

    let metadata = serde_json::to_string(&AtlasMeta { animations, frames })
        .context("Serializing atlas JSON")?;
    fs::write(json, metadata).with_context(|| format!("Saving atlas JSON to {json:?}"))?;

    Ok(Report {
        inputs: files.to_vec(),
        outputs,
        warnings,
    })
}

fn ase_read_sprites(
    ase: AsepriteFile,
    name: &str,
    sprites: &mut Vec<Sprite>,
    animations: &mut BTreeMap<String, Vec<String>>,
    warnings: &mut Vec<String>,
) -> anyhow::Result<()> {
    if ase.tags().is_empty() {
        let mut animation = Vec::new();
        for (frame_index, frame) in ase.frames().iter().enumerate() {
            let name = read_frame(&ase, name, sprites, frame_index, frame, None, warnings)?;
            animation.push(name);
        }

        // TODO: check for duplicates
        animations.insert(name.to_owned(), animation);
    } else {
        for tag in ase.tags() {
            let mut animation = Vec::new();
            for frame_index in tag.from_frame..=tag.to_frame {
                let frame = &ase.frames()[frame_index];
                let name =
                    read_frame(&ase, name, sprites, frame_index, frame, Some(tag), warnings)?;
                animation.push(name);
            }
            let animation_name = format!("{}-{}", name, tag.name.clone());

            // TODO: check for duplicates
            animations.insert(animation_name, animation);
        }
    }

    Ok(())
}

fn read_frame(
    ase: &AsepriteFile,
    name: &str,
    sprites: &mut Vec<Sprite>,
    frame_index: usize,
    frame: &aseprite::Frame,
    tag: Option<&Tag>,
    warnings: &mut Vec<String>,
) -> Result<String, anyhow::Error> {
    let mut pixmap = tiny_skia::Pixmap::new(ase.width() as u32, ase.height() as u32).unwrap();
    for (layer_index, layer_meta) in ase.layers().iter().enumerate() {
        let layer = ase
            .layer_ref(layer_index)
            .with_context(|| format!("Ase does not contain layer with index {layer_index}"))?;

        let cel = ase.cel(layer, frame_index).with_context(|| {
            format!("Ase does not contain cel for layer {layer_index} and frame {frame_index}")
        })?;

        let (pixels, x, y) = match cel.kind {
            aseprite::CelKind::Raw { ref pixels, x, y } => (pixels, x, y),
            aseprite::CelKind::Compressed {
                ref pixels, x, y, ..
            } => (pixels, x, y),
            _ => {
                warnings.push(format!(
                    "{name}: cel at layer {} and frame {} has unsupported kind",
                    layer_meta.name, frame_index
                ));
                continue;
            }
        };

        // TODO: sort by z-order
        let frame_pixmap = tiny_skia::Pixmap::try_from(pixels.clone())?;
        pixmap.as_mut().draw_pixmap(
            x as i32,
            y as i32,
            frame_pixmap.as_ref(),
            &PixmapPaint::default(),
            Transform::default(),
            None,
        );
    }

    let name = match tag {
        None => format!("{name}-{frame_index}"),
        Some(tag) => format!("{name}-{}-{}", tag.name, frame_index - tag.from_frame),
    };

    sprites.push(Sprite {
        pixmap,
        name: name.clone(),
        duration: frame.duration_ms as u32,
    });

    Ok(name)
}

fn try_pack_shelf(sprites: &[Sprite], atlas_size: u32) -> Option<BTreeMap<String, AtlasFrame>> {
    let mut frames = BTreeMap::new();

    let mut cursor_x = 0u32;
    let mut cursor_y = 0u32;
    let mut shelf_height = 0u32;

    for sprite in sprites {
        let (w, h) = (sprite.pixmap.width(), sprite.pixmap.height());

        if w > atlas_size {
            return None;
        }

        if cursor_x + w > atlas_size {
            cursor_x = 0;
            cursor_y += shelf_height;
            shelf_height = 0;
        }

        if cursor_y + h > atlas_size {
            return None;
        }

        // TODO: check for duplicates
        frames.insert(
            sprite.name.clone(),
            AtlasFrame {
                x: cursor_x,
                y: cursor_y,
                w,
                h,
                duration: sprite.duration,
            },
        );

        cursor_x += w;
        shelf_height = shelf_height.max(h);
    }

    Some(frames)
}

fn pack_atlas(mut sprites: Vec<Sprite>) -> (u32, Vec<Sprite>, BTreeMap<String, AtlasFrame>) {
    sprites.sort_by_key(|b| std::cmp::Reverse(b.pixmap.height()));

    let mut size = 16u32;
    loop {
        if let Some(frames) = try_pack_shelf(&sprites, size) {
            return (size, sprites, frames);
        }
        size *= 2;

        if size > 2048 {
            panic!("Sprites do not fit into an 8192x8192 atlas");
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
struct AtlasMeta {
    animations: BTreeMap<String, Vec<String>>,
    frames: BTreeMap<String, AtlasFrame>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
struct AtlasFrame {
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    duration: u32,
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::export_atlas;

    #[test]
    fn validates_all_inputs_before_opening_files() {
        let png = Path::new("atlas.png");
        let json = Path::new("atlas.json");
        let inputs = ["missing.ase".into(), "invalid.png".into()];

        assert!(export_atlas(&[], png, json).is_err());

        let error = export_atlas(&inputs, png, json).unwrap_err();

        assert!(error.to_string().contains("invalid.png"));
    }
}
