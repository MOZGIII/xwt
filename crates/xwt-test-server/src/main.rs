//! The main entrypoint of the test echo server used by xwt.
//!
//! The test server runs as the native app and implements a WebTransport server
//! that responds to the interactions by sending the received data back
//! to the sender.

#[cfg(not(target_family = "wasm"))]
#[tokio::main]
async fn main() -> color_eyre::eyre::Result<()> {
    tracing_subscriber::fmt::init();
    color_eyre::install()?;

    // Expired test assets fail every TLS handshake; this stops early with
    // a clear error instead, and makes the next build regenerate them.
    xwt_test_assets_build::remove_if_stale(xwt_test_assets::DIR, xwt_test_assets::GENERATED_AT)?;

    let addr = envfury::or_parse("ADDR", "127.0.0.1:8080")?;
    let endpoint = xwt_test_server::endpoint(xwt_test_server::EndpointParams {
        addr: Some(addr),
        identity: None,
    })
    .await?;
    xwt_test_server::serve_endpoint(endpoint).await?;

    Ok(())
}

#[cfg(target_family = "wasm")]
fn main() {}
