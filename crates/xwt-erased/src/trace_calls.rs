#[cfg(feature = "trace-calls")]
#[macro_export]
macro_rules! trace_call {
    () => {
        fn r#fn() {}
        tracing::trace!(
            message = "entering",
            r#fn = %$crate::trace_calls::fn_name($crate::trace_calls::type_name_of(r#fn))
        );
    };
}

#[cfg(feature = "trace-calls")]
pub(crate) fn type_name_of<T>(_: T) -> &'static str {
    core::any::type_name::<T>()
}

/// Returns the name of the function that defines the `r#fn` marker item,
/// given the type name of that item.
#[cfg(feature = "trace-calls")]
pub(crate) fn fn_name(marker_type_name: &'static str) -> &'static str {
    // The marker is named `<function>::fn` in a sync function, and
    // `<function>::{{closure}}::fn` in an async function, as its body is
    // a closure.
    let name = marker_type_name
        .strip_suffix("::fn")
        .unwrap_or(marker_type_name);
    name.strip_suffix("::{{closure}}").unwrap_or(name)
}

#[cfg(not(feature = "trace-calls"))]
#[macro_export]
macro_rules! trace_call {
    () => {};
}

#[cfg(all(test, feature = "trace-calls"))]
mod tests {
    use super::*;

    fn sync_marker() -> &'static str {
        fn r#fn() {}
        type_name_of(r#fn)
    }

    async fn async_marker() -> &'static str {
        fn r#fn() {}
        type_name_of(r#fn)
    }

    #[test]
    fn sync_fn_name() {
        assert_eq!(
            fn_name(sync_marker()),
            "xwt_erased::trace_calls::tests::sync_marker"
        );
    }

    #[test]
    fn async_fn_name() {
        let marker = block_on(async_marker());
        assert_eq!(
            fn_name(marker),
            "xwt_erased::trace_calls::tests::async_marker"
        );
    }

    /// Polls a future that never waits to completion.
    fn block_on<F: core::future::Future>(fut: F) -> F::Output {
        struct Noop;

        impl alloc::task::Wake for Noop {
            fn wake(self: alloc::sync::Arc<Self>) {}
        }

        let waker = core::task::Waker::from(alloc::sync::Arc::new(Noop));
        let mut cx = core::task::Context::from_waker(&waker);
        let mut fut = core::pin::pin!(fut);
        match fut.as_mut().poll(&mut cx) {
            core::task::Poll::Ready(output) => output,
            core::task::Poll::Pending => unreachable!("the future never waits"),
        }
    }
}
