use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
};

use anyhow::{Context as _, bail};
use tempfile::TempDir;

use crate::validate_paths;

/// Stage and publish one export, creating missing parent directories as needed.
///
/// Call [`validate_paths`] with the export's inputs first to protect source files.
/// The writer must create and finish one regular file per staging path, in the
/// same order as `outputs`. Use the original paths for diagnostics. A write,
/// verification or backup error leaves the previous output files untouched.
///
/// Identical files retain their timestamps. Output symlinks keep their directory
/// entries and receive updated targets. Replacing a hard link leaves the other
/// link names on the old file.
///
/// Publication replaces files one at a time. If a replacement fails, completed
/// replacements are rolled back in reverse order. A failed rollback reports
/// the affected paths and retains any backups needed for manual recovery.
/// Callers must exclude concurrent writers. Readers may see a partial export
/// during publication or after a crash.
pub fn publish(
    outputs: &[PathBuf],
    write: impl FnOnce(&[PathBuf]) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    publish_with(outputs, write, |from, to| fs::rename(from, to))
}

struct StagedOutput<'a> {
    requested: &'a Path,
    destination: PathBuf,
    temporary: TempDir,
    existed: bool,
}

impl<'a> StagedOutput<'a> {
    fn new(requested: &'a Path) -> anyhow::Result<Self> {
        let path = std::path::absolute(requested)
            .with_context(|| format!("Resolving output {requested:?}"))?;
        let parent = path
            .parent()
            .with_context(|| format!("No parent for output {requested:?}"))?;

        // Create missing components before inspecting e.g. new/../existing.png.
        fs::create_dir_all(parent)
            .with_context(|| format!("Creating directory {parent:?} for output {requested:?}"))?;

        let (destination, existed) = match fs::metadata(&path) {
            Ok(metadata) if metadata.is_file() => {
                let target = path
                    .canonicalize()
                    .with_context(|| format!("Resolving output {requested:?}"))?;
                (target, true)
            }
            Ok(_) => bail!("Output {requested:?} is not a regular file"),
            Err(error) if error.kind() == io::ErrorKind::NotFound => (path, false),
            Err(error) => {
                return Err(error).with_context(|| format!("Inspecting output {requested:?}"));
            }
        };

        // A symlink target may be on a different filesystem.
        let parent = destination
            .parent()
            .with_context(|| format!("No parent for output {requested:?}"))?;
        let temporary = tempfile::Builder::new()
            .prefix(".asset-pipeline-")
            .tempdir_in(parent)
            .with_context(|| format!("Staging output {requested:?}"))?;

        Ok(Self {
            requested,
            destination,
            temporary,
            existed,
        })
    }

    fn staged(&self) -> PathBuf {
        self.temporary.path().join("staged")
    }

    fn backup(&self) -> PathBuf {
        self.temporary.path().join("backup")
    }

    fn verify(&self) -> anyhow::Result<()> {
        let requested = self.requested;
        let metadata = fs::symlink_metadata(self.staged())
            .with_context(|| format!("Verifying staged output {requested:?}"))?;

        if !metadata.is_file() {
            bail!("Staged output for {requested:?} is not a regular file");
        }

        Ok(())
    }

    fn back_up_if_changed(&self) -> anyhow::Result<bool> {
        if !self.existed {
            return Ok(true);
        }

        let requested = self.requested;
        if same_contents(&self.destination, &self.staged())
            .with_context(|| format!("Comparing output {requested:?}"))?
        {
            return Ok(false);
        }

        fs::copy(&self.destination, self.backup())
            .with_context(|| format!("Backing up output {requested:?}"))?;

        Ok(true)
    }
}

fn same_contents(previous: &Path, staged: &Path) -> io::Result<bool> {
    let mut previous = fs::File::open(previous)?;
    let mut staged = fs::File::open(staged)?;

    if previous.metadata()?.len() != staged.metadata()?.len() {
        return Ok(false);
    }

    let mut left = [0; 8192];
    let mut right = [0; 8192];

    loop {
        let count = previous.read(&mut left)?;
        if count == 0 {
            return Ok(true);
        }

        staged.read_exact(&mut right[..count])?;
        if left[..count] != right[..count] {
            return Ok(false);
        }
    }
}

fn publish_with(
    outputs: &[PathBuf],
    write: impl FnOnce(&[PathBuf]) -> anyhow::Result<()>,
    mut replace: impl FnMut(&Path, &Path) -> io::Result<()>,
) -> anyhow::Result<()> {
    validate_paths(&[], outputs)?;

    let staged = outputs
        .iter()
        .map(|path| StagedOutput::new(path))
        .collect::<anyhow::Result<Vec<_>>>()?;
    let staging_paths: Vec<_> = staged.iter().map(StagedOutput::staged).collect();
    write(&staging_paths)?;

    for output in &staged {
        output.verify()?;
    }

    let mut changed = Vec::new();

    for output in staged {
        if output.back_up_if_changed()? {
            changed.push(output);
        }
    }

    for (index, output) in changed.iter().enumerate() {
        let requested = output.requested;
        if let Err(error) = replace(&output.staged(), &output.destination)
            .with_context(|| format!("Publishing output {requested:?}"))
        {
            return Err(rollback(changed, index, error, replace));
        }
    }

    Ok(())
}

