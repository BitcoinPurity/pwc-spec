# TASK-CLIENT-007: REMOTE transport in the Client, and the pairing store

## Goal

The Client side of PWC-TRANSPORT-REMOTE-001 v0.1.0 in `pwc-client`: an invitation with the SAS step, a `Client` over Nostr relays, and an encrypted store for a pairing (`input/requirements.md`, "REMOTE transport in the Client"). Delivered by pull request #10.

## Tests first (`tests/remote_transport.rs`)

Against the Rust Provider and a scripted Provider, on the relay of the Provider's tests (`pwc-provider/tests/common/remote.rs`, included by path):

- Pair with the Rust Provider, compare the SAS with its prompt, call Core, change relays, ping, send a message in parts, unpair.
- R-01: a `remote.paired` with another `secret` is ignored. R-02: only the first `remote.paired` is accepted, and its author pinned. R-17: after `remote.relaysChanged` the requests go to the new relays; the same notification from another key is ignored.
- R-04: a mismatch sends nothing and keeps nothing. A refused pairing gives `USER_REJECTED`. R-16: after 10 minutes the invitation takes no answer.
- R-13: no response in 30 seconds gives `PROVIDER_UNAVAILABLE`.
- A kept pairing survives a restart of the process and `unpair` deletes it; a store with another key, a changed record, loose permissions or a symbolic link is refused; an open pairing locks its store.
- A restored pairing keeps the relay changes and the replay memory.

## Implementation

- `src/remote.rs`, `src/remote/wire.rs`, `src/remote/store.rs`.
- `src/client.rs`: the enumeration `Transport`, `remote_ping`, `remote_update_relays`, `unpair` over REMOTE.
- `src/ffi.rs`: `RemoteInvitation`, `RemoteComparison`, `RemotePairingStore`.
- The crate `pwc-relay/`, shared with `pwc-provider`.

## Done when

`cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test` pass in `pwc-client/`, with and without the feature `uniffi`.
