//! This test ensures that waiting for the read stream to finish reports
//! the data that is still pending on the stream instead of finishing
//! successfully.

use xwt_core::prelude::*;

/// The byte the test sends to the echo server, which comes back as
/// the trailing data.
pub const TRAILING_BYTE: u8 = 0x42;

#[derive(Debug, thiserror::Error)]
pub enum Error<Endpoint>
where
    Endpoint: xwt_core::endpoint::Connect + std::fmt::Debug,
    Endpoint::Connecting: std::fmt::Debug,
    ConnectSessionFor<Endpoint>: xwt_core::session::stream::OpenBi + std::fmt::Debug,
{
    #[error("connect: {0}")]
    Connect(#[source] xwt_error::Connect<Endpoint>),
    #[error("open: {0}")]
    Open(#[source] xwt_error::OpenBi<ConnectSessionFor<Endpoint>>),
    #[error("send: {0}")]
    Send(#[source] WriteErrorFor<SendStreamFor<ConnectSessionFor<Endpoint>>>),
    #[error("the read stream finished even though it had trailing data")]
    Finished,
    #[error("unexpected read stream finished error: {0}")]
    UnexpectedFinishedError(#[source] FinishedErrorFor<RecvStreamFor<ConnectSessionFor<Endpoint>>>),
}

/// Sends [`TRAILING_BYTE`] to the echo server and waits for the read stream
/// to finish while the echoed byte is still unread.
///
/// The `is_trailing_data` check decides whether the resulting error reports
/// the trailing data correctly; the error type is specific to each driver.
pub async fn run<Endpoint>(
    endpoint: Endpoint,
    url: &str,
    is_trailing_data: impl FnOnce(&FinishedErrorFor<RecvStreamFor<ConnectSessionFor<Endpoint>>>) -> bool,
) -> Result<(), Error<Endpoint>>
where
    Endpoint: xwt_core::endpoint::Connect + std::fmt::Debug,
    Endpoint::Connecting: std::fmt::Debug,
    ConnectSessionFor<Endpoint>: xwt_core::session::stream::OpenBi + std::fmt::Debug,
{
    let session = crate::utils::connect(&endpoint, url)
        .await
        .map_err(Error::Connect)?;

    let (mut send_stream, recv_stream) =
        crate::utils::open_bi(&session).await.map_err(Error::Open)?;

    // The echo server sends the byte back without finishing the stream, so
    // the byte arrives as trailing data.
    send_stream
        .write(&[TRAILING_BYTE])
        .await
        .map_err(Error::Send)?;

    match recv_stream.finished().await {
        Ok(()) => Err(Error::Finished),
        Err(error) if is_trailing_data(&error) => Ok(()),
        Err(error) => Err(Error::UnexpectedFinishedError(error)),
    }
}
