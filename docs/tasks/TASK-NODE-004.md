# TASK-NODE-004: REMOTE server, delegation and the loopback relay

## Goal

A Node.js host serves REMOTE Clients, pairs them from a pairing URI, pairs delegators when delegation is on, manages their origins, and runs the loopback relay.

## Tests written first

- `test/peer.ts`: `remote_peer` of `pwc-provider/` as a process
- `test/loopback-relay.test.ts`: listening on `127.0.0.1` until closed, a taken port, invalid ports
- `test/remote-server.test.ts`: pairing with the SAS until the Client unpairs, a refused pairing, a delegator through a loopback relay with its origin in the permission prompt and the listing and revocation of origins, delegation switched off, an ordinary pairing, invalid relays and URIs, `close` during a pairing

## Implementation

- `native/src/provider.rs` (`NativeRemoteServer`), `native/src/loopback.rs`
- `src/servers.ts`: `RemoteServer`, `LoopbackRelay`

## Acceptance criteria

- `input/requirements.md`, "Node.js Provider SDK", §2 and §4
