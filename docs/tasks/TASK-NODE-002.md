# TASK-NODE-002: Provider, LOCAL server, prompts, events and state

## Goal

A Node.js host creates a Provider on the in-memory backend, serves it over LOCAL, answers the five kinds of prompt, reports events, and saves and restores its state.

## Tests written first

- `test/local-server.test.ts`: directory and socket permissions, `close` removes the socket, `EndpointError` kinds, a stale socket, the default directory and endpoint, Windows pipes, a closed Provider
- `test/pairing.test.ts`: pairing prompt with claims and peer, rejection, withdrawal, expiry, a throwing or rejecting handler, unpairing
- `test/permissions.test.ts`: the permission request, grants, revocation, validation of the grant choice
- `test/signing.test.ts` (in-memory backend): PSBT and message signing prompts, finalize and broadcast
- `test/events.test.ts`: `notify` for the five event types; invalid events
- `test/state.test.ts`: restore, corrupt and unknown snapshots, invalid configuration
- `test/local-client.ts`, `test/harness.ts`: a LOCAL Client for the tests and a Provider on a temporary endpoint

## Implementation

- `native/src/provider.rs`, `native/src/prompts.rs`
- `src/provider.ts`, `src/servers.ts` (`LocalServer`), `src/prompts.ts`, `src/index.ts`

## Acceptance criteria

- `input/requirements.md`, "Node.js Provider SDK", §2 and §4
