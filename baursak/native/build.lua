local module = "baursak/native/assets.so"

return {
    cache = {
        inputs = { "Cargo.toml", "Cargo.lock", "crates/*/Cargo.toml", "crates/*/src/**" },
        outputs = { module },
    },
    run = function()
        sh({
            "cargo", "rustc", "--locked", "-p", "asset-pipeline-lua",
            "--lib", "--crate-type", "cdylib", "--target-dir", "target",
        })
        sh({ "cp", "target/debug/libassets.so", module .. ".tmp" })
        sh({ "mv", module .. ".tmp", module })
    end,
}
