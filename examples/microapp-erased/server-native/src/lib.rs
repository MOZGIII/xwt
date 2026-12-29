//! The native server example for `xwt`.

#![cfg(not(target_family = "wasm"))]

use std::sync::Arc;

use wtransport::tls::rustls;
use xwt_erased_example_server_shared::ExampleServer;

/// The main entrypoint.
pub async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let addr = "[::]:8080".parse().unwrap();

    let cfg = xwt_wtransport::wtransport::ServerConfig::builder()
        .with_bind_address(addr)
        .with_custom_tls(tls_config()?)
        .build();
    let endpoint = xwt_wtransport::wtransport::Endpoint::server(cfg)?;
    let endpoint = xwt_wtransport::Endpoint(endpoint);
    let endpoint = xwt_erased::Server::new(endpoint);

    let server = xwt_erased_example_server_shared::ExampleServer::default();
    let server = Arc::new(server);

    loop {
        let Some(accepting) = endpoint.accept().await? else {
            break;
        };

        let server = Arc::clone(&server);
        tokio::spawn(async move {
            if let Err(error) = handle(server, accepting).await {
                eprintln!("Handling error: {error}");
            }
        });
    }

    Ok(())
}

/// Handle connecting users.
async fn handle(
    server: Arc<ExampleServer>,
    accepting: xwt_erased::endpoint::server::Accepting,
) -> Result<(), Box<dyn std::error::Error>> {
    // Run the handshake on the incoming socket.
    let request = accepting.wait_accept().await?;

    // TODO
    // // Verify some of the `wtransport`-specific details on the incoming
    // // connection.
    // // We have access to it here because this function specifies concrete
    // // type for the `accepting` argument; if it was generic, we would have
    // // to require additional trait bounds.
    // // Access underlying [`wtransport::endpoint::SessionRequest`] from
    // // the [`xwt_wtransport::SessionRequest`].
    // let session_request: &wtransport::endpoint::SessionRequest = &request.as_downcast_ref();
    // // Access the underlying type.
    // if session_request.path() != "/" {
    //     request.close(404).await?;
    //     return Ok(());
    // }

    // Approve the WebTransport session and get the connection.
    let connection = request.ok().await?;

    server.handle(connection).await;

    Ok(())
}

/// Prepares the TLS config with the post-quantum key exchange.
fn tls_config() -> Result<rustls::ServerConfig, rustls::Error> {
    // The hybrid of X25519 and ML-KEM-768 comes first, as we prefer it.
    // X25519 alone is there for the browsers that lack the post-quantum
    // key exchange.
    let provider = rustls::crypto::CryptoProvider {
        kx_groups: vec![
            rustls::crypto::aws_lc_rs::kx_group::X25519MLKEM768,
            rustls::crypto::aws_lc_rs::kx_group::X25519,
        ],
        ..rustls::crypto::aws_lc_rs::default_provider()
    };

    let cert_chain = vec![xwt_test_assets::CERT.into()];
    let private_key = rustls::pki_types::PrivatePkcs8KeyDer::from(xwt_test_assets::KEY);

    let mut tls_config = rustls::ServerConfig::builder_with_provider(Arc::new(provider))
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_no_client_auth()
        .with_single_cert(cert_chain, private_key.into())?;
    tls_config.alpn_protocols = vec![wtransport::tls::WEBTRANSPORT_ALPN.to_vec()];

    Ok(tls_config)
}