fn rollback(
    changed: Vec<StagedOutput<'_>>,
    published_count: usize,
    publish_error: anyhow::Error,
    mut replace: impl FnMut(&Path, &Path) -> io::Result<()>,
) -> anyhow::Error {
    let mut failures = Vec::new();

    for output in changed.into_iter().take(published_count).rev() {
        let requested = output.requested;
        let result = if output.existed {
            replace(&output.backup(), &output.destination)
        } else {
            fs::remove_file(&output.destination)
        };

        if let Err(error) = result {
            let destination = &output.destination;
            if output.existed {
                let backup = output.backup();
                let _ = output.temporary.keep();
                failures.push(format!(
                    "Restoring {requested:?} at {destination:?}: {error}. Backup retained at {backup:?}"
                ));
            } else {
                failures.push(format!(
                    "Removing new output {requested:?} at {destination:?}: {error}"
                ));
            }
        }
    }

    if failures.is_empty() {
        publish_error
    } else {
        anyhow::anyhow!("{publish_error:#}\n{}", failures.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use super::*;

    fn write_all(staged: &[PathBuf]) -> anyhow::Result<()> {
        for path in staged {
            fs::write(path, "new")?;
        }

        Ok(())
    }

    #[test]
    fn failed_or_incomplete_writes_leave_outputs_untouched() -> anyhow::Result<()> {
        let root = tempfile::tempdir()?;
        let outputs = [root.path().join("first"), root.path().join("last")];
        fs::write(&outputs[0], "old")?;

        let error = publish(&outputs, |staged| {
            fs::write(&staged[0], "partial")?;
            bail!("encoding failed")
        })
        .unwrap_err();

        assert!(error.to_string().contains("encoding failed"));
        assert_eq!(fs::read(&outputs[0])?, b"old");

        let error = publish(&outputs, |staged| write_all(&staged[..1])).unwrap_err();

        assert!(error.to_string().contains("last"));
        assert_eq!(fs::read(&outputs[0])?, b"old");
        assert_eq!(fs::read_dir(root.path())?.count(), 1);
        Ok(())
    }

    #[test]
    fn only_replaces_changed_files() -> anyhow::Result<()> {
        let root = tempfile::tempdir()?;
        let outputs = [root.path().join("same"), root.path().join("changed")];
        fs::write(&outputs[0], "new")?;
        fs::write(&outputs[1], "old")?;

        let stamp = UNIX_EPOCH + Duration::from_secs(1_000_000_000);
        fs::File::options()
            .write(true)
            .open(&outputs[0])?
            .set_modified(stamp)?;

        publish(&outputs, write_all)?;

        assert_eq!(outputs[0].metadata()?.modified()?, stamp);
        assert_eq!(fs::read(&outputs[1])?, b"new");
        assert_eq!(fs::read_dir(root.path())?.count(), 2);
        Ok(())
    }

    #[test]
    fn rolls_back_in_reverse_order_and_allows_retry() -> anyhow::Result<()> {
        let root = tempfile::tempdir()?;
        let outputs = [
            root.path().join("missing/../first"),
            root.path().join("introduced"),
            root.path().join("last"),
        ];
        fs::write(root.path().join("first"), "old")?;
        fs::write(&outputs[2], "original")?;

        let error = publish_with(&outputs, write_all, |from, to| {
            if to.ends_with("last") {
                assert_eq!(fs::read(&outputs[0])?, b"new");
                assert!(outputs[1].exists());
                return Err(io::Error::other("publish failed"));
            }

            if from.ends_with("backup") {
                assert!(!outputs[1].exists());
            }

            fs::rename(from, to)
        })
        .unwrap_err();

        assert!(format!("{error:#}").contains("publish failed"));
        assert_eq!(fs::read(&outputs[0])?, b"old");
        assert!(!outputs[1].exists());
        assert_eq!(fs::read(&outputs[2])?, b"original");

        publish(&outputs, write_all)?;

        for path in outputs {
            assert_eq!(fs::read(path)?, b"new");
        }

        Ok(())
    }

    #[test]
    fn failed_restore_reports_both_errors_and_keeps_backup() -> anyhow::Result<()> {
        let root = tempfile::tempdir()?;
        let outputs = [root.path().join("first"), root.path().join("last")];
        fs::write(&outputs[0], "old")?;
        let mut backup = PathBuf::new();

        let error = publish_with(&outputs, write_all, |from, to| {
            if to.ends_with("last") {
                return Err(io::Error::other("publish failed"));
            }

            if from.ends_with("backup") {
                backup = from.to_owned();
                return Err(io::Error::other("restore failed"));
            }

            fs::rename(from, to)
        })
        .unwrap_err();

        let message = format!("{error:#}");
        assert!(message.contains("publish failed"));
        assert!(message.contains("restore failed"));
        assert!(message.contains(&format!("{backup:?}")));
        assert_eq!(fs::read(backup)?, b"old");
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn follows_symlinks_and_leaves_other_hard_links_unchanged() -> anyhow::Result<()> {
        let root = tempfile::tempdir()?;
        let target = root.path().join("target");
        let alias = root.path().join("alias");
        let link = root.path().join("link");
        fs::write(&target, "old")?;
        fs::hard_link(&target, &alias)?;
        std::os::unix::fs::symlink("target", &link)?;

        publish(std::slice::from_ref(&link), write_all)?;

        assert_eq!(fs::read_link(link)?, Path::new("target"));
        assert_eq!(fs::read(target)?, b"new");
        assert_eq!(fs::read(alias)?, b"old");
        Ok(())
    }
}
