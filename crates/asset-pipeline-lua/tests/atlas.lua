local atlas = require("assets").aseprite.atlas
local source, png, json = ...
assert(json, "expected source, PNG and JSON paths")

local result = atlas { files = { source }, png = png, json = json }
assert(#result.inputs == 1 and result.inputs[1] == source)
assert(#result.outputs == 2 and result.outputs[1] == png and result.outputs[2] == json)
assert(type(result.warnings) == "table")

local function reject(options, field)
    local ok, err = pcall(atlas, options)
    assert(not ok and tostring(err):find(field, 1, true), tostring(err))
end

reject({ files = {}, png = png, json = json }, "files")
reject({ files = { source, [3] = source }, png = png, json = json }, "files")
reject({ files = { 123 }, png = png, json = json }, "files")
reject({ files = { source }, png = png, json = json, layers = "Face" }, "layers")
reject({ files = { source }, png = png, json = json, tag = 1 }, "tag")
reject({ files = { source }, png = png, json = png }, "conflicts")
