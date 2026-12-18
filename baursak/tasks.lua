local assets = require("assets")

task("atlas", {
    args = { "source", "png", "json" },
    run = function(args)
        local result = assets.aseprite.atlas {
            files = { args.source },
            png = args.png,
            json = args.json,
        }

        for _, warning in ipairs(result.warnings) do
            io.stderr:write("WARNING: ", warning, "\n")
        end
        for _, path in ipairs(result.outputs) do
            print(path)
        end
    end,
})
