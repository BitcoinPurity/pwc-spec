# TASK-NODE-003: JavaScript wallet backends

## Goal

A host implements `WalletBackend` in JavaScript, synchronously or with Promises, and the Provider answers as with the in-memory backend.

## Tests written first

- `test/forwarding-backend.ts`: a JavaScript backend over the in-memory one that records its calls, can fail, and can answer with Promises
- `test/js-backend.test.ts`: every read method answers as with the in-memory backend (synchronous and asynchronous); a `PwcError` keeps its code, message, details and `retryable`; `notify` from inside a backend method; other exceptions and invalid values give `INTERNAL_ERROR` and are printed; a failing inventory reads as empty; `wallet` is optional
- `test/signing.test.ts` with the two JavaScript backends

## Implementation

- `native/src/backend.rs`: `JsBackend` and `BackendReply`
- `src/backend.ts`: `WalletBackend` and the dispatcher

## Acceptance criteria

- `input/requirements.md`, "Node.js Provider SDK", §2 and §4
