# asset-pipeline
Asset Processing Tool for Jedragons Games

## Lua 5.5 on Linux

With Rust and Baursak installed, run this from the workspace root using your own sprite.

```sh
bk atlas hero.aseprite target/hero.png target/hero.json
```

Baursak runs the cached task in `baursak/native/build.lua` before loading
`baursak/tasks.lua`. It builds the Rust module and installs it locally as
`baursak/native/assets.so`. The module uses the host's Lua 5.5 runtime.
A separate Lua installation is only needed to run standalone scripts.

```lua
local assets = require("assets")
local result = assets.aseprite.atlas {
    files = { "hero.aseprite" },
    png = "target/hero.png",
    json = "target/hero.json",
    tag = "Run",         -- optional
    layer = "Face/Eyes", -- optional
}

print(result.outputs[1], result.outputs[2])
```

Pass one options table. Use a nonempty ordered array of paths for `files`
and UTF-8 strings for all paths and names. The result contains `inputs`,
`outputs` (PNG then JSON) and `warnings` arrays. Read frame metadata from the
JSON file. Use `pcall(assets.aseprite.atlas, options)` to catch errors.

To build and test with standalone Lua 5.5, run these commands from the same directory.
The test writes a PNG and JSON file to the two output paths you supply.

```sh
cargo rustc --locked -p asset-pipeline-lua --lib --crate-type cdylib --target-dir target
LUA_CPATH='./target/debug/lib?.so;;' lua crates/asset-pipeline-lua/tests/atlas.lua \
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
