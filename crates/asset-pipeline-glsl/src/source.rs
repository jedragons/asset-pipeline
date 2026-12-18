use std::{
    collections::HashSet,
    fs,
    path::{Component, Path, PathBuf},
};

use anyhow::{Context, bail, ensure};

const MAX_DEPTH: usize = 64;
const MAX_BYTES: usize = 16 * 1024 * 1024;

#[derive(Default)]
pub(super) struct Shader {
    pub text: String,
    pub inputs: Vec<PathBuf>,
}

pub(super) fn resolve(path: &Path, defines: &[String]) -> anyhow::Result<Shader> {
    let mut shader = Shader::default();
    let mut stack = Vec::new();
    let definitions = definitions(defines)?;
    shader.expand(path, &mut stack, &definitions)?;
    Ok(shader)
}

fn definitions(defines: &[String]) -> anyhow::Result<String> {
    let mut names = HashSet::new();
    let mut text = String::new();

    for define in defines {
        let (name, value) = define.split_once('=').unwrap_or((define, "1"));
        ensure!(
            !name.is_empty()
                && !name.as_bytes()[0].is_ascii_digit()
                && name.bytes().all(|c| c == b'_' || c.is_ascii_alphanumeric()),
            "Invalid GLSL define name {name:?}"
        );
        ensure!(names.insert(name), "Duplicate GLSL define {name:?}");
        ensure!(
            !value.trim().is_empty()
                && !value.contains(['\n', '\r', '\0'])
                && !value.ends_with('\\'),
            "Expected a nonempty single-line value for {name}"
        );
        text.push_str(&format!("#define {name} {value}\n"));
    }

    Ok(text)
}

impl Shader {
    fn expand(
        &mut self,
        path: &Path,
        stack: &mut Vec<PathBuf>,
        defines: &str,
    ) -> anyhow::Result<()> {
        ensure!(
            stack.len() < MAX_DEPTH,
            "GLSL include depth exceeds {MAX_DEPTH} files at {path:?}"
        );
        let canonical = path
            .canonicalize()
            .with_context(|| format!("Resolving shader {path:?}"))?;
        ensure!(
            !stack.contains(&canonical),
            "GLSL include cycle at {path:?}"
        );
        stack.push(canonical);

        let size = fs::metadata(path)
            .with_context(|| format!("Reading shader {path:?}"))?
            .len();
        ensure!(
            size <= MAX_BYTES as u64,
            "Shader file exceeds 16 MiB at {path:?}"
        );
        let source =
            fs::read_to_string(path).with_context(|| format!("Reading shader {path:?}"))?;
        let id = self
            .inputs
            .iter()
            .position(|p| p == path)
            .unwrap_or_else(|| {
                self.inputs.push(path.to_owned());
                self.inputs.len() - 1
            });

        if id != 0 {
            self.text.push_str(&format!("#line 1 {id}\n"));
        }

        let mut in_comment = false;
        let mut pending = defines;
        for (index, line) in source.lines().enumerate() {
            let number = index + 1;
            let code = uncomment(line, &mut in_comment);
            let start = code.len() - code.trim_start().len();
            let directive = code.trim_start().strip_prefix('#').map(str::trim_start);
            let version = directive.is_some_and(|s| s.split_whitespace().next() == Some("version"));
            if version && id != 0 {
                bail!("{path:?}:{number}: #version is only allowed in the root shader");
            }

            self.text.push_str(&line[..start]);
            if !pending.is_empty() && start < line.len() && !version {
                self.text.push_str(pending);
                self.text.push_str(&format!("#line {number} {id}\n"));
                pending = "";
            }

            if let Some(include) = directive.and_then(|s| s.strip_prefix("include")) {
                let name = include
                    .trim()
                    .strip_prefix('"')
                    .and_then(|s| s.strip_suffix('"'));
                let name = name
                    .filter(|name| {
                        // Windows rooted and drive-relative paths can both replace the parent.
                        !name.contains('"')
                            && matches!(
                                Path::new(name).components().next(),
                                Some(
                                    Component::Normal(_) | Component::CurDir | Component::ParentDir
                                )
                            )
                    })
                    .with_context(|| {
                        format!("{path:?}:{number}: expected #include \"relative/path.glsl\"")
                    })?;

                let child = path.with_file_name(name);
                self.expand(&child, stack, "")
                    .with_context(|| format!("Including {child:?} from {path:?}:{number}"))?;
                self.text.push_str(&format!("#line {} {id}", number + 1));
                self.text.push_str(&line[code.trim_end().len()..]);
            } else {
                self.text.push_str(&line[start..]);
            }
            self.text.push('\n');

            ensure!(
                self.text.len() <= MAX_BYTES,
                "Resolved shader exceeds 16 MiB at {path:?}:{number}"
            );
        }

        stack.pop();
        Ok(())
    }
}

