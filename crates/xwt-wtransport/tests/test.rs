//! Integration tests.

#![cfg(not(target_family = "wasm"))]
#![feature(once_cell_try)]

use std::matches;

static_assertions::assert_impl_all!(xwt_wtransport::Endpoint<wtransport::endpoint::endpoint_side::Client>: xwt_core::endpoint::Connect);
static_assertions::assert_impl_all!(xwt_wtransport::Endpoint<wtransport::endpoint::endpoint_side::Server>: xwt_core::endpoint::Accept);
static_assertions::assert_impl_all!(xwt_wtransport::Session: xwt_core::base::Session);

fn setup() -> color_eyre::eyre::Result<()> {
    static INIT: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    INIT.get_or_try_init::<_, color_eyre::eyre::Error>(|| {
        // Expired test assets fail every TLS handshake; this stops early
        // with a clear error instead, and makes the next build regenerate
        // them.
        // An error leaves the cell empty, so every test runs this again; it
        // has to come before the global installs, which panic the second time.
        xwt_test_assets::remove_if_stale()?;
        tracing_subscriber::fmt::init();
        color_eyre::install()?;
        Ok(())
    })?;
    Ok(())
}

fn test_endpoint() -> xwt_wtransport::Endpoint<wtransport::endpoint::endpoint_side::Client> {
    let mut root_store = wtransport::tls::rustls::RootCertStore::empty();
    root_store.add_parsable_certificates(
        [xwt_test_assets::CERT].map(wtransport::tls::rustls::pki_types::CertificateDer::from_slice),
    );

    let digest = xwt_cert_fingerprint::Sha256::compute_for_der(xwt_test_assets::CERT);
    tracing::info!("certificate sha256 digest: {digest}");

    // `rustls` only picks a default provider when exactly one is compiled in,
    // and other crates in the workspace can enable more of them.
    let provider = wtransport::tls::rustls::crypto::ring::default_provider();

    let mut tls_config =
        wtransport::tls::rustls::ClientConfig::builder_with_provider(std::sync::Arc::new(provider))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(root_store)
            .with_no_client_auth();

    tls_config.alpn_protocols = vec!["h3".into()];

    let endpoint = wtransport::Endpoint::client(
        wtransport::ClientConfig::builder()
            .with_bind_address("0.0.0.0:0".parse().unwrap())
            .with_custom_tls(tls_config)
            .build(),
    )
    .unwrap();

    xwt_wtransport::Endpoint(endpoint)
}

#[tokio::test]
async fn streams() -> color_eyre::eyre::Result<()> {
    setup()?;

    let endpoint = test_endpoint();

    xwt_tests::tests::streams::run(endpoint, xwt_tests::consts::ECHO_SERVER_URL).await?;

    Ok(())
}

#[tokio::test]
async fn datagrams() -> color_eyre::eyre::Result<()> {
    setup()?;

    let endpoint = test_endpoint();

    xwt_tests::tests::datagrams::run(endpoint, xwt_tests::consts::ECHO_SERVER_URL).await?;

    Ok(())
}

#[tokio::test]
async fn datagrams_read_into() -> color_eyre::eyre::Result<()> {
    setup()?;

    let endpoint = test_endpoint();

    xwt_tests::tests::datagrams_read_into::run(endpoint, xwt_tests::consts::ECHO_SERVER_URL)
        .await?;

    Ok(())
}

#[tokio::test]
async fn datagrams_read_into_short_buf() -> color_eyre::eyre::Result<()> {
    setup()?;

    let endpoint = test_endpoint();

    xwt_tests::tests::datagrams_read_into_short_buf::run(
        endpoint,
        xwt_tests::consts::ECHO_SERVER_URL,
    )
    .await?;

    Ok(())
}

#[tokio::test]
async fn read_small_buf() -> color_eyre::eyre::Result<()> {
    setup()?;

    let endpoint = test_endpoint();

    xwt_tests::tests::read_small_buf::run(endpoint, xwt_tests::consts::ECHO_SERVER_URL).await?;

    Ok(())
}

#[tokio::test]
async fn read_resize_buf() -> color_eyre::eyre::Result<()> {
    setup()?;

    let endpoint = test_endpoint();

    xwt_tests::tests::read_resize_buf::run(endpoint, xwt_tests::consts::ECHO_SERVER_URL).await?;

    Ok(())
}

#[tokio::test]
async fn tokio_io_read_shrink_buf() -> color_eyre::eyre::Result<()> {
    setup()?;

    let endpoint = test_endpoint();

    xwt_tests::tests::tokio_io_read_shrink_buf::run(endpoint, xwt_tests::consts::ECHO_SERVER_URL)
        .await?;

    Ok(())
}

