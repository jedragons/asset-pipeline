use asset_pipeline::glsl::{self, ShaderStage, ValidateOptions};
use mlua::{Error, Lua, MultiValue, Result, Table, Value};

use super::{report_table, string};

pub(super) fn module(lua: &Lua) -> Result<Table> {
    let shaders = lua.create_table()?;
    shaders.set("validate", lua.create_function(validate)?)?;
    Ok(shaders)
}

fn validate(lua: &Lua, mut args: MultiValue) -> Result<Table> {
    let [Value::Table(options)] = args.make_contiguous() else {
        return Err(Error::runtime("Expected one GLSL options table"));
    };

    let mut source = None;
    let mut output = None;
    let mut stage = None;
    let mut defines = Vec::new();
    let mut depfile = None;

    for pair in options.pairs::<Value, Value>() {
        let (key, value) = pair?;
        let key = string(key, "option name")?;
        match key.as_str() {
            "source" => source = Some(string(value, "source")?),
            "output" => output = Some(string(value, "output")?),
            "stage" => stage = Some(string(value, "stage")?),
            "defines" => defines = parse_defines(value)?,
            "depfile" => depfile = Some(string(value, "depfile")?.into()),
            _ => return Err(Error::runtime(format!("Unknown GLSL option {key:?}"))),
        }
    }

    let source = source.ok_or_else(|| Error::runtime("Missing GLSL option source"))?;
    let output = output.ok_or_else(|| Error::runtime("Missing GLSL option output"))?;
    let stage = match stage.as_deref() {
        Some("vertex") => ShaderStage::Vertex,
        Some("fragment") => ShaderStage::Fragment,
        _ => return Err(Error::runtime("Expected GLSL stage 'vertex' or 'fragment'")),
    };

    let options = ValidateOptions {
        stage,
        defines,
        depfile,
    };
    let report = glsl::validate(source.as_ref(), output.as_ref(), &options)
        .map_err(|error| Error::runtime(format!("{error:#}")))?;

    report_table(lua, report)
}

fn parse_defines(value: Value) -> Result<Vec<String>> {
    let Value::Table(table) = value else {
        return Err(Error::runtime("Expected defines to be an array of strings"));
    };

    let mut defines = Vec::new();
    for value in table.sequence_values::<Value>() {
        defines.push(string(value?, "defines entry")?);
    }

    if defines.len() != table.pairs::<Value, Value>().count() {
        return Err(Error::runtime(
            "Expected defines to be an array without gaps",
        ));
    }

    Ok(defines)
}
