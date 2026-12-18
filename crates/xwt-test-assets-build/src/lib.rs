//! The build dependency for the xwt test assets.

#![cfg(not(target_family = "wasm"))]
#![allow(missing_docs, clippy::missing_docs_in_private_items)]

use std::{
    io::ErrorKind,
    matches,
    path::{Path, PathBuf},
};

use p256::pkcs8::{
    der::{Encode, EncodePem},
    EncodePrivateKey,
};

pub type AnyBytes = Box<dyn AsRef<[u8]>>;

pub const GENERATED_AT_FILE_NAME: &str = "generated-at.txt";

pub fn generate() -> Vec<(&'static str, AnyBytes)> {
    let params =
        xwt_cert_gen::Params::new("xwt-test-certificate", &["localhost", "127.0.0.1", "::1"]);

    use p256::elliptic_curve::Generate as _;
    let key = p256::SecretKey::generate_from_rng(&mut rand::rng());
    let key = p256::ecdsa::SigningKey::from(key);
    let cert = params
        .self_signed::<_, p256::ecdsa::DerSignature>(&key)
        .unwrap();

    let key: p256::SecretKey = key.into();

    let line_ending = p256::pkcs8::LineEnding::LF;

    let generated_at = time::UtcDateTime::now();
    let generated_at_string = generated_at
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap();

    vec![
        ("cert.der", Box::new(cert.to_der().unwrap())),
        ("cert.pem", Box::new(cert.to_pem(line_ending).unwrap())),
        ("key-sec1.der", Box::new(key.to_sec1_der().unwrap())),
        (
            "key-sec1.pem",
            Box::new(key.to_sec1_pem(line_ending).unwrap()),
        ),
        (
            "key-pkcs8.der",
            Box::new(key.to_pkcs8_der().unwrap().to_bytes()),
        ),
        (
            "key-pkcs8.pem",
            Box::new(key.to_pkcs8_pem(line_ending).unwrap()),
        ),
        (GENERATED_AT_FILE_NAME, Box::new(generated_at_string)),
    ]
}

pub fn env_dir(key: &str) -> PathBuf {
    PathBuf::from(std::env::var_os(key).unwrap())
}

#[derive(Debug)]
pub enum SaveOutcome {
    AllFilesWerePresent,
    AllFilesWereWritten,
}

