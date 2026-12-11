# TASK-CPP-004: REMOTE, delegation and the loopback relay from C++

Milestone: C++ SDK

## Goal

A C++ host serves REMOTE pairings, switches delegation on, manages delegated origins and runs a loopback relay.

## Tests written first

- `pwc-provider-cpp`, with `remote_peer` of `pwc-provider/` as a process:
  - `RemoteServerTest`: pairing with the SAS of the prompt, the Client served until it unpairs; a refused pairing; through a `LoopbackRelay` started from C++, a delegator pairing whose request has `delegator` set, a delegated permission request whose requester carries the origin and the delegator, `delegated_principals` and `revoke_delegated`; delegation off refuses a delegator without a prompt (`DelegationDisabled`); an ordinary pairing is not a delegator; invalid relays and URIs; `close` ends a pairing that waits for the User and withdraws its prompt
  - `LoopbackRelayTest`: `url()`, `close()` twice, a taken port throws `EndpointError` of kind `Io` with the port in its message

## Implementation

- C crate: the REMOTE server in `provider.rs`, `loopback.rs`
- C++: `RemoteServer`, `LoopbackRelay`

## Acceptance criteria

- `input/requirements.md`, "C++ Provider SDK", §1 and §4
