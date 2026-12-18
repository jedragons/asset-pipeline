use std::{
    collections::BTreeMap,
    ffi::OsStr,
    fs,
    ops::{Range, RangeInclusive},
    path::{Path, PathBuf},
};

use anyhow::{Context as _, bail};
use aseprite::{AsepriteFile, CelKind, ColorMode, LayerKind, LayerRef, Pixels, Tag};
use asset_pipeline_core::{Report, publish, validate_paths};
use resvg::{
    tiny_skia::{self, BlendMode, PixmapPaint},
    usvg::Transform,
};
use serde::{Deserialize, Serialize};

const MAX_ATLAS_SIZE: u32 = 2048;

struct Sprite {
    pixmap: tiny_skia::Pixmap,
    name: String,
    duration: u32,
}

/// Selection applied to every input in the atlas.
#[derive(Debug, Default)]
pub struct AtlasOptions {
    /// Export only this exact, case-sensitive tag. Each input must contain it once.
    pub tag: Option<String>,
    /// Select a unique layer or group name, or a full path such as `Face/Eyes`.
    /// Prefix a root name with `/` to disambiguate it. Matching is case-sensitive.
    /// The selection is shown even under hidden parents. Children keep their visibility.
    pub layer: Option<String>,
    /// Inclusive zero-based offsets within the selected tag, or the full timeline.
    /// Without a tag, a range exports one animation including any untagged frames.
    /// Frame names retain their original tag or timeline offsets.
    pub frame_range: Option<RangeInclusive<usize>>,
}

/// Pack the supplied files in one PNG atlas with JSON frame metadata.
///
/// Animation frames stay in source order. Tagged animations also have a
/// `playback` entry with their direction and repeat count (0 means unspecified).
pub fn export_atlas(files: &[PathBuf], png: &Path, json: &Path) -> anyhow::Result<Report> {
    export_atlas_with_options(files, png, json, &AtlasOptions::default())
}

/// Pack the selected animations using the same atlas format as [`export_atlas`].
pub fn export_atlas_with_options(
    files: &[PathBuf],
    png: &Path,
    json: &Path,
    options: &AtlasOptions,
) -> anyhow::Result<Report> {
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
    let mut playback = BTreeMap::new();
    let mut sources = BTreeMap::new();
    let mut warnings = Vec::new();

    for path in files {
        let file_name = path.file_stem().unwrap_or_default().to_string_lossy();
        let file = fs::File::open(path).with_context(|| format!("Opening sprite {path:?}"))?;
        let ase = AsepriteFile::from_reader(file)
            .with_context(|| format!("Parsing Aseprite file {path:?}"))?;

        let selections = selected_frames(&ase, options, path)?;
        let layers = visible_layers(&ase, options.layer.as_deref(), path)?;

        for selection in &selections {
            let key = selection.name(&file_name);
            if let Some(first) = sources.insert(key.clone(), path) {
                bail!("Duplicate animation key {key:?} in {first:?} and {path:?}");
            }

            if let Some(tag) = selection.tag {
                playback.insert(key, Playback::from(tag));
            }
        }

        ase_read_sprites(
            &ase,
            selections,
            &layers,
            &file_name,
            &mut sprites,
            &mut animations,
            &mut warnings,
        )
        .with_context(|| format!("Rendering sprite {path:?}"))?;
    }

    let (atlas_size, frames) = pack_atlas(&mut sprites)?;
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

    publish(&outputs, |staged| {
        image
            .save_png(&staged[0])
            .with_context(|| format!("Saving atlas PNG to {png:?}"))?;

        let metadata = serde_json::to_string(&AtlasMeta {
            animations,
            frames,
            playback,
        })
        .context("Serializing atlas JSON")?;
        fs::write(&staged[1], metadata).with_context(|| format!("Saving atlas JSON to {json:?}"))
    })?;

    Ok(Report {
        inputs: files.to_vec(),
        outputs,
        warnings,
    })
}

fn selected_tags<'a>(
    tags: &'a [Tag],
    name: Option<&str>,
    path: &Path,
) -> anyhow::Result<&'a [Tag]> {
    let Some(name) = name else {
        return Ok(tags);
    };

    let mut matching = tags.iter().filter(|tag| tag.name == name);
    let tag = matching
        .next()
        .with_context(|| format!("No tag named {name:?} in {path:?}"))?;

    if matching.next().is_some() {
        bail!("Multiple tags named {name:?} in {path:?}");
    }

    Ok(std::slice::from_ref(tag))
}

