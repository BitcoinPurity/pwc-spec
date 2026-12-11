# TASK-CPP-002: Provider, LOCAL server, prompts and the in-memory backend from C++

Milestone: C++ SDK

## Goal

A C++ host creates a Provider on the in-memory backend, serves it over LOCAL, answers pairing and permission prompts, manages paired Clients and grants, and drives the simulation.

## Tests written first

- A test LOCAL Client in C++ (`tests/support/`): Unix socket or Windows pipe, JSON-RPC lines, HMAC-SHA256 proofs, events kept aside
- `LocalServerTest`: directory and socket permissions, the socket removed by `close`, `UNSAFE_DIRECTORY`, `PATH_TOO_LONG`, `ALREADY_RUNNING`, a stale socket replaced, the default directory, the default endpoint of the platform and the `provider_id` of `local.hello`, the Windows pipe
- `PairingTest`: the pairing prompt's claims and peer, approve and reject, a second answer throws, withdrawal when the connection closes, expiry, a throwing handler refuses, a dropped prompt is refused, an answer from another thread, `paired_clients`, `unpair_client`
- `PermissionsTest`: the permission prompt's request, `grant` creates a grant, `grants`, `revoke_grant`, rejection, an invalid grant choice throws `std::invalid_argument`
- `MemoryBackendTest`: inventory, balances, addresses, UTXOs, transactions, every simulation control, PSBTs, messages and broadcast, Core errors as `PwcError`, an unknown identifier throws

## Implementation

- C crate: `provider.rs` (the Provider and the LOCAL server), `prompts.rs`, `memory.rs`, `convert.rs`, `records.rs`
- C++: `Provider`, `LocalServer`, `Prompt` and its subclasses, `MemoryBackend`

## Acceptance criteria

- `input/requirements.md`, "C++ Provider SDK", §1 and §4
