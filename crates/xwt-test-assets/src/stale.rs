//! Detection of the stale assets.

use std::{
    io::ErrorKind,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// The directory the assets are generated into.
const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/target");

/// The name of the file with the time the assets were generated at.
const GENERATED_AT_FILE_NAME: &str = "generated-at.txt";

/// The time the assets were generated at, in the RFC 3339 format.
const GENERATED_AT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/target/generated-at.txt"
));

/// The time the assets are due for regeneration at, in seconds since
/// the Unix epoch.
const EXPIRES_AT: u64 = match u64::from_str_radix(env!("XWT_TEST_ASSETS_EXPIRES_AT"), 10) {
    Ok(expires_at) => expires_at,
    Err(_) => panic!("XWT_TEST_ASSETS_EXPIRES_AT is not a number"),
};

/// The error of [`remove_if_stale`] that reports the stale assets.
#[derive(Debug)]
pub struct StaleAssets {
    /// The removed file, whose absence makes the next build regenerate
    /// the assets.
    pub removed: PathBuf,
}

impl std::fmt::Display for StaleAssets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "the xwt test assets generated at {} are stale; removed {} so that the next build regenerates them, rebuild and run again",
            GENERATED_AT.trim_ascii(),
            self.removed.display(),
        )
    }
}

impl std::error::Error for StaleAssets {}

/// Makes the next build regenerate the assets when they are stale.
///
/// Returns an error when the assets are stale, since the running program has
/// them embedded and has to be rebuilt.
pub fn remove_if_stale() -> Result<(), StaleAssets> {
    remove_if_stale_at(Path::new(DIR), EXPIRES_AT, SystemTime::now())
}

/// Removes the generation time file from `dir` when `now` is past
/// `expires_at`, given in seconds since the Unix epoch.
fn remove_if_stale_at(dir: &Path, expires_at: u64, now: SystemTime) -> Result<(), StaleAssets> {
    if now <= UNIX_EPOCH + Duration::from_secs(expires_at) {
        return Ok(());
    }

    // The build script of the assets tracks this file, so cargo reruns it
    // once the file is gone.
    let removed = dir.join(GENERATED_AT_FILE_NAME);
    match std::fs::remove_file(&removed) {
        Ok(()) => {}
        Err(err) if err.kind() == ErrorKind::NotFound => {}
        other => other.unwrap(),
    }

    Err(StaleAssets { removed })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Creates a directory with a generation time file for a test, unique to
    /// the test process.
    fn test_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("xwt-test-assets-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(GENERATED_AT_FILE_NAME), "").unwrap();
        dir
    }

    const TEST_EXPIRES_AT: u64 = 1_000_000;

    fn at(secs: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(secs)
    }

    #[test]
    fn stale_assets_are_removed() {
        let dir = test_dir("stale");

        // The second round covers the file that is gone already.
        for _ in 0..2 {
            let error =
                remove_if_stale_at(&dir, TEST_EXPIRES_AT, at(TEST_EXPIRES_AT + 1)).unwrap_err();
            assert_eq!(error.removed, dir.join(GENERATED_AT_FILE_NAME));
            assert!(!error.removed.exists());
        }

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn fresh_assets_are_kept() {
        let dir = test_dir("fresh");

        remove_if_stale_at(&dir, TEST_EXPIRES_AT, at(TEST_EXPIRES_AT)).unwrap();

        assert!(dir.join(GENERATED_AT_FILE_NAME).exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn embedded_assets_are_fresh() {
        remove_if_stale().unwrap();
    }
}
