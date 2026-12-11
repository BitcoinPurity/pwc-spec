# Task index

Requirements: `input/requirements.md`. Each task writes its failing tests first, then the implementation.

| Task | Title | Milestone | Tests covered | Status |
|---|---|---|---|---|
| [TASK-001](TASK-001.md) | Project scaffold and schema validation helper | M0 | — | Done |
| [TASK-002](TASK-002.md) | Error codes, semantic types, fee formula and authentication proofs | M1 | C-22, C-23, C-26, C-29, L-12 | Done |
| [TASK-003](TASK-003.md) | LOCAL transport and handshake | M2 | L-01, L-03 to L-11, L-14 to L-17, L-25 to L-28 | Done |
| [TASK-004](TASK-004.md) | Sessions, grants, Operations, idempotency and the order of checks | M3 | C-01, C-05, C-18, C-20, C-31, C-33, C-37, C-50, C-51, C-52, C-56, C-62, L-18, L-19, L-20, L-23 | Done |
| [TASK-005](TASK-005.md) | Backend trait and read methods | M4 | C-02, C-16, C-17, C-24, C-25, C-34, C-35, C-36, C-38, C-57, C-58 | Done |
| [TASK-006](TASK-006.md) | psbt.combine and psbt.finalize | M5 | C-11 to C-14, C-30, C-40, C-55 | Done |
| [TASK-007](TASK-007.md) | psbt.create, reservations and broadcast | M6 | C-15, C-19, C-39, C-44, C-46 to C-49, C-54, C-64 | Done |
| [TASK-008](TASK-008.md) | psbt.sign and message signing | M7 | C-03, C-04, C-06 to C-10, C-32, C-41 to C-43, C-45, C-59 to C-61, C-63 | Done |
| [TASK-009](TASK-009.md) | Event push | M8 | C-27, C-53, L-21, L-22 | Done |
| [TASK-010](TASK-010.md) | State save and load | M9 | Core §8.5, §9.3; LOCAL §5.5 | Done |

Test files are in `pwc-provider/tests/`. C-15 and C-54 (an accepted and a repeated broadcast) need a signed transaction and are checked by the end-to-end test in `core_sign.rs`.

Not applicable: C-21 (no external signer), L-13 (a Client-side test), L-29 to L-34 (delegation over LOCAL, removed in LOCAL v0.2.0; `core_access.rs` checks that its methods are unknown). L-02 needs a second operating-system user and remains a manual test. L-24 is covered on Windows by `tests/windows_pipe.rs` (TASK-018), except a pipe created by another user, which needs a second user and remains manual.

## Java Provider SDK

Requirements: `input/requirements.md` §5. Tests are JUnit 5 tests in `pwc-provider-java/src/test/java/`; `ForwardingBackend` is a Java backend over the in-memory one, and `DemoRunnerTest` runs `pwc-testkit/local_runner.py` against the Java demo program.

| Task | Title | Milestone | Status |
|---|---|---|---|
| [TASK-011](TASK-011.md) | Java SDK scaffold and native library loading | M10 | Done |
| [TASK-012](TASK-012.md) | Provider, LOCAL server and pairing prompts from Java | M11 | Done |
| [TASK-013](TASK-013.md) | In-memory backend and permission prompts | M12 | Done |
| [TASK-014](TASK-014.md) | Java wallet backends | M13 | Done |
| [TASK-015](TASK-015.md) | Signing prompts and events | M14 | Done |
| [TASK-016](TASK-016.md) | State, demo program and CI | M15 | Done |

## Java Provider SDK 0.2

Requirements: `input/requirements.md` §6.

| Task | Title | Milestone | Status |
|---|---|---|---|
| [TASK-017](TASK-017.md) | MIT license for all code | M16 | Done |
| [TASK-018](TASK-018.md) | Windows named pipe endpoint | M17 | Done |
| [TASK-019](TASK-019.md) | Java interface without bitcoinj | M18 | Done |
| [TASK-020](TASK-020.md) | Native loading, JPMS module and Windows in the Java SDK | M19 | Done |
| [TASK-021](TASK-021.md) | Four-platform jar, publishing and CI | M20 | Done |

## Java Provider SDK 0.2.1

Requirements: `input/requirements.md` §7 and §8.

