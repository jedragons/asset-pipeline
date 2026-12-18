# asset-pipeline
Asset Processing Tool for Jedragons Games

## Lua 5.5 on Linux and macOS

Install Rust and a version of Baursak with
[native Lua module support](https://github.com/jedragons/baursak/pull/19).
From the workspace root, run the atlas task with your own sprite.

```sh
bk atlas hero.aseprite target/hero.png target/hero.json
```

Baursak runs the cached task in `baursak/native/build.lua` before loading
`baursak/tasks.lua`. It builds the Rust module and installs it locally as
`baursak/native/assets.so`. The module uses the host's Lua 5.5 runtime.
A separate Lua installation is only needed to run standalone scripts.

### Blender GLB

With `blender` on PATH, export one named mesh from the active scene of a
self-contained project. Use the exact object name. The static mesh retains
world rotation and scale, with its origin at zero in the Y-up GLB.

```lua
local assets = require("assets")
local result = assets.blender.glb {
    blend = "star-skiff.blend",
    object = "Kestrel • 07",
    output = "target/ship.glb",
}
print(result.outputs[1])
```

All three fields require UTF-8 strings. The result contains `inputs`, `outputs`
and `warnings` arrays. Use `pcall(assets.blender.glb, options)` to catch errors.

### Aseprite atlas

```lua
local assets = require("assets")
local result = assets.aseprite.atlas {
    files = { "hero.aseprite" },
    png = "target/hero.png",
    json = "target/hero.json",
    tag = "Run",         -- optional
    layer = "Face/Eyes", -- optional
    frame_range = { from = 0, to = 2 }, -- optional
}

print(result.outputs[1], result.outputs[2])
```

Frame numbers are zero-based and inclusive. With `tag`, the example exports
the first three frames of Run. Without `tag`, a range exports one animation
from the full timeline, including frames outside tags. Both `from` and `to`
must be nonnegative Lua integers. The range must fit every input.

Pass one options table. Use a nonempty ordered array of paths for `files`
and UTF-8 strings for all paths and names. The result contains `inputs`,
`outputs` (PNG then JSON) and `warnings` arrays. Read frame metadata from the
JSON file. Use `pcall(assets.aseprite.atlas, options)` to catch errors.

### FamiStudio audio

Set `FAMISTUDIO` to an executable path or put `FamiStudio` on PATH.

```lua
local music = require("assets").famistudio
local project = music.inspect { project = "music.fms" }
local result = music.export {
    project = "music.fms",
    song = project.songs[1].index,
    output = "target/theme.ogg",
}
print(result.outputs[1])
```

`inspect` returns the project `name`, instrument names in `instruments` and
`songs` in project order. Lua arrays start at one. Each song has a zero-based
`index`, `name`, `length_patterns` and a zero-based `loop_point`. An absent
project name or loop point is `nil`.

`export` accepts optional integers `sample_rate` (default 44100 Hz), `loops`
(default 1), `bitrate` (OGG only, default 192 kbps) and `channels` (source
bitmask such as `0xff`). For a song with a loop point after the start, add
`intro = "target/intro.ogg"` to save the intro once and repeat only the loop.
Use distinct paths of the same format (WAV or OGG). The report lists the
main output first and the optional intro second. Catch errors with `pcall`.

### Standalone Lua tests

To build and test with standalone Lua 5.5, run these commands from the same directory.
The test writes a PNG and JSON file to the two output paths you supply.

#### Linux

```sh
cargo rustc --locked -p asset-pipeline-lua --lib --crate-type cdylib --target-dir target
LUA_CPATH='./target/debug/lib?.so;;' lua crates/asset-pipeline-lua/tests/atlas.lua \
    hero.aseprite target/test.png target/test.json
```

#### macOS

The linker resolves Lua symbols from the host at load time. Cargo produces
a `.dylib`, which Baursak installs as `baursak/native/assets.so` to keep the
same module path on both platforms.

```sh
cargo rustc --locked -p asset-pipeline-lua --lib --crate-type cdylib --target-dir target \
    -- -Clink-arg=-Wl,-undefined,dynamic_lookup
LUA_CPATH='./target/debug/lib?.dylib;;' lua crates/asset-pipeline-lua/tests/atlas.lua \
    hero.aseprite target/test.png target/test.json
```

### Validate a GLSL shader

Install `glslangValidator` on PATH. The shader task accepts a source file,
`vertex` or `fragment`, an output path and an optional Make-style depfile path.

```sh
bk shader shaders/lit.fs fragment target/lit.fs target/lit.d
```

For a cached Baursak task, use the same fixed depfile path in both places.
Include the native module in the cache inputs so processor changes trigger a rebuild.

```lua
local assets = require("assets")

task("lit", {
    cache = {
        inputs = { "baursak/native/assets.so" },
        outputs = { "target/lit.fs" },
        depfile = "target/lit.d",
    },
    run = function()
        local result = assets.glsl.validate {
            source = "shaders/lit.fs",
            stage = "fragment",
            output = "target/lit.fs",
            defines = { "FOG", "LIGHTS=4" },
            depfile = "target/lit.d",
        }
        print(result.outputs[1])
    end,
})
```

`defines` is an optional ordered array of `NAME` or `NAME=VALUE` strings.
The processor expands quoted includes relative to each source file, including
those in inactive branches. The report lists the root and included files in
`inputs`, the validated GLSL and optional depfile in `outputs`, and diagnostics
in `warnings`. Use `pcall(assets.glsl.validate, options)` to catch errors.
