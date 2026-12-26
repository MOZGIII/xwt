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
            emit_expires_at(dir);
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

    emit_expires_at(dir);
    SaveOutcome::AllFilesWereWritten
}

/// The name of the environment variable that carries the expiration time of
/// the assets, in seconds since the Unix epoch, into the assets crate.
pub const EXPIRES_AT_ENV: &str = "XWT_TEST_ASSETS_EXPIRES_AT";

/// Passes the expiration time of the assets in `dir` to the assets crate.
///
/// Cargo replays the variable on the builds that skip the build script, so
/// it always matches the embedded assets.
fn emit_expires_at(dir: &Path) {
    let generated_at = std::fs::read_to_string(dir.join(GENERATED_AT_FILE_NAME)).unwrap();
    let expires_at = expires_at(&generated_at).unwrap();
    println!(
        "cargo::rustc-env={EXPIRES_AT_ENV}={}",
        expires_at.unix_timestamp()
    );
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

/// Returns the time when the assets generated at the given time, in
/// the format of the [`GENERATED_AT_FILE_NAME`] file, are due for
/// regeneration, or [`None`] when the contents are empty.
///
/// The assets are due a day before the two weeks of the certificate validity
/// run out.
fn expires_at(generated_at: &str) -> Option<time::UtcDateTime> {
    let generated_at = generated_at.trim_ascii();
    if generated_at.is_empty() {
        return None;
    }

    let generated_at =
        time::UtcDateTime::parse(generated_at, &time::format_description::well_known::Rfc3339)
            .unwrap();

    Some(generated_at.saturating_add(time::Duration::weeks(2) - time::Duration::days(1)))
}

/// Checks whether the assets generated at the given time are due for
/// regeneration. Empty contents count as stale.
fn is_stale(generated_at: &str) -> bool {
    expires_at(generated_at).is_none_or(|expires_at| time::UtcDateTime::now() > expires_at)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_assets_are_stale() {
        assert!(is_stale("2000-01-01T00:00:00Z"));
    }

    #[test]
    fn fresh_assets_are_not_stale() {
        let generated_at = time::UtcDateTime::now()
            .format(&time::format_description::well_known::Rfc3339)
            .unwrap();
        assert!(!is_stale(&generated_at));
    }

    #[test]
    fn empty_generation_time_is_stale() {
        assert!(is_stale(""));
        assert!(is_stale("\n"));
    }
}
