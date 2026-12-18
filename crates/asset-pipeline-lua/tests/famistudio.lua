local music = require("assets").famistudio
local source, output, intro = ...
assert(output, "expected project, output and optional intro paths")

local project = music.inspect { project = source }
assert(project.name == nil or type(project.name) == "string")
assert(type(project.instruments) == "table")
local selected
for i, song in ipairs(project.songs) do
    assert(song.index == i - 1 and type(song.name) == "string")
    assert(math.type(song.length_patterns) == "integer")
    assert(song.loop_point == nil or math.type(song.loop_point) == "integer")
    if not selected and (not intro or (song.loop_point or 0) > 0) then
        selected = song.index
    end
end

assert(selected, "expected a song with a separate intro when an intro path is supplied")
local options = { project = source, song = selected, output = output, intro = intro }
local result = music.export(options)
assert(#result.inputs == 1 and result.inputs[1] == source)
assert(result.outputs[1] == output and result.outputs[2] == intro)
assert(type(result.warnings) == "table")

local function reject(fn, field, ...)
    local ok, err = pcall(fn, ...)
    assert(not ok and tostring(err):find(field, 1, true), tostring(err))
end

reject(music.inspect, "project", { project = 42 })
reject(music.inspect, "song", { project = source, song = 0 })
reject(music.export, "table", options, {})
reject(music.export, "output", { project = source, song = 0 })
reject(music.export, "chanels", { chanels = 1 })

local invalid = {
    song = -1,
    sample_rate = 44100.5,
    channels = "0xff",
    loops = false,
    bitrate = 0x100000000,
}
for field, value in pairs(invalid) do
    reject(music.export, field, { [field] = value })
end
