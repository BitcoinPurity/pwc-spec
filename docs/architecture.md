# Architecture: pwc-provider and pwc-provider-java

## 1. Modules

```text
pwc-provider/
├── Cargo.toml
├── src/
│   ├── lib.rs          module declarations
│   ├── main.rs         demo binary: arguments, approval modes, startup
│   ├── error.rs        ErrorCode (36 codes) and PwcError
│   ├── types.rs        semantic types (validated when parsed), shared wire types, fee formula
│   ├── methods.rs      method registry and parameter structures
│   ├── backend.rs      WalletBackend trait and its data types
│   ├── memory.rs       MemoryBackend: simulated wallets and chains
│   ├── balance.rs      balance computation (Core §4.3)
│   ├── psbt.rs         raw PSBT key-value parsing, combine, finalize, signing status, size estimates
│   ├── message.rs      BIP-322 simple and legacy message signatures
│   ├── prompt.rs       approval request types
│   ├── provider/
│   │   ├── mod.rs      Provider, Config, state, order of checks, events, save and load
│   │   ├── grants.rs   grant coverage and narrowing
│   │   ├── operations.rs Operation states, idempotency records, reservations
│   │   └── handlers.rs check 10 of each method
│   ├── local.rs        LOCAL transport: frames, JSON-RPC, handshake, generic over the stream
│   ├── local/
│   │   ├── unix.rs     endpoint directory and AF_UNIX socket, peer check through SO_PEERCRED
│   │   └── windows.rs  named pipe with first-instance flag and DACL, peer check through the process token
│   ├── remote.rs       REMOTE transport: pairing URI, events, replay protection, parts, remote.* methods
│   └── remote/
│       └── delegate.rs the delegated sessions of a delegator pairing
├── examples/
│   └── remote_peer.rs  the relay and the REMOTE Client of the tests as a program
└── tests/              integration tests over the Unix socket, and over a relay inside the tests
```

## 2. Layers

```text
Host wallet / demo binary
   │  Prompt channel (approval)   save_state / with_state   notify(BackendEvent)
   ▼
local.rs ──frames, handshake──► Provider (order of checks, grants, Operations, idempotency, reservations, events)
remote.rs ─events, pairing────►    │
   │                               ▼
   ▼                         WalletBackend trait ◄── MemoryBackend
pwc-relay ──WebSocket──► relays
```

- **local.rs** handles only the transport: endpoint, peer user, frames, the JSON-RPC envelope, the `local.*` methods and time limits. The `Endpoint` keeps the `provider_id` it was bound with and gives it to each connection for `local.hello`. After authentication it passes Core methods to `Provider::handle`.
- **remote.rs** handles the REMOTE transport. `Remote::pair` parses the URI, asks the User, sends `remote.paired` and registers the Client. Each pairing then runs as one task: it verifies, decrypts and deduplicates incoming events, puts parts together, answers the `remote.*` methods itself and passes Core methods to `Provider::handle`; responses and events of its session go out encrypted and signed, split when large. The JSON-RPC parsing and error envelope are those of `local.rs`.
- **pwc-relay** keeps one WebSocket to one relay for one pairing. It publishes that pairing's events and, on a relay the Provider listens on, subscribes for kind 27180 events to the pairing's key. It verifies nothing; `remote.rs` does. It tells `remote.rs` when the relay has the subscription (`EOSE`) and when it accepted an event (`OK` true), which `Remote::pair` waits for, and it keeps the last events until the relay answered them, so that a connection is not closed over an event the relay has not handled. `remote.rs` signs an event once for all relays and gives each connection the payload too, with a flag that the connections share and set when a relay accepted the event; a connection that sends an event more than 30 seconds late drops it when the flag is set and signs it again otherwise. It sends one event at a time, the next after the relay's answer to the one before or after 2 seconds. When the relay refuses an event as rate-limited, the connection takes nothing from its queue for 30 seconds, then sends the refused events again one at a time, and only then the queued ones; a second refusal doubles the pause and a third gives the event up.
- **Provider** is transport-independent and owns the Core semantics: order of checks, grants, the Operation state machine, idempotency, reservations, pagination cursors, event fan-out and the approval flow.
- **WalletBackend** owns wallet data and keys: wallet and account inventory, balances, addresses, UTXOs, history, output ownership, coin selection and PSBT construction, signing, broadcast and message signing.

## 3. Order of checks

`Provider::handle(session, method, params)` follows Core §8 exactly:

| Step | Check | On failure |
|---|---|---|
| 1 | Authenticated (ensured by local.rs) | `UNAUTHENTICATED` |
| 2 | Request quota (not implemented) | — |
| 3 | Method in the registry | `UNSUPPORTED_METHOD` |
| 4 | Parameter syntax; size limits | `INVALID_ARGUMENT`; `PAYLOAD_TOO_LARGE` |
| 5 | Idempotency record: an exact retry gets the original response | `IDEMPOTENCY_CONFLICT` |
| 6 | An active grant holds the scope | `PERMISSION_REVOKED` / `PERMISSION_REQUIRED` |
| 7 | The wallet or account exists and a grant covers it | `WALLET_NOT_FOUND` / `ACCOUNT_NOT_FOUND`, fixed content |
| 8 | Wallet state | `WALLET_LOCKED` / `STATE_UNAVAILABLE` |
| 9 | Unfinished Operations; approval prompt rate | `RATE_LIMITED` |
| 10 | Method-specific checks, including grant constraints | the method's codes |

A successful request writes its idempotency record. A request that fails with a direct error writes none.

## 4. Approval

