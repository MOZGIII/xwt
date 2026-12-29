//! The server certificate verification by the certificate hash.

use std::{sync::Arc, time::Duration};

use rustls::{
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    crypto::CryptoProvider,
    pki_types::{CertificateDer, ServerName, UnixTime},
    CertificateError, DigitallySignedStruct, Error, SignatureScheme,
};
use wtransport::tls::rustls;
use x509_cert::der::Decode as _;

/// The longest validity period of a certificate that can be trusted by its hash.
const MAX_VALIDITY: Duration = Duration::from_secs(60 * 60 * 24 * 14);

/// Accepts only the server certificate with the given hash.
///
/// The certificate also has to be currently valid, with a validity period of
/// two weeks at most. The server name is not checked.
#[derive(Debug)]
pub struct CertHashVerifier {
    /// The hash of the certificate to accept.
    pub hash: xwt_cert_fingerprint::Sha256,
    /// The crypto provider to verify the handshake signatures with.
    pub provider: Arc<CryptoProvider>,
}

// This does the same as the `serverCertificateHashes` option in the browsers.
// `wtransport` has a verifier like this too, but it only accepts P-256 keys.
impl ServerCertVerifier for CertHashVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        if xwt_cert_fingerprint::Sha256::compute_for_der(end_entity) != self.hash {
            return Err(CertificateError::ApplicationVerificationFailure.into());
        }

        let cert = x509_cert::Certificate::from_der(end_entity)
            .map_err(|_| CertificateError::BadEncoding)?;
        let validity = cert.tbs_certificate().validity();
        let not_before = validity.not_before.to_unix_duration();
        let not_after = validity.not_after.to_unix_duration();
        let now = Duration::from_secs(now.as_secs());

        if now < not_before {
            return Err(CertificateError::NotValidYet.into());
        }
        if now > not_after {
            return Err(CertificateError::Expired.into());
        }
        if not_after - not_before > MAX_VALIDITY {
            return Err(CertificateError::ApplicationVerificationFailure.into());
        }

        Ok(ServerCertVerified::assertion())
    }

    // The signature checks prove that the server has the private key of
    // the certificate; without them anyone could present a copy of it.

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}
