local assets = require("assets")

local function show_report(result)
    for _, warning in ipairs(result.warnings) do
        io.stderr:write("WARNING: ", warning, "\n")
    end
    for _, path in ipairs(result.outputs) do
        print(path)
    end
end

task("shader", {
    args = { "source", "stage", "output", { name = "depfile", optional = true } },
    run = function(args)
        show_report(assets.glsl.validate {
            source = args.source,
            stage = args.stage,
            output = args.output,
            depfile = args.depfile,
        })
    end,
})

task("atlas", {
    args = { "source", "png", "json" },
    run = function(args)
        show_report(assets.aseprite.atlas {
            files = { args.source },
            png = args.png,
            json = args.json,
        })
    end,
})
