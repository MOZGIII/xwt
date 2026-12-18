//! RFC 7469 fingerprint tests.
//!
//! The expected pins are computed with OpenSSL from the fixture
//! certificates:
//!
//! ```shell
//! openssl x509 -inform DER -in cert.der -pubkey -noout \
//!   | openssl pkey -pubin -outform DER \
//!   | openssl dgst -sha256 -binary \
//!   | base64
//! ```

use x509_cert::der::{Decode, Encode};
use xwt_cert_fingerprint::Rfc7469;

/// A self-signed certificate with a P-256 key, whose `SubjectPublicKeyInfo`
/// length fits the short DER length form.
const P256_CERT: &[u8] = include_bytes!("fixtures/p256.der");
const P256_PIN: &str = "YV3sT31nSoRoWZ6yTTY0NBYb6mkRSGnZpL40q+M1umI=";

/// A self-signed certificate with an RSA 2048 key, whose
/// `SubjectPublicKeyInfo` length needs the long DER length form.
const RSA2048_CERT: &[u8] = include_bytes!("fixtures/rsa2048.der");
const RSA2048_PIN: &str = "u1k72x0x95DX1hXXGyinXA+z6ycV3NPEKo/O/G7QMCY=";

/// Returns the DER-encoded `SubjectPublicKeyInfo` of the certificate in
/// the given buffer.
fn spki_der<'a>(cert: &x509_cert::Certificate, buf: &'a mut [u8]) -> &'a [u8] {
    cert.tbs_certificate()
        .subject_public_key_info()
        .encode_to_slice(buf)
        .unwrap()
}

/// Returns the contents of the DER `SEQUENCE`, without its tag and length.
fn sequence_contents(der: &[u8]) -> &[u8] {
    assert_eq!(der[0], 0x30, "not a SEQUENCE");
    let header_len = if der[1] < 0x80 {
        2
    } else {
        2 + usize::from(der[1] & 0x7f)
    };
    &der[header_len..]
}

fn check(cert_der: &[u8], expected_pin: &str) {
    let cert = x509_cert::Certificate::from_der(cert_der).unwrap();

    assert_eq!(Rfc7469::compute_x509_cert(&cert), expected_pin);

    let mut buf = [0u8; 1024];
    let spki_der = spki_der(&cert, &mut buf);
    assert_eq!(Rfc7469::compute_for_spki_der(spki_der), expected_pin);

    let anchor = rustls_pki_types::TrustAnchor {
        subject: rustls_pki_types::Der::from_slice(&[]),
        subject_public_key_info: rustls_pki_types::Der::from_slice(sequence_contents(spki_der)),
        name_constraints: None,
    };
    assert_eq!(Rfc7469::compute_rustls_pki_types(&anchor), expected_pin);
}

#[test]
fn p256() {
    check(P256_CERT, P256_PIN);
}

#[test]
fn rsa2048() {
    check(RSA2048_CERT, RSA2048_PIN);
}
