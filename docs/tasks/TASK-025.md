# TASK-025: Relay connections, state and the demo

Milestone: M23

## Goal

Relay connections that last: reconnection, NIP-42 authentication, and pairings that are served again after a restart. The demo binary offers REMOTE.

## Tests written first

- `pwc-provider/tests/remote_transport.rs`:
  - a relay that requires NIP-42 authentication: pairing and requests work
  - a relay connection that is lost is made again, and the Client is answered
  - a snapshot with a pairing is loaded into a new Provider, which answers the Client on the relays the pairing announced
  - LOCAL and REMOTE serve one Provider; each transport refuses the other's methods
- `pwc-provider/tests/remote_demo.rs`: the demo binary with `--relay` pairs from a URI on its standard input and answers the Client

## Implementation

- `src/remote/relay.rs`: one WebSocket per pairing and relay over `tokio-tungstenite` and rustls; `REQ`, `EVENT`, `AUTH`, `OK`; ping, silence limit and reconnection with backoff
- Snapshot: the REMOTE record of a Client (transport private key, `session_id`, Provider relays); version 1 kept
- `src/main.rs`: `--relay URL`, and pairing URIs on standard input
- `examples/remote_peer.rs`: the relay and the Client of the tests as a program

## Acceptance criteria

- `input/requirements.md` §9.4: the remaining items of `cargo test`, the demo binary, no TCP or UDP listener
