local atlas = require("assets").aseprite.atlas
local source, png, json = ...
assert(json, "expected source, PNG and JSON paths")

local options = { files = { source }, png = png, json = json }
options.frame_range = { from = 0, to = 0 }
local result = atlas(options)
assert(result.outputs[1] == png and result.outputs[2] == json)

local function read(path)
    local file <close> = assert(io.open(path, "rb"))
    return file:read("a")
end

local image, metadata = read(png), read(json)
assert(metadata:find('-0"', 1, true))
assert(not metadata:find('"playback":', 1, true))

for _, invalid in ipairs({
    "0,1", { 0, 1 }, { from = 0 }, { to = 0 },
    { from = 0, to = 0, extra = 1 },
    { from = -1, to = 0 }, { from = 0, to = "0" },
    { from = 0.0, to = 0 }, { from = 2, to = 1 },
    { from = 0, to = math.maxinteger },
}) do
    options.frame_range = invalid
    assert(not pcall(atlas, options))
    assert(read(png) == image and read(json) == metadata)
end
