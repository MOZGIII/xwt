#![cfg_attr(
    target_family = "wasm",
    doc = "The [`web_wt_sys`]-powered implementation of [`xwt_core`]."
)]
#![cfg_attr(
    not(target_family = "wasm"),
    doc = "The `web_wt_sys`-powered implementation of `xwt_core`."
)]
#![cfg(target_family = "wasm")]

use std::{num::NonZeroUsize, rc::Rc};

use wasm_bindgen::prelude::*;

mod error;
mod error_as_error_code;
mod options;

pub use web_sys;
pub use web_wt_sys;
pub use xwt_core as core;

pub use {error::*, options::*};

/// An endpoint for the xwt.
///
/// Internally holds the connection options and can create
/// a new `WebTransport` object on the "web" side on a connection request.
#[derive(Debug, Clone, Default)]
pub struct Endpoint {
    /// The options to use to create the `WebTransport`s.
    pub options: web_wt_sys::WebTransportOptions,
}

impl xwt_core::endpoint::Connect for Endpoint {
    type Error = Error;
    type Connecting = Connecting;

    async fn connect(&self, url: &str) -> Result<Self::Connecting, Self::Error> {
        let transport = web_wt_sys::WebTransport::new_with_options(url, &self.options)?;
        Ok(Connecting { transport })
    }
}

/// Connecting represents the transient connection state when
/// the [`web_wt_sys::WebTransport`] has been created but is not ready yet.
#[derive(Debug)]
pub struct Connecting {
    /// The WebTransport instance.
    pub transport: web_wt_sys::WebTransport,
}

impl xwt_core::endpoint::connect::Connecting for Connecting {
    type Session = Session;
    type Error = Error;

    async fn wait_connect(self) -> Result<Self::Session, Self::Error> {
        let Connecting { transport } = self;

        // Wait for whichever of the two settles first.
        //
        // Waiting on `ready` alone is not enough: Safari does not reliably
        // settle it when the session fails to establish, while `closed` may
        // still settle in that case.
        // Safari can also leave both pending, in which case this wait never
        // completes:
        // - <https://bugs.webkit.org/show_bug.cgi?id=320424>
        let ready = transport.ready();
        let closed = transport.closed();
        let candidates = js_sys::Array::of2(&ready, &closed);
        let outcome =
            wasm_bindgen_futures::JsFuture::from(js_sys::Promise::race(&candidates)).await?;

        // `ready` fulfills with `undefined`, while `closed` fulfills with
        // a close info, so any other value means the session was closed before
        // it ever became ready.
        if !outcome.is_undefined() {
            return Err(Error(
                JsError::new("xwt: the session was closed before it became ready").into(),
            ));
        }

        Ok(Session::new(transport))
    }
}

/// Session holds the [`web_wt_sys::WebTransport`] and is responsible for
/// providing access to the Web API of WebTransport in a way that is portable.
/// It also holds handles to the datagram reader and writer, as well as
/// the datagram reader state.
#[derive(Debug)]
pub struct Session {
    /// The WebTransport instance.
    transport: Option<Rc<web_wt_sys::WebTransport>>,

    /// The datagrams state for this session.
    pub datagrams: Datagrams,

    /// The readers of the incoming streams for this session.
    pub incoming_streams: IncomingStreams,

    /// Whether to close the session on drop.
    pub close_on_drop: bool,
}

impl Session {
    /// Construct a new session from a [`web_wt_sys::WebTransport`].
    pub fn new(transport: web_wt_sys::WebTransport) -> Self {
        let datagrams = Datagrams::from_transport(&transport);
        let incoming_streams = IncomingStreams::from_transport(&transport);
        Self {
            transport: Some(Rc::new(transport)),
            datagrams,
            incoming_streams,
            close_on_drop: true,
        }
    }