fn find_layer(ase: &AsepriteFile, name: &str, path: &Path) -> anyhow::Result<usize> {
    let layers = ase.layers();
    let mut matches = layers.iter().enumerate().filter(|(_, layer)| {
        if !name.contains('/') {
            return layer.name == name;
        }

        // Walk from the leaf to the root, comparing every path component.
        let full_path = name.strip_prefix('/').unwrap_or(name);
        std::iter::successors(Some(*layer), |current| current.parent.map(|i| &layers[i]))
            .map(|current| current.name.as_str())
            .eq(full_path.rsplit('/'))
    });

    let (index, _) = matches
        .next()
        .with_context(|| format!("No layer or group named {name:?} in {path:?}"))?;

    if matches.next().is_some() {
        bail!("Ambiguous layer or group {name:?} in {path:?}");
    }

    Ok(index)
}

fn visible_layers(
    ase: &AsepriteFile,
    selection: Option<&str>,
    path: &Path,
) -> anyhow::Result<Vec<usize>> {
    let layers = ase.layers();
    let selected = selection
        .map(|name| find_layer(ase, name, path))
        .transpose()?;

    // Groups precede their children. An explicit selection starts a visible subtree.
    let mut group_visible = vec![false; layers.len()];
    let mut visible = Vec::new();

    for (index, layer) in layers.iter().enumerate() {
        let parent_visible = layer
            .parent
            .map_or(selected.is_none(), |parent| group_visible[parent]);
        let shown = Some(index) == selected || (parent_visible && layer.visible);

        if layer.kind == LayerKind::Group {
            group_visible[index] = shown;
        } else if shown
            || (selection.is_none() && parent_visible && layer.kind != LayerKind::Normal)
        {
            visible.push(index);
        }
    }

    Ok(visible)
}

struct FrameSelection<'a> {
    tag: Option<&'a Tag>,
    frames: Range<usize>,
}

impl FrameSelection<'_> {
    fn name(&self, stem: &str) -> String {
        match self.tag {
            Some(tag) => format!("{stem}-{}", tag.name),
            None => stem.to_owned(),
        }
    }
}

fn selected_frames<'a>(
    ase: &'a AsepriteFile,
    options: &AtlasOptions,
    path: &Path,
) -> anyhow::Result<Vec<FrameSelection<'a>>> {
    let count = ase.frames().len();
    let tags = selected_tags(ase.tags(), options.tag.as_deref(), path)?;
    let select = |frames: Range<usize>| -> anyhow::Result<Range<usize>> {
        let Some(range) = &options.frame_range else {
            return Ok(frames);
        };

        let length = frames.len();
        if range.is_empty() || *range.end() >= length {
            bail!("Invalid frame range {range:?} in {path:?} ({length} available frames)");
        }

        Ok(frames.start + range.start()..frames.start + range.end() + 1)
    };

    // An explicit timeline range includes frames outside all tags.
    if tags.is_empty() || (options.frame_range.is_some() && options.tag.is_none()) {
        return Ok(vec![FrameSelection {
            tag: None,
            frames: select(0..count)?,
        }]);
    }

    let mut selections = Vec::new();
    for tag in tags {
        if tag.from_frame > tag.to_frame || tag.to_frame >= count {
            bail!(
                "Invalid frame range {}..={} for tag {:?} in {path:?} ({count} frames)",
                tag.from_frame,
                tag.to_frame,
                tag.name
            );
        }

        selections.push(FrameSelection {
            tag: Some(tag),
            frames: select(tag.from_frame..tag.to_frame + 1)?,
        });
    }

    Ok(selections)
}

fn ase_read_sprites(
    ase: &AsepriteFile,
    selections: Vec<FrameSelection<'_>>,
    layers: &[usize],
    name: &str,
    sprites: &mut Vec<Sprite>,
    animations: &mut BTreeMap<String, Vec<String>>,
    warnings: &mut Vec<String>,
) -> anyhow::Result<()> {
    let width = u32::from(ase.width());
    let height = u32::from(ase.height());

    if width == 0 || height == 0 || width > MAX_ATLAS_SIZE || height > MAX_ATLAS_SIZE {
        bail!(
            "Invalid sprite size {width}x{height}: width and height must be between 1 and {MAX_ATLAS_SIZE} pixels"
        );
    }

    for selection in selections {
        let key = selection.name(name);
        let mut animation = Vec::new();

        for frame_index in selection.frames {
            let frame = read_frame(
                ase,
                name,
                sprites,
                frame_index,
                layers,
                selection.tag,
                warnings,
            )?;
            animation.push(frame);
        }

        animations.insert(key, animation);
    }

    Ok(())
}

