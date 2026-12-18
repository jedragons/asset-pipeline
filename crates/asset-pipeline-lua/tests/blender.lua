local glb = require("assets").blender.glb
local blend, object, output = ...
assert(output, "expected .blend path, exact mesh name and output path")

local options = { blend = blend, object = object, output = output }
local result = glb(options)
assert(#result.inputs == 1 and result.inputs[1] == blend)
assert(#result.outputs == 1 and result.outputs[1] == output)
assert(#result.warnings == 0)

local function read_output()
    local file <close> = assert(io.open(output, "rb"))
    return file:read("a")
end

local original = read_output()
assert(original:sub(1, 4) == "glTF")

local function reject(fields, message)
    local ok, err = pcall(glb, fields)
    assert(not ok and tostring(err):find(message, 1, true), tostring(err))
end

assert(not pcall(glb, options, options))
reject({ blend = blend, output = output }, "object")
reject({ blend = blend, object = 42, output = output }, "object")
reject({ blend = blend, object = object, output = blend }, "conflicts")
reject({ blend = blend, object = object, output = output, extra = 1 }, "extra")
-- Blender names cannot be 256 bytes long.
reject({ blend = blend, object = string.rep("x", 256), output = output }, "No object named")
assert(read_output() == original)