    /// If possible, relieves the underlying [`web_wt_sys::WebTransport`] of
    /// any `xwt-web`-held locks and dependencies and exposes it.
    pub fn try_unwrap(mut self) -> Result<web_wt_sys::WebTransport, Self> {
        // Take the transport out of the session; this state is not valid
        // "publicly", only while we're in this fn.
        let transport = self.transport.take().unwrap();

        // We want to ensure there are no other references to
        // the transport's [`Rc`], otherwise something must still be using it.
        // If we can't unwrap it successfully - we reinsert the transport back
        // into `self` and return it as an `Err` - it will thus remain
        // operational to permit doing whatever work may have to be done
        // further.
        let unwrapped = match Rc::try_unwrap(transport) {
            Ok(unwrapped) => unwrapped,
            Err(transport) => {
                let _ = self.transport.insert(transport);
                return Err(self);
            }
        };

        // Do not close the transport (we have taken it out anyway).
        self.close_on_drop = false;

        // Dropping the session releases the datagram and incoming stream
        // readers/writers.
        drop(self);

        // Return the unwrapped transport.
        Ok(unwrapped)
    }

    /// Obtain a transport ref.
    pub const fn transport_ref(&self) -> &Rc<web_wt_sys::WebTransport> {
        // Trnasport should never be gone generally, only inside of
        // the `try_unwrap`.
        self.transport.as_ref().unwrap()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if self.close_on_drop {
            self.transport_ref().close();
        }
    }
}

/// The reader for the datagrams readable stream.
///
/// Per the WebTransport spec, the datagrams readable is a regular (non-byte)
/// [`web_sys::ReadableStream`], which only supports default readers. Setting
/// `datagramsReadableType` to `"bytes"` enables BYOB reading. Chromium has historically allowed
/// BYOB even without `datagramsReadableType` set, but this behavior contradicts the latest
/// WebTransport spec and we must not rely on it.
///
/// We feature-detect BYOB support and fall back to a default reader.
#[derive(Debug)]
pub enum DatagramsReader {
    /// A BYOB reader, used when the datagrams readable is a byte stream.
    Byob(web_sys::ReadableStreamByobReader),

    /// A default reader, used when the datagrams readable is not
    /// a byte stream.
    Default(web_sys::ReadableStreamDefaultReader),
}

impl DatagramsReader {
    /// Acquire a reader for the given datagrams readable stream, preferring
    /// a BYOB reader when the stream supports it.
    pub fn for_stream(readable_stream: web_sys::ReadableStream) -> Self {
        match web_sys_stream_utils::try_get_reader_byob(readable_stream.clone()) {
            Ok(reader) => Self::Byob(reader),
            Err(_) => Self::Default(web_sys_stream_utils::get_reader(readable_stream)),
        }
    }

    /// Release the stream lock held by the reader.
    pub fn release_lock(&self) {
        match self {
            Self::Byob(reader) => reader.release_lock(),
            Self::Default(reader) => reader.release_lock(),
        }
    }
}

/// Datagrams hold the portions of the session that are responsible for working
/// with the datagrams.
#[derive(Debug)]
pub struct Datagrams {
    /// The datagram reader.
    pub readable_stream_reader: DatagramsReader,

    /// The datagram writer.
    pub writable_stream_writer: web_sys::WritableStreamDefaultWriter,

    /// The desired size of the datagram read buffer.
    /// Used to allocate the datagram read buffer in case it gets lost.
    pub read_buffer_size: u32,

    /// The datagram read internal buffer.
    pub read_buffer: tokio::sync::Mutex<Option<js_sys::ArrayBuffer>>,

    /// Unlock the streams on drop.
    pub unlock_streams_on_drop: bool,
}

impl Datagrams {
    /// Create a datagrams state from the transport.
    pub fn from_transport(transport: &web_wt_sys::WebTransport) -> Self {
        Self::from_transport_datagrams(&transport.datagrams())
    }

    /// Create a datagrams state from the transport datagrams.
    pub fn from_transport_datagrams(
        datagrams: &web_wt_sys::WebTransportDatagramDuplexStream,
    ) -> Self {
        let read_buffer_size = 65536; // 65k buffers as per spec recommendation

        let readable_stream_reader = DatagramsReader::for_stream(datagrams.readable());
        // Feature-detect `createWritable`; fall back to the legacy `writable`
        // attribute on browsers that do not implement it yet.
        let writable: web_sys::WritableStream = if datagrams.has_create_writable() {
            datagrams.create_writable().unwrap().into()
        } else {
            #[expect(deprecated)]
            let writable = datagrams.writable();
            writable
        };
        let writable_stream_writer = web_sys_stream_utils::get_writer(writable);

        let read_buffer = js_sys::ArrayBuffer::new(read_buffer_size);
        let read_buffer = tokio::sync::Mutex::new(Some(read_buffer));

        Self {
            readable_stream_reader,
            writable_stream_writer,
            read_buffer_size,
            read_buffer,
            unlock_streams_on_drop: true,
        }
    }
}

