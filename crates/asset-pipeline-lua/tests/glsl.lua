local validate = require("assets").glsl.validate
local source = os.tmpname()
local include = source .. ".glsl"
local output = source .. ".fs"
local depfile = source .. ".d"

local function write(path, text)
    local file <close> = assert(io.open(path, "w"))
    assert(file:write(text))
end

local function read(path)
    local file <close> = assert(io.open(path, "r"))
    return file:read("a")
end

write(include, "vec4 tint() { return vec4(FOG / float(LIGHTS)); }")
write(source, ([[
#version 330
#include "%s"
out vec4 color;
void main() { color = tint(); }
]]):format(include:match("[^/]+$")))

local options = {
    source = source,
    stage = "fragment",
    output = output,
    depfile = depfile,
    defines = { "FOG", "LIGHTS=4" },
}

local result = validate(options)
assert(#result.inputs == 2 and result.inputs[1] == source and result.inputs[2] == include)
assert(#result.outputs == 2 and result.outputs[1] == output and result.outputs[2] == depfile)
assert(type(result.warnings) == "table")
local shader, rule = read(output), read(depfile)
assert(shader:find("#define FOG 1\n#define LIGHTS 4", 1, true))
assert(rule:find(include, 1, true))

local function reject(field, value)
    local previous = options[field]
    options[field] = value
    local ok, err = pcall(validate, options)
    options[field] = previous
    assert(not ok and tostring(err):find(field, 1, true), tostring(err))
end

reject("stage", "compute")
reject("source", nil)
reject("output", 123)
reject("defines", { 123 })
reject("defines", { [2] = "FOG" })
reject("define", "FOG")

write(include, "broken")
local ok, err = pcall(validate, options)
assert(not ok and tostring(err):find(include, 1, true))
assert(read(output) == shader and read(depfile) == rule)

for _, path in ipairs({ source, include, output, depfile }) do
    assert(os.remove(path))
end