`Provider::new` returns `(Arc<Provider>, PromptReceiver)`. When the User must decide, the Provider sends a `Prompt` on the channel; each `Prompt` carries a oneshot reply:

| Prompt | Reply |
|---|---|
| `Pairing` | `bool` |
| `RemotePairing` | `bool` |
| `Permissions` | `Option<GrantChoice>`; `None` refuses |
| `SignPsbt` | `bool` |
| `SignMessage` | `bool` |

- A host that drops the reply refuses the request.
- `RemotePairing` comes from `Remote::pair`, which waits for the reply or `pairing_timeout`; dropping that call withdraws the prompt.
- The Provider withdraws a prompt by dropping its receiving end (connection closed, canceled, expired, grant revoked). The host can observe this with `reply.is_closed()`.
- The Provider narrows the User's grant choice: scopes are intersected with the request, expiry and constraints are never looser than requested, and resources never exceed those requested when the request listed any.

Each Operation awaiting approval has a task that waits for the first of: the User's reply, expiry, a cancellation signal. After approval the request is authorized again, and the wallet state checked, before anything is signed.

## 5. State and concurrency

- All mutable Provider state lives in one state lock, `Mutex<Inner>`. It is held only while state is read or changed: every backend call is made through `MutexGuard::unlocked`, which releases it for the duration of the call.
- A second lock, the backend lock, serializes backend calls, so backend methods never run concurrently. A Core request, an approval decision and the event thread hold it from start to end; it is always taken before the state lock. Requests that call the backend are therefore serialized, so requests competing for the same UTXO cannot race (Core §9.3).
- The handshake, pairing, `local.unpair`, prompt answers, Operation expiry and the host's calls take only the state lock, so a waiting backend call never holds them up.
- `local.rs` runs each Core request with `spawn_blocking`, and approval decisions run the same way, so a request waiting for the backend lock does not occupy an asynchronous worker. A panic in a request ends its blocking task; the connection answers `INTERNAL_ERROR`.
- `notify` and revocation queue a job for the event thread, a plain thread started with the Provider that ends when the Provider is dropped. It handles jobs in order under the backend lock: a backend event is delivered to authorized Clients; a re-evaluation fails the unfinished Operations a revoked or expired grant authorized (Core §7 step 6). `notify` therefore never waits, and a backend method may call it.
- The locks are those of `parking_lot`, which a panic does not poison.
- Each connection has a bounded output channel and a writer task. Responses use `send().await`; events use `try_send`, and a full channel closes that connection (LOCAL §8).
- A pending pairing prompt runs in its own task, which the connection aborts when it closes; aborting drops the reply's receiver and so withdraws the prompt.
- A REMOTE pairing is a session like a LOCAL connection: an output channel the Provider sends events into, and a kill signal that `unpair_client` raises. Its task owns the session and removes it when it ends. Its requests run with `spawn_blocking` in a `JoinSet`, at most 16 at a time; a full output channel drops the event instead of ending the pairing.
- Dropping the `Remote` aborts the pairing tasks. Each relay task then sees its channel closed, closes its WebSocket and ends.

## 6. State snapshot

The persistent part of the state serializes to a JSON snapshot:

```text
Snapshot { version: 1, cursor_key, clients, grants, operations, idempotency, reservations }
```