#[tokio::test]
async fn tokio_io_read_partial_buf() -> color_eyre::eyre::Result<()> {
    setup()?;

    let endpoint = test_endpoint();

    xwt_tests::tests::tokio_io_read_partial_buf::run(endpoint, xwt_tests::consts::ECHO_SERVER_URL)
        .await?;

    Ok(())
}

#[tokio::test]
async fn session_drop() -> color_eyre::eyre::Result<()> {
    setup()?;

    let endpoint = test_endpoint();

    xwt_tests::tests::session_drop::run(endpoint, xwt_tests::consts::ECHO_SERVER_URL, |error| {
        matches!(
            error,
            xwt_wtransport::StreamReadError::Read(wtransport::error::StreamReadError::NotConnected)
        )
    })
    .await?;

    Ok(())
}

#[tokio::test]
async fn accept_bi_stream() -> color_eyre::eyre::Result<()> {
    setup()?;

    let endpoint = test_endpoint();

    xwt_tests::tests::accept_bi_stream::run(endpoint, xwt_tests::consts::ECHO_OPEN_BI_SERVER_URL)
        .await?;

    Ok(())
}

#[tokio::test]
async fn accept_bi_stream_twice() -> color_eyre::eyre::Result<()> {
    setup()?;

    let endpoint = test_endpoint();

    xwt_tests::tests::accept_bi_stream::run_n(
        endpoint,
        xwt_tests::consts::ECHO_OPEN_BI_TWICE_SERVER_URL,
        2,
    )
    .await?;

    Ok(())
}

#[tokio::test]
async fn closed_uni_stream() -> color_eyre::eyre::Result<()> {
    setup()?;

    let endpoint = test_endpoint();

    xwt_tests::tests::closed_uni_stream::run(
        endpoint,
        xwt_tests::concat!(xwt_tests::consts::ECHO_CLOSE_SERVER_URL, "/uni"),
        0,
    )
    .await?;

    Ok(())
}

#[tokio::test]
async fn closed_uni_stream_with_error() -> color_eyre::eyre::Result<()> {
    setup()?;

    let endpoint = test_endpoint();

    xwt_tests::tests::closed_uni_stream::run(
        endpoint,
        xwt_tests::concat!(xwt_tests::consts::ECHO_CLOSE_SERVER_URL, "/uni/error"),
        123,
    )
    .await?;

    Ok(())
}

#[tokio::test]
async fn closed_bi_read_stream() -> color_eyre::eyre::Result<()> {
    setup()?;

    let endpoint = test_endpoint();

    xwt_tests::tests::closed_bi_read_stream::run(
        endpoint,
        xwt_tests::concat!(xwt_tests::consts::ECHO_CLOSE_SERVER_URL, "/bi/recv"),
        0,
    )
    .await?;

    Ok(())
}

#[tokio::test]
async fn closed_bi_read_stream_with_error() -> color_eyre::eyre::Result<()> {
    setup()?;

    let endpoint = test_endpoint();

    xwt_tests::tests::closed_bi_read_stream::run(
        endpoint,
        xwt_tests::concat!(xwt_tests::consts::ECHO_CLOSE_SERVER_URL, "/bi/recv/error"),
        123,
    )
    .await?;

    Ok(())
}

#[tokio::test]
async fn closed_bi_send_stream() -> color_eyre::eyre::Result<()> {
    setup()?;

    let endpoint = test_endpoint();

    xwt_tests::tests::closed_bi_send_stream::run(
        endpoint,
        xwt_tests::concat!(xwt_tests::consts::ECHO_CLOSE_SERVER_URL, "/bi/send"),
        0,
    )
    .await?;

    Ok(())
}

#[tokio::test]
async fn closed_bi_send_stream_with_error() -> color_eyre::eyre::Result<()> {
    setup()?;

    let endpoint = test_endpoint();

    xwt_tests::tests::closed_bi_send_stream::run(
        endpoint,
        xwt_tests::concat!(xwt_tests::consts::ECHO_CLOSE_SERVER_URL, "/bi/send/error"),
        123,
    )
    .await?;

    Ok(())
}

#[tokio::test]
async fn tokio_io() -> color_eyre::eyre::Result<()> {
    setup()?;

    let endpoint = test_endpoint();

    xwt_tests::tests::tokio_io::run(endpoint, xwt_tests::consts::ECHO_SERVER_URL).await?;

    Ok(())
}

#[tokio::test]
async fn tokio_io_read_small_buf() -> color_eyre::eyre::Result<()> {
    setup()?;

    let endpoint = test_endpoint();

    xwt_tests::tests::tokio_io_read_small_buf::run(endpoint, xwt_tests::consts::ECHO_SERVER_URL)
        .await?;

    Ok(())
}

