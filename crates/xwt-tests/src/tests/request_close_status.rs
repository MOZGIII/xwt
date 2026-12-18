//! This test ensures that the server side rejects a session request with
//! the status code it is given, and hands the request back when it cannot
//! send that status code.

use xwt_core::prelude::*;

/// The status code the test rejects the session request with.
pub const SUPPORTED_STATUS: u16 = 403;

type CloseErrorFor<Server> =
    <AcceptRequestFor<Server> as xwt_core::endpoint::accept::Request>::CloseError;

#[derive(Debug, thiserror::Error)]
pub enum Error<Server>
where
    Server: xwt_core::endpoint::Accept + std::fmt::Debug,
{
    #[error("accept: {0}")]
    Accept(#[source] Server::Error),
    #[error("the endpoint stopped accepting before a session came in")]
    NoIncomingSession,
    #[error("accepting: {0}")]
    Accepting(#[source] <Server::Accepting as xwt_core::endpoint::accept::Accepting>::Error),
    #[error("closing with the unsupported status succeeded")]
    UnsupportedStatusClosed,
    #[error("closing with the unsupported status did not hand the request back")]
    UnsupportedStatusNotHandedBack,
    #[error("close: {0}")]
    Close(#[source] CloseErrorFor<Server>),
    #[error("the client connected even though the session request was rejected")]
    Connected,
}

/// Accepts a session request on `server` from `client` connecting to `url`,
/// tries to close it with `unsupported_status`, and then closes it with
/// [`SUPPORTED_STATUS`].
///
/// The `take_back_request` check extracts the request from the error of
/// the unsupported close, or returns [`None`] when the error does not carry
/// it; the error type is specific to each driver.
pub async fn run<Server, Client>(
    server: Server,
    client: Client,
    url: &str,
    unsupported_status: u16,
    take_back_request: impl FnOnce(CloseErrorFor<Server>) -> Option<AcceptRequestFor<Server>>,
) -> Result<(), Error<Server>>
where
    Server: xwt_core::endpoint::Accept + std::fmt::Debug,
    Client: xwt_core::endpoint::Connect,
{
    let serve = async {
        let accepting = server
            .accept()
            .await
            .map_err(Error::Accept)?
            .ok_or(Error::NoIncomingSession)?;
        let request = accepting.wait_accept().await.map_err(Error::Accepting)?;

        let request = match request.close(unsupported_status).await {
            Ok(()) => return Err(Error::UnsupportedStatusClosed),
            Err(error) => take_back_request(error).ok_or(Error::UnsupportedStatusNotHandedBack)?,
        };

        request.close(SUPPORTED_STATUS).await.map_err(Error::Close)
    };

    let connect = async { crate::utils::connect(&client, url).await.is_ok() };

    let (served, connected) = tokio::join!(serve, connect);
    served?;

    if connected {
        return Err(Error::Connected);
    }

    Ok(())
}
