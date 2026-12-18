use std::path::Path;

use anyhow::Context as _;

mod android;
mod common;
mod desktop;
mod ios;
mod web;

pub fn build(input: &Path, output: &Path) -> anyhow::Result<()> {
    let sprite_groups = common::discover_sprite_groups(input)?;

    android::build(input, output, &sprite_groups).context("Building Android resources")?;
    ios::build(input, output).context("Building iOS resources")?;
    desktop::build(output, &sprite_groups).context("Building desktop resources")?;
    web::build(output, &sprite_groups).context("Building web resources")?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use std::{env, fs, path::PathBuf, process};

    use super::build;

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn new(name: &str) -> Self {
            let path = env::temp_dir().join(format!("asset-pipeline-{}-{name}", process::id()));
            fs::create_dir(&path).unwrap();

            Self(path)
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn discovery_failure_leaves_output_absent() {
        let directory = TestDirectory::new("discovery-failure");
        let output = directory.0.join("output");

        let error = build(&directory.0, &output).unwrap_err();

        assert!(format!("{error:#}").contains("sprites directory"));
        assert!(!output.exists());
    }

    #[test]
    fn first_export_failure_skips_later_exports() {
        let directory = TestDirectory::new("export-failure");
        let sprite_dir = directory.0.join("sprites").join("group");
        let sprite = sprite_dir.join("invalid.aseprite");
        let output = directory.0.join("output");

        fs::create_dir_all(&sprite_dir).unwrap();
        fs::write(&sprite, b"invalid sprite").unwrap();

        let error = build(&directory.0, &output).unwrap_err();
        let message = format!("{error:#}");

        assert!(message.contains("invalid.aseprite"), "{message}");
        assert!(message.contains("is not valid aseprite file"), "{message}");
        assert!(!output.exists());
    }
}
