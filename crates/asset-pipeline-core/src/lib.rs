use std::{
    fs, io,
    path::{Component, Path, PathBuf},
};

use anyhow::{Context as _, bail};

mod publication;

pub use publication::publish;

/// Files and warnings from a successful export, in processing order.
#[derive(Debug, Default)]
pub struct Report {
    pub inputs: Vec<PathBuf>,
    pub outputs: Vec<PathBuf>,
    pub warnings: Vec<String>,
}

/// Reject overlapping file destinations before a processor starts writing.
///
/// Windows and macOS comparisons ignore ASCII case, even on case-sensitive volumes.
/// Existing hard links are detected on Unix. On Windows, distinct hard links to
/// the same file can pass this check.
pub fn validate_paths(inputs: &[PathBuf], outputs: &[PathBuf]) -> anyhow::Result<()> {
    let mut checked = Vec::new();

    for input in inputs {
        checked.push((input, resolve(input)?));
    }

    for path in outputs {
        let output = resolve(path)?;

        for (original, previous) in &checked {
            if paths_overlap(&output, previous) || same_file(&output, previous) {
                bail!("Output {path:?} conflicts with {original:?}");
            }
        }

        checked.push((path, output));
    }

    Ok(())
}

fn paths_overlap(left: &Path, right: &Path) -> bool {
    // Conservatively reject case aliases even on case-sensitive volumes.
    if cfg!(any(windows, target_os = "macos")) {
        return left
            .components()
            .zip(right.components())
            .all(|(a, b)| a.as_os_str().eq_ignore_ascii_case(b.as_os_str()));
    }

    left.starts_with(right) || right.starts_with(left)
}

// Resolve symlinks in existing parents even when the destination does not exist yet.
fn resolve(path: &Path) -> anyhow::Result<PathBuf> {
    let absolute = std::path::absolute(path).with_context(|| format!("Resolving {path:?}"))?;
    let mut resolved = PathBuf::new();

    for component in absolute.components() {
        match component {
            Component::ParentDir => {
                resolved.pop();
            }
            Component::Normal(name) => {
                resolved.push(name);

                match fs::canonicalize(&resolved) {
                    Ok(target) => resolved = target,
                    Err(error) if error.kind() == io::ErrorKind::NotFound => {
                        if resolved.is_symlink() {
                            bail!("Dangling symlink {resolved:?} in {path:?}");
                        }
                    }
                    Err(error) => return Err(error).with_context(|| format!("Resolving {path:?}")),
                }
            }
            _ => resolved.push(component),
        }
    }

    Ok(resolved)
}

#[cfg(unix)]
fn same_file(left: &Path, right: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;

    match (left.metadata(), right.metadata()) {
        (Ok(a), Ok(b)) => a.dev() == b.dev() && a.ino() == b.ino(),
        _ => false,
    }
}

#[cfg(not(unix))]
fn same_file(_left: &Path, _right: &Path) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::validate_paths;

    #[test]
    fn rejects_output_aliases() {
        let inputs = ["artist/hero.ase".into()];

        assert!(validate_paths(&inputs, &["artist/./hero.ase".into()]).is_err());
        assert!(
            validate_paths(
                &inputs,
                &["output.png".into(), "folder/../output.png".into()]
            )
            .is_err()
        );
    }

    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn rejects_case_only_output_aliases_before_creation() {
        let outputs = ["new/sheet.png".into(), "NEW/SHEET.PNG".into()];

        assert!(validate_paths(&[], &outputs).is_err());
    }
}
