# TASK-037: Loopback relay in the demo binary, the tests and `remote_peer`

Milestone: M32

## Goal

The demo binary serves Clients on the same computer through a loopback relay, and the tests use the loopback relay in place of their own plain relay.

## Tests written first

- `pwc-provider/tests/demo_binary.rs`:
  - `--loopback-relay-port 0 --delegation` pairs a delegator and answers a delegated request through the relay
  - without `--loopback-relay` the process has no TCP or UDP listener; with it, only the relay's, on `127.0.0.1`
  - a taken port makes the demo binary report it and stop

## Implementation

- `src/main.rs`: `--loopback-relay`, `--loopback-relay-port N`; REMOTE starts without `--relay` when the loopback relay runs
- `tests/common/remote.rs`: the plain relay mode becomes a `LoopbackRelay`; the slow, refusing, rate-limiting and NIP-42 relays stay
- `examples/remote_peer.rs`: starts a `LoopbackRelay` in place of its own relay
- The tests of `pwc-client` and `pwc-client-ffi`, which include `tests/common/remote.rs`, get the new development dependency

## Acceptance criteria

- `input/requirements.md`, "Web pages through a browser extension over REMOTE", §2.3 and §5.3