A Client of a REMOTE pairing also has `remote` (the Client's transport key and relays) and a record with the pairing's transport private key, its `session_id` and the Provider's relays. These fields are absent for LOCAL Clients, so the version stays 1 and older snapshots load.

Not included: live sessions, rate-limit counters and waiting tasks. All times are UTC timestamps and compare normally after loading.

## 7. Dependencies

| Crate | Use |
|---|---|
| tokio | Unix sockets, timers, channels, signals |
| parking_lot | The state and backend locks |
| serde, serde_json | Wire format and snapshot |
| bitcoin 0.32 | Addresses, transactions, PSBT, sighash, secp256k1, HMAC/SHA-256, legacy message signatures |
| miniscript 13 | `psbt.finalize` only |
| base64 | Canonical padded base64 |
| getrandom | Randomness for secrets, nonces and identifiers |
| time | RFC 3339 timestamps |
| libc | `geteuid` |
| nostr 0.45 | REMOTE: events, Schnorr signatures, NIP-44 version 2, NIP-42 authentication events. It brings secp256k1 0.30 next to the 0.29 of bitcoin |
| tokio-tungstenite 0.30, futures-util | REMOTE: WebSocket connections to relays |
| pwc-loopback-relay | The demo binary's loopback relay (`--loopback-relay`) |
| rustls 0.23 (ring), webpki-roots | REMOTE: TLS to relays, with the Mozilla root certificates |
| percent-encoding | REMOTE: the pairing URI |
| jsonschema, tempfile (tests only) | Validating output against the strict schema; temporary endpoint directories |

## 8. Java Provider SDK

### 8.1 Modules

```text
pwc-provider-java/
├── settings.gradle.kts, build.gradle.kts, gradlew   Gradle 9.1.0
├── native/                    Rust cdylib pwc-provider-jni (path dependency on ../../pwc-provider)
│   └── src/
│       ├── lib.rs             JNI_OnLoad, the shared runtime, error and panic mapping, Config
│       ├── convert.rs         Java values to Rust values and back; the class cache
│       ├── records.rs         backend records in both directions
│       ├── provider.rs        native methods of Provider, LocalServer, RemoteServer and Prompt
│       ├── memory.rs          native methods of MemoryBackend
│       ├── backend.rs         JavaBackend: WalletBackend over a Java object
│       └── prompts.rs         the prompt thread and reply handles
└── src/main/java/org/bitcoinpurity/pwc/provider/
    ├── Native.java            every native method; loads the library from the jar
    ├── NativeHandle.java      owns a native pointer; frees it on close or by a Cleaner
    ├── Provider.java, Config.java, Limits.java, RateLimit.java, LocalServer.java, RemoteServer.java
    ├── Prompt.java and its five subclasses, PromptHandler.java, request records
    ├── WalletBackend.java, MemoryBackend.java, backend records and enums, BackendEvent.java
    ├── ErrorCode.java, PwcException.java, StateException.java, EndpointException.java, RemoteException.java
    └── demo/Main.java         demo program
```

### 8.2 Layers

```text
Java host wallet
   │ Provider, the servers, MemoryBackend       ▲ PromptHandler.onPrompt     ▲ WalletBackend calls
   ▼                                            │                            │
Native.java ──JNI──► pwc-provider-jni ──────────┴── prompt thread            JavaBackend
                          │                                                  ▲
                          ▼                                                  │
                     pwc-provider: Provider, local::serve, remote::start ────┘ (or MemoryBackend directly)
```

- All native methods are static methods of `Native`. Java objects that own native memory hold a `NativeHandle`: a pointer to a `Box` on the Rust side, freed exactly once by `close()` or by a `Cleaner`.
- One multi-thread tokio runtime, created on first use, runs every server and connection. Each native call enters it.
- `Provider.create` with a `MemoryBackend` passes its `Arc<MemoryBackend>` to the Rust Provider. With any other backend it passes a `JavaBackend`, which holds a global reference to the Java object.
- `JavaBackend` attaches the calling tokio thread to the JVM as a daemon thread and runs each call inside a JNI local frame, so references do not accumulate on long-lived threads.
- A dedicated thread, attached as a daemon, receives from the `PromptReceiver` and calls the Java dispatcher with a `Prompt` object. The object holds a reply handle: a `Box` with the `oneshot::Sender`. Answering takes the sender out and sends; freeing the handle without an answer drops the sender, which refuses the prompt. `isWithdrawn` is `Sender::is_closed`.
- `LocalServer.start` calls `local::bind` and spawns `local::serve`. `close` aborts that task and waits until it has ended, so the socket file is gone when `close` returns.
- `RemoteServer.start` calls `remote::start` and keeps the `Remote` in an `Arc`. `pair` blocks its Java thread on the runtime until `Remote::pair` ends or the server is closed; the prompt reaches the handler on the prompt thread meanwhile. `close` drops the handle, which wakes the waiting calls of `pair`; the `Remote` is dropped when the last of them has returned.
- Rust panics never cross the boundary: each native function catches them and throws `IllegalStateException`.
- Classes are looked up through the class loader of `Native`, remembered at `JNI_OnLoad`, so that threads started by Rust find the SDK classes under any class loader.
- `Native` first calls `System.loadLibrary("pwc_provider_jni")`; when the library is not on `java.library.path` it extracts `native/<os>-<arch>/<library>` from the jar to a temporary file.
- On Windows `LocalServer.start(provider[, id])` binds the pipe through `local::bind_pipe`; the directory overloads throw `UnsupportedOperationException`.
- A Java backend must not call the Provider: its methods run while the Provider holds its lock (section 5).

### 8.3 Value mapping

| Rust | Java |
|---|---|
| `Id`, `Text`, `Network`, `Scope`, `Address` | `String`, validated with the Rust `Deserialize` rules when entering Rust |
| `Hash256`, `bitcoin::Txid` | `String`, lower-case hex in display order |
| `bitcoin::OutPoint`, `Reserved` | `OutPoint(String txid, int vout)`, `Set<OutPoint>` |
| `bitcoin::Script`, `Hex` of a script | `byte[]`; `OutputSummary.scriptPubKey` stays a hex `String` as in Rust |
| `bitcoin::TxOut`, `(ScriptBuf, u64)` | `TxOut(long valueSats, byte[] scriptPubKey)` |
| `bitcoin::Transaction` | `byte[]` (consensus serialization) |
| `bitcoin::Psbt` | `byte[]` (BIP-174 serialization) |
| `Sats`, `SignedSats`, `u64` | `long` |
| `u32` | `int`; a negative value is refused when entering Rust |
| `Timestamp` | `Instant`, millisecond precision |
| `Option<T>` field | nullable field; `Option<T>` return value of a backend method: `Optional<T>` / `OptionalLong` |
| `&'static str` values | enums: `SyncState`, `AddressRole`, `AddressState`, `UtxoRestriction`, `TransactionStatus`; `AccountInfo.methods` are method names looked up in the Rust method registry, unknown names are dropped |
| `Vec<Value>` of `Provider::grants` | `List<Grant>` |
| `PwcError` | `PwcException` |
| `sign_psbt(&mut Psbt, ..) -> Vec<u32>` | `SignedPsbt signPsbt(String, byte[], List<Integer>)`; the returned PSBT replaces the input |

### 8.4 Dependencies

| Component | Use |
|---|---|
| `jni` 0.21.1 | JNI functions and calls into the JVM |
| `pwc-provider`, tokio, bitcoin, serde_json, time | As in section 7 |
| JUnit 5, Jackson (tests only) | Tests and the test LOCAL Client |
| `remote_peer` of `pwc-provider/` (tests only) | The relay and the REMOTE Client the tests pair with; Gradle builds it with cargo before the tests |

### 8.5 Build and distribution

- `./gradlew build` builds this platform's library with cargo and, for the tests, `remote_peer` of `pwc-provider/`. `-PnativeLibs=<dir>` instead takes prebuilt libraries laid out as `<os>-<arch>/<library>`.
- CI (`.github/workflows/ci.yml`):
  - The `java-sdk` matrix runs `ci/build.sh <platform>` on the four platforms. Each job builds, tests and uploads its library with `actions/upload-artifact`; run steps get no Buildkite agent token, so `buildkite-agent` cannot be called from them.
  - `java-sdk-jar` downloads the four libraries and runs `ci/assemble.sh`, which checks that the jar has `module-info.class` and all four libraries.
  - `java-sdk-publish` runs only on a tag `pwc-provider-java-v<version>`, after `java-sdk-jar`, and publishes the libraries downloaded from `java-sdk`, a job it therefore also lists in `needs`, with `ci/assemble.sh --publish <tag>`, using the `PWC_PACKAGES_TOKEN` secret. It is a job of its own because the runner resolves every secret a job references before the job starts.
- `provider-windows` runs the Rust tests on Windows, where they run over the named pipe.
- Jobs on one Buildkite agent share the home directory, so every Rust job outside Windows sets its own `CARGO_HOME` under the job's workspace before installing the toolchain; the toolchains in `~/.rustup` stay shared.

# PWC Client (Rust)

## 1. Modules

```text
pwc-client/
├── Cargo.toml
├── src/
│   ├── lib.rs          module declarations and re-exports
│   ├── error.rs        ErrorCode, PwcError, Error
│   ├── types.rs        Core wire types, method parameters and results
│   ├── local.rs        LOCAL transport: endpoint directory, discovery, frames, JSON-RPC, handshake
│   ├── remote.rs       REMOTE transport: invitation, SAS, pinned Provider, JSON-RPC, relay changes, unpairing
│   ├── remote/wire.rs  parts, and the checks on received events: signature, recipient, time window, replay
│   ├── remote/store.rs RemotePairingStore: one encrypted pairing per directory
│   ├── client.rs       Client: raw request, typed Core methods, helpers
│   └── credential.rs   Credential, CredentialStore, FileCredentialStore
└── tests/              integration tests over Unix sockets and over a relay inside the tests
```

## 2. Layers

```text
Application / future language SDK
   │  typed methods, helpers            CredentialStore (implemented by the host)
   ▼
client.rs ──request(method, params)──┬► local.rs (Connection) ──frames──► Provider
                                     └► remote.rs (RemoteLink) ──events──► pwc-relay ──► relays ──► Provider
```

- **local.rs** owns the LOCAL transport: the directory check, the socket, frames, the JSON-RPC envelope, `local.hello`, `local.pair`, `local.authenticate` and the proofs.
- **remote.rs** owns the REMOTE transport: the invitation and its URI, the SAS, encryption and signatures, the JSON-RPC envelope, the request time limit, relay changes and unpairing. **remote/wire.rs** splits and reassembles messages and checks received events; **remote/store.rs** keeps a pairing. The WebSocket connections are those of the crate `pwc-relay/`, shared with the Provider.
- **client.rs** owns everything above `request`: serialization of parameters, parsing of results, and the helpers. It does not know about sockets or relays.

`Client` holds its connection as a private enumeration `Transport { Local, Remote }`; `request`, `subscribe_events`, `close` and `unpair` match on it, and nothing else in `client.rs` depends on the transport.

## 3a. REMOTE link

- **Invitation.** `RemotePairing::start` opens the connections on the Client's relays and returns once one has the subscription (30 seconds at most). A task reads the events until the first acceptable `remote.paired` or `remote.pairingRejected`; dropping the invitation aborts it. The confirmation hands the connections, the key and the memory of event ids to the `RemoteLink`.
- **Reader task.** One per `RemoteLink`. It drops events that are not from the pinned Provider key or fail REMOTE §5.5, decrypts, reassembles parts, and dispatches: a response to the waiting request by its `id`, `pwc.event` to a broadcast channel of 256 events, `remote.relaysChanged` to new publishing connections. After each accepted event a kept pairing is saved, with the ids seen, so that a restored Client also drops replays.
- **Requests.** Each request has a new random `id` of 32 hexadecimal characters, so that a late response to a request of an earlier run is not taken for a new one. The request is published to every relay of the Provider and waits 30 seconds for the response; a message over 8192 bytes is sent as parts of at most 6000 bytes.
- **Relay changes.** `remote_update_relays` opens and subscribes on the new relays first and saves them as pending, so that a pairing restored after a crash listens on both; the old connections are replaced when the Provider acknowledges.
- **Pairing store.** The record holds the transport key, the pinned Provider key, the fields of `remote.paired`, the relays and the ids seen. It is encrypted with AES-256-GCM, written to a temporary file and renamed through a locked directory descriptor, and refused when the directory or file is not private to the user.

## 3. Connection

- A connection has one reader task. It reads frames, hands each response to the waiting request through a oneshot channel keyed by `id`, and sends each `pwc.event` notification into a broadcast channel of capacity 256.
- Writes go through a mutex around the socket's write half, one frame at a time.
- When the socket closes or a frame cannot be parsed, the reader task ends and every waiting request gets `ConnectionClosed`.
- `id` values are integers counted per connection, so an outstanding `id` is never reused.

## 4. Foreign-function readiness

The public interface keeps to these rules so that a later binding crate needs no adapter logic:

| Rule | Reason |
|---|---|
| `Client` is a cheap-to-clone handle; every method takes `&self` | Maps to a foreign object |
| No lifetimes, generics or borrowed return values in public signatures | Binding generators cannot express them |
| Data types are records and enumerations with public fields | Map to foreign records |
| One `Error` enumeration | Maps to one foreign exception type |
| Events are pulled with `EventStream::next` | No callback crosses the boundary |
| `CredentialStore` is the only interface the host implements | Maps to a foreign trait backed by the platform's credential store |
| A REMOTE pairing is a sequence of objects (invitation, comparison) whose steps are methods | No callback crosses the boundary to show the URI or the SAS |

`serde_json::Value` appears in `request`, `Operation::result` and `PwcEvent::payload`; a binding passes it as JSON text.

## 5. Types

- Amounts and fee rates are integers in Rust (`u64`, `i64`) and canonical decimal strings on the wire. Parsing rejects non-canonical forms and values above 2100000000000000 (fee rates: 1000000000).
- Timestamps, hashes, hex, base64, addresses, identifiers and cursors stay strings in their wire form.
- Results accept unknown members (Core §3.1). Optional members are omitted, never `null`.
- Error codes outside Core §10 parse as `ErrorCode::Other`.

## 6. Dependencies

| Crate | Use |
|---|---|
| tokio | Unix sockets, tasks, channels, timers |
| serde, serde_json | Wire format |
| hmac, sha2 | Authentication proofs, compared in constant time |
| getrandom | Nonces, pairing codes, idempotency keys |
| libc | `geteuid` |
| pwc-relay | REMOTE: WebSocket connections to relays, relay lists, the SAS |
| nostr 0.45 (`nip44`), base64, percent-encoding | REMOTE: events, signatures, NIP-44 version 2; parts; the pairing URI |
| ring, rustix, zeroize | REMOTE pairing store: AES-256-GCM, file operations relative to a locked directory, clearing keys from memory |
| jsonschema, tempfile (tests only) | Validating frames against `pwc-schema/`; temporary endpoint directories |
| pwc-provider (tests only) | The Provider for the end-to-end tests |
| bitcoin, futures-util, tokio-tungstenite (tests only) | Needed by `pwc-provider/tests/common/remote.rs`, the relay of the Provider's tests, which the tests include by path |

# Python binding of the Client (pwc-client-ffi)

## 1. Layout

```text
pwc-client/
├── uniffi.toml         how JSON values and paths appear in each language
└── src/ffi.rs          feature `uniffi`: scaffolding, custom types, adapters

pwc-client-ffi/
├── Cargo.toml          cdylib; depends on pwc-client with the feature `uniffi`
├── README.md           how to build and generate
├── src/lib.rs          re-exports the scaffolding of pwc-client
├── src/bin/uniffi-bindgen.rs
└── tests/
    ├── python.rs       builds the bindings, starts a Provider over LOCAL and over a relay, runs the Python program
    └── test_bindings.py
```

## 2. Where the annotations are

The types and methods are annotated where they are defined, with `cfg_attr(feature = "uniffi", ...)`, so the binding cannot drift from the Rust interface and no type is declared twice. `pwc-client-ffi` only links the library into a C dynamic library and re-exports its scaffolding, which makes `pwc_client` the single generated module.

## 3. Adapters (`src/ffi.rs`)

The Rust interface was designed for this, so only what UniFFI cannot express directly is adapted:

| Rust interface | In the binding | Reason |
|---|---|---|
| `serde_json::Value` | Custom type over a string; `uniffi.toml` converts it with the language's JSON module | Not a UniFFI type |
| `PathBuf` in `Endpoint` | Custom type over a string | Not a UniFFI type |
| `discover(&Path)` | A function of the same name taking a string | Borrowed path |
| `Client::connect(&Endpoint, ...)`, `Client::pair(...)` | Constructors of the same names taking the record by value | Borrowed record |
| `Client::subscribe_events() -> EventStream` | Returns a shared handle | Objects cross the boundary as shared handles |
| `CredentialStore` with `&str` parameters | A trait of the same name with `String` parameters, wrapped to implement the Rust trait | Foreign implementations take owned values |
| `FileCredentialStore::new` | The function `file_credential_store`, returning a `CredentialStore` | So that it can be passed where a store is expected |
| `RemotePairing`, `RemoteConfirmation` | The objects `RemoteInvitation` and `RemoteComparison`, holding them until their step is taken | Their methods consume them; objects cross the boundary as shared handles |
| `RemotePairingStore::new(dir, &[u8; 32])` | A constructor taking a string and `bytes`; another length gives `Protocol` | Borrowed array |
| `Connection` | Not exposed | Its methods consume the connection |

## 4. Runtime

Asynchronous methods are exported with UniFFI's Tokio support: the library runs them on its own runtime and completes the foreign future, so the Python event loop is never blocked. Calls into a Python `CredentialStore` are synchronous and short.

## 5. Dependencies

| Crate | Use |
|---|---|
| uniffi 0.32 (`tokio`) | Optional dependency of `pwc-client` |
| uniffi 0.32 (`cli`) | The binding generator program in `pwc-client-ffi` |
| pwc-provider, tempfile, tokio (tests only) | The Provider for the Python test |
| base64, bitcoin, futures-util, getrandom, jsonschema, nostr, serde_json, tokio-tungstenite (tests only) | Needed by the relay of the Provider's tests, which the Python test includes by path |

# Web pages through a browser extension

Requirements: `input/requirements.md`, "Web pages through a browser extension over REMOTE".

```text
web page ──BROWSER page interface──► extension (pwc-client-js, delegator pairing)
                                        │ REMOTE events
                                        ▼
                    loopback relay (127.0.0.1) or public relays
                                        │
                                        ▼
            remote.rs: pairing task ──► delegated sessions ──► Provider::handle(delegated session, …)
```

## 1. Delegation in `pwc-provider` (milestone 1)

| Module | Change |
|---|---|
| `src/remote.rs` | The URI parameter `delegator`; `delegator: true` in `remote.paired`; `remote.openDelegate`, `remote.delegated` and `remote.closeDelegate` answered in the pairing task; the limits on unanswered requests |
| `src/remote/delegate.rs` | The open delegated sessions of one pairing: `delegate_id` to session, the limit on sessions, the parameters and origins of the three methods |
| `src/provider/mod.rs` | A delegated principal is a Client with a `delegation` record (delegator `client_id`, origin, `private`): looked up or created for the pair (delegator, origin), deleted with its grants for a private principal when its session ends, listed and revoked by the host, deleted with its delegator. The prompt rate of a delegated principal is counted for it and for its delegator. `remote.delegatedEvent` is built by `emit` for a delegated session |
| `src/prompt.rs` | `RemotePairingRequest.delegator`; `Requester.delegation` |
| `src/main.rs` | `--delegation` |

- A delegated session is a session like the pairing's own, with its own `session_id` and the delegated `client_id`. Its requests run in the pairing's `JoinSet`; its events go out as `remote.delegatedEvent` through the pairing's output channel, and it shares the pairing's kill signal. Ending it removes its session, so that its later requests give `UNAUTHENTICATED`; the pairing task forgets ended sessions when it next opens one, and closes its open ones when it stops.
- The pairing task answers `remote.delegated` with the inner request's response, as `local.rs` answers a Core method; the order of checks of Core §8 runs unchanged in the delegated session.
- Snapshot: the Client record gains an optional `delegation`; private principals are not written. The version stays 1, and a snapshot without the member loads.

## 2. `pwc-loopback-relay` (milestone 2)

```text
pwc-loopback-relay/
├── Cargo.toml
├── src/lib.rs      LoopbackRelay, LoopbackConfig: listener, handshake checks, connections, subscriptions, fan-out
└── tests/relay.rs  limits, handshakes, no storage, pairing end to end between pwc-client and pwc-provider
```

- `LoopbackRelay::start` binds `127.0.0.1:<port>` and spawns the accept task. Each connection is checked during the WebSocket handshake (`accept_hdr_async`): over the connection limit gives 503, an `Origin` that is `null` or an `http` or `https` origin gives 403.
- One task per connection reads its messages and writes what its bounded output channel holds. Subscriptions live in a map shared by the connections. A semaphore of `max_connections` permits, taken during the handshake, bounds the connections. An accepted `EVENT` is answered with `OK` and handed to every matching subscription at once, then dropped; a connection whose output channel is full does not get it. Nothing is written to disk.
- `close` and drop stop the accept task and close every connection.
- Dependencies: tokio, tokio-tungstenite 0.30 (server side, no TLS), futures-util, serde_json. Its tests take `pwc-client` and `pwc-provider` as development dependencies.
- `pwc-provider` depends on it for the demo binary's `--loopback-relay`. `tests/common/remote.rs` serves it as `Relay::start()`, so the tests of `pwc-provider`, `pwc-client` and `pwc-client-ffi`, which include that file, take it too, the last two as a development dependency. `Relay::recording()`, the relay of the tests that keeps what it accepted, serves the tests that look at a relay's events or close its connections; the slow, refusing, rate-limiting and NIP-42 relays stay.

## 3. Java Provider SDK 0.4.0 (milestone 3)

- `native/src/lib.rs`: the delegation member of `Config`; `native/src/provider.rs`: `delegator` of `PairedClient`, `delegatedPrincipals`, `revokeDelegated`; `native/src/prompts.rs`: `delegator` of the REMOTE pairing prompt, an extra argument of its constructor only, and `delegation` of the requester; a new `native/src/loopback.rs` for `LoopbackRelay`, which keeps the Rust `LoopbackRelay` behind its handle and runs `start` and `close` on the library's runtime. The JNI crate depends on `pwc-loopback-relay`.
- Java: `Delegation`, `DelegatedPrincipal` and `LoopbackRelay` are new; `Config`, `RemotePairingPrompt`, `Requester`, `PairedClient`, `Provider` and `RemoteException` gain members. A taken port is an `EndpointException` of kind `IO` with an empty path.
- `pwc-provider/examples/remote_peer.rs`: `--delegator`, for the Java tests.

## 4. `pwc-client-js` (milestone 4)

```text
pwc-client-js/
├── package.json     private; the cryptography packages of decision P-4; typescript as the only development dependency
├── tsconfig.json    libraries ES2022 and WebWorker; no DOM, no Node.js types
├── src/
│   ├── index.ts      exports
│   ├── storage.ts    the Storage interface and the records kept in it
│   ├── crypto.ts     keys, BIP-340 signatures, event ids, NIP-44 version 2, SAS
│   ├── uri.ts        pairing URI, relay URL check
│   ├── wire.ts       events, parts, checks of received events, the memory of event ids
│   ├── relay.ts      one WebSocket per pairing and relay: reconnection, NIP-42, one event at a time, pauses
│   ├── invitation.ts invitation, answer, SAS, confirmation
│   ├── pairing.ts    requests, Core methods, remote.* methods, events, delegated sessions
│   └── errors.ts     PwcError and the library's own errors
├── examples/
│   └── guide.ts      the example of PWC-CLIENT-GUIDE-001 §5.2: pairing once, a delegated session per document
└── test/            node:test: vectors, a scripted Provider, end to end against the Rust demo binary
    ├── vectors/      the official NIP-44 version 2 vectors; an event signed by pwc-provider
    ├── fake-socket.ts a WebSocket whose relay side a test scripts
    ├── scripted.ts   relays and a Provider scripted in the tests, a storage in memory
    └── demo.ts       the Rust demo binary with its loopback relay, for the end-to-end tests and the guide's example
```

- Records in `Storage`: `pwc/index` lists the invitations and pairings; `pwc/invitation/<key>` and `pwc/pairing/<key>`, named by the Client's transport public key, hold one each. An invitation keeps the wallet's answer once it arrived, so that a restart shows the same SAS; a pairing keeps the fields of `remote.paired`, its relays, a relay change not yet acknowledged, the event ids of the last 600 seconds and the open delegated sessions. Changes to one storage are made one at a time, so the index stays whole.

- Every state change goes to `Storage` first and takes effect outside afterwards, so that a process ended at any point resumes in a state the Provider agrees with. `resume(storage)` reads the records, opens the connections and continues.
- `pairing.ts` keeps the outstanding requests in memory only: after a restart the caller repeats them with the same `idempotency_key`.
- The sources and the examples compile with `tsc`; the tests run with `node --test`. The end-to-end tests and the test of the guide's example start the Rust demo binary on a free port of the loopback relay; the latter also checks that PWC-CLIENT-GUIDE-001 §5.2 quotes the example as it is.

# C++ Provider SDK (pwc-provider-cpp)

## 1. Modules

```text
pwc-provider-cpp/
├── CMakeLists.txt             builds the C crate with cargo, the C++ library, the demo program and the tests
├── include/
│   ├── pwc_provider.h         the C interface of pwc-provider-c
│   └── pwc/provider.hpp       the C++ interface
├── native/                    Rust cdylib pwc-provider-c (path dependencies on ../../pwc-provider, ../../pwc-loopback-relay)
│   └── src/
│       ├── lib.rs             the shared runtime, the last error, panic catching, Config
│       ├── ffi.rs             #[repr(C)] mirrors of the structures of pwc_provider.h
│       ├── convert.rs         reading C arguments; Arena, which owns the C views of Rust values
│       ├── records.rs         backend records and prompt values in both directions
│       ├── backend.rs         pwc_result_* and CBackend: WalletBackend over a table of C callbacks
│       ├── memory.rs          pwc_memory_*: the in-memory backend
│       ├── prompts.rs         the prompt thread and the answer handles
│       ├── provider.rs        pwc_provider_*, pwc_local_*, pwc_remote_server_*
│       └── loopback.rs        pwc_loopback_relay_*
├── src/                       the C++ library over the C interface
│   ├── convert.hpp/.cpp       C views to C++ values and back
│   ├── internal.hpp           CBackend and CPromptHandler: the callback tables that call C++ code
│   ├── backend.cpp            the backend callbacks
│   ├── prompts.cpp            Prompt and the prompt callback
│   ├── provider.cpp, servers.cpp, memory.cpp, errors.cpp
├── demo/main.cpp              demo program
├── cmake/                     the package configuration used by find_package, and the platform names of lib/
├── tests/                     GoogleTest tests; support/ has a LOCAL Client, a process runner and SHA-256/HMAC;
│                              package/ is a program built against an installed tree or the release package
└── ci/                        build.sh: the CI steps of one platform; package.sh: the release package
```

## 2. Layers

```text
C++ host wallet
   │ Provider, the servers, MemoryBackend     ▲ PromptHandler               ▲ WalletBackend calls
   ▼                                          │                             │
pwc::provider (C++) ──C ABI──► pwc-provider-c ┴── prompt thread              CBackend ──C callbacks──► C++ backend
                                   │                                         ▲
                                   ▼                                         │
                              pwc-provider: Provider, local::serve, remote::start ──┘ (or MemoryBackend directly)
```

- Every C function runs its body inside the shared multi-thread tokio runtime, created on first use, and inside `catch_unwind`: a Rust panic becomes `PWC_INTERNAL`. A failure is returned as a status and stored as the calling thread's last error, which `pwc_last_error` reads and the next call clears; the C++ layer turns it into an exception.
- Handles are `Box`es: `pwc_provider` holds an `Arc<Provider>`, `pwc_memory` an `Arc<MemoryBackend>`, `pwc_local_server` the `serve` task and the path, `pwc_remote_server` the `Remote` and a `watch` channel, `pwc_prompt` the reply sender. The C++ classes own one handle each and free it in their destructor; they are move-only.
- Values cross as C views that the receiver copies during the call: Rust builds them in an `Arena` that lives until the call returns; C++ builds them in a `Views` object that points into the C++ values. Results reach the caller through a callback called before the function returns.
- `Provider::create` with a `MemoryBackend` passes its handle, and the Rust Provider uses the `Arc<MemoryBackend>` without callbacks. Any other backend becomes a `pwc_backend` whose context owns a `std::shared_ptr<WalletBackend>`; `CBackend` on the Rust side calls it and puts its release callback in `Drop`, armed only once the Provider exists, so that a failed creation leaves the backend to the caller.
- A backend callback puts its result with a `pwc_result_*` function into the `pwc_result` the library passes; the result's type is checked against the method, and a value the library refuses is printed and counts as no result. The C++ callbacks catch every exception: a `PwcError` becomes `pwc_result_error`, any other is printed.
- A dedicated thread `pwc-prompts` receives from the `PromptReceiver` and calls the handler's `on_prompt` with a new `pwc_prompt` and the prompt's C view. Answering takes the sender out and sends; `pwc_prompt_free` without an answer drops it, which refuses the prompt. When the Provider is gone the thread calls the handler's `release`. The C++ handler wraps the handle in a `Prompt` subclass and passes a `std::shared_ptr`; the `Prompt` destructor frees the handle.
- `pwc_local_server_start` calls `local::bind`, or `local::bind_pipe` on Windows, and spawns `local::serve`. `pwc_local_server_close` aborts that task and waits until it has ended, so the socket file is gone when it returns.
- `pwc_remote_server_pair` blocks its thread on the runtime until `Remote::pair` ends or the `watch` channel changes. `pwc_remote_server_close` takes the `Remote` out and signals the channel; the `Remote` is dropped when the last waiting call has returned.
- `pwc_loopback_relay_start` and `_close` block on `LoopbackRelay::start` and `close`.

## 3. Value mapping

| Rust | C | C++ |
|---|---|---|
| `Id`, `Text`, `Network`, `Scope`, `Address` | `const char *`, validated with the Rust `Deserialize` rules when entering Rust | `std::string` |
| `Hash256`, `bitcoin::Txid` | `const char *`, lower-case hex in display order; `char[PWC_TXID_SIZE]` when returned | `std::string` |
| `bitcoin::OutPoint`, `Reserved` | `pwc_outpoint`, `pwc_outpoints` | `OutPoint`, `std::set<OutPoint>` |
| Scripts, transactions, PSBTs | `pwc_bytes` | `Bytes` (`std::vector<std::uint8_t>`) |
| A message to sign | `pwc_str` (may contain NUL) | `std::string` |
| `Timestamp` | `int64_t` Unix milliseconds | `Timestamp`, a `system_clock` time point in milliseconds |
| `Duration` | `uint64_t` milliseconds | `std::chrono::milliseconds` |
| `Option<T>` | `NULL`, or a `has_<name>` flag | `std::optional<T>` |
| Enumerations and `&'static str` values | `int32_t` constants in the order of the strict schema; any other value is refused | `enum class` with the same order |
| `Vec<Value>` of `Provider::grants` | `pwc_grant` | `Grant` |
| `PwcError` | `PWC_CORE_ERROR` with `pwc_error`, or `pwc_result_error` | `PwcError` |
| `BackendEvent` | `pwc_backend_event` | `std::variant` of five structs |

## 4. Dependencies

| Component | Use |
|---|---|
| `pwc-provider`, `pwc-loopback-relay`, tokio, bitcoin, serde, serde_json, time | The C crate |
| GoogleTest 1.17.0, nlohmann/json 3.12.0 (tests only) | Downloaded by CMake with a fixed SHA-256: tests and the test LOCAL Client |
| `remote_peer` of `pwc-provider/` (tests only) | The relay and REMOTE Client the tests pair with; CMake builds it with cargo |
| python3 (tests only, macOS and Linux) | Runs `pwc-testkit/local_runner.py` against the demo program |

## 5. Build

- `cmake -S pwc-provider-cpp -B <build>` and `cmake --build <build>`: a custom target runs `cargo build --release --locked` with its target directory under `<build>`, then the C++ library links to the imported shared library. The environment variable `CARGO` overrides the `cargo` on `PATH`.
- The C library sets its soname on Linux and the install name `@rpath/libpwc_provider_c.dylib` on macOS (`native/build.rs`). On Windows the programs of the build get a copy of `pwc_provider_c.dll` next to them.
- Warnings are errors in the project's own build with GCC and Clang (`-Wall -Wextra -Wpedantic`); MSVC uses `/W4`.
- The CI job `cpp-sdk` runs `ci/build.sh` on the four platforms of the Java SDK, with a private `CARGO_HOME` outside Windows.

## 6. Release package

```text
pwc-provider-cpp-<version>/
├── include/                   pwc_provider.h, pwc/provider.hpp
├── src/                       the sources of the C++ library
├── lib/<platform>/            pwc_provider_c: libpwc_provider_c.so, libpwc_provider_c.dylib, or pwc_provider_c.dll and pwc_provider_c.dll.lib
├── cmake/                     pwc_provider_cppConfig.cmake, pwc_provider_cppConfigVersion.cmake, pwc_provider_cpp_platform.cmake
└── LICENSE
```

- `cmake --install` of the project's own build installs this layout with the library of the build platform; the platform names are those of the Java SDK, given by `cmake/pwc_provider_cpp_platform.cmake` from the target system, processor and pointer size.
- `pwc_provider_cppConfig.cmake` imports `lib/<platform>/` as the shared library `pwc_provider_c`, with `IMPORTED_SONAME` `@rpath/libpwc_provider_c.dylib` on macOS so that CMake gives the programs an rpath (also in the project's own build), and builds the static library `pwc_provider_cpp` from `src/` with the host's compiler, aliased `pwc::provider`. The version file accepts requests of the same minor version, whatever the pointer size.
- `ci/build.sh` installs into `build/stage/`, which `cpp-sdk` uploads as the artifact `pwc-provider-cpp-<platform>`. `ci/package.sh`, in `cpp-sdk-package`, takes the four trees from `build/stages/<platform>/`, checks the libraries of each platform, writes `build/package/pwc-provider-cpp-<version>.zip` with `cmake -E tar`, extracts it and runs `tests/package/check.cmake` against it. With `--release <tag>`, in `cpp-sdk-release`, it also checks the tag and uploads the zip through the GitHub REST API to the release of the tag, created if missing. That job alone references the secret `PWC_RELEASE_TOKEN`, as `java-sdk-publish` does `PWC_PACKAGES_TOKEN`.
