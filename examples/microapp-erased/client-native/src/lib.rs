//! The native client example for `xwt`.

#![cfg(not(target_family = "wasm"))]

mod cert_hash;

use std::sync::Arc;

use wtransport::tls::rustls;

/// The main entrypoint.
pub async fn make_client(
) -> Result<xwt_erased_example_client_shared::ExampleClient, Box<dyn std::error::Error>> {
    let cfg = xwt_wtransport::wtransport::ClientConfig::builder()
        .with_bind_default()
        .with_custom_tls(tls_config()?)
        .build();
    let endpoint = xwt_wtransport::wtransport::Endpoint::client(cfg)?;
    let endpoint = xwt_wtransport::Endpoint(endpoint);
    let endpoint = xwt_erased::Client::new(endpoint);

    let connect_result = endpoint.connect("https://localhost:8080").await;

    let connecting = match connect_result {
        Ok(connecting) => connecting,
        Err(error) => {
            // TODO
            // if let wtransport::error::ConnectingError::ConnectionError(_) = &error {
            //     eprintln!("Note: make sure to run the example server before running the examples")
            // }
            return Err(error.into());
        }
    };

    let session = connecting.wait_connect().await?;

    Ok(xwt_erased_example_client_shared::ExampleClient {
        session,
        nickname: format!("desktop-{}", rand::random::<u16>()),
        chat_write,
    })
}

/// Print the chat text to the stdout.
fn chat_write(text: &str) {
    use std::io::Write as _;
    std::io::stdout().write_all(text.as_bytes()).unwrap()
}

/// Prepares the TLS config with the post-quantum key exchange.
fn tls_config() -> Result<rustls::ClientConfig, rustls::Error> {
    // The hybrid of X25519 and ML-KEM-768 is the only key exchange we offer, so
    // the connection is either post-quantum or not established at all.
    let provider = rustls::crypto::CryptoProvider {
        kx_groups: vec![rustls::crypto::aws_lc_rs::kx_group::X25519MLKEM768],
        ..rustls::crypto::aws_lc_rs::default_provider()
    };

    let provider = Arc::new(provider);

    // The server certificate is self-signed, so we trust it by its hash.
    let cert_verifier = cert_hash::CertHashVerifier {
        hash: xwt_cert_fingerprint::Sha256::compute_for_der(xwt_test_assets::CERT),
        provider: Arc::clone(&provider),
    };

    let mut tls_config = rustls::ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(cert_verifier))
        .with_no_client_auth();
    tls_config.alpn_protocols = vec![wtransport::tls::WEBTRANSPORT_ALPN.to_vec()];

    Ok(tls_config)
}
