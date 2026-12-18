local module = "baursak/native/assets.so"

return {
    cache = {
        inputs = { "Cargo.toml", "Cargo.lock", "crates/*/Cargo.toml", "crates/*/src/**" },
        outputs = { module },
    },
    run = function()
        local build = {
            "cargo", "rustc", "--locked", "-p", "asset-pipeline-lua",
            "--lib", "--crate-type", "cdylib", "--target-dir", "target",
        }
        local library = "target/debug/libassets.so"
        if is_plat("macos") then
            -- Resolve the Lua API against the host process when the module loads.
            build[#build + 1] = "--"
            build[#build + 1] = "-Clink-arg=-Wl,-undefined,dynamic_lookup"
            library = "target/debug/libassets.dylib"
        end

        sh(build)
        sh({ "cp", library, module .. ".tmp" })
        sh({ "mv", module .. ".tmp", module })
    end,
}