#[tokio::test]
async fn tokio_io_read_buf_resize() -> color_eyre::eyre::Result<()> {
    setup()?;

    let endpoint = test_endpoint();

    xwt_tests::tests::tokio_io_read_buf_resize::run(endpoint, xwt_tests::consts::ECHO_SERVER_URL)
        .await?;

    Ok(())
}

#[tokio::test]
async fn large_payload() -> color_eyre::eyre::Result<()> {
    setup()?;

    let endpoint = test_endpoint();

    xwt_tests::tests::large_payload::run(endpoint, xwt_tests::consts::ECHO_SERVER_URL).await?;

    Ok(())
}

#[tokio::test]
async fn multiple_streams() -> color_eyre::eyre::Result<()> {
    setup()?;

    let endpoint = test_endpoint();

    xwt_tests::tests::multiple_streams::run(endpoint, xwt_tests::consts::ECHO_SERVER_URL).await?;

    Ok(())
}

#[tokio::test]
async fn uni_streams() -> color_eyre::eyre::Result<()> {
    setup()?;

    let endpoint = test_endpoint();

    xwt_tests::tests::uni_streams::run(endpoint, xwt_tests::consts::ECHO_UNI_SERVER_URL).await?;

    Ok(())
}

#[tokio::test]
async fn connect_rejected() -> color_eyre::eyre::Result<()> {
    setup()?;

    let endpoint = test_endpoint();

    xwt_tests::tests::connect_rejected::run(endpoint, xwt_tests::consts::UNKNOWN_SERVER_URL)
        .await?;

    Ok(())
}

#[tokio::test]
async fn finished_bi_read_stream() -> color_eyre::eyre::Result<()> {
    setup()?;

    let endpoint = test_endpoint();

    xwt_tests::tests::finished_bi_read_stream::run(
        endpoint,
        xwt_tests::concat!(xwt_tests::consts::ECHO_CLOSE_SERVER_URL, "/bi/send"),
    )
    .await?;

    Ok(())
}

#[tokio::test]
async fn aborted_bi_read_stream_with_error() -> color_eyre::eyre::Result<()> {
    setup()?;

    let endpoint = test_endpoint();

    xwt_tests::tests::aborted_bi_read_stream::run(
        endpoint,
        xwt_tests::concat!(xwt_tests::consts::ECHO_CLOSE_SERVER_URL, "/bi/send/error"),
        123,
    )
    .await?;

    Ok(())
}

#[tokio::test]
async fn abort_bi_send_stream() -> color_eyre::eyre::Result<()> {
    setup()?;

    let endpoint = test_endpoint();

    xwt_tests::tests::abort_bi_send_stream::run(
        endpoint,
        xwt_tests::concat!(xwt_tests::consts::ABORT_SERVER_URL, "/bi/send"),
        123,
    )
    .await?;

    Ok(())
}

#[tokio::test]
async fn finished_trailing_data() -> color_eyre::eyre::Result<()> {
    setup()?;

    let endpoint = test_endpoint();

    xwt_tests::tests::finished_trailing_data::run(
        endpoint,
        xwt_tests::consts::ECHO_SERVER_URL,
        |error| {
            matches!(
                error,
                xwt_wtransport::StreamFinishedError::TrailingData { first_byte, .. }
                    if *first_byte == xwt_tests::tests::finished_trailing_data::TRAILING_BYTE
            )
        },
    )
    .await?;

    Ok(())
}

#[tokio::test]
async fn request_close_status() -> color_eyre::eyre::Result<()> {
    setup()?;

    let identity = wtransport::tls::Identity::new(
        wtransport::tls::CertificateChain::single(wtransport::tls::Certificate::from_der(
            xwt_test_assets::CERT.to_vec(),
        )?),
        wtransport::tls::PrivateKey::from_der_pkcs8(xwt_test_assets::KEY.to_vec()),
    );
    let server_config = wtransport::ServerConfig::builder()
        .with_bind_address("127.0.0.1:0".parse()?)
        .with_identity(identity)
        .build();
    let server = xwt_wtransport::Endpoint(wtransport::Endpoint::server(server_config)?);
    let port = server.0.local_addr()?.port();

    xwt_tests::tests::request_close_status::run(
        server,
        test_endpoint(),
        &format!("https://127.0.0.1:{port}/"),
        42,
        |error| match error {
            xwt_wtransport::RequestCloseError::UnsupportedStatus {
                status: 42,
                request,
            } => Some(request),
            _ => None,
        },
    )
    .await?;

    Ok(())
}
