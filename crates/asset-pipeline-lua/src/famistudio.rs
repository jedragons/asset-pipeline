use asset_pipeline::famistudio;
use mlua::{Error, Lua, MultiValue, Result, Table, Value};

use super::{report_table, string};

pub(super) fn module(lua: &Lua) -> Result<Table> {
    let module = lua.create_table()?;
    module.set("inspect", lua.create_function(inspect)?)?;
    module.set("export", lua.create_function(export)?)?;
    Ok(module)
}

fn inspect(lua: &Lua, mut args: MultiValue) -> Result<Table> {
    let [Value::Table(options)] = args.make_contiguous() else {
        return Err(Error::runtime(
            "Expected one famistudio.inspect options table",
        ));
    };

    let mut project = None;
    for pair in options.pairs::<Value, Value>() {
        let (key, value) = pair?;
        let key = string(key, "option name")?;
        match key.as_str() {
            "project" => project = Some(string(value, "project")?),
            _ => {
                return Err(Error::runtime(format!(
                    "Unknown famistudio.inspect option {key:?}"
                )));
            }
        }
    }

    let project =
        project.ok_or_else(|| Error::runtime("Missing famistudio.inspect option project"))?;
    let metadata = famistudio::inspect(project.as_ref())
        .map_err(|error| Error::runtime(format!("{error:#}")))?;

    let songs = lua.create_table()?;
    for song in metadata.songs {
        let entry = lua.create_table()?;
        entry.set("index", song.index)?;
        entry.set("name", song.name)?;
        entry.set("length_patterns", song.length_patterns)?;
        entry.set("loop_point", song.loop_point)?;
        songs.push(entry)?;
    }

    let result = lua.create_table()?;
    result.set("name", metadata.name)?;
    result.set("songs", songs)?;
    result.set("instruments", metadata.instruments)?;
    Ok(result)
}

fn export(lua: &Lua, mut args: MultiValue) -> Result<Table> {
    let [Value::Table(options)] = args.make_contiguous() else {
        return Err(Error::runtime(
            "Expected one famistudio.export options table",
        ));
    };

    let mut project = None;
    let mut song = None;
    let mut output = None;
    let mut intro = None;
    let mut audio = famistudio::AudioOptions::default();

    for pair in options.pairs::<Value, Value>() {
        let (key, value) = pair?;
        let key = string(key, "option name")?;
        match key.as_str() {
            "project" => project = Some(string(value, "project")?),
            "song" => song = Some(integer(value, "song")?),
            "output" => output = Some(string(value, "output")?),
            "intro" => intro = Some(string(value, "intro")?),
            "sample_rate" => audio.sample_rate = integer(value, "sample_rate")?,
            "bitrate" => audio.bitrate_kbps = Some(integer(value, "bitrate")?),
            "channels" => audio.channel_mask = Some(integer(value, "channels")?),
            "loops" => audio.loops = integer(value, "loops")?,
            _ => {
                return Err(Error::runtime(format!(
                    "Unknown famistudio.export option {key:?}"
                )));
            }
        }
    }

    let project =
        project.ok_or_else(|| Error::runtime("Missing famistudio.export option project"))?;
    let song = song.ok_or_else(|| Error::runtime("Missing famistudio.export option song"))?;
    let output = output.ok_or_else(|| Error::runtime("Missing famistudio.export option output"))?;

    let report = match intro {
        Some(path) => famistudio::export_song_with_intro(
            project.as_ref(),
            song,
            output.as_ref(),
            path.as_ref(),
            &audio,
        ),
        None => famistudio::export_song(project.as_ref(), song, output.as_ref(), &audio),
    }
    .map_err(|error| Error::runtime(format!("{error:#}")))?;

    report_table(lua, report)
}

fn integer<T: TryFrom<i64>>(value: Value, field: &str) -> Result<T> {
    let Value::Integer(value) = value else {
        return Err(Error::runtime(format!("Expected an integer for {field}")));
    };
    T::try_from(value).map_err(|_| Error::runtime(format!("Integer out of range for {field}")))
}
