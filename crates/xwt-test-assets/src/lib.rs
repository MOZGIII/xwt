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
