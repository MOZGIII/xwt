//! The handler that will open two bidi streams in the same session.

use crate::handling::{AcceptSessionRequestWith, RouteSession};

use super::echo_open_bi::open_bi_stream;

pub struct Route;

impl RouteSession for Route {
    const PATH: &'static str = "/echo-open-bi-twice";

    fn handler() -> impl crate::handling::HandleSessionRequest {
        AcceptSessionRequestWith((open_bi_stream, open_bi_stream))
    }
}