fn grayscale_pixels(pixels: &Pixels) -> anyhow::Result<Pixels> {
    let (pairs, remainder) = pixels.data.as_chunks::<2>();
    if !remainder.is_empty()
        || pairs.len() != usize::from(pixels.width) * usize::from(pixels.height)
    {
        bail!(
            "Invalid grayscale pixel data for {}x{} cel",
            pixels.width,
            pixels.height
        );
    }

    let mut data = Vec::with_capacity(pairs.len() * 4);
    for &[value, alpha] in pairs {
        data.extend_from_slice(&[value, value, value, alpha]);
    }

    Ok(Pixels {
        data,
        width: pixels.width,
        height: pixels.height,
    })
}

// aseprite-io exposes one palette for the whole sprite.
fn indexed_pixels(ase: &AsepriteFile, pixels: &Pixels, background: bool) -> Result<Pixels, u8> {
    let mut data = Vec::with_capacity(pixels.data.len() * 4);

    for &index in &pixels.data {
        if !background && index == ase.transparent_index() {
            data.extend_from_slice(&[0; 4]);
            continue;
        }

        let color = ase.palette().get(usize::from(index)).ok_or(index)?;
        let alpha = if background { 255 } else { color.a };
        data.extend_from_slice(&[color.r, color.g, color.b, alpha]);
    }

    Ok(Pixels {
        data,
        width: pixels.width,
        height: pixels.height,
    })
}

// A linked cel shares only the source pixels. Its own position belongs to the
// current frame. The dependency's resolve_cel follows just one link.
fn linked_pixels(
    ase: &AsepriteFile,
    layer: LayerRef,
    mut source_frame: usize,
) -> anyhow::Result<Option<&Pixels>> {
    // Following more links than there are frames would revisit a cel.
    for _ in ase.frames() {
        let source = ase
            .cel(layer, source_frame)
            .with_context(|| format!("Missing source cel at frame {source_frame}"))?;

        match &source.kind {
            CelKind::Linked {
                source_frame: next, ..
            } => source_frame = *next,
            CelKind::Raw { pixels, .. } | CelKind::Compressed { pixels, .. } => {
                let supported = matches!(
                    ase.color_mode(),
                    ColorMode::Rgba | ColorMode::Indexed | ColorMode::Grayscale
                );
                return Ok(supported.then_some(pixels));
            }
            _ => return Ok(None),
        }
    }

    bail!("Cyclic cel link at frame {source_frame}")
}

