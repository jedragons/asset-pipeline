use std::{
    fs,
    io::{BufReader, Read},
    path::Path,
    process::Command,
};

use anyhow::{Context as _, bail, ensure};
use asset_pipeline_core::{Report, publish, validate_paths};

/// Export one named mesh from the active scene of a self-contained Blender file.
///
/// Requires `blender` on PATH. The static mesh uses the saved frame, keeps its
/// world rotation and scale, and places its origin at zero in a Y-up GLB.
/// Pack external resources into the source file before exporting.
pub fn export_glb(blend: &Path, object: &str, output: &Path) -> anyhow::Result<Report> {
    let inputs = vec![blend.to_owned()];
    let outputs = vec![output.to_owned()];
    validate_paths(&inputs, &outputs)?;

    ensure!(
        blend
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("blend")),
        "Expected a .blend file, got {blend:?}"
    );
    ensure!(!object.is_empty(), "Expected an object name in {blend:?}");
    let source =
        fs::canonicalize(blend).with_context(|| format!("Opening Blender file {blend:?}"))?;

    publish(&outputs, |staged| {
        // Blender appends the format extension when the staging path lacks one.
        let glb = staged[0].with_extension("glb");
        run_blender(&source, object, &glb)?;
        check_glb(&glb, object).context("Checking Blender output")?;
        fs::rename(&glb, &staged[0]).context("Staging GLB")
    })
    .with_context(|| format!("Exporting object {object:?} from {blend:?} to {output:?}"))?;

    Ok(Report {
        inputs,
        outputs,
        warnings: Vec::new(),
    })
}

fn run_blender(source: &Path, object: &str, output: &Path) -> anyhow::Result<()> {
    let result = Command::new("blender")
        .args([
            "--background",
            "--factory-startup",
            "--disable-autoexec",
            "-noaudio",
        ])
        // OpenAL can still try to connect to the desktop audio server at startup.
        .env("ALSOFT_DRIVERS", "null")
        .args([
            "--python-exit-code",
            "1",
            "--python-expr",
            include_str!("export.py"),
            "--",
        ])
        .arg(source)
        .arg(object)
        .arg(output)
        .output()
        .context("Starting Blender (check that blender is on PATH)")?;

    if !result.status.success() {
        let diagnostic = if result.stderr.is_empty() {
            &result.stdout
        } else {
            &result.stderr
        };
        bail!(
            "Blender failed ({}): {}",
            result.status,
            String::from_utf8_lossy(diagnostic).trim()
        );
    }

    Ok(())
}

fn check_glb(path: &Path, object: &str) -> anyhow::Result<()> {
    let file = fs::File::open(path)?;
    let size = file.metadata()?.len();
    let mut reader = BufReader::new(file);
    let mut header = [0; 20];
    reader.read_exact(&mut header)?;

    let length = u32::from_le_bytes(header[8..12].try_into()?);
    let json_length = u32::from_le_bytes(header[12..16].try_into()?);
    ensure!(
        &header[..8] == b"glTF\x02\0\0\0" && u64::from(length) == size && &header[16..] == b"JSON",
        "Invalid GLB header"
    );

    // Inspect the JSON and the binary chunk header without loading the mesh.
    let document: serde_json::Value =
        serde_json::from_reader(reader.by_ref().take(u64::from(json_length)))?;
    let mut binary = [0; 8];
    reader.read_exact(&mut binary)?;
    let binary_length = u32::from_le_bytes(binary[..4].try_into()?);
    ensure!(
        &binary[4..] == b"BIN\0"
            && binary_length > 0
            && size == 28 + u64::from(json_length) + u64::from(binary_length),
        "Invalid GLB binary chunk"
    );

    ensure!(
        document["meshes"]
            .as_array()
            .is_some_and(|meshes| meshes.len() == 1)
            && document["nodes"]
                .as_array()
                .is_some_and(|nodes| nodes.len() == 1)
            && document["nodes"][0]["name"] == object
            && document["nodes"][0]["mesh"] == 0,
        "Expected one mesh named {object:?} in the GLB"
    );

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_inputs_before_running_blender() {
        let source = Path::new("source.blend");
        let output = Path::new("model.glb");

        assert!(
            export_glb(source, "Cube", source)
                .unwrap_err()
                .to_string()
                .contains("conflicts")
        );
        assert!(
            export_glb(source, "", output)
                .unwrap_err()
                .to_string()
                .contains("object name")
        );
        assert!(
            export_glb(Path::new("source.obj"), "Cube", output)
                .unwrap_err()
                .to_string()
                .contains(".blend")
        );
    }

    #[test]
    fn rejects_truncated_blender_output() -> anyhow::Result<()> {
        let file = tempfile::NamedTempFile::new()?;
        fs::write(file.path(), b"glTF")?;

        assert!(check_glb(file.path(), "Cube").is_err());
        Ok(())
    }

    #[test]
    #[ignore = "requires Blender with the glTF exporter on PATH"]
    fn exports_one_mesh_and_preserves_it_on_failure() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("star-skiff.blend");
        let output = dir.path().join("ship.glb");
        let name = "Kestrel • 07";
        let fixture = r#"
import bpy, sys
cube = bpy.data.objects["Cube"]
cube.name = sys.argv[-2]
cube.location = (10, 20, 30)
cube.scale = (2, 3, 4)
bpy.ops.mesh.primitive_cube_add()
bpy.ops.wm.save_as_mainfile(filepath=sys.argv[-1])
"#;
        let status = Command::new("blender")
            .env("ALSOFT_DRIVERS", "null")
            .args([
                "--background",
                "--factory-startup",
                "--disable-autoexec",
                "--python-exit-code",
                "1",
                "--python-expr",
                fixture,
                "--",
                name,
            ])
            .arg(&source)
            .status()?;
        assert!(status.success());

        let report = export_glb(&source, name, &output)?;
        assert_eq!(report.inputs, std::slice::from_ref(&source));
        assert_eq!(report.outputs, std::slice::from_ref(&output));
        assert!(report.warnings.is_empty());

        let bytes = fs::read(&output)?;
        let length = u32::from_le_bytes(bytes[12..16].try_into()?) as usize;
        let gltf: serde_json::Value = serde_json::from_slice(&bytes[20..20 + length])?;
        let node = &gltf["nodes"][0];
        assert_eq!(node["name"], name);
        assert!(node["translation"].is_null());
        assert_eq!(node["scale"], serde_json::json!([2, 4, 3]));

        let error = export_glb(&source, "missing", &output).unwrap_err();
        assert!(format!("{error:#}").contains("missing"));
        assert_eq!(fs::read(output)?, bytes);
        Ok(())
    }
}
