# TASK-RN-003: REMOTE server and the four prompt kinds

## Goal

A React Native host serves REMOTE Clients through relays, pairs them from a pairing URI with the SAS of the prompt, and answers permission, PSBT signing and message signing prompts.

## Tests written first

- `test/relay.ts`: the example `loopback_relay` as a process; `test/client.ts`: a `pwc-client-js` Client paired with the Provider
- `test/remote-server.test.ts`: pairing with the SAS until the Client unpairs, the provider identifier and name, a refused pairing, a prompt not answered in time, invalid relays and URIs, `close` during a pairing, a closed Provider, pairings and grants that survive a restart from the saved state
- `test/prompts.test.ts`: each of the four kinds with its properties and `toString()`; granting, narrowing and refusing permissions; approving and refusing a PSBT and a message; an invalid `GrantChoice`; a second answer; a withdrawn prompt; a handler that throws or whose Promise rejects; prompts delivered one at a time, in order; `close` of the Provider refuses the prompts that wait and ends the delivery; a prompt never answered is refused when it is garbage-collected (the tests run with `--expose-gc`)

## Implementation

- `rust/src/remote.rs`, `rust/src/prompts.rs`, `rust/examples/loopback_relay.rs`
- `src/remote.ts`, `src/prompts.ts`

## Acceptance criteria

- `input/requirements.md`, "React Native Provider SDK", §2 and §4
