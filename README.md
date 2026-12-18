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