impl Drop for Datagrams {
    fn drop(&mut self) {
        if self.unlock_streams_on_drop {
            self.readable_stream_reader.release_lock();
            self.writable_stream_writer.release_lock();
        }
    }
}

/// Incoming streams hold the readers of the streams that the peer opens.
#[derive(Debug)]
pub struct IncomingStreams {
    /// The reader of the incoming bidirectional streams.
    pub bidirectional_reader: web_sys::ReadableStreamDefaultReader,

    /// The reader of the incoming unidirectional streams.
    pub unidirectional_reader: web_sys::ReadableStreamDefaultReader,

    /// Whether to unlock the streams on drop.
    pub unlock_streams_on_drop: bool,
}

impl IncomingStreams {
    /// Creates an incoming streams state from the transport.
    pub fn from_transport(transport: &web_wt_sys::WebTransport) -> Self {
        // Each incoming streams readable admits only one reader at a time, so
        // the readers are acquired once here and reused for every accept call.
        Self {
            bidirectional_reader: web_sys_stream_utils::get_reader(
                transport.incoming_bidirectional_streams(),
            ),
            unidirectional_reader: web_sys_stream_utils::get_reader(
                transport.incoming_unidirectional_streams(),
            ),
            unlock_streams_on_drop: true,
        }
    }
}

impl Drop for IncomingStreams {
    fn drop(&mut self) {
        if self.unlock_streams_on_drop {
            self.bidirectional_reader.release_lock();
            self.unidirectional_reader.release_lock();
        }
    }
}

impl xwt_core::session::stream::SendSpec for Session {
    type SendStream = SendStream;
}

impl xwt_core::session::stream::RecvSpec for Session {
    type RecvStream = RecvStream;
}

/// Send the data into a WebTransport stream.
pub struct SendStream {
    /// The WebTransport instance.
    pub transport: Rc<web_wt_sys::WebTransport>,

    /// The handle to the stream to write to.
    pub stream: web_wt_sys::WebTransportSendStream,

    /// A writer to conduct the operation.
    pub writer: web_sys_async_io::Writer,

    /// Unlock the writer on drop.
    pub unlock_writer_on_drop: bool,
}

impl Drop for SendStream {
    fn drop(&mut self) {
        if self.unlock_writer_on_drop {
            self.writer.inner.release_lock();
        }
    }
}

/// Recv the data from a WebTransport stream.
#[derive(Debug)]
pub struct RecvStream {
    /// The WebTransport instance.
    pub transport: Rc<web_wt_sys::WebTransport>,

    /// The handle to the stream to read from.
    pub stream: web_wt_sys::WebTransportReceiveStream,

    /// A reader to conduct the operation.
    pub reader: web_sys_async_io::Reader,

    /// Unlock the reader on drop.
    pub unlock_reader_on_drop: bool,
}

impl Drop for RecvStream {
    fn drop(&mut self) {
        if self.unlock_reader_on_drop {
            self.reader.inner.release_lock();
        }
    }
}

/// Open a reader for the given stream and create a [`RecvStream`].
fn wrap_recv_stream(
    transport: &Rc<web_wt_sys::WebTransport>,
    stream: web_wt_sys::WebTransportReceiveStream,
) -> RecvStream {
    // Per the WebTransport spec, the receive stream is a byte stream
    // supporting BYOB reads (this is what Chrome and Firefox implement);
    // Safari, however, does not implement it as a byte stream.
    // We feature-detect BYOB support and fall back to a default reader.
    let reader = match web_sys_stream_utils::try_get_reader_byob(stream.clone()) {
        Ok(reader) => web_sys_async_io::reader::Mode::Byob {
            reader,
            internal_buf: None,
        },
        Err(_) => web_sys_async_io::reader::Mode::Default {
            reader: web_sys_stream_utils::get_reader(stream.clone()),
        },
    };
    let reader = web_sys_async_io::Reader::new(reader);

    RecvStream {
        transport: Rc::clone(transport),
        stream,
        reader,
        unlock_reader_on_drop: true,
    }
}