| Task | Title | Milestone | Status |
|---|---|---|---|
| [TASK-022](TASK-022.md) | `local.hello` reports the endpoint's `provider_id` | M21 | Done |
| [TASK-023](TASK-023.md) | Backend calls without the state lock | M21 | Done |

## REMOTE transport and Java Provider SDK 0.3.0

Requirements: `input/requirements.md` §9. The Rust tests use a relay and a REMOTE Client inside the tests (`pwc-provider/tests/common/remote.rs`); the Java tests run them as the program `remote_peer`.

| Task | Title | Milestone | Tests covered | Status |
|---|---|---|---|---|
| [TASK-024](TASK-024.md) | REMOTE pairing, events and methods | M22 | R-03, R-05 to R-12, R-14, R-15, R-18 | Done |
| [TASK-025](TASK-025.md) | Relay connections, state and the demo | M23 | REMOTE §5.2, §7, §8 | Done |
| [TASK-026](TASK-026.md) | REMOTE in the Java Provider SDK 0.3.0 | M24 | — | Done |
| [TASK-027](TASK-027.md) | Relay answers: subscription before `remote.paired`, `OK` before closing | M25 | REMOTE §4.3, §5.2 | Done |
| [TASK-028](TASK-028.md) | Events refused as rate-limited are sent again with backoff | M26 | REMOTE §5.2 | Done |
| [TASK-029](TASK-029.md) | A connection pauses when a relay limits it | M27 | REMOTE §5.2 | Done |
| [TASK-030](TASK-030.md) | A connection sends one event at a time | M28 | REMOTE §5.2 | Done |
| [TASK-031](TASK-031.md) | Events sent late are signed again | M29 | REMOTE §5.2, §5.5 | Done |

Not applicable: R-01, R-02, R-04, R-13, R-16 and R-17 are tests of the Client side; TASK-CLIENT-007 covers them.

## Web pages through a browser extension over REMOTE

Requirements: `input/requirements.md`, "Web pages through a browser extension over REMOTE". M30 is step 1, the specifications; milestones 1 to 5 of that section are M31 to M35, one pull request each. The tasks of milestone 4 are in the `pwc-client-js` part below.

| Task | Title | Milestone | Tests covered | Status |
|---|---|---|---|---|
| [TASK-032](TASK-032.md) | Specifications for delegation over REMOTE and loopback relays | M30 | — | Done |
| [TASK-033](TASK-033.md) | Remove the LOCAL delegation stubs | M31 | — | Done |
| [TASK-034](TASK-034.md) | Delegator pairing and delegated sessions | M31 | R-19 to R-25, R-27, R-30 to R-32; R-33 (Provider side) | Done |
| [TASK-035](TASK-035.md) | Delegated principals in the host interface and the saved state | M31 | R-20 (after a restart), R-28, R-29 | Done |
| [TASK-036](TASK-036.md) | Loopback relay crate | M32 | R-34 to R-38 | Done |
| [TASK-037](TASK-037.md) | Loopback relay in the demo binary, the tests and `remote_peer` | M32 | REMOTE §5.7 | Done |
| [TASK-038](TASK-038.md) | Delegation and the loopback relay in the Java Provider SDK 0.4.0 | M33 | — | Done |
| [TASK-039](TASK-039.md) | JavaScript in the Client guide, and the conformance counts | M35 | — | Done |

Not applicable here: R-26 is a test of the Client side (TASK-JS-004). B-01 to B-21 need a browser and an extension, which this repository does not contain.

# PWC Client (Rust)

| Task | Title | Tests covered | Status |
|---|---|---|---|
| [TASK-CLIENT-001](TASK-CLIENT-001.md) | Crate scaffold, errors and wire types | C-22, C-26 (amount types) | Done |
| [TASK-CLIENT-002](TASK-CLIENT-002.md) | LOCAL endpoints and authentication proofs | L-12; LOCAL §3.2, §3.5 (Client side) | Done |
| [TASK-CLIENT-003](TASK-CLIENT-003.md) | Connection, handshake and events | L-13; LOCAL §4, §5.2 to §5.4, §8 (Client side) | Done |
| [TASK-CLIENT-004](TASK-CLIENT-004.md) | Typed Core methods | Core §8 (all 24 methods) | Done |
| [TASK-CLIENT-005](TASK-CLIENT-005.md) | Helpers and the mock Provider | LOCAL §5.6, §5.7, §7; Client Guide §2 to §4 | Done |
| [TASK-CLIENT-006](TASK-CLIENT-006.md) | End-to-end tests against the Rust Provider, and CI | L-20; Client Guide §2, §3, §7, §8 | Done |
| [TASK-CLIENT-007](TASK-CLIENT-007.md) | REMOTE transport in the Client, and the pairing store | R-01, R-02, R-04, R-13, R-16, R-17 | Done |
| [TASK-CLIENT-008](TASK-CLIENT-008.md) | Core over REMOTE end to end against the Rust Provider | R-12; REMOTE §5.2, §6, §8 | Done |

