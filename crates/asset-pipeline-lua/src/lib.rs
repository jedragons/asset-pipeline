#![cfg(any(target_os = "linux", target_os = "macos"))]

mod blender;

use std::path::PathBuf;

use asset_pipeline::aseprite;
use mlua::{Error, Lua, MultiValue, Result, Table, Value};

mod famistudio;

#[mlua::lua_module]
fn assets(lua: &Lua) -> Result<Table> {
    let module = lua.create_table()?;
    module.set("blender", blender::module(lua)?)?;
    let sprites = lua.create_table()?;
    sprites.set("atlas", lua.create_function(atlas)?)?;
    module.set("famistudio", famistudio::module(lua)?)?;
    module.set("aseprite", sprites)?;
    module.set("glsl", glsl::module(lua)?)?;
    Ok(module)
}

fn atlas(lua: &Lua, mut args: MultiValue) -> Result<Table> {
    let [Value::Table(options)] = args.make_contiguous() else {
        return Err(Error::runtime("Expected one atlas options table"));
    };

    let mut files = None;
    let mut png = None;
    let mut json = None;
    let mut selection = aseprite::AtlasOptions::default();

    for pair in options.pairs::<Value, Value>() {
        let (key, value) = pair?;
        let key = string(key, "option name")?;
        match key.as_str() {
            "files" => files = Some(input_files(value)?),
            "png" => png = Some(string(value, "png")?),
            "json" => json = Some(string(value, "json")?),
            "tag" => selection.tag = Some(string(value, "tag")?),
            "layer" => selection.layer = Some(string(value, "layer")?),
            "frame_range" => selection.frame_range = Some(frame_range(value)?),
            _ => return Err(Error::runtime(format!("Unknown atlas option {key:?}"))),
        }
    }

    let files = files.ok_or_else(|| Error::runtime("Missing atlas option files"))?;
    let png = png.ok_or_else(|| Error::runtime("Missing atlas option png"))?;
    let json = json.ok_or_else(|| Error::runtime("Missing atlas option json"))?;

    let report =
        aseprite::export_atlas_with_options(&files, png.as_ref(), json.as_ref(), &selection)
            .map_err(|error| Error::runtime(format!("{error:#}")))?;

    report_table(lua, report)
}

fn report_table(lua: &Lua, report: asset_pipeline::Report) -> Result<Table> {
    let result = lua.create_table()?;
    result.set("inputs", report.inputs)?;
    result.set("outputs", report.outputs)?;
    result.set("warnings", report.warnings)?;
    Ok(result)
}

// Lua's standard string conversion also accepts numbers. Paths and names must be strings.
fn string(value: Value, field: &str) -> Result<String> {
    let Value::String(value) = value else {
        return Err(Error::runtime(format!("Expected a string for {field}")));
    };
    Ok(value.to_str()?.to_owned())
}

fn frame_range(value: Value) -> Result<std::ops::RangeInclusive<usize>> {
    let Value::Table(range) = value else {
        return Err(Error::runtime(
            "Expected frame_range = { from = 0, to = 2 }",
        ));
    };

    let index = |field: &str| -> Result<usize> {
        if let Value::Integer(value) = range.raw_get::<Value>(field)?
            && let Ok(index) = usize::try_from(value)
        {
            return Ok(index);
        }

        Err(Error::runtime(format!(
            "Expected a nonnegative integer for frame_range.{field}"
        )))
    };

    let from = index("from")?;
    let to = index("to")?;
    if range.pairs::<Value, Value>().count() != 2 {
        return Err(Error::runtime("Expected only from and to in frame_range"));
    }

    Ok(from..=to)
}

fn input_files(value: Value) -> Result<Vec<PathBuf>> {
    let Value::Table(table) = value else {
        return Err(Error::runtime("Expected files to be an array of paths"));
    };

    let mut files = Vec::new();
    for value in table.sequence_values::<Value>() {
        files.push(PathBuf::from(string(value?, "files entry")?));
    }

    if files.is_empty() || files.len() != table.pairs::<Value, Value>().count() {
        return Err(Error::runtime(
            "Expected files to be a nonempty array without gaps",
        ));
    }

    Ok(files)
}

mod glsl;
