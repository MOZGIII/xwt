# The `microapp` example

Here is an example of an app that uses `xwt` for its communication.

The app models an abstract game where players have a nickname and can chat and
move.

The client-side works works in the native and the web environments.

The server-side works works in the native environment only.

## Post-quantum key exchange

The native client and the server use the `X25519MLKEM768` key exchange, a hybrid
of X25519 and ML-KEM-768, via the `aws-lc-rs` crypto provider of `rustls`.

The native client offers nothing else. The server also accepts plain X25519, for
the browsers that don't support the hybrid yet.

## Running the example

### Client

Native:

```shell
cargo run --bin xwt-example-client
```

Web:

```shell
cargo run --bin xwt-example-client --target wasm32-unknown-unknown
```

### Server

Native:

```shell
cargo run --bin xwt-example-server
```

Web is not supported.
