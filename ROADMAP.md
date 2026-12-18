# Asset Pipeline roadmap

Asset Pipeline turns game sources into runtime assets and platform packages.
Baursak watches files, decides when to rebuild and notifies the running game.
An explicit pipeline build runs once and exits. The Rust library, CLI and
native Lua module should expose the same operations.

## Next · Live game demo

The first milestone is a Raylib game running as a Baursak task on desktop Linux.
Editing a sprite, song or shader should update the game without resetting it.

### 1. One-shot builds and a Rust library

- [ ] Move asset processing into a Rust library. Keep argument parsing, paths
      from user configuration and terminal output in a thin CLI.
- [ ] Remove the default watcher, the `watch` command and the per-input task
      index. Let Baursak own cache decisions and scheduling between tasks.
      Keep parallel work within a single export where it helps.
- [ ] Allow individual exports without generating unrelated platforms or
      requiring app icons. Return generated paths and discovered inputs.
- [ ] Propagate failures to callers. Report the source path and cause, exit
      nonzero in the CLI and preserve the last successful outputs.

### 2. Aseprite rendering and export controls

- [ ] Verify pixels and timing against Aseprite reference exports. Cover linked
      and empty cels, visibility, layer groups, opacity, blending, draw order,
      palettes and transparent pixels. Report unsupported features explicitly.
- [ ] Select files, layers, groups, tags and frame ranges. Preserve durations,
      animation direction and repeats, slices, pivots, nine-patch and user data.
- [ ] Export a flattened PNG, separate images per frame, layer or animation,
      a grid sheet, or a packed atlas. Support one or multiple texture pages
      with JSON metadata and configurable filenames.
- [ ] Configure scale, trimming, padding, edge extrusion, maximum dimensions,
      power-of-two sizing and duplicate frame reuse. Detect name collisions
      and report oversized frames without panicking.

### 3. Atlas compatibility

- [ ] Compare [Aseprite JSON Array](https://www.aseprite.org/docs/cli/) and
      TexturePacker JSON Hash using the same sample art. Test actual imports
      in Phaser and PixiJS, including trimmed frames and animations.
- [ ] Prefer Aseprite JSON Array for animation data. Evaluate TexturePacker
      JSON Hash for multi-page sheets and other consumers. Document which
      metadata survives each export before choosing defaults.
- [ ] Keep one internal representation. Retire the custom JSON format once
      the selected exporters cover the demo. No legacy reader is required.

### 4. Native Lua bindings

- [ ] Expose the Rust operations through a Lua 5.5 module loaded with
      `require("assets")`. Accept Lua options tables and return output paths
      and metadata. Surface export errors as Lua errors.
- [ ] Provide a Baursak example with one cached task returned by
      `baursak/native/build.lua` and separate sprite, music and shader tasks.
      Verify CLI and Lua outputs match.

### 5. FamiStudio audio

- [ ] Run [FamiStudio](https://famistudio.org/doc/cmdline/) with
      `famistudio-txt-export` in a unique temporary directory. Read song names
      in project order, instruments and loop metadata. Clean up after failures.
- [ ] Render each selected song separately with its zero-based project index.
      Support WAV and OGG, sample rate, bitrate where applicable, channel
      selection, loop count and separate intro and loop files.
- [ ] Emit a music catalog mapping song names to files. Handle duplicate names,
      unsafe filename characters and reordered songs. Test a multi-song project.

### 6. Blender object export

- [ ] Export one named object from a `.blend` file to a single GLB file.

```sh
asset-pipeline blender glb star-skiff.blend \
  --object "Kestrel • 07" \
  --output ship.glb
```

### 7. Shaders and reliable reloads

- [ ] Resolve shader includes, detect cycles, apply defines and validate GLSL.
      Emit Make-style depfiles so Baursak can track transitive inputs.
- [ ] Make output order deterministic and skip unchanged writes. Stage related
      files together and publish only complete exports. Track ownership so
      deleting a source removes only obsolete generated files.
- [ ] Verify a clean build matches an incremental build after edits, renames
      and deletions. Test a broken export followed by a fix.
- [ ] Demonstrate `bk --watch demo` with selective texture, music and shader
      replacement via `watch.on_reload`. Keep drawing during a rebuild and
      retain working resources if the game rejects a replacement.

## After the demo · Application packaging

- [ ] Define a project-local `app.toml` with app ID, display name, version,
      build number, icon artwork and platform overrides. Replace hardcoded
      game names. Accept a single icon or separate foreground and background.
- [ ] Generate resources independently of packaging. Then accept compiled
      game binaries and assets and invoke the platform toolchains. Keep
      signing credentials outside the manifest.

| Target | Generated resources | Packaging goal |
| --- | --- | --- |
| Android | Manifest, strings, adaptive and legacy icons | APK, then AAB |
| iOS | Info.plist and app icon catalog | Xcode-built .app, then signed IPA |
| Windows | Multi-size ICO and version resources | Embed resources in the EXE before signing |
| Linux | Desktop entry, icons and AppDir | Evaluate AppImage distribution |

## Developer experience

- [ ] Add `inspect` for sprite layers, animations, atlas utilization, texture
      memory estimates, songs and instruments.
- [ ] Add `doctor` to report missing tools, versions and target-specific setup.
- [ ] Generate asset identifiers for C, C3, Rust and Lua with collision checks.
- [ ] Keep small reference projects and documented commands for reproducing
      each export on a clean machine.

## Future

- Texture compression, font atlases, SVG variants and audio normalization.
- Tiled and LDtk maps, glTF models, localization and indexed asset bundles.
- macOS bundles and web distribution.
