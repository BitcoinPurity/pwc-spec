# TASK-FFI-003: REMOTE in the Python binding

## Goal

Export the REMOTE interface of `pwc-client` through UniFFI and prove it from Python against the Rust Provider.

## Tests first

`tests/python.rs` also starts the relay of the Provider's tests and serves the Provider over REMOTE. It takes the pairing URI that the Python program writes to a file, hands it to the Provider, and writes the SAS of the Provider's pairing prompt to another file. `tests/test_bindings.py` then checks:

- `Client.connect_remote` raises `Error.NotPaired` with an empty store; an invalid relay raises `Error.Protocol`.
- `RemoteOffer.open`, `uri()`, `wait()`: the SAS equals the one of the wallet's prompt.
- `confirm` saves the pairing in a store written in Python; the pairing has the Provider's `provider_id` and the Client's relay.
- `hello` reports `pwc-remote/1`; `ping`; `close`.
- The store from `file_remote_pairing_store` saves with file mode 0600, and `Client.connect_remote` accepts it.
- A permission request and `wait_operation`, then a balance, over REMOTE.
- `update_relays`, then `unpair`, after which the store is empty.

## Implementation

- `pwc-client/src/ffi.rs`: the foreign trait `RemotePairingStore`, `file_remote_pairing_store`, the constructors `RemoteOffer.open` and `Client.connect_remote`, the method `RemoteOffer.confirm`.
- `pwc-client-ffi/Cargo.toml`: the development dependencies of the included relay.
- `pwc-client-ffi/README.md`: the REMOTE example.

## Done when

`cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test` pass in `pwc-client-ffi/`, and `cargo clippy --all-targets --all-features -- -D warnings` and `cargo test --all-features` pass in `pwc-client/`.