/// Open a writer for the given stream and create a [`SendStream`].
fn wrap_send_stream(
    transport: &Rc<web_wt_sys::WebTransport>,
    stream: web_wt_sys::WebTransportSendStream,
) -> SendStream {
    let writer = stream.get_writer().unwrap();
    let writer = web_sys_async_io::Writer::new(writer.into());
    SendStream {
        transport: Rc::clone(transport),
        stream,
        writer,
        unlock_writer_on_drop: true,
    }
}

/// Take a bidi stream and wrap a reader and writer for it.
fn wrap_bi_stream(
    transport: &Rc<web_wt_sys::WebTransport>,
    stream: web_wt_sys::WebTransportBidirectionalStream,
) -> (SendStream, RecvStream) {
    let writable = stream.writable();
    let readable = stream.readable();

    let send_stream = wrap_send_stream(transport, writable);
    let recv_stream = wrap_recv_stream(transport, readable);

    (send_stream, recv_stream)
}

impl xwt_core::session::stream::OpenBi for Session {
    type Opening = xwt_core::utils::dummy::OpeningBiStream<Session>;

    type Error = Error;

    async fn open_bi(&self) -> Result<Self::Opening, Self::Error> {
        let transport = self.transport_ref();
        let value =
            wasm_bindgen_futures::JsFuture::from(transport.create_bidirectional_stream()).await?;
        let value = wrap_bi_stream(transport, value);
        Ok(xwt_core::utils::dummy::OpeningBiStream(value))
    }
}

impl xwt_core::session::stream::AcceptBi for Session {
    type Error = Error;

    async fn accept_bi(&self) -> Result<(Self::SendStream, Self::RecvStream), Self::Error> {
        let transport = self.transport_ref();
        let reader = &self.incoming_streams.bidirectional_reader;
        let read_result = wasm_bindgen_futures::JsFuture::from(reader.read()).await?;
        let read_result: web_wt_sys::ReadableStreamReadResult<
            web_wt_sys::WebTransportBidirectionalStream,
        > = read_result.unchecked_into();
        if read_result.is_done() {
            return Err(Error(JsError::new("xwt: accept bi reader is done").into()));
        }
        let Some(value) = read_result.get_value() else {
            return Err(Error(
                JsError::new("xwt: accept bi read result has no value").into(),
            ));
        };
        let value = wrap_bi_stream(transport, value);
        Ok(value)
    }
}

impl xwt_core::session::stream::OpenUni for Session {
    type Opening = xwt_core::utils::dummy::OpeningUniStream<Session>;
    type Error = Error;

    async fn open_uni(&self) -> Result<Self::Opening, Self::Error> {
        let transport = self.transport_ref();
        let value =
            wasm_bindgen_futures::JsFuture::from(transport.create_unidirectional_stream()).await?;
        let send_stream = wrap_send_stream(transport, value);
        Ok(xwt_core::utils::dummy::OpeningUniStream(send_stream))
    }
}

impl xwt_core::session::stream::AcceptUni for Session {
    type Error = Error;

    async fn accept_uni(&self) -> Result<Self::RecvStream, Self::Error> {
        let transport = self.transport_ref();
        let reader = &self.incoming_streams.unidirectional_reader;
        let read_result = wasm_bindgen_futures::JsFuture::from(reader.read()).await?;
        let read_result: web_wt_sys::ReadableStreamReadResult<
            web_wt_sys::WebTransportReceiveStream,
        > = read_result.unchecked_into();
        if read_result.is_done() {
            return Err(Error(JsError::new("xwt: accept uni reader is done").into()));
        }
        let Some(value) = read_result.get_value() else {
            return Err(Error(
                JsError::new("xwt: accept uni read result has no value").into(),
            ));
        };
        let recv_stream = wrap_recv_stream(transport, value);
        Ok(recv_stream)
    }
}

