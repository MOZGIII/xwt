//! The xwt test assets.

/// The certificate in the DER X.509 format.
pub const CERT: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/target/cert.der"));

/// The private key in the DER PKCS 8 format.
pub const KEY: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/target/key-pkcs8.der"));

/// The directory the assets are generated into.
pub const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/target");

/// The time the assets were generated at, in the RFC 3339 format.
pub const GENERATED_AT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/target/generated-at.txt"
));

/// The time the assets are due for regeneration at, in seconds since
/// the Unix epoch.
pub const EXPIRES_AT: &str = env!("XWT_TEST_ASSETS_EXPIRES_AT");

/// The error of [`remove_if_stale`] that reports the stale assets.
#[cfg(not(target_family = "wasm"))]
#[derive(Debug)]
pub struct StaleAssets {
    /// The removed file, whose absence makes the next build regenerate
    /// the assets.
    pub removed: std::path::PathBuf,
}

#[cfg(not(target_family = "wasm"))]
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

#[cfg(not(target_family = "wasm"))]
impl std::error::Error for StaleAssets {}

/// Removes the generation time file of the assets when the assets are due
/// for regeneration.
///
/// The build script of the assets tracks that file, so the next build
/// regenerates the assets.
#[cfg(not(target_family = "wasm"))]
pub fn remove_if_stale() -> Result<(), StaleAssets> {
    remove_if_stale_at(
        std::path::Path::new(DIR),
        EXPIRES_AT,
        std::time::SystemTime::now(),
    )
}

/// Removes the generation time file from `dir` when `now` is past
/// `expires_at`, given in seconds since the Unix epoch.
#[cfg(not(target_family = "wasm"))]
fn remove_if_stale_at(
    dir: &std::path::Path,
    expires_at: &str,
    now: std::time::SystemTime,
) -> Result<(), StaleAssets> {
    let expires_at: u64 = expires_at.parse().unwrap();
    let expires_at = std::time::UNIX_EPOCH + std::time::Duration::from_secs(expires_at);
    if now <= expires_at {
        return Ok(());
    }

    let removed = dir.join("generated-at.txt");
    match std::fs::remove_file(&removed) {
        Ok(()) => {}
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        other => other.unwrap(),
    }

    Err(StaleAssets { removed })
}

#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    use super::*;

    /// Creates a directory with a generation time file for a test, unique to
    /// the test process.
    fn test_dir(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("xwt-test-assets-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("generated-at.txt"), "").unwrap();
        dir
    }

    const EXPIRES_AT_SECS: u64 = 1_000_000;

    fn at(secs: u64) -> std::time::SystemTime {
        std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs)
    }

    #[test]
    fn stale_assets_are_removed() {
        let dir = test_dir("stale");

        let error = remove_if_stale_at(&dir, &EXPIRES_AT_SECS.to_string(), at(EXPIRES_AT_SECS + 1))
            .unwrap_err();

        assert_eq!(error.removed, dir.join("generated-at.txt"));
        assert!(!error.removed.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn fresh_assets_are_kept() {
        let dir = test_dir("fresh");

        remove_if_stale_at(&dir, &EXPIRES_AT_SECS.to_string(), at(EXPIRES_AT_SECS)).unwrap();

        assert!(dir.join("generated-at.txt").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn embedded_assets_are_fresh() {
        remove_if_stale().unwrap();
    }
}
