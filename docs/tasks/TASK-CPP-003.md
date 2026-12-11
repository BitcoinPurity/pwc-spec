# TASK-CPP-003: C++ wallet backends, signing prompts, events and state

Milestone: C++ SDK

## Goal

A host implements `WalletBackend` in C++; the Provider calls it through the callback table of the C interface. Signing prompts, `notify` and snapshots work from C++.

## Tests written first

- `ForwardingBackend` (tests): a C++ backend over `MemoryBackend` that records each method called and can be made to throw
- `CppBackendTest`: the read methods answer as with the in-memory backend; a `PwcError` becomes the request's error with its code, message, details and `retryable`; another exception gives `INTERNAL_ERROR`; a failing inventory reads as empty; records the library refuses count as no result; `notify` from inside a backend method; the backend is released with the Provider
- `SigningTest`, with the in-memory and the C++ backend: an approved payment is signed, finalized and broadcast, with the PSBT prompt's request computed from the PSBT; a message prompt with the exact message; rejected signatures
- `EventsTest`: `notify` of every event kind reaches the authorized Clients only; an invalid identifier or txid throws `std::invalid_argument`
- `StateTest`: a restored Provider keeps credentials, grants and its config; corrupt and unknown snapshots throw `StateError` of the right kind

## Implementation

- C crate: `backend.rs` (the callback table, `pwc_result_*`), records in both directions
- C++: the backend adapter, `Provider::notify`, `save_state`, `with_state`

## Acceptance criteria

- `input/requirements.md`, "C++ Provider SDK", §1 and §4