impl tokio::io::AsyncWrite for SendStream {
    fn poll_write(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &[u8],
    ) -> std::task::Poll<Result<usize, std::io::Error>> {
        std::pin::Pin::new(&mut self.writer).poll_write(cx, buf)
    }

    fn poll_flush(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Result<(), std::io::Error>> {
        std::pin::Pin::new(&mut self.writer).poll_flush(cx)
    }

    fn poll_shutdown(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Result<(), std::io::Error>> {
        std::pin::Pin::new(&mut self.writer).poll_shutdown(cx)
    }
}

impl tokio::io::AsyncRead for RecvStream {
    fn poll_read(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.reader).poll_read(cx, buf)
    }
}

/// An error that can occur during the stream writes.
#[derive(Debug, thiserror::Error)]
pub enum StreamWriteError {
    /// The write was called with a zero-size write buffer.
    #[error("zero size write buffer")]
    ZeroSizeWriteBuffer,

    /// The write call thrown an exception.
    #[error("write error: {0}")]
    Write(Error),
}

impl xwt_core::stream::Write for SendStream {
    type Error = StreamWriteError;

    async fn write(&mut self, buf: &[u8]) -> Result<NonZeroUsize, Self::Error> {
        let Some(buf_len) = NonZeroUsize::new(buf.len()) else {
            return Err(StreamWriteError::ZeroSizeWriteBuffer);
        };

        web_sys_stream_utils::write(&self.writer.inner, buf)
            .await
            .map_err(|err| StreamWriteError::Write(err.into()))?;

        Ok(buf_len)
    }
}

/// Build the abort reason that carries the given stream error code.
///
/// The code only reaches the peer when the reason is a
/// [`web_wt_sys::WebTransportError`] with the `streamErrorCode` set; for any
/// other reason the code `0` is sent instead.
///
/// Engines differ in which constructor form they implement, so we try both:
///
/// - the spec form first: engines with only the legacy form throw on it,
///   while engines with the spec form (such as Firefox 160) accept the legacy
///   form without throwing but drop the code, so the reverse order would never
///   reach the spec form there;
/// - then the legacy form.
///
/// A form only counts when the resulting error reads back the code. If neither
/// does, we use the legacy-form error anyway. That happens on engines with
/// only the legacy form for codes above `255`, which that form cannot carry,
/// so the peer gets a different code than the one given.
fn stream_abort_reason(error_code: xwt_core::stream::ErrorCode) -> JsValue {
    let options = web_wt_sys::WebTransportErrorOptions::new();
    options.set_source(web_wt_sys::WebTransportErrorSource::Stream);
    options.set_stream_error_code(error_code);

    if let Ok(error) = web_wt_sys::WebTransportError::new_with_message_and_options("", &options) {
        if error.stream_error_code() == Some(error_code) {
            return error.into();
        }
    }

    web_wt_sys::WebTransportError::new_with_init(&options).into()
}

impl xwt_core::stream::WriteAbort for SendStream {
    type Error = Error;

    async fn abort(self, error_code: xwt_core::stream::ErrorCode) -> Result<(), Self::Error> {
        wasm_bindgen_futures::JsFuture::from(
            self.writer
                .inner
                .abort_with_reason(&stream_abort_reason(error_code)),
        )
        .await
        .map(|val| {
            debug_assert!(val.is_undefined());
        })
        .map_err(Error::from)
    }
}

/// Extracts the stream error code from the rejection reason of a stream
/// `closed` promise.
///
/// Returns an [`Error`] holding the reason when it carries no stream error
/// code.
fn stream_abort_error_code(value: JsValue) -> Result<xwt_core::stream::ErrorCode, Error> {
    // Engines do not always reject with a `WebTransportError`: Safari rejects
    // with a `DOMException` `AbortError` when the session closes, and Firefox
    // with a plain `TypeError` when the peer resets the stream.
    let error: web_wt_sys::WebTransportError = match value.dyn_into() {
        Ok(error) => error,
        Err(value) => return Err(Error(value)),
    };
    if error.source() != web_wt_sys::WebTransportErrorSource::Stream {
        return Err(Error(error.into()));
    }
    let Some(code) = error.stream_error_code() else {
        return Err(Error(error.into()));
    };
    Ok(code)
}

impl xwt_core::stream::WriteAborted for SendStream {
    type Error = Error;

