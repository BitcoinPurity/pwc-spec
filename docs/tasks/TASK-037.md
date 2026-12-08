# TASK-037: Loopback relay in the demo binary, the tests and `remote_peer`

Milestone: M32

## Goal

The demo binary serves Clients on the same computer through a loopback relay, and the tests use the loopback relay in place of their own plain relay.

## Tests written first

- `pwc-provider/tests/remote_demo.rs`:
  - `--loopback-relay-port 0 --delegation` pairs a delegator and answers a delegated request through the relay
  - without `--loopback-relay` the process has no TCP or UDP listener; with it, only the relay's, on `127.0.0.1`
  - a taken port makes the demo binary report it and stop
- The tests of `pwc-provider`, `pwc-client` and `pwc-client-ffi` pass on the loopback relay

## Implementation

- `src/main.rs`: `--loopback-relay`, `--loopback-relay-port N`; REMOTE starts without `--relay` when the loopback relay runs
- `tests/common/remote.rs`: `Relay::start()` is a `LoopbackRelay`; the former plain relay stays as `Relay::recording()` for the tests that look at what a relay accepted or close its connections; the slow, refusing, rate-limiting and NIP-42 relays stay
- `examples/remote_peer.rs`: starts a `LoopbackRelay`, through `Relay::start()`, in place of its own relay
- The tests of `pwc-client` and `pwc-client-ffi`, which include `tests/common/remote.rs`, get the new development dependency
- `pwc-provider-java/build.gradle.kts`: the crate among the inputs of the cargo builds; `native/Cargo.lock` updated

## Acceptance criteria

- `input/requirements.md`, "Web pages through a browser extension over REMOTE", §2.3 and §5.3