Test files are in `pwc-client/tests/`. Client tasks are numbered `TASK-CLIENT-0xx`. Requirements of the REMOTE tasks: `input/requirements.md`, "REMOTE transport in the Client".

# Python binding of the Client (pwc-client-ffi)

| Task | Title | Status |
|---|---|---|
| [TASK-FFI-001](TASK-FFI-001.md) | UniFFI annotations and adapters in pwc-client | Done |
| [TASK-FFI-002](TASK-FFI-002.md) | pwc-client-ffi, the Python module and its test | Done |
| [TASK-FFI-003](TASK-FFI-003.md) | REMOTE from Python | Done |

The Python test is `pwc-client-ffi/tests/test_bindings.py`, run by `pwc-client-ffi/tests/python.rs`.

# PWC Client for JavaScript (pwc-client-js)

Requirements: `input/requirements.md`, "Web pages through a browser extension over REMOTE", §2.5. Milestone M34.

The tests are in `pwc-client-js/test/`. R-12 end to end: a request repeated with its `idempotency_key` after a restart from the storage gives the Operation of the first. The end-to-end tests need the demo binary built in `pwc-provider/target/debug/`.

| Task | Title | Tests covered | Status |
|---|---|---|---|
| [TASK-JS-001](TASK-JS-001.md) | Package scaffold, storage interface and cryptography | R-03; NIP-44 version 2 vectors | Done |
| [TASK-JS-002](TASK-JS-002.md) | Events, parts and relay connections | R-33 (Client side); REMOTE §5.2 to §5.6 (Client side) | Done |
| [TASK-JS-003](TASK-JS-003.md) | Invitation, pairing, requests, events and resume | R-01, R-02, R-04, R-13, R-16, R-17 | Done |
| [TASK-JS-004](TASK-JS-004.md) | Delegator operations, end to end against the Rust Provider, and CI | R-26; R-12 end to end | Done |

# Node.js Provider SDK (pwc-provider-node)

Requirements: `input/requirements.md`, "Node.js Provider SDK". Tests are `node:test` tests in `pwc-provider-node/test/`; `ForwardingBackend` is a JavaScript backend over the in-memory one, and `demo.test.ts` runs `pwc-testkit/local_runner.py` against the Node.js demo program.

| Task | Title | Status |
|---|---|---|
| [TASK-NODE-001](TASK-NODE-001.md) | Package scaffold, native library and in-memory backend | Done |
| [TASK-NODE-002](TASK-NODE-002.md) | Provider, LOCAL server, prompts, events and state | Done |
| [TASK-NODE-003](TASK-NODE-003.md) | JavaScript wallet backends | Done |
| [TASK-NODE-004](TASK-NODE-004.md) | REMOTE server, delegation and the loopback relay | Done |
| [TASK-NODE-005](TASK-NODE-005.md) | Demo program, package and CI | Done |

# React Native Provider SDK (pwc-provider-rn)

Requirements: `input/requirements.md`, "React Native Provider SDK". Tests are `node:test` tests in `pwc-provider-rn/test/`, run with `tsx` on Node.js over the `napi` bindings; the end-to-end tests pair `pwc-client-js` with the Provider through the loopback relay of `rust/examples/loopback_relay.rs`.

| Task | Title | Status |
|---|---|---|
| [TASK-RN-001](TASK-RN-001.md) | Package scaffold, binding crate and in-memory backend | To do |
| [TASK-RN-002](TASK-RN-002.md) | Provider, configuration, state and prompt delivery | To do |
| [TASK-RN-003](TASK-RN-003.md) | REMOTE server and the four prompt kinds | To do |
| [TASK-RN-004](TASK-RN-004.md) | TypeScript wallet backends and delegation | To do |
| [TASK-RN-005](TASK-RN-005.md) | Android and iOS libraries, the package and CI | To do |