    async fn aborted(self) -> Result<xwt_core::stream::ErrorCode, Self::Error> {
        // Hack our way through...
        let result = wasm_bindgen_futures::JsFuture::from(self.writer.inner.closed()).await;
        match result {
            Ok(value) => {
                debug_assert!(value.is_undefined());
                Ok(0)
            }
            Err(value) => stream_abort_error_code(value),
        }
    }
}

impl xwt_core::stream::Finish for SendStream {
    type Error = Error;

    async fn finish(self) -> Result<(), Self::Error> {
        wasm_bindgen_futures::JsFuture::from(self.writer.inner.close())
            .await
            .map(|val| {
                debug_assert!(val.is_undefined());
            })
            .map_err(Error::from)
    }
}

/// The error that occurs when stream is expected to be finished.
#[derive(Debug, thiserror::Error)]
pub enum StreamFinishedError {
    /// The read from the stream failed.
    #[error("stream read: {0}")]
    Read(StreamReadError),

    /// The stream was expected to have no data,
    /// but it actually had some trailing data.
    #[error(
        "the stream was expected to be finished but it had more data (first byte: {first_byte:02x?})"
    )]
    TrailingData {
        /// The first byte of the data leftovers.
        /// You may choose to try reading the data further - in which case
        /// prepend this byte to the rest of the data.
        first_byte: u8,

        /// The recv stream that was expected to finish.
        stream: RecvStream,
    },
}

impl xwt_core::stream::Finished for RecvStream {
    type Error = StreamFinishedError;

    async fn finished(mut self) -> Result<(), Self::Error> {
        // A read, unlike the reader `closed` promise, completes while
        // the stream still has unread data, including the leftovers of
        // a previously read chunk that the reader keeps on the Rust side, so
        // the trailing data is reported instead of waiting for it to be
        // consumed.
        let mut buf = [0u8; 1];
        let read = self
            .reader
            .read_into(&mut buf)
            .await
            .map_err(|error| StreamFinishedError::Read(error.into()))?;
        if read == 0 {
            return Ok(());
        }
        Err(StreamFinishedError::TrailingData {
            first_byte: buf[0],
            stream: self,
        })
    }
}

/// An error that can occur while reading stream data.
#[derive(Debug, thiserror::Error)]
pub enum StreamReadError {
    /// This is an odd case, which is still tbd what to do with.
    #[error("byob read consumed the buffer and didn't provide a new one")]
    ByobReadConsumedBuffer,

    /// The `read_byob` call thrown an exception.
    #[error("read error: {0}")]
    Read(Error),

    /// The stream was closed, and there is no more data to expect there.
    #[error("stream closed")]
    Closed,
}

impl From<web_sys_async_io::ReadError> for StreamReadError {
    fn from(err: web_sys_async_io::ReadError) -> Self {
        match err {
            web_sys_async_io::ReadError::Read(err) => Self::Read(err.into()),
            web_sys_async_io::ReadError::ByobReadConsumedBuffer => Self::ByobReadConsumedBuffer,
        }
    }
}

impl xwt_core::stream::Read for RecvStream {
    type Error = StreamReadError;

    async fn read(&mut self, buf: &mut [u8]) -> Result<NonZeroUsize, Self::Error> {
        let len = self.reader.read_into(buf).await?;

        // Detect when the read is aborted because the stream was closed
        // without an error.
        NonZeroUsize::new(len).ok_or(StreamReadError::Closed)
    }
}

impl xwt_core::stream::ReadAbort for RecvStream {
    type Error = Error;

    async fn abort(self, error_code: xwt_core::stream::ErrorCode) -> Result<(), Self::Error> {
        wasm_bindgen_futures::JsFuture::from(
            self.reader
                .inner
                .cancel_with_reason(&stream_abort_reason(error_code)),
        )
        .await
        .map(|_| ())
        .map_err(Error::from)
    }
}

