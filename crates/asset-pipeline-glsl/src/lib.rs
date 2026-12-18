//! Validate a single GLSL shader and export source suitable for runtime loading.
//!
//! ```sh
//! asset-pipeline glsl validate shaders/lit.fs --stage fragment --define FOG \
//!   --define LIGHTS=4 --output build/lit.fs --depfile build/lit.d
//! ```

use std::{
    fs::{self, File},
    io::{Seek, Write},
    path::{Path, PathBuf},
    process::Command,
    time::SystemTime,
};

use anyhow::{Context, bail};
use asset_pipeline_core::{Report, publish, validate_paths};

mod source;

#[derive(Clone, Copy, Debug)]
pub enum ShaderStage {
    Vertex,
    Fragment,
}

#[derive(Debug)]
pub struct ValidateOptions {
    pub stage: ShaderStage,
    /// Unique ASCII identifiers, NAME (value 1) or NAME=VALUE on one line.
    pub defines: Vec<String>,
    /// Optional Make-style rule listing the shader and all transitive includes.
    pub depfile: Option<PathBuf>,
}

/// Expand standalone `#include "file.glsl"` lines relative to each including file.
/// Includes are textual, even inside inactive conditionals. Repeated includes are
/// expanded each time. The maximum depth is 64 files and source limit is 16 MiB.
/// Only the root may declare `#version`. Defines follow it or precede unversioned code.
///
/// Requires `glslangValidator` on PATH. The output is GLSL with numeric `#line`
/// source IDs indexing the report's inputs. Paths are relative to the task's
/// working directory unless absolute. The optional depfile's modification time
/// is refreshed during staging even when its contents are unchanged. Baursak
/// checks this timestamp on each successful run.
pub fn validate(source: &Path, output: &Path, options: &ValidateOptions) -> anyhow::Result<Report> {
    let shader = source::resolve(source, &options.defines)?;
    let mut outputs = vec![output.to_owned()];
    outputs.extend(options.depfile.iter().cloned());
    validate_paths(&shader.inputs, &outputs)?;

    let warnings = check(&shader, options.stage)
        .with_context(|| format!("Validating {source:?} as a {:?} shader", options.stage))?;

    publish(&outputs, |staged| {
        fs::write(&staged[0], &shader.text)
            .with_context(|| format!("Writing shader {output:?}"))?;

        if let Some(path) = &options.depfile {
            let rule = dependency_rule(output, &shader.inputs)?;
            fs::write(&staged[1], &rule).with_context(|| format!("Writing depfile {path:?}"))?;

            // Identical files skip replacement. Refresh before publishing either
            // output so a permissions error leaves the previous shader intact.
            if fs::read(path).is_ok_and(|bytes| bytes == rule.as_bytes()) {
                File::options()
                    .write(true)
                    .open(path)
                    .and_then(|file| file.set_modified(SystemTime::now()))
                    .with_context(|| format!("Refreshing depfile {path:?}"))?;
            }
        }

        Ok(())
    })?;

    Ok(Report {
        inputs: shader.inputs,
        outputs,
        warnings,
    })
}

fn check(shader: &source::Shader, stage: ShaderStage) -> anyhow::Result<Vec<String>> {
    let mut input = tempfile::tempfile()?;
    input.write_all(shader.text.as_bytes())?;
    input.rewind()?;

    let stage = match stage {
        ShaderStage::Vertex => "vert",
        ShaderStage::Fragment => "frag",
    };

    // Link a single stage to check its entry point without imposing SPIR-V rules.
    let result = Command::new("glslangValidator")
        .args(["--quiet", "--stdin", "-S", stage, "-l"])
        .stdin(input)
        .output()
        .context("Starting glslangValidator (check that it is on PATH)")?;

    let mut diagnostics = String::from_utf8_lossy(&result.stdout).into_owned();
    diagnostics.push_str(&String::from_utf8_lossy(&result.stderr));

    if diagnostics.trim().is_empty() && result.status.success() {
        return Ok(Vec::new());
    }

    for (id, path) in shader.inputs.iter().enumerate() {
        diagnostics.push_str(&format!("\nSource {id}: {}", path.display()));
    }

    if !result.status.success() {
        bail!(
            "glslangValidator failed ({}):\n{diagnostics}",
            result.status
        );
    }

    Ok(vec![diagnostics])
}

fn dependency_rule(output: &Path, inputs: &[PathBuf]) -> anyhow::Result<String> {
    fn escape(path: &Path) -> anyhow::Result<String> {
        let text = path
            .to_str()
            .with_context(|| format!("Non-UTF-8 depfile path {path:?}"))?;
        let mut escaped = String::new();
        for ch in text.chars() {
            match ch {
                '\n' | '\r' => bail!("Newline in depfile path {path:?}"),
                '$' => escaped.push('$'),
                ' ' | '\t' | '#' | ':' | '\\' => escaped.push('\\'),
                _ => {}
            }
            escaped.push(ch);
        }
        Ok(escaped)
    }

    let mut rule = escape(output)?;
    rule.push(':');
    for path in inputs {
        rule.push(' ');
        rule.push_str(&escape(path)?);
    }
    rule.push('\n');
    Ok(rule)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_make_paths() -> anyhow::Result<()> {
        let rule = dependency_rule(Path::new("shader out"), &["file:#$".into(), r"a\b".into()])?;
        assert_eq!(rule, "shader\\ out: file\\:\\#$$ a\\\\b\n");
        Ok(())
    }

    #[test]
    fn protects_includes_and_output_paths_before_validation() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("shader.fs");
        let include = dir.path().join("lib.glsl");
        let output = dir.path().join("shader.d");
        fs::write(&root, "#include \"lib.glsl\"")?;
        fs::write(&include, "original")?;
        let options = ValidateOptions {
            stage: ShaderStage::Fragment,
            defines: vec![],
            depfile: Some(output.clone()),
        };

        for path in [&include, &output] {
            let error = validate(&root, path, &options).unwrap_err();
            assert!(error.to_string().contains("conflicts"));
        }

        assert_eq!(fs::read_to_string(include)?, "original");
        assert!(!output.exists());
        Ok(())
    }

    #[test]
    #[ignore = "requires glslangValidator on PATH"]
    fn validates_before_publishing_shader_and_dependencies() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("shader.fs");
        let include = dir.path().join("color.glsl");
        let output = dir.path().join("ready.fs");
        let depfile = dir.path().join("shader.d");
        fs::write(
            &root,
            "#version 330\n#include \"color.glsl\"\nout vec4 col;\nvoid main() { col = color(); }",
        )?;
        fs::write(&include, "vec4 color() { return vec4(TINT); }")?;

        let options = ValidateOptions {
            stage: ShaderStage::Fragment,
            defines: vec!["TINT=0.5".into()],
            depfile: Some(depfile.clone()),
        };
        let report = validate(&root, &output, &options)?;
        assert_eq!(report.inputs, [root.clone(), include.clone()]);
        assert_eq!(report.outputs, [output.clone(), depfile.clone()]);
        let shader = fs::read(&output)?;
        let rule = fs::read(&depfile)?;

        fs::write(include, "vec4 color() { return broken; }")?;
        let error = validate(&root, &output, &options).unwrap_err();
        assert!(format!("{error:#}").contains("color.glsl"));
        assert_eq!(fs::read(output)?, shader);
        assert_eq!(fs::read(depfile)?, rule);
        Ok(())
    }
}