fn read_frame(
    ase: &AsepriteFile,
    name: &str,
    sprites: &mut Vec<Sprite>,
    frame_index: usize,
    layers: &[usize],
    tag: Option<&Tag>,
    warnings: &mut Vec<String>,
) -> Result<String, anyhow::Error> {
    let mut pixmap = tiny_skia::Pixmap::new(ase.width() as u32, ase.height() as u32).unwrap();

    // Older files may not store a valid layer opacity.
    let has_layer_opacity = ase.flags() & 1 != 0;

    for &layer_index in layers {
        let layer_meta = &ase.layers()[layer_index];
        let layer = ase
            .layer_ref(layer_index)
            .with_context(|| format!("Ase does not contain layer with index {layer_index}"))?;

        let Some(cel) = ase.cel(layer, frame_index) else {
            continue;
        };

        let image = match cel.kind {
            CelKind::Raw { ref pixels, x, y }
            | CelKind::Compressed {
                ref pixels, x, y, ..
            } => Some((pixels, x, y)),
            CelKind::Linked { source_frame, x, y } => linked_pixels(ase, layer, source_frame)
                .with_context(|| {
                    format!(
                        "Resolving linked cel on layer {:?} at frame {frame_index}",
                        layer_meta.name
                    )
                })?
                .map(|pixels| (pixels, x, y)),
            _ => None,
        };

        let Some((pixels, x, y)) = image else {
            let feature = match (&layer_meta.kind, &cel.kind) {
                (LayerKind::Tilemap { .. }, _) | (_, CelKind::Tilemap { .. }) => "tilemap cel",
                (_, CelKind::Linked { .. }) => "linked cel target",
                _ => "cel kind",
            };

            warnings.push(format!(
                "{name}: unsupported {feature} on layer {} at frame {frame_index}",
                layer_meta.name
            ));
            continue;
        };

        // Aseprite rounds the combined opacity to eight bits before blending.
        let opacity = if has_layer_opacity {
            (u16::from(layer_meta.opacity) * u16::from(cel.opacity) + 127) / 255
        } else {
            u16::from(cel.opacity)
        };

        // Aseprite composites indexed sprites without layer blend modes.
        let blend_mode = match layer_meta.blend_mode {
            _ if ase.color_mode() == ColorMode::Indexed => BlendMode::SourceOver,
            aseprite::BlendMode::Normal => BlendMode::SourceOver,
            aseprite::BlendMode::Multiply => BlendMode::Multiply,
            aseprite::BlendMode::Screen => BlendMode::Screen,
            aseprite::BlendMode::Overlay => BlendMode::Overlay,
            aseprite::BlendMode::Darken => BlendMode::Darken,
            aseprite::BlendMode::Lighten => BlendMode::Lighten,
            aseprite::BlendMode::HardLight => BlendMode::HardLight,
            aseprite::BlendMode::Difference => BlendMode::Difference,
            mode => {
                let warning = format!(
                    "{name}: unsupported blend mode {mode:?} on layer {} ({layer_index}), using Normal",
                    layer_meta.name
                );
                if !warnings.contains(&warning) {
                    warnings.push(warning);
                }

                BlendMode::SourceOver
            }
        };

        let paint = PixmapPaint {
            blend_mode,
            opacity: f32::from(opacity) / 255.0,
            ..Default::default()
        };

        // TODO: sort by z-order
        let rgba = match ase.color_mode() {
            ColorMode::Grayscale => grayscale_pixels(pixels)?,
            ColorMode::Indexed => match indexed_pixels(ase, pixels, layer_meta.background) {
                Ok(rgba) => rgba,
                Err(index) => {
                    warnings.push(format!(
                        "{name}: missing palette entry {index} on layer {} at frame {frame_index}",
                        layer_meta.name
                    ));
                    continue;
                }
            },
            _ => pixels.clone(),
        };

        let frame_pixmap = tiny_skia::Pixmap::try_from(rgba)?;
        pixmap.as_mut().draw_pixmap(
            x as i32,
            y as i32,
            frame_pixmap.as_ref(),
            &paint,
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
        duration: ase.frames()[frame_index].duration_ms as u32,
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

        // Each frame appends its index to a unique animation key.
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

fn pack_atlas(sprites: &mut [Sprite]) -> anyhow::Result<(u32, BTreeMap<String, AtlasFrame>)> {
    sprites.sort_by_key(|b| std::cmp::Reverse(b.pixmap.height()));

    let mut size = 16;
    while size <= MAX_ATLAS_SIZE {
        if let Some(frames) = try_pack_shelf(sprites, size) {
            return Ok((size, frames));
        }

        size *= 2;
    }

    bail!("Sprites do not fit into a {MAX_ATLAS_SIZE}x{MAX_ATLAS_SIZE} atlas")
}

#[derive(Debug, Clone, Deserialize, Serialize)]
struct AtlasMeta {
    animations: BTreeMap<String, Vec<String>>,
    frames: BTreeMap<String, AtlasFrame>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    playback: BTreeMap<String, Playback>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
struct Playback {
    direction: String,
    repeat: u16,
}

impl From<&Tag> for Playback {
    fn from(tag: &Tag) -> Self {
        use aseprite::LoopDirection;

        let direction = match tag.direction {
            LoopDirection::Reverse => "reverse",
            LoopDirection::PingPong => "pingpong",
            LoopDirection::PingPongReverse => "pingpong_reverse",
            _ => "forward",
        };

        Self {
            direction: direction.to_owned(),
            repeat: tag.repeat,
        }
    }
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
    use std::{collections::BTreeMap, path::Path};

    use aseprite::{AsepriteFile, ColorMode, LinkedCelOptions, Pixels};

    use super::{Sprite, ase_read_sprites, export_atlas, linked_pixels};

    fn render(ase: AsepriteFile) -> anyhow::Result<(Vec<Sprite>, Vec<String>)> {
        let mut sprites = Vec::new();
        let mut warnings = Vec::new();

        ase_read_sprites(
            &ase,
            super::selected_frames(&ase, &Default::default(), Path::new("demo.ase"))?,
            &super::visible_layers(&ase, None, Path::new("demo.ase"))?,
            "demo",
            &mut sprites,
            &mut BTreeMap::new(),
            &mut warnings,
        )?;

        Ok((sprites, warnings))
    }

    #[test]
    fn linked_cels_keep_their_own_position_and_duration() -> anyhow::Result<()> {
        // Aseprite 1.3.18.7 renders this chain as one red pixel at x = 0, 1, 2.
        let mut ase = AsepriteFile::new(4, 1, ColorMode::Rgba);
        let layer = ase.add_layer("dot");
        let red = Pixels::new(vec![255, 0, 0, 255], 1, 1, ColorMode::Rgba)?;

        ase.add_frame(75);
        ase.set_cel(layer, 0, red, 0, 0)?;

        for duration in [160, 210] {
            let frame = ase.add_frame(duration);
            let options = LinkedCelOptions {
                x: frame as i16,
                ..Default::default()
            };
            ase.set_linked_cel_with(layer, frame, frame - 1, options)?;
        }

        let (sprites, warnings) = render(ase)?;

        assert!(warnings.is_empty());
        assert_eq!(sprites.len(), 3);

        for (frame, duration) in [75, 160, 210].into_iter().enumerate() {
            let mut expected = [0; 16];
            let offset = frame * 4;
            expected[offset..offset + 4].copy_from_slice(&[255, 0, 0, 255]);
            assert_eq!(sprites[frame].pixmap.data(), expected);
            assert_eq!(sprites[frame].duration, duration);
        }

        Ok(())
    }

    #[test]
    fn empty_cels_leave_other_layers_and_empty_frames_intact() -> anyhow::Result<()> {
        let mut ase = AsepriteFile::new(1, 1, ColorMode::Rgba);
        ase.add_layer("empty");
        let layer = ase.add_layer("dot");
        let red = Pixels::new(vec![255, 0, 0, 255], 1, 1, ColorMode::Rgba)?;

        ase.add_frame(85);
        ase.add_frame(130);
        ase.set_raw_cel(layer, 0, red, 0, 0)?;

        let (sprites, warnings) = render(ase)?;

        assert!(warnings.is_empty());
        assert_eq!(sprites.len(), 2);
        assert_eq!(sprites[0].pixmap.data(), [255, 0, 0, 255]);
        assert_eq!(sprites[1].pixmap.data(), [0; 4]);
        assert_eq!(sprites[1].duration, 130);
        Ok(())
    }

    #[test]
    fn grayscale_cels_and_links_preserve_value_and_alpha() -> anyhow::Result<()> {
        let mut ase = AsepriteFile::new(3, 1, ColorMode::Grayscale);
        let layer = ase.add_layer("shades");
        let pixels = Pixels::new(vec![83, 255, 128, 128, 255, 0], 3, 1, ColorMode::Grayscale)?;

        ase.add_frame(75);
        ase.add_frame(160);
        ase.add_frame(210);
        ase.set_raw_cel(layer, 0, pixels.clone(), 0, 0)?;
        ase.set_cel(layer, 1, pixels, 0, 0)?;
        ase.set_linked_cel(layer, 2, 1)?;

        let (sprites, warnings) = render(ase)?;

        assert!(warnings.is_empty());
        assert_eq!(sprites.len(), 3);

        for sprite in sprites {
            // The pixmap stores premultiplied RGBA.
            assert_eq!(
                sprite.pixmap.data(),
                [83, 83, 83, 255, 64, 64, 64, 128, 0, 0, 0, 0]
            );
        }

        Ok(())
    }

    fn color(r: u8, g: u8, b: u8, a: u8) -> aseprite::Color {
        aseprite::Color {
            r,
            g,
            b,
            a,
            name: None,
        }
    }

    #[test]
    fn indexed_cels_and_links_use_palette_alpha_and_transparent_index() -> anyhow::Result<()> {
        let mut ase = AsepriteFile::new(3, 1, ColorMode::Indexed);
        ase.set_palette(&[
            color(0, 255, 0, 255),
            color(255, 0, 0, 128),
            color(0, 0, 255, 255),
        ])?;
        ase.set_transparent_index(2);

        let layer = ase.add_layer("colors");
        let pixels = Pixels::new(vec![0, 1, 2], 3, 1, ColorMode::Indexed)?;
        ase.add_frame(75);
        ase.add_frame(160);
        ase.set_cel(layer, 0, pixels, 0, 0)?;
        ase.set_linked_cel(layer, 1, 0)?;

        let (sprites, warnings) = render(ase)?;

        assert!(warnings.is_empty());
        assert_eq!(sprites.len(), 2);
        for sprite in sprites {
            assert_eq!(
                sprite.pixmap.data(),
                [0, 255, 0, 255, 128, 0, 0, 128, 0, 0, 0, 0]
            );
        }
        Ok(())
    }

    #[test]
    fn indexed_background_draws_all_colors_opaque() -> anyhow::Result<()> {
        let mut ase = AsepriteFile::new(2, 1, ColorMode::Indexed);
        ase.set_palette(&[color(255, 0, 0, 0), color(0, 0, 255, 128)])?;
        let layer = ase.add_layer_with(
            "background",
            aseprite::LayerOptions {
                background: true,
                ..Default::default()
            },
        );

        let pixels = Pixels::new(vec![0, 1], 2, 1, ColorMode::Indexed)?;
        ase.add_frame(100);
        ase.set_raw_cel(layer, 0, pixels, 0, 0)?;

        let (sprites, warnings) = render(ase)?;

        assert!(warnings.is_empty());
        assert_eq!(sprites[0].pixmap.data(), [255, 0, 0, 255, 0, 0, 255, 255]);
        Ok(())
    }

    #[test]
    fn missing_palette_entry_warns_once_and_skips_the_cel() -> anyhow::Result<()> {
        let mut ase = AsepriteFile::new(2, 1, ColorMode::Indexed);
        let layer = ase.add_layer("colors");
        let pixels = Pixels::new(vec![3, 3], 2, 1, ColorMode::Indexed)?;
        ase.add_frame(100);
        ase.set_cel(layer, 0, pixels, 0, 0)?;

        let (sprites, warnings) = render(ase)?;

        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("missing palette entry 3 on layer colors at frame 0"));
        assert_eq!(sprites[0].pixmap.data(), [0; 8]);
        Ok(())
    }

    #[test]
    fn rejects_invalid_canvas_dimensions_before_rendering() {
        for (width, height) in [(0, 1), (1, 0), (2049, 1), (1, 2049)] {
            let mut ase = AsepriteFile::new(width, height, ColorMode::Rgba);
            ase.add_frame(100);

            let Err(error) = render(ase) else {
                panic!("Accepted {width}x{height} sprite");
            };
            assert!(error.to_string().contains(&format!("{width}x{height}")));
        }
    }

    #[test]
    fn full_width_and_full_height_frames_only_fit_separately() -> anyhow::Result<()> {
        let mut sprites = Vec::new();

        for (width, height) in [(2048, 1), (1, 2048)] {
            let mut ase = AsepriteFile::new(width, height, ColorMode::Rgba);
            ase.add_frame(100);

            let (mut frames, _) = render(ase)?;
            frames[0].name = format!("{width}x{height}");

            let (size, _) = super::pack_atlas(&mut frames)?;
            assert_eq!(size, 2048);
            sprites.extend(frames);
        }

        let error = super::pack_atlas(&mut sprites).unwrap_err();
        assert!(error.to_string().contains("2048x2048"));
        Ok(())
    }

    #[test]
    fn rejects_missing_and_cyclic_link_targets() -> anyhow::Result<()> {
        let mut ase = AsepriteFile::new(1, 1, ColorMode::Rgba);
        let layer = ase.add_layer("dot");
        ase.add_frame(100);
        ase.add_frame(100);
        ase.set_linked_cel(layer, 1, 0)?;

        let error = linked_pixels(&ase, layer, 0).unwrap_err();
        assert!(error.to_string().contains("Missing source cel"));

        ase.set_linked_cel(layer, 0, 1)?;
        let error = linked_pixels(&ase, layer, 0).unwrap_err();
        assert!(error.to_string().contains("Cyclic cel link"));
        Ok(())
    }

    #[test]
    fn unsupported_link_targets_warn_and_continue() -> anyhow::Result<()> {
        let mut ase = AsepriteFile::new(1, 1, ColorMode::Rgba);
        let layer = ase.add_tilemap_layer("tiles", 0);
        ase.add_frame(100);
        ase.add_frame(100);
        ase.set_tilemap_cel(layer, 0, vec![1], 1, 1, 0, 0)?;
        ase.set_linked_cel(layer, 1, 0)?;

        let (sprites, warnings) = render(ase)?;

        assert_eq!(sprites.len(), 2);
        assert_eq!(warnings.len(), 2);
        assert!(warnings[1].contains("tilemap cel on layer tiles at frame 1"));
        Ok(())
    }

    fn blended_sprite(mode: aseprite::BlendMode) -> anyhow::Result<AsepriteFile> {
        let mut ase = AsepriteFile::new(1, 1, ColorMode::Rgba);
        let bottom = ase.add_layer("base");
        let top = ase.add_layer_with(
            "effect",
            aseprite::LayerOptions {
                blend_mode: mode,
                ..Default::default()
            },
        );

        ase.add_frame(100);
        let base = Pixels::new(vec![96, 200, 40, 255], 1, 1, ColorMode::Rgba)?;
        let effect = Pixels::new(vec![128, 70, 176, 255], 1, 1, ColorMode::Rgba)?;
        ase.set_cel(bottom, 0, base, 0, 0)?;
        ase.set_cel(top, 0, effect, 0, 0)?;

        ase.add_frame(130);
        ase.set_linked_cel(bottom, 1, 0)?;
        ase.set_linked_cel(top, 1, 0)?;
        Ok(ase)
    }

    #[test]
    fn layer_blend_modes_match_aseprite_on_opaque_pixels() -> anyhow::Result<()> {
        use aseprite::BlendMode;

        // Reference colors from Aseprite 1.3.18.7.
        for (mode, expected) in [
            (BlendMode::Multiply, [48, 55, 28, 255]),
            (BlendMode::Screen, [176, 215, 188, 255]),
            (BlendMode::Overlay, [96, 175, 55, 255]),
            (BlendMode::Darken, [96, 70, 40, 255]),
            (BlendMode::Lighten, [128, 200, 176, 255]),
            (BlendMode::HardLight, [97, 110, 122, 255]),
            (BlendMode::Difference, [32, 130, 136, 255]),
        ] {
            let (sprites, warnings) = render(blended_sprite(mode)?)?;

            assert!(warnings.is_empty());
            for sprite in sprites {
                assert_eq!(sprite.pixmap.data(), expected, "{mode:?}");
            }
        }

        Ok(())
    }

    #[test]
    fn unsupported_blend_modes_warn_once_and_use_normal() -> anyhow::Result<()> {
        let (sprites, warnings) = render(blended_sprite(aseprite::BlendMode::Divide)?)?;

        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("unsupported blend mode Divide on layer effect"));
        for sprite in sprites {
            assert_eq!(sprite.pixmap.data(), [128, 70, 176, 255]);
        }

        Ok(())
    }

    #[test]
    fn indexed_layers_ignore_blend_modes() -> anyhow::Result<()> {
        let mut ase = AsepriteFile::new(1, 1, ColorMode::Indexed);
        ase.set_palette(&[
            color(0, 0, 0, 0),
            color(255, 0, 0, 255),
            color(0, 0, 255, 255),
        ])?;
        let bottom = ase.add_layer("red");
        let top = ase.add_layer_with(
            "blue",
            aseprite::LayerOptions {
                blend_mode: aseprite::BlendMode::Multiply,
                ..Default::default()
            },
        );

        ase.add_frame(100);
        ase.set_cel(
            bottom,
            0,
            Pixels::new(vec![1], 1, 1, ColorMode::Indexed)?,
            0,
            0,
        )?;
        ase.set_cel(
            top,
            0,
            Pixels::new(vec![2], 1, 1, ColorMode::Indexed)?,
            0,
            0,
        )?;

        let (sprites, warnings) = render(ase)?;

        assert!(warnings.is_empty());
        assert_eq!(sprites[0].pixmap.data(), [0, 0, 255, 255]);
        Ok(())
    }

    #[test]
    fn hidden_groups_hide_nested_children_but_not_siblings() -> anyhow::Result<()> {
        let mut ase = AsepriteFile::new(2, 1, ColorMode::Rgba);
        let hidden = ase.add_group_with(
            "hidden",
            aseprite::LayerOptions {
                visible: false,
                ..Default::default()
            },
        );
        let nested = ase.add_group_in("nested", hidden);
        let child = ase.add_layer_in("child", nested);
        let sibling = ase.add_layer("sibling");
        let red = Pixels::new(vec![255, 0, 0, 255], 1, 1, ColorMode::Rgba)?;

        ase.add_frame(100);
        ase.set_cel(child, 0, red.clone(), 0, 0)?;
        ase.set_cel(sibling, 0, red, 1, 0)?;

        let (sprites, warnings) = render(ase)?;

        assert!(warnings.is_empty());
        assert_eq!(sprites[0].pixmap.data(), [0, 0, 0, 0, 255, 0, 0, 255]);
        Ok(())
    }

    #[test]
    fn grouped_layers_keep_draw_order_and_opacity() -> anyhow::Result<()> {
        let mut ase = AsepriteFile::new(1, 1, ColorMode::Rgba);
        let group = ase.add_group("visible");
        let bottom = ase.add_layer_in("red", group);
        let nested = ase.add_group_in("nested", group);
        let top = ase.add_layer_in_with(
            "blue",
            nested,
            aseprite::LayerOptions {
                opacity: 128,
                ..Default::default()
            },
        );
        let red = Pixels::new(vec![255, 0, 0, 255], 1, 1, ColorMode::Rgba)?;
        let blue = Pixels::new(vec![0, 0, 255, 255], 1, 1, ColorMode::Rgba)?;

        ase.add_frame(100);
        ase.set_cel(bottom, 0, red, 0, 0)?;
        ase.set_cel(top, 0, blue, 0, 0)?;

        let (sprites, warnings) = render(ase)?;

        assert!(warnings.is_empty());
        assert_eq!(sprites[0].pixmap.data(), [127, 0, 128, 255]);
        Ok(())
    }

    #[test]
    fn hidden_layers_leave_visible_pixels_untouched() -> anyhow::Result<()> {
        let mut ase = AsepriteFile::new(1, 1, ColorMode::Rgba);
        let bottom = ase.add_layer("red");
        let top = ase.add_layer_with(
            "blue",
            aseprite::LayerOptions {
                visible: false,
                ..Default::default()
            },
        );

        let red = Pixels::new(vec![255, 0, 0, 255], 1, 1, ColorMode::Rgba)?;
        let blue = Pixels::new(vec![0, 0, 255, 255], 1, 1, ColorMode::Rgba)?;

        ase.add_frame(100);
        ase.set_cel(bottom, 0, red, 0, 0)?;
        ase.set_cel(top, 0, blue, 0, 0)?;

        let (sprites, warnings) = render(ase)?;

        assert!(warnings.is_empty());
        assert_eq!(sprites[0].pixmap.data(), [255, 0, 0, 255]);
        Ok(())
    }

    #[test]
    fn combines_layer_opacity_with_each_cels_own_opacity() -> anyhow::Result<()> {
        let mut ase = AsepriteFile::new(1, 1, ColorMode::Rgba);
        let bottom = ase.add_layer("red");
        let top = ase.add_layer_with(
            "blue",
            aseprite::LayerOptions {
                opacity: 128,
                ..Default::default()
            },
        );
        let red = Pixels::new(vec![255, 0, 0, 255], 1, 1, ColorMode::Rgba)?;
        let blue = Pixels::new(vec![0, 0, 255, 255], 1, 1, ColorMode::Rgba)?;

        for opacity in [255, 128, 1, 0] {
            let frame = ase.add_frame(100);
            ase.set_cel(bottom, frame, red.clone(), 0, 0)?;

            if frame == 0 {
                ase.set_cel(top, frame, blue.clone(), 0, 0)?;
            } else {
                let options = LinkedCelOptions {
                    opacity,
                    ..Default::default()
                };
                ase.set_linked_cel_with(top, frame, 0, options)?;
            }
        }

        let (sprites, warnings) = render(ase)?;

        assert!(warnings.is_empty());
        assert_eq!(sprites[0].pixmap.data(), [127, 0, 128, 255]);
        assert_eq!(sprites[1].pixmap.data(), [191, 0, 64, 255]);
        assert_eq!(sprites[2].pixmap.data(), [254, 0, 1, 255]);
        assert_eq!(sprites[3].pixmap.data(), [255, 0, 0, 255]);
        Ok(())
    }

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