impl xwt_core::stream::ReadAborted for RecvStream {
    type Error = Error;

    async fn aborted(self) -> Result<xwt_core::stream::ErrorCode, Self::Error> {
        // Hack our way through...
        let result = wasm_bindgen_futures::JsFuture::from(self.reader.inner.closed()).await;
        match result {
            Ok(value) => {
                debug_assert!(value.is_undefined());
                Ok(0)
            }
            Err(value) => stream_abort_error_code(value),
        }
    }
}

impl Datagrams {
    /// Receive the datagram and handle the buffer with the given function.
    ///
    /// Cloning the buffer in the `f` will result in the undefined behaviour,
    /// because it will create a second reference to an object that is intended
    /// to be under a `mut ref`.
    /// Although is would not teachnically be unsafe, it would violate
    /// the borrow checker rules.
    pub async fn receive_with<R>(
        &self,
        max_read_size: Option<u32>,
        f: impl FnOnce(&mut js_sys::Uint8Array) -> R,
    ) -> Result<R, Error> {
        let mut buffer_guard = self.read_buffer.lock().await;

        match &self.readable_stream_reader {
            DatagramsReader::Byob(reader) => {
                let buffer = buffer_guard
                    .take()
                    .unwrap_or_else(|| js_sys::ArrayBuffer::new(self.read_buffer_size));
                let view = if let Some(max_read_size) = max_read_size {
                    let desired_buffer_length = buffer.byte_length().min(max_read_size);
                    js_sys::Uint8Array::new_with_byte_offset_and_length(
                        &buffer,
                        0,
                        desired_buffer_length,
                    )
                } else {
                    js_sys::Uint8Array::new(&buffer)
                };

                let maybe_view = web_sys_stream_utils::read_byob(reader, view).await?;
                let Some(mut view) = maybe_view else {
                    return Err(wasm_bindgen::JsError::new("unexpected stream termination").into());
                };

                let result = f(&mut view);

                *buffer_guard = Some(view.buffer());
                Ok(result)
            }
            DatagramsReader::Default(reader) => {
                let maybe_view = web_sys_stream_utils::read_uint8array(reader).await?;
                let Some(view) = maybe_view else {
                    return Err(wasm_bindgen::JsError::new("unexpected stream termination").into());
                };

                // A default reader always yields the whole datagram; honor
                // the requested read size limit by truncating the view.
                let mut view = match max_read_size {
                    Some(max_read_size) if view.length() > max_read_size => {
                        view.subarray(0, max_read_size)
                    }
                    _ => view,
                };

                let result = f(&mut view);

                Ok(result)
            }
        }
    }
}

impl xwt_core::session::datagram::MaxSize for Session {
    fn max_datagram_size(&self) -> Option<usize> {
        let transport = self.transport_ref();
        let max_datagram_size = transport.datagrams().max_datagram_size();
        Some(usize::try_from(max_datagram_size).unwrap()) // u32 should fit in a usize on WASM
    }
}

impl xwt_core::session::datagram::Receive for Session {
    type Datagram = Vec<u8>;
    type Error = Error;

    async fn receive_datagram(&self) -> Result<Self::Datagram, Self::Error> {
        self.datagrams
            .receive_with(None, |buffer| buffer.to_vec())
            .await
    }
}

impl xwt_core::session::datagram::ReceiveInto for Session {
    type Error = Error;

    async fn receive_datagram_into(&self, buf: &mut [u8]) -> Result<usize, Self::Error> {
        let max_read_size = buf.len().try_into().unwrap();
        self.datagrams
            .receive_with(Some(max_read_size), |buffer| {
                let len = buffer.length() as usize;
                buffer.copy_to(&mut buf[..len]);
                len
            })
            .await
    }
}

impl xwt_core::session::datagram::Send for Session {
    type Error = Error;

    async fn send_datagram<D>(&self, payload: D) -> Result<(), Self::Error>
    where
        D: AsRef<[u8]>,
    {
        web_sys_stream_utils::write(&self.datagrams.writable_stream_writer, payload.as_ref())
            .await?;
        Ok(())
    }
}
