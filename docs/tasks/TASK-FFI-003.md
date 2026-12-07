# TASK-FFI-003: REMOTE from Python

## Goal

Prove the REMOTE interface of the Python module against the Rust Provider.

## Tests first

`tests/python.rs` also starts the relay of the Provider's tests and serves the Provider over REMOTE. It hands the pairing URI that the Python program writes to `<scratch>/remote-uri` to the Provider, and writes the SAS of the Provider's pairing prompt to `<scratch>/remote-sas`. `tests/test_bindings.py` then checks:

- `RemotePairingStore.restore` raises `Error.NotPaired` on an empty store; an invalid relay raises `Error.Protocol`.
- Cancelling the task that awaits `wait()` ends the invitation; `wait()` then raises `Error.ConnectionClosed`.
- `RemoteInvitation.start`, `uri()`, `wait()`: the SAS of the `RemoteComparison` equals the one of the wallet's prompt. `confirm_persisted` keeps the pairing with file mode 0600; a second confirmation raises `Error.ConnectionClosed`.
- `hello` reports `pwc-remote/1`; `remote_ping`; `get_session_info`. The open pairing locks its store. After `close`, `restore` gives the same `client_id` and `session_id`.
- A permission request and `wait_operation`, then a balance.
- `remote_update_relays`, then `unpair`, after which `restore` raises `Error.NotPaired`.

## Implementation

- `pwc-client-ffi/Cargo.toml`: the development dependencies of the included relay.
- `pwc-client-ffi/README.md`: the REMOTE example.

## Done when

`cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test` pass in `pwc-client-ffi/`, and the `client-ffi` job passes.
