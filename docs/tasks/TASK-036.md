# TASK-036: Loopback relay crate

Milestone: M32

## Goal

`pwc-loopback-relay/`: the relay of REMOTE v0.2.0 §5.7, which a desktop Provider runs on `127.0.0.1`.

## Tests written first

- `pwc-loopback-relay/tests/relay.rs`:
  - R-34: the listening socket is bound to `127.0.0.1`
  - R-35: an event of another kind gets `OK` false and is not delivered
  - R-36: a subscription opened after an event was published gets `EOSE` and not the event
  - R-37: handshakes with `Origin` `https://site.example`, `http://localhost` and `null` get 403; without `Origin`, and with `chrome-extension://…`, they are accepted
  - R-38: a filter without `#p` or without kind 27180 gets `CLOSED`; the 129th connection gets 503; the 9th subscription gets `CLOSED`; a message above 262144 bytes closes the connection
  - an event not of the NIP-01 shape gets `OK` false; other messages get `NOTICE`
  - an event reaches every matching subscription, and no other
  - `close` and drop end every connection; a taken port fails `start`
  - the defaults of `LoopbackConfig`
  - pairing and requests end to end, `pwc-client` against `pwc-provider`, through the relay

## Implementation

- `src/lib.rs`: `LoopbackRelay`, `LoopbackConfig`
- Dependencies: tokio, tokio-tungstenite 0.30, futures-util, serde_json; for the tests `pwc-client` and `pwc-provider`
- `.github/workflows/ci.yml`: `cargo fmt --check`, `cargo clippy` and `cargo test` of the crate

## Acceptance criteria

- `input/requirements.md`, "Web pages through a browser extension over REMOTE", §2.3 and §5.3
