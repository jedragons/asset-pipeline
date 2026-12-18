use std::path::Path;

use super::common::{SpriteGroup, build_atlases};

pub fn build(output: &Path, sprite_groups: &[SpriteGroup]) -> anyhow::Result<()> {
    build_atlases(sprite_groups, &output.join("desktop").join("assets"))
}