pub fn save(dir: impl AsRef<Path>, files: Vec<(&'static str, AnyBytes)>) -> SaveOutcome {
    use std::io::Write;

    let dir = dir.as_ref();

    std::fs::create_dir_all(dir).unwrap();

    let expiration_check_result = check_for_expired_generation(dir);

    let open = |file| {
        std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(file)
    };

    let paths = files.iter().map(|(file_name, _)| dir.join(file_name));

    for path in paths.clone() {
        println!("cargo::rerun-if-changed={}", path.display());
    }

    let results: Vec<_> = paths.map(open).collect();

    let all_files_exist = results
        .iter()
        .all(|result| matches!(result, Err(err) if err.kind() == ErrorKind::AlreadyExists));

    // *Before* writing the files, check if all the files are present -
    // as maybe we don't need to do anything.
    // But only when the stuff we have is not expired...
    if let ExpirationCheckResult::NotStale = expiration_check_result {
        if all_files_exist {
            // We should check if the files are expired here and force-replace
            // them if needed - but I'll skip this for now.
            return SaveOutcome::AllFilesWerePresent;
        }
    }

    eprintln!("Saving new xwt test assets");

    for (result, (file_name, data)) in results.into_iter().zip(files) {
        let mut file = match result {
            Ok(file) => file,
            Err(err) if err.kind() == ErrorKind::AlreadyExists => std::fs::OpenOptions::new()
                .write(true)
                .truncate(true)
                .open(dir.join(file_name))
                .unwrap(),
            other => other.unwrap(),
        };

        file.write_all((*data).as_ref()).unwrap();
        file.flush().unwrap();
    }

    SaveOutcome::AllFilesWereWritten
}

enum ExpirationCheckResult {
    ShouldRegenerate,
    NotStale,
}

fn check_for_expired_generation(dir: &Path) -> ExpirationCheckResult {
    let generated_at_string = match std::fs::read_to_string(dir.join(GENERATED_AT_FILE_NAME)) {
        Ok(val) => val,
        Err(err) if err.kind() == ErrorKind::NotFound => {
            return ExpirationCheckResult::ShouldRegenerate
        }
        other => other.unwrap(),
    };

    if generated_at_string.is_empty() {
        eprintln!("The xwt test assets are not present and should be created");
        return ExpirationCheckResult::ShouldRegenerate;
    }

    if is_stale(&generated_at_string) {
        eprintln!("The xwt test assets are expired and should be updated");
        return ExpirationCheckResult::ShouldRegenerate;
    }

    eprintln!("The xwt test assets are up-to-date");
    ExpirationCheckResult::NotStale
}

/// Checks whether the assets generated at the given time, in the format of
/// the [`GENERATED_AT_FILE_NAME`] file, are due for regeneration.
///
/// The assets are due a day before the two weeks of the certificate validity
/// run out. Empty contents count as stale.
pub fn is_stale(generated_at: &str) -> bool {
    let generated_at = generated_at.trim_ascii();
    if generated_at.is_empty() {
        return true;
    }

    let generated_at =
        time::UtcDateTime::parse(generated_at, &time::format_description::well_known::Rfc3339)
            .unwrap();

    let generated_expires_at =
        generated_at.saturating_add(time::Duration::weeks(2) - time::Duration::days(1));

    time::UtcDateTime::now() > generated_expires_at
}

/// The error of [`remove_if_stale`] that reports the stale assets.
#[derive(Debug)]
pub struct StaleAssets {
    /// The generation time of the stale assets.
    pub generated_at: String,

    /// The removed file, whose absence makes the next build regenerate
    /// the assets.
    pub removed: PathBuf,
}

impl std::fmt::Display for StaleAssets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "the xwt test assets generated at {} are stale; removed {} so that the next build regenerates them, rebuild and run again",
            self.generated_at.trim_ascii(),
            self.removed.display(),
        )
    }
}

impl std::error::Error for StaleAssets {}

/// Removes the [`GENERATED_AT_FILE_NAME`] file from the assets `dir` when
/// the assets generated at `generated_at` are stale.
///
/// The build script of the assets tracks that file, so the next build
/// regenerates the assets.
pub fn remove_if_stale(dir: impl AsRef<Path>, generated_at: &str) -> Result<(), StaleAssets> {
    if !is_stale(generated_at) {
        return Ok(());
    }

    let removed = dir.as_ref().join(GENERATED_AT_FILE_NAME);
    match std::fs::remove_file(&removed) {
        Ok(()) => {}
        Err(err) if err.kind() == ErrorKind::NotFound => {}
        other => other.unwrap(),
    }

    Err(StaleAssets {
        generated_at: generated_at.to_owned(),
        removed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Creates an empty directory for a test, unique to the test process.
    fn test_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "xwt-test-assets-build-{}-{name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn stale_assets_are_removed() {
        let dir = test_dir("stale");
        let generated_at = "2000-01-01T00:00:00Z";
        std::fs::write(dir.join(GENERATED_AT_FILE_NAME), generated_at).unwrap();

        let error = remove_if_stale(&dir, generated_at).unwrap_err();

        assert_eq!(error.removed, dir.join(GENERATED_AT_FILE_NAME));
        assert!(!error.removed.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn fresh_assets_are_kept() {
        let dir = test_dir("fresh");
        let generated_at = time::UtcDateTime::now()
            .format(&time::format_description::well_known::Rfc3339)
            .unwrap();
        std::fs::write(dir.join(GENERATED_AT_FILE_NAME), &generated_at).unwrap();

        remove_if_stale(&dir, &generated_at).unwrap();

        assert!(dir.join(GENERATED_AT_FILE_NAME).exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn empty_generation_time_is_stale() {
        assert!(is_stale(""));
        assert!(is_stale("\n"));
    }
}
