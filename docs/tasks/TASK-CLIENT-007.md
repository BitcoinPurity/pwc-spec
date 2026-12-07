# TASK-CLIENT-007: REMOTE transport: pairing, relay connections and the pairing store

## Goal

The Client side of PWC-TRANSPORT-REMOTE-001 v0.1.0 in `pwc-client`: a pairing offer with the SAS step, a `Client` over Nostr relays, and a store for the pairing (`input/requirements.md`, "REMOTE transport in the Client").

## Tests first

Unit tests in `src/remote.rs`, with the vectors of `pwc-testkit/vectors/misc.json`:

- R-03: the SAS vectors.
- R-09 to R-11: the split vectors; reassembly in any order; a duplicate part, a part of another `count`, a message over the limit and a message incomplete after 120 seconds are dropped.
- R-08: an event id is remembered for 600 seconds.
- Relay lists: `wss:` only, `ws:` for loopback, 1 to 8, duplicates removed.

`tests/remote_transport.rs`, against a scripted Provider on the relay of the Provider's tests (`pwc-provider/tests/common/remote.rs`, included by path). Every event the Client sends validates against `NostrEvent` and every plaintext against `Plaintext` of the REMOTE schema.

- The pairing URI has the form of REMOTE §4.1 and is percent-encoded; every offer has a new key and a new `secret` (R-15); an invalid relay list or name gives `Protocol`; a relay that cannot be reached gives `Io`.
- R-01: a `remote.paired` with another `secret` is ignored.
- R-02: only the first `remote.paired` is accepted, and its author pinned.
- A refused pairing gives `USER_REJECTED`.
- R-04: a discarded offer sends nothing, and `confirm` then fails. `discard` ends a `wait` in progress.
- R-16: after 10 minutes the offer gives `OPERATION_EXPIRED` and takes no answer.
- `confirm` before an answer gives `NotPaired`. After `confirm` the pairing is in the store, and its `Debug` output hides the transport key; `hello`, a typed method, overlapping requests, a `PwcError` and `ping` work.
- R-05 to R-07: events of another author, with an invalid signature or 301 seconds old are dropped. R-08: an event delivered twice is processed once.
- R-09: a large request leaves in parts and a large response is reassembled; a request over `max_message_bytes` gives `FrameTooLarge`.
- R-13: no response in 30 seconds gives `PROVIDER_UNAVAILABLE`, and a late response is ignored.
- R-17: after `remote.relaysChanged` the requests go to the new relays, and the pairing is saved.
- `update_relays` moves the Client to the new relays and saves; a refusal keeps the old ones.
- `unpair` deletes the pairing and closes. `connect_remote` uses the stored pairing; `NotPaired` without one.
- `wait_operation` polls every 5 seconds, and ends at once on the Operation's event.
- A relay that requires NIP-42 authentication.
- `FileRemotePairingStore`: file mode 0600, replace, delete.

## Implementation

- `src/remote.rs`, `src/remote/relay.rs` (the relay connection of `pwc-provider`, copied).
- `src/credential.rs`: `RemotePairing`, `RemotePairingStore`, `FileRemotePairingStore`.
- `src/client.rs`: the enumeration `Transport`, `connect_remote`, `ping`, `update_relays`; `unpair`, `close` and `wait_operation` by transport.
- `Cargo.toml`: `nostr`, `tokio-tungstenite`, `rustls`, `webpki-roots`, `futures-util`, `base64`, `percent-encoding`.

## Done when

`cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test` pass in `pwc-client/`, and the LOCAL tests pass unchanged.