// Mask comments with spaces to keep byte offsets into the original UTF-8 line.
fn uncomment(line: &str, in_comment: &mut bool) -> String {
    let mut code = String::new();
    let mut chars = line.chars().peekable();
    let mut quoted = false;

    while let Some(ch) = chars.next() {
        if *in_comment {
            if ch == '*' && chars.next_if_eq(&'/').is_some() {
                *in_comment = false;
                code.push(' ');
            }
            code.extend(std::iter::repeat_n(' ', ch.len_utf8()));
        } else if !quoted && ch == '/' && chars.next_if_eq(&'/').is_some() {
            code.push_str(&" ".repeat(line.len() - code.len()));
            break;
        } else if !quoted && ch == '/' && chars.next_if_eq(&'*').is_some() {
            *in_comment = true;
            code.push_str("  ");
        } else {
            if ch == '"' {
                quoted = !quoted;
            }
            code.push(ch);
        }
    }

    code
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_nested_and_repeated_includes_in_order() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("main.fs");
        let outer = dir.path().join("lib/colors.glsl");
        let inner = dir.path().join("lib/tint.glsl");
        fs::create_dir(dir.path().join("lib"))?;
        fs::write(
            &root,
            "/* 🎨\n#include \"missing\"\n*/ #version 330\n# include \"lib/colors.glsl\" // tint\n",
        )?;
        fs::write(&outer, "#include \"tint.glsl\"\n#include \"tint.glsl\"")?;
        fs::write(&inner, "color *= TINT;")?;

        let shader = resolve(&root, &["FOG".into(), "TINT=0.5".into()])?;

        assert_eq!(shader.inputs, [root, outer, inner]);
        assert!(
            shader
                .text
                .contains("#version 330\n#define FOG 1\n#define TINT 0.5\n")
        );
        assert_eq!(shader.text.matches("#line 1 2\ncolor *= TINT;").count(), 2);
        assert!(shader.text.ends_with("#line 5 0 // tint\n"));
        Ok(())
    }

    #[test]
    fn rejects_bad_defines_and_include_directives() -> anyhow::Result<()> {
        for invalid in ["", "2FOG", "A-B", "A=", "A=B\nC", "A=1\\"] {
            assert!(definitions(&[invalid.into()]).is_err());
        }
        assert!(definitions(&["A".into(), "A=2".into()]).is_err());

        let dir = tempfile::tempdir()?;
        let root = dir.path().join("main.fs");
        for invalid in [
            "#include <file>",
            "#include FILE",
            "#include \"/file\"",
            #[cfg(windows)]
            r#"#include "\file""#,
            #[cfg(windows)]
            r#"#include "C:file""#,
            #[cfg(windows)]
            r#"#include "C:\file""#,
        ] {
            fs::write(&root, invalid)?;
            assert!(
                resolve(&root, &[])
                    .err()
                    .unwrap()
                    .to_string()
                    .contains("expected #include")
            );
        }

        fs::write(&root, "#if 0\n#include \"lib\"\n#endif")?;
        let child = dir.path().join("lib");
        fs::write(&child, "#include \"./main.fs\"")?;
        let error = resolve(&root, &[]).err().unwrap();
        assert!(format!("{error:#}").contains("cycle"));

        fs::write(child, "#version 330")?;
        let error = resolve(&root, &[]).err().unwrap();
        assert!(format!("{error:#}").contains("#version"));
        Ok(())
    }

    #[test]
    fn bounds_depth_and_expanded_size() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        for index in 0..=MAX_DEPTH {
            fs::write(
                dir.path().join(index.to_string()),
                format!("#include \"{}\"", index + 1),
            )?;
        }
        let error = resolve(&dir.path().join("0"), &[]).err().unwrap();
        assert!(format!("{error:#}").contains("depth exceeds 64"));

        fs::write(dir.path().join("0"), "#include \"1\"\n#include \"1\"")?;
        fs::write(dir.path().join("1"), "x".repeat(MAX_BYTES / 2))?;
        let error = resolve(&dir.path().join("0"), &[]).err().unwrap();
        assert!(format!("{error:#}").contains("exceeds 16 MiB"));
        Ok(())
    }
}
