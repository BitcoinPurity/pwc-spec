# Requirements: PWC Provider (Rust) and Java Provider SDK

This file is the single entry point for requirements. When a requirement changes, update this file first, then bring `docs/requirements/product-spec.md`, `docs/architecture.md`, `docs/api-contract.md` and `docs/tasks/` in line.

## 1. Goal

Implement the PWC server side, the Provider (wallet side), as specified in `specs/`:

- every one of the 24 methods of Core v0.2.1 (`specs/PWC-Core-v0.2.1-EN.md`);
- served over the LOCAL transport v0.1.0 (`specs/PWC-Transport-Local-v0.1.0-EN.md`): Unix socket, JSON-RPC 2.0, pairing, mutual HMAC-SHA256 authentication, event push.

The specifications define no HTTP interface. The LOCAL transport forbids any TCP or UDP listener.

## 2. Decisions

| Item | Decision |
|---|---|
| Language | Rust, a single crate in `pwc-provider/` |
| Methods | All Core methods, including `psbt.create`, `psbt.sign`, `psbt.combine`, `psbt.finalize`, `psbt.releaseReservation`, `transaction.broadcast`, `message.sign` and `message.verify` |
| Wallet backend | A backend trait; the first version ships an in-memory simulation and connects to no real node |
| Networks | `mainnet`, `signet`, `regtest`. Purity addresses use exactly the Bitcoin Core formats |
| Script types | `p2wpkh` (PSBT creation and signing), `p2pkh` (read methods and `legacy` message signing) |
| Message formats | `bip322-simple` (P2WPKH), `legacy` (P2PKH) |
| Persistence | The Provider writes no files. It offers library calls to save and load its state; the host wallet calls them and stores the snapshot |
| Event push | Implemented; `event_push` is advertised |
| User approval | Delivered to the host's UI through a channel. The demo binary can ask on the terminal or approve automatically |
| Method | Test first |

## 3. Out of scope

- Delegated principals (LOCAL §5.8): `local.openDelegate`, `local.delegated` and `local.closeDelegate` return `UNSUPPORTED_OPERATION`, and `local.hello` reports `delegation: false`.
- The BROWSER and MOBILE transports. (Windows named pipes and the REMOTE transport were out of scope here; they are added in sections 6 and 9.)
- The `awaiting_unlock` state: Operation-returning methods on a locked wallet fail with `WALLET_LOCKED`.
- Request quotas (Core §8 check 2, a MAY).
- Taproot, multisignature accounts, hardware signers.
- Persistence in the demo binary.

## 4. Acceptance

- `cargo test` passes and covers the C-xx and L-xx test identifiers listed in `docs/tasks/README.md`.
- With the demo binary in automatic-approval mode, `pwc-testkit/local_runner.py --pair --allow-destructive` reports no failure.
- The process has no TCP or UDP listener.
- The repository's existing `run_vectors.py` and `check_schema.py` give the same results as before.
- The CI workflow (`.github/workflows/ci.yml`, run by Buildkite) runs on every push to any branch and on manual dispatch: the specification check scripts, and `cargo fmt --check`, `cargo clippy -D warnings` and `cargo test` for `pwc-provider`, and a line-coverage report of the test suite in the job summary, without a threshold.

## 5. Java Provider SDK

Added after the Rust Provider. It builds on `pwc-provider/` and changes nothing in its library. One of its tests is changed: L-22 (`tests/events.rs`) let its "fast" Client fall behind on a busy machine, so the test now lets that Client catch up after every 50 events.

### 5.1 Goal

Let a Java host wallet embed the Rust Provider through a JNI binding, with the whole host-facing interface of the Rust library available from Java:

- create a Provider with a `Config`, or restore one from a snapshot; save its state;
- serve it over the LOCAL transport, and stop serving;
- receive the four kinds of approval prompt and answer them;
- implement the wallet backend in Java, or use the in-memory backend and its simulation controls;
- list paired Clients and grants, revoke a grant, unpair a Client, report wallet changes as events;
- a demo program with the options of the Rust demo binary.

### 5.2 Decisions

| Item | Decision |
|---|---|
| Form | JNI binding of the Rust library: a Rust `cdylib` crate with the JNI functions, and a Java library over it |
| Location | `pwc-provider-java/`; the JNI crate is `pwc-provider-java/native/` and depends on `pwc-provider/` by path |
| Rust JNI crate | `jni` 0.21.1 |
| Java | Java 25 (LTS); Java package `org.bitcoinpurity.pwc.provider` |
| Build | Gradle 9.1.0 (wrapper, Kotlin DSL). The Gradle build runs `cargo build` and puts the native library in the jar |
| Bitcoin types in the Java interface | bitcoinj 0.17.1: `Sha256Hash` (txids), `TransactionOutPoint`, `Script`, `Transaction`, `TransactionOutput`. PSBTs are BIP-174 bytes |
| Platforms | Those of the Rust LOCAL transport: Linux and macOS. The jar carries the native library of the platform it was built on |
| Behavior | Exactly that of the Rust library: the Java layer adds no protocol logic |
| Method | Test first (JUnit 5) |

### 5.3 Out of scope

- Everything out of scope for the Rust Provider (section 3).
- Publishing the jar to a repository; jars with native libraries for several platforms.
- Rust modules that are not part of the host interface (`methods`, `psbt`, `message`, `balance`, `types`) and the `client_proof` and `server_proof` helpers.

### 5.4 Acceptance

- `./gradlew build` in `pwc-provider-java/` passes. Its tests cover every class of the Java interface, the Java backend callbacks for all backend methods, and the four prompt kinds.
- The Java demo program in automatic-approval mode passes `pwc-testkit/local_runner.py --pair --allow-destructive` with no failure.
- `cargo fmt --check` and `cargo clippy -D warnings` are clean for the JNI crate.
- The `pwc-provider` library is unchanged, and its CI jobs pass while the Java SDK job runs at the same time.
- CI has a job for the Java SDK.

## 6. Java Provider SDK 0.2: Windows, portable interface and distribution

Prepares the SDK for embedding in PurityWallet desktop (`PurityWallet/PurityWalletPC`). The wallet itself is not changed here. Where this section and section 5 differ, this section applies.

### 6.1 Goal

- The LOCAL transport also runs on Windows, over a named pipe (LOCAL §3.3, §3.4, test L-24), in the Rust library, its demo binary and the Java SDK.
- The Java interface uses only Java types, byte arrays and strings; the SDK has no third-party Java dependency.
- The SDK loads its native library from `java.library.path` first, and from the jar otherwise.
- The SDK is a JPMS module.
- One jar carries the native libraries of every supported platform.
- The jar is published to GitHub Packages.
- All code in this repository is licensed under MIT.

### 6.2 Decisions

| Item | Decision |
|---|---|
| Windows endpoint | `\\.\pipe\pwc-<sid>-<provider_id>`. The first instance is created with `FILE_FLAG_FIRST_PIPE_INSTANCE`, `PIPE_REJECT_REMOTE_CLIENTS`, byte mode and a protected DACL granting access to the user's SID only |
| Existing pipe name | If the name exists, the Provider connects to it and checks the server process's SID: the same SID means another instance is running (`ALREADY_RUNNING`); any other SID, or no answer, means the name is taken and is not used (`NAME_TAKEN`) |
| Windows peer check | `GetNamedPipeClientProcessId` and the process token's user SID; executable from `QueryFullProcessImageNameW` |
| macOS peer executable | `proc_pidpath` |
| Java value types | Transaction ids: lower-case hex `String`s in display order. Outpoints: `OutPoint(String txid, int vout)`. Scripts, transactions and PSBTs: `byte[]`. Outputs: `TxOut(long valueSats, byte[] scriptPubKey)` |
| Java endpoint selection | `LocalServer.start(provider)` and `start(provider, providerId)` use the platform's default endpoint; `start(provider, dir, providerId)` exists on macOS and Linux only |
| Native library | Name `pwc_provider_jni`. Jar resources `org/bitcoinpurity/pwc/provider/native/<os>-<arch>/`, with `<os>` one of `linux`, `macos`, `windows` and `<arch>` one of `x86_64`, `aarch64` |
| Platforms in the published jar | linux-x86_64, linux-aarch64, macos-aarch64, windows-x86_64. Not macos-x86_64: there is no Intel Mac build agent |
| JPMS module | `org.bitcoinpurity.pwc.provider`, exporting `org.bitcoinpurity.pwc.provider` |
| Publishing | Maven coordinates `org.bitcoinpurity.pwc:pwc-provider-java:<version>` on `https://maven.pkg.github.com/BitcoinPurity/pwc-spec`. CI publishes on a tag `pwc-provider-java-v<version>`, with a token from a Buildkite secret. Version 0.2.0; 0.2.1 in section 7 |
| License | MIT for all code: `pwc-provider/`, `pwc-provider-java/`, `pwc-client/`, `pwc-client-ffi/`, the scripts in `pwc-schema/` and `pwc-testkit/`. Documents, schemas, the registry and test vectors stay CC BY 4.0 |
| CI | Rust tests on Linux and Windows. Java SDK build and tests on all four platforms, then one jar with all four native libraries |

### 6.3 Out of scope

- PurityWallet changes.
- Windows support in the Python test kit (`pwc_local_client.py`, `local_runner.py`), which opens `AF_UNIX` sockets only. Its run against the demo programs stays on macOS and Linux.
- Code signing of the native libraries.

### 6.4 Acceptance

- `cargo test` in `pwc-provider/` passes on Linux and on Windows; the Windows tests cover the pipe name, the DACL, `ALREADY_RUNNING`, the peer check and the protocol over the pipe.
- `./gradlew build` in `pwc-provider-java/` passes on all four platforms.
- The assembled jar contains the four native libraries, has a `module-info.class` and depends on no other artifact.
- `cargo clippy -D warnings` is clean for Linux and for the Windows target.

## 7. Java Provider SDK 0.2.1: the `provider_id` of `local.hello`

A fix. Where this section and sections 2 to 6 differ, this section applies.

### 7.1 Problem

`local.hello` always answered `provider_id` `pwc-provider`, whatever id the endpoint was bound with. A host that serves on its own id, for example `LocalServer.start(provider, "puritywallet")`, listens on `puritywallet.sock` but reports `pwc-provider`, and a Client that checks the id against the socket name (LOCAL §3.2, §5.2), such as `pwc-client`, refuses to connect.

### 7.2 Decisions

| Item | Decision |
|---|---|
| `provider_id` of `local.hello` | The id the endpoint was bound with: `local::bind(dir, provider_id)` or `local::bind_pipe(provider_id)` |
| Default id | `PROVIDER_ID` stays `pwc-provider`; the demo binary and `LocalServer.start(provider)` still use it |
| Java SDK version | 0.2.1, published on a tag `pwc-provider-java-v0.2.1`. The Java interface is unchanged |

### 7.3 Acceptance

- `cargo test` in `pwc-provider/` checks that `local.hello` reports the id of the endpoint, with an id other than `pwc-provider`.
- A Java test checks the same through `LocalServer.start(provider, providerId)`, on every platform.
- A `pwc-client` test connects to the Rust Provider bound with an id other than `pwc-provider`.
- The checks of section 6.4 still pass.

## 8. Java Provider SDK 0.2.1: backend calls without the state lock

A fix in the same release as section 7. Where this section and sections 2 to 6 differ, this section applies.

### 8.1 Problem

The Provider called the wallet backend while holding the one lock that guards all of its state. A backend method that waits, for example a `broadcast` that waits for the User to confirm a warning, blocked every request of every Client, including `local.authenticate`, and the host's own calls (`grants`, `revoke_grant`, `save_state`). A backend method that called `notify`, or waited for a thread that called it, deadlocked the Provider.

### 8.2 Decisions

| Item | Decision |
|---|---|
| State lock | Guards the Provider's state and is held only while reading or changing it, never during a backend call |
| Backend lock | A second lock serializes backend calls: backend methods still never run concurrently. It is taken before the state lock |
| Core requests and approval decisions | Run on Tokio's blocking pool, so a waiting backend call does not occupy an asynchronous worker |
| Calls that never wait for the backend | `local.hello`, `local.pair`, `local.authenticate`, `local.unpair`, the answers to prompts, and the host's `paired_clients`, `grants`, `revoke_grant`, `unpair_client` and `save_state` |
| `notify` | Queues the event and returns at once. A Provider thread delivers queued events in order, reading the backend under the backend lock. It may be called from any thread, including from inside a backend method |
| Revocation | A revoked or expired grant stops authorizing requests at once. Unfinished Operations that it authorized fail with `PERMISSION_REVOKED` shortly after, on the thread that delivers events |
| A panic while handling a Core request | Answered with `INTERNAL_ERROR`; the Provider keeps serving |
| Lock implementation | `parking_lot` 0.12, already in the dependency tree; its locks are not poisoned by a panic |

### 8.3 Acceptance

- `cargo test` in `pwc-provider/` shows that, while a backend call waits: another Client authenticates, the host's calls return and `notify` returns.
- `notify` called from inside a backend method does not deadlock, and its event is delivered.
- Under parallel requests of several Clients and `notify` calls, backend methods never run concurrently.
- A backend panic during a request gives `INTERNAL_ERROR`, and the next request is answered.
- A Java test calls `Provider.notify` from inside a Java backend method and the request completes.
- The checks of sections 6.4 and 7.3 still pass.

## 9. REMOTE transport and Java Provider SDK 0.3.0

Adds the Provider side of the REMOTE transport v0.1.0 (`specs/PWC-Transport-Remote-v0.1.0-EN.md`) next to LOCAL. Where this section and sections 1 to 8 differ, this section applies.

### 9.1 Goal

- The Rust library serves a Provider to Clients on other devices through Nostr relays: pairing from a `pwc-remote:` URI with a SAS prompt, encrypted and signed events, replay protection, splitting of large messages, the `remote.*` methods, and `pwc.event` delivery.
- A relay that asks for NIP-42 authentication is answered.
- The demo binary and the Java SDK offer the same.
- LOCAL keeps working unchanged, and both transports can serve one Provider at the same time.

### 9.2 Decisions

| Item | Decision |
|---|---|
| Location | `pwc-provider/src/remote.rs` and the shared `pwc-relay/` crate |
| Nostr | The `nostr` crate 0.45 for events, Schnorr signatures and NIP-44 version 2. No encryption code of our own |
| Relay connections | `tokio-tungstenite` 0.30 over rustls with the `ring` provider and the `webpki-roots` certificates |
| Host interface | `remote::start(provider, provider_id, relays)` returns a `Remote`; `Remote::pair(uri)` pairs from a scanned URI and returns the `PairedClient`; dropping the `Remote` stops the transport |
| Provider relays | Given to `start` and announced in `remote.paired`. A pairing keeps listening on the relays it announced, also after a restart with other relays |
| Relay URLs | `wss:` only, except `ws:` to a loopback host, for tests and local development. At most 8 relays in a list |
| Connections | One WebSocket per pairing and relay, so a relay cannot link two pairings through one subscription. Reconnection after 1 second, doubling to at most 60; a ping every 30 seconds, and a new connection after 90 seconds of silence |
| Pairing prompt | A fifth prompt kind, `RemotePairing`, with the claimed name, the Client's relays, the SAS and the Client's transport key. It waits `pairing_timeout` |
| Refusal | `remote.pairingRejected` is sent once, without waiting for it |
| `remote.paired` | Sent once one of the Provider's relays has the subscription (`EOSE`), because the Client answers there at once. The pairing exists once one of the Client's relays accepted the message (`OK` true). If that does not happen within 10 seconds, `pair` fails and nothing is kept |
| Closing a connection | A relay may drop what a connection sent just before it closed. A connection that is no longer used waits up to 2 seconds for the relay's `OK` to what it sent, then closes |
| Session | One per pairing, with the `session_id` of `remote.paired`. It is open while the transport runs |
| Requests | Requests of one pairing run concurrently, at most 16 at a time; one more gets `RATE_LIMITED` |
| `max_message_bytes` | 1048576. The parts a pairing holds for unfinished messages never exceed it together |
| Events | A `pwc.event` that does not fit a pairing's output buffer is dropped; the pairing stays |
| State | The snapshot also holds each pairing's transport private key, the Client's key and relays, the Provider's relays and the `session_id`. Its version stays 1, and older snapshots load |
| Paired Clients | `PairedClient` and the `Requester` of a prompt carry the Client's transport key and relays for a REMOTE pairing. `unpair_client` removes a pairing with the effect of `remote.unpair` |
| One event at a time | A connection sends an event after the relay answered the one before with `OK`, or after 2 seconds without an answer. A relay that limits writes then refuses one event and not several: against relay.damus.io, whose answer takes a quarter of a second, three events sent 0.1 seconds apart were refused before the first refusal arrived, and that brought the ban |
| Events that are sent late | An event is signed once, when its message is handed to the connections, so that it has one id on all relays and a Client drops the copies (REMOTE §5.5). An event that a connection sends more than 30 seconds later, after a pause or a long queue, would be refused as expired: relay.damus.io takes no ephemeral event older than about a minute. Such an event is not sent when another relay of the pairing has accepted it; otherwise the connection signs it again with the current time. A Client with several relays can then receive a message twice, when all of them were late |
| Rate limits | When a relay refuses an event with `OK` false and a reason that starts with `rate-limited`, its connection sends nothing for 30 seconds. It then sends the refused events again, the oldest first and one at a time, each after the relay answered the one before; the events that came in the meantime follow. An event refused a second time makes the connection wait 60 seconds, and an event refused a third time is given up. Other refusals are not repeated. A connection that is no longer used does not wait for a pause, and `remote.paired` refused this way makes `pair` fail, because its 10 seconds pass first. The times come from relay.damus.io, which accepts an event again between 16 and 48 seconds after it refused one, and refuses everything from an address for 1 to 2 minutes after three refusals in a row: sending again after 1 and 2 seconds brought that ban |
| NIP-42 | An `AUTH` challenge is answered with the pairing's transport key; the subscription and the events the relay refused for lack of authentication are then sent again, once |
| Demo binary | `--relay URL`, repeatable, starts REMOTE. A line on standard input that starts with `pwc-remote://` is a pairing URI |
| Java SDK | `RemoteServer` (`start`, `pair`, `close`), `RemotePairingPrompt`, `RemoteException`, and `remote` in `PairedClient` and `Requester`. Version 0.3.0, published on a tag `pwc-provider-java-v0.3.0` |
| Tests | A relay and a REMOTE Client inside the tests (`pwc-provider/tests/common/remote.rs`). The example program `remote_peer` runs them for the Java tests; with `--relay URL` its Client uses an existing relay, for example a public one |
| Method | Test first |

### 9.3 Out of scope

The original Provider milestone excluded the Client side. The Rust Client now implements REMOTE, including the Client checks R-01, R-02, R-04, R-13, R-16 and R-17. The following items remain outside the Provider milestone.
- `remote.relaysChanged`: a host cannot change the relays of an existing pairing.
- Ending pairings that were unused for some time, and `session.expired`.
- `wake_url`, the `return` parameter and everything else of MOBILE.
- A REMOTE conformance runner in `pwc-testkit/`.

### 9.4 Acceptance

- `cargo test` in `pwc-provider/` covers R-03, R-05 to R-12, R-14, R-15 and R-18 against the relay of the tests, and: pairing and its refusal, the three `remote.*` methods, a relay that requires NIP-42, a relay connection that is lost and made again, a snapshot that is saved and loaded, and LOCAL and REMOTE serving one Provider together.
- Every message the Provider sends validates against `pwc-schema/pwc-transport-remote-0.1.0.schema.json`.
- The demo binary with `--relay` pairs from a URI on its standard input and answers the Client.
- `./gradlew build` in `pwc-provider-java/` passes; its tests pair a Java Provider with `remote_peer`, compare the SAS, answer requests, are unpaired by the Client, and refuse a pairing.
- A relay that handles its input late receives the last message of a pairing before the connection closes, and the first request of a Client is answered when the Provider's relay is slower than the Client's.
- An event sent again after a pause carries the current time. It is not sent again when another relay of the pairing accepted it.
- Of several events sent at once, a relay that limits writes refuses one only.
- An event that a relay refuses as rate-limited arrives after a pause of 30 seconds, and after 60 more when the relay refuses it again. During a pause the connection sends nothing; the events that waited arrive after it, in their order. An event refused three times is given up, and the connection sends again.
- The process still has no TCP or UDP listener.
- The checks of sections 4, 6.4, 7.3 and 8.3 still pass.

# PWC LOCAL Client (Rust)

## 1. Goal

Implement the PWC Client side as a library that applications import, as specified in `specs/`:

- the Client side of the LOCAL transport v0.1.0 (`specs/PWC-Transport-Local-v0.1.0-EN.md`): discovery, Unix socket, JSON-RPC 2.0, pairing, mutual HMAC-SHA256 authentication, event notifications;
- a typed function for each of the 24 methods of Core v0.2.1 (`specs/PWC-Core-v0.2.1-EN.md`);
- helpers for the tasks every Client has (`specs/PWC-Client-Guide-v0.1.0-EN.md`): storing the credential, waiting for an Operation, following pagination, reading events.

The library is the single implementation of the protocol logic. SDKs for other languages will later wrap it through a foreign-function interface; they are not part of this work.

## 2. Decisions

| Item | Decision |
|---|---|
| Language | Rust, a single crate in `pwc-client/` |
| Multi-language strategy | The public interface uses only shapes that a binding generator (UniFFI) maps directly: shared handles with `&self` async methods, plain data records, one error enumeration, events read by pulling |
| Transport | LOCAL only, on macOS and Linux |
| Methods | A typed function for every Core method, and a raw `request(method, params)` |
| Credential storage | A `CredentialStore` interface implemented by the host; the crate ships a file store (mode 0600) |
| Idempotency keys | Supplied by the application for every intended action; the library offers a generator and never chooses a key by itself |
| Dependencies | The library does not depend on `pwc-provider`; the tests use it as a development dependency |
| End-to-end tests | Against the Rust Provider of `pwc-provider/` with its in-memory wallet, started inside the test process, with the test answering the Provider's approval prompts |
| Continuous integration | A `client` job in `.github/workflows/ci.yml`: `cargo fmt --check`, `cargo clippy -D warnings` and `cargo test` for `pwc-client` |
| Method | Test first |

## 3. Out of scope

- Language bindings and their packaging.
- Automatic reconnection: after `ConnectionClosed` the application connects again and retries with the same idempotency key.
- Windows named pipes; the BROWSER and MOBILE transports. (The REMOTE transport was out of scope here; it is added in the section "REMOTE transport in the Client".)
- Typed functions for delegated principals (LOCAL §5.8); `request` can send them.
- Operating-system credential stores (Keychain, Secret Service): the host implements `CredentialStore`.

## 4. Acceptance

- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test` pass in `pwc-client/`.
- Every request the library sends validates against `pwc-schema/`; every result fixture used by the tests validates against the strict schema before the library parses it.
- The library pairs, authenticates and calls Core methods against `pwc-testkit/mock_local_provider.py`.
- Against the Rust Provider, the library completes the flow of the Client guide: pair, reconnect, obtain a grant, read the account, create, sign, finalize and broadcast a transaction, sign and verify a message, receive events, and handle a refusal, a revocation and unpairing.
- The `client` job of GitHub Actions passes.
- Test L-13 holds: after a wrong `server_proof` the Client sends nothing further and closes.
- The repository's existing `run_vectors.py`, `check_schema.py` and `check_family.py` give the same results as before.

# Python binding of the Client (pwc-client-ffi)

## 1. Goal

Let Python applications import the Client. The binding is generated from `pwc-client` with UniFFI, so the protocol logic stays in the Rust library. Python is the first language; the same annotations serve the other languages UniFFI generates later.

## 2. Decisions

| Item | Decision |
|---|---|
| Generator | UniFFI 0.32, procedural macros, library mode |
| Annotations | In `pwc-client`, behind the optional feature `uniffi`; without the feature the library is unchanged and has no UniFFI dependency |
| Shared library | The crate `pwc-client-ffi/` builds the C dynamic library and holds the binding generator program |
| Python module | `pwc_client`, one generated file next to the shared library |
| Interface | The same names as the Rust interface: `Client` with the 24 Core methods, `request`, the helpers, `EventStream`, the data types and `Error` |
| Asynchronous methods | Python coroutines, run on the library's own Tokio runtime |
| JSON values | `request` parameters and results, `Operation.result`, `PwcEvent.payload` and `PwcError.details` are Python objects (`dict`, `list`, ...), converted with the `json` module |
| Credential storage | The application implements `CredentialStore` in Python, for example over the `keyring` package; the file store is also available |
| Low-level handshake | `Connection` is not exposed; Python uses `Client.connect` and `Client.pair` |
| Method | Test first |

## 3. Out of scope

- Bindings for other languages.
- Packaging as a wheel and publishing to a package index.
- Windows.

## 4. Acceptance

- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test` pass in `pwc-client-ffi/`, and `pwc-client` passes the same with and without the feature `uniffi`.
- `cargo test` in `pwc-client-ffi/` generates the Python module and runs a Python program against the Rust Provider of `pwc-provider/`: pair with a credential store written in Python, reconnect, obtain a grant, read the account, create, sign, finalize and broadcast a transaction, receive an event, and handle errors by their code.
- GitHub Actions runs these checks.

# REMOTE transport in the Client (pwc-client and pwc-client-ffi)

Adds the Client side of the REMOTE transport v0.1.0 (`specs/PWC-Transport-Remote-v0.1.0-EN.md`) to `pwc-client` next to LOCAL, and to its Python binding. Where this section and the two Client sections above differ, this section applies. The implementation was delivered by pull request #10; this section records its decisions and the tests that complete it.

## 1. Goal

- An application pairs with a wallet on another device: it shows a `pwc-remote:` URI as a QR code or link, receives `remote.paired`, shows the SAS, and uses the pairing only after the User confirmed it.
- The paired `Client` is the one of LOCAL: `request`, the 24 typed Core methods, the helpers and the event stream work unchanged over Nostr relays.
- A pairing can be kept, encrypted, so that the application reaches the wallet again after a restart without pairing again.
- `remote.ping`, `remote.updateRelays`, `remote.unpair` and the Provider's `remote.relaysChanged` are supported.
- The same from Python.

## 2. Decisions

| Item | Decision |
|---|---|
| Location | `pwc-client/src/remote.rs`, `src/remote/wire.rs` (parts and checks of received events) and `src/remote/store.rs` (the pairing store) |
| Relay connections | The crate `pwc-relay/`, shared with `pwc-provider`: one WebSocket per relay with reconnection, NIP-42, and the pauses after a rate-limit refusal |
| Pairing | `RemotePairing::start(name, relays)` subscribes before it returns the URI; `wait()` returns a `RemoteConfirmation` with the SAS; `confirm(matches)` or `confirm_persisted(matches, store)` returns the `Client`. No request can be sent before the confirmation, and a mismatch discards the transport key. Dropping the invitation, or cancelling `wait`, ends it |
| Pairing answers | The first `remote.paired` with the invitation's `secret` is accepted and its author pinned; `remote.pairingRejected` with the `secret` gives `USER_REJECTED`; after 10 minutes `wait` gives `Timeout` |
| Pairing store | `RemotePairingStore::new(directory, wrapping_key)`: one pairing per directory, encrypted and authenticated with AES-256-GCM under a 32-byte key that the application keeps in the platform's key store; owner-only permissions, atomic writes, an exclusive lock while the pairing is open. `restore()` reconnects and checks `client_id` and `session_id` with the wallet; `forget()` deletes the pairing without the wallet |
| Request time limit | 30 seconds; then `PROVIDER_UNAVAILABLE`, generated by the library (REMOTE §8) |
| Relay changes | `remote_update_relays(relays)` subscribes on the new relays before it sends `remote.updateRelays`; `remote.relaysChanged` is followed. A kept pairing is saved after each change |
| Unpairing | `unpair()` sends `remote.unpair`; on its acknowledgement the kept pairing is deleted and the Client closes. A `session.expired` event for the session does the same |
| Python | `RemoteInvitation`, `RemoteComparison` and `RemotePairingStore`; `Client.remote_ping` and `Client.remote_update_relays` |
| Tests | The relay of the Provider's tests (`pwc-provider/tests/common/remote.rs`) is included by path. A scripted Provider sends what the Rust Provider never sends |
| Method | Test first |

## 3. Out of scope

- The `return` parameter of the URI, `wake_url` and everything else of MOBILE.
- Drawing the QR code: the application draws the URI.
- A `remote.paired` that arrives in parts.
- Windows; bindings for languages other than Python.

## 4. Acceptance

- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test` pass in `pwc-client/`, with and without the feature `uniffi`, and in `pwc-client-ffi/`.
- The Client tests of REMOTE §11 hold: R-01, R-02, R-04, R-13, R-16 and R-17.
- Against the Rust Provider served by `pwc_provider::remote::start` through the relay of the tests: pair and compare the SAS with the wallet's prompt; keep the pairing and restore it after a restart; obtain a grant, read the account, create, sign, finalize and broadcast a transaction, and receive events; `wait_operation` ends on the Operation's event; retry a lost request with the same key (R-12); continue after a relay connection is lost; a pairing the User refuses; unpair, after which the wallet no longer knows the Client.
- The Python program of `pwc-client-ffi/` pairs over REMOTE, compares the SAS with the wallet's prompt, keeps the pairing, restores it, obtains a grant, reads the balance, changes relays and unpairs; cancelling `wait` ends an invitation.
- The LOCAL tests of both crates pass unchanged.

# Web pages through a browser extension over REMOTE

Lets a web page use a wallet through a browser extension: web page → (BROWSER page interface, unchanged) → extension → (REMOTE) → a desktop or phone wallet. The extension pairs once with each wallet as a *delegator* and forwards the requests of each website as a delegated principal, reporting the origin that the browser determined. It uses REMOTE only, for desktop and phone wallets alike; there is no native messaging host. This section supplies every part except the extension itself. Where it and the sections above differ, this section applies.

## 1. Goal

- **Specifications.** REMOTE defines delegated principals and loopback relays; BROWSER's bridge mode becomes "the extension is a REMOTE delegator Client"; the rest of the family follows.
- **Milestone 1, `pwc-provider`.** The Provider side of REMOTE delegation, switched on by a configuration item, with its delegated principals in the saved state.
- **Milestone 2, loopback relay.** A new crate with a relay that a desktop Provider runs on the loopback interface, used by the demo binary and by the tests.
- **Milestone 3, Java Provider SDK.** Milestones 1 and 2 from Java.
- **Milestone 4, `pwc-client-js`.** A REMOTE Client in TypeScript, including every delegator operation, that runs in a web page, in a Manifest V3 service worker and in Node.js.
- **Milestone 5, documents.** The Client guide shows JavaScript over REMOTE, run by a test; PWC-CONFORMANCE-001 lists the new files and the numbers of automated and manual tests.

## 2. Decisions

### 2.1 Specifications

| Item | Decision |
|---|---|
| Versions (PWC-GOVERNANCE-001 §4.2) | REMOTE 0.2.0: compatible additions (MINOR). LOCAL 0.2.0 and BROWSER 0.2.0: incompatible changes, which before 1.0 take the next MINOR version, as Core 0.1.0 to 0.2.0 did. REGISTRY 0.2.0 and CONFORMANCE 0.2.0: names and a class are removed. Informative documents: OVERVIEW, SECURITY and CLIENT-GUIDE 0.2.0 (new content), UX 0.1.1 (references only). Core, MOBILE and GOVERNANCE do not change |
| Files | Documents and their companion schemas and registry are renamed to the new versions (PWC-GOVERNANCE-001 §9). The versions hold until milestone 5; a later milestone that changes a document adds to the same change-history entry |
| Change history | Each changed document gets a change-history appendix with its entry for the new version |
| REMOTE structure | New subsections only, so that every existing section number stays: §4.6 delegator pairing, §5.7 loopback relays, §6.2 delegated principals (§6's table and text become §6.1). New tests R-19 to R-38 |
| Delegator pairing | URI parameter `delegator=1`. The Provider's prompt states that the application will act on behalf of websites, that the wallet will trust the website identities it reports, and that each website still needs its own permission; the SAS is compared as for any pairing. `remote.paired` carries `delegator: true` only for an accepted delegator pairing. A Provider that does not offer it refuses the pairing or pairs an ordinary Client; a Client that asked and does not get `delegator: true` does not forward any request and sends `remote.unpair` |
| Delegated principals | `remote.openDelegate`, `remote.delegated`, `remote.closeDelegate` and the notification `remote.delegatedEvent`, with the semantics of LOCAL v0.1.0 §5.8: the pair (delegator `client_id`, origin) maps to a stable delegated `client_id`; a `private` principal is deleted with its grants when its session ends; the origin is an `https` origin or an `http` origin on a loopback host; the inner method cannot be a transport method; the Provider may limit delegated sessions; prompts show the origin as the requester and the delegator as the path; the wallet lists the origins of each delegator and revokes them one by one; unpairing a delegator deletes all of its delegated principals |
| Additions to those semantics | An unknown or ended `delegate_id` gives `UNAUTHENTICATED`. The Provider ends the open delegated sessions of an origin the User revokes, and sends `session.expired` before ending a delegated session for any reason other than `remote.closeDelegate`. It SHOULD also rate-limit prompts across all delegated principals of one pairing, because one website can use many origins |
| Relay URLs | Everywhere a relay URL appears: a `wss:` URL, or a `ws:` URL whose host is `localhost`, an address in `127.0.0.0/8` or `[::1]`. Implementations MUST accept these `ws:` URLs and MUST refuse every other `ws:` URL |
| Loopback relay | A relay that a Provider MAY run for Clients on the same computer. It listens on loopback addresses only; accepts only events of kind 27180 and never stores them; refuses subscriptions that do not name kind 27180 and a `#p` key; bounds connections, subscriptions per connection and message size; refuses a WebSocket handshake whose `Origin` is `null` or an `http` or `https` origin, so that web pages cannot use it. Default address `ws://127.0.0.1:27180`, changeable on both sides (§3, P-1) |
| BROWSER bridge mode | The extension is a REMOTE Client paired as a delegator. Pairing starts only in the extension's interface, which shows the URI as a QR code and as a copyable `pwc-remote:` link, then the SAS. The transport key and pairing state are kept where only the extension's own pages and service worker can read them, never in storage the browser synchronizes, and deleted on unpairing. `PROVIDER_UNAVAILABLE` when no relay of the wallet can be reached or the wallet does not answer within 30 seconds (REMOTE §8). One announcement per paired wallet (§3, P-2). The native messaging host, BROWSER §7.1 and §7.3 and test B-16 are removed |
| LOCAL | §5.8, `delegation` in `local.hello`, `delegator` in `local.pair` and tests L-29 to L-34 are removed (§3, P-3) |
| Test numbers | Removed tests (B-16, L-29 to L-34) keep their numbers unused |
| Conformance classes | New P-REMOTE-DELEGATION, C-REMOTE-DELEGATION and P-LOOPBACK-RELAY; X-BRIDGE is a REMOTE delegator Client; P-LOCAL-DELEGATION is removed; R-33 (relay URLs) joins P-REMOTE and C-REMOTE |
| Core §15 | Still describes delegation in LOCAL and a LOCAL bridge. Recorded as a finding of PWC-SECURITY-001 for the next Core revision, so that Core and every Provider's `pwc_version` stay unchanged |

### 2.2 Milestone 1: delegation in `pwc-provider`

| Item | Decision |
|---|---|
| Switch | `Config.delegation`, default `false`. Off: a URI with `delegator=1` is refused before any prompt, `remote.pairingRejected` is sent once and `Remote::pair` fails with `RemoteError::DelegationDisabled`; `remote.openDelegate` gives `UNSUPPORTED_OPERATION` on every pairing. A delegator pairing made while it was on keeps its delegated principals while it is off. The demo binary's `--delegation` sets it |
| Delegated session | One per `remote.openDelegate`, with its own `session_id`, until `remote.closeDelegate`, the revocation of its origin, the end of the pairing or the end of the transport. Not saved |
| Limits | At most 64 open delegated sessions per pairing; one more gets `RATE_LIMITED`. Unanswered requests: at most 16 per principal (the pairing's own and each delegated session) and 64 per pairing; one more gets `RATE_LIMITED` |
| Prompt rate | `prompt_limit` applies to each delegated principal, and once more to all delegated principals of one pairing together |
| Prompts | `RemotePairingRequest.delegator`. `Requester.delegation`: the origin, `private`, and the delegator's `client_id` and claimed name |
| Host interface | `PairedClient.delegator`; `Provider::delegated_principals(client_id)` lists a delegator's principals as `DelegatedPrincipal` (delegated `client_id`, origin, `private`), private ones included; `Provider::revoke_delegated(client_id)` deletes one, with its grants, and ends its sessions; `unpair_client` of a delegator deletes them all |
| State | The snapshot holds the non-private delegated principals as Clients with their delegator and origin, and their grants, Operations, idempotency records and reservations as for any Client. Private principals and open delegated sessions are not saved. The version stays 1, and older snapshots load |
| Tests | The REMOTE Client of `tests/common/remote.rs` learns the delegator operations and drives every test |

### 2.3 Milestone 2: loopback relay

| Item | Decision |
|---|---|
| Crate | `pwc-loopback-relay/`, a library: the relay server. `pwc-relay/` stays the relay client of both Rust libraries |
| Interface | `LoopbackRelay::start(config)` binds and serves in the background; `url()`; dropping it, or `close()`, stops it and closes its connections. `config`: port (default 27180; 0 for any free port), limits |
| Listener | `127.0.0.1` only |
| Protocol | NIP-01 messages `EVENT`, `REQ` and `CLOSE` from clients; `EVENT`, `OK`, `EOSE`, `CLOSED` and `NOTICE` to clients. No NIP-42, no NIP-11. Events are checked for their NIP-01 shape and kind 27180; ids and signatures are checked by the recipients (REMOTE §5.4) |
| Limits | 128 connections, 8 subscriptions per connection, 262144 bytes per relay message, the largest that `pwc-relay` accepts. A connection over the limit is refused at the handshake with HTTP 503; a message over the size limit closes its connection |
| Origin | A handshake whose `Origin` is `null`, or whose scheme is `http` or `https`, gets HTTP 403. No `Origin`, or the origin of a browser extension, is accepted |
| Dependencies | tokio, tokio-tungstenite 0.30 (already in the tree, server side, no TLS), serde_json |
| Demo binary | `--loopback-relay` starts the relay on port 27180, `--loopback-relay-port N` on another, and adds its URL to the REMOTE relays; REMOTE then starts without `--relay` too |
| Listeners | The process opens a TCP listener only when the loopback relay is started, and then only that one. LOCAL never listens on TCP (L-28) |
| Tests | The plain relay of `pwc-provider/tests/common/remote.rs`, which the tests of `pwc-client` and `pwc-client-ffi` include, and the relay of `remote_peer` become the loopback relay. The relays that misbehave on purpose (slow, refusing, rate-limiting, requiring NIP-42) stay in the tests, and so does a recording relay for the tests that look at the events a relay accepted or close its connections, which the loopback relay, keeping nothing, cannot serve |

### 2.4 Milestone 3: Java Provider SDK 0.4.0

| Item | Decision |
|---|---|
| Interface | `Config.Builder.delegation(boolean)`; `RemotePairingPrompt.isDelegator()`; `Requester.delegation()`, a nullable `Delegation(String origin, boolean isPrivate, String viaClientId, String viaName)`; `PairedClient.isDelegator()`; `Provider.delegatedPrincipals(String clientId)`, a list of `DelegatedPrincipal`, and `Provider.revokeDelegated(String clientId)`; `LoopbackRelay.start(int port)`, `url()` and `close()`; `RemoteException` reason `DELEGATION_DISABLED` |
| Demo program | `--delegation`, `--loopback-relay` and `--loopback-relay-port`, as the Rust demo binary |
| Tests | `remote_peer` gains `--delegator`: it pairs as a delegator, opens a delegated session, has a permission request prompted with its origin, and closes it. The Java tests also start and stop a loopback relay and pair through it |
| Release | Version 0.4.0, published on a tag `pwc-provider-java-v0.4.0`. PurityWallet is not changed |

### 2.5 Milestone 4: `pwc-client-js`

| Item | Decision |
|---|---|
| Location and form | `pwc-client-js/`: TypeScript, ES modules, an npm package marked `private`, not published |
| Runtimes | Web pages, Manifest V3 service workers and Node.js 22 or later. The library uses only `WebSocket`, `crypto.getRandomValues`, `TextEncoder`, `TextDecoder` and timers from the global scope. Its sources compile with the TypeScript libraries `ES2022` and `WebWorker`, without `DOM` and without Node.js types |
| State | Kept only through a storage interface the caller supplies: `get(key)`, `set(key, value)` and `delete(key)`, asynchronous, with string values. The library keeps there each open invitation, each pairing (transport key, pinned Provider key, the fields of `remote.paired`, relays), the event ids of the last 600 seconds and the open delegated sessions. A change is saved before it takes effect outside: before the URI is returned, before a confirmation resolves, before a `delegate_id` is returned. The library writes nowhere else and never logs a key, the `secret` or a decrypted message |
| Restart | Any time the process may be ended. `resume(storage)` gives back the open invitations and the pairings, which reconnect to their relays; a request that was outstanding is retried by the caller with the same `idempotency_key` (REMOTE §8) |
| Interface | Invitation: start with a name, relays and `delegator`, the URI, wait for the answer, the SAS, confirm. Pairing: `request`, the Core methods by name, `ping`, `updateRelays`, `unpair`, events; for a delegator pairing `openDelegate`, `delegated`, `closeDelegate` and delegated events. Several pairings in one storage, each under its own key |
| Protocol | As `pwc-client`: one WebSocket per pairing and relay, reconnection after 1 second doubling to 60, NIP-42, one event at a time, the pauses after a rate-limit refusal; parts of at most 6000 bytes above 8192; 16777216 bytes at most after reassembly; replay checks of REMOTE §5.5; 30 seconds per request, then `PROVIDER_UNAVAILABLE` with `retryable` true, generated by the library |
| Cryptography | §3, P-4 |
| Tooling | `typescript` is the only development dependency; tests use `node:test` |
| Tests | The `misc.json` vectors of `pwc-testkit` (SAS, splitting); the official NIP-44 version 2 vectors, kept in the package with their source and SHA-256; the Client tests R-01, R-02, R-04, R-13, R-16, R-17, R-26 and the Client side of R-33 against a scripted Provider; end to end through the loopback relay against the Rust demo binary started with `--approve auto --delegation --loopback-relay-port`: pairing with the SAS of its prompt, Core methods, events, unpairing, delegated sessions with the origin in the prompt, and a restart from storage |
| CI | A `client-js` job: Node.js 22, `npm ci`, type check, tests; it builds the Rust demo binary for the end-to-end tests |

### 2.6 Milestone 5: documents

| Item | Decision |
|---|---|
| Client guide | A section on JavaScript over REMOTE. Its example is a file of `pwc-client-js/` that a test runs against the Rust Provider; the guide quotes it |
| Conformance | §3 lists the new files, §4 how to run them, and the numbers of automated and manual tests are updated |

## 3. Decisions taken

The Specification Owner adopted every proposal below on 2026-12-08; `specs/` follows them.

| ID | Question | Decision | Reason | Alternative not taken |
|---|---|---|---|---|
| P-1 | How the extension learns the address of a wallet's loopback relay | A default address `ws://127.0.0.1:27180` in PWC-REGISTRY-001, changeable in the wallet and in the extension. A Provider whose port is taken MAY use the relay already listening there | Pairing needs no extra step in the usual case; the extension subscribes there before showing the URI. 27180 is the REMOTE event kind, easy to recognize. A relay that another program or user runs on the port can only delay messages and see what any relay sees (REMOTE §10) | The User types the address into the extension; or the extension tries a list of ports |
| P-2 | Several paired wallets in BROWSER | One `pwc:announceProvider` per paired wallet, each with its own `uuid` and `PwcProvider`; requests on it go to that wallet only | It is the discovery pattern BROWSER already has (§4.1): the page lets the User choose, and no extra extension dialog is needed per website | One announcement, and the extension asks the User which wallet each origin uses. Pages then cannot learn how many wallets are paired, or their names |
| P-3 | LOCAL §5.8 and L-29 to L-34 | Remove them (LOCAL 0.2.0). Then, before milestone 1, also remove the stubs: in `pwc-provider` the answers to the three `local.*` delegation methods, `delegation` in `local.hello` and the handling of `delegator`; in `pwc-testkit` those of the mock Provider, the minimal Client and the runner; and `HelloInfo.delegation` of `pwc-client` and its Python binding, which would otherwise wait for a member the Provider no longer sends | With bridges on REMOTE nothing uses it, and nothing implements it | Keep §5.8 as an optional, unimplemented part of LOCAL, and change only BROWSER |
| P-4 | Cryptography of `pwc-client-js` | `@noble/curves` (secp256k1, BIP-340), `@noble/hashes` (SHA-256, HMAC, HKDF) and `@noble/ciphers` (ChaCha20): three audited packages without dependencies. NIP-44 version 2 is put together from them as NIP-44 specifies, and checked against the full official vector set | Fewest dependencies | `nostr-tools`, which implements NIP-44 and events itself, at the cost of about seven packages |
| P-5 | Additions to the brief | The loopback relay also refuses `Origin: null`; it refuses subscriptions without kind 27180 and a `#p` key; prompts are rate-limited across one delegator's principals; an unknown `delegate_id` gives `UNAUTHENTICATED`, and `session.expired` precedes the end of a delegated session; the loopback `ws:` URLs are a MUST, not a MAY | `null` is the origin of sandboxed frames and `file:` pages; without a `#p` key any local process could watch all traffic; one website can use many origins; an extension has to know when to open a session again; extensions and wallets of different vendors must agree on the URLs | — |

## 4. Out of scope

- The browser extension itself: page interface, content scripts, service worker, extension interface.
- BROWSER tests that need a real browser and extension (B-01 to B-21).
- Changes to PurityWallet, including registering a handler for `pwc-remote:` links.
- Phones: Android and iOS builds of the Provider, and the MOBILE transport.
- Delegation in the Rust `pwc-client` and in `pwc-client-ffi` (Python).
- Running a public relay.
- Publishing `pwc-client-js` to a package registry.
- A REMOTE conformance runner in `pwc-testkit/`.

## 5. Acceptance

### 5.1 Specifications

- `input/requirements.md`, `docs/requirements/product-spec.md`, `docs/architecture.md`, `docs/api-contract.md` and `docs/tasks/` agree with each other.
- `check_schema.py`, `run_vectors.py` and `check_family.py` pass; the examples of REMOTE §12 validate against the new schema.
- Every existing job of CI passes.
- The Specification Owner has decided P-1 to P-5.

### 5.2 Milestone 1

- `cargo test` in `pwc-provider/` covers R-19 to R-25, R-27 to R-32 and the Provider side of R-33 through the REMOTE Client of the tests, and: delegation switched off, the limits on sessions and requests, the prompt rate across one delegator, a restart from a saved state with a non-private principal and its grant, private principals not saved, and an older snapshot that loads.
- Every message the Provider sends validates against `pwc-schema/pwc-transport-remote-0.2.0.schema.json`.
- The checks of §9.4 of the first section still pass, except the one on TCP listeners, which §5.3 below replaces.

### 5.3 Milestone 2

- `cargo test` in `pwc-loopback-relay/` covers R-34 to R-38: pairing and a request end to end through it, each limit, handshakes with and without a web origin, and no stored events.
- The demo binary with `--loopback-relay` pairs and answers through the relay; without it the process has no TCP or UDP listener, and with it only the relay's, on `127.0.0.1`.
- The tests of `pwc-provider`, `pwc-client` and `pwc-client-ffi`, and `remote_peer`, use the loopback relay wherever they used the plain test relay, and pass.

### 5.4 Milestone 3

- `./gradlew build` in `pwc-provider-java/` passes on the four platforms; its tests cover every new method and the delegator pairing with `remote_peer --delegator`, through a loopback relay started from Java.
- The jar is published on the tag `pwc-provider-java-v0.4.0`.

### 5.5 Milestone 4

- In `pwc-client-js/`, `npm ci`, the type check and `npm test` pass, in the `client-js` job of CI too.
- The tests listed in §2.5 pass, including the end-to-end tests with delegation against the Rust demo binary.
- The library's sources compile without the `DOM` library and without Node.js types.

### 5.6 Milestone 5

- The JavaScript example of the Client guide is the file a test runs, and that test passes.
- PWC-CONFORMANCE-001 §3 and §4 match the repository, and `check_family.py` passes.

# Node.js Provider SDK

Added after the Java Provider SDK 0.4.0. It builds on `pwc-provider/` and `pwc-loopback-relay/` and changes nothing in them, in the Java SDK or in the Clients.

## 1. Goal

Let a Node.js host wallet embed the Rust Provider through a Node-API binding, with the interface of the Java Provider SDK 0.4.0:

- create a Provider with a `Config`, or restore one from a snapshot; save its state;
- serve it over the LOCAL transport and over the REMOTE transport, pair REMOTE Clients from a pairing URI, and stop serving;
- run the loopback relay;
- receive the five kinds of approval prompt and answer them;
- implement the wallet backend in JavaScript, or use the in-memory backend and its simulation controls;
- list paired Clients, grants and the delegated principals of a delegator; revoke a grant or a delegated principal, unpair a Client, report wallet changes as events;
- a demo program with the options of the Rust demo binary.

## 2. Decisions

| Item | Decision |
|---|---|
| Form | Node-API binding of the Rust library: a Rust `cdylib` crate with the Node-API functions, and a TypeScript library over it |
| Location | `pwc-provider-node/`; the binding crate is `pwc-provider-node/native/` and depends on `pwc-provider/` and `pwc-loopback-relay/` by path |
| Rust binding crates | `napi` 3 (Node-API version 8), `napi-derive` 3, `napi-build` 2 |
| Node.js | Node.js 22 or later. An ES module package; the TypeScript sources compile to `dist/` with type declarations. TypeScript 6, as in `pwc-client-js/` |
| Package | `@bitcoinpurity/pwc-provider-node`, version 0.1.0, MIT |
| Interface | The classes and methods of the Java SDK 0.4.0 under the same names, in JavaScript form: an options object (`directory`, `providerId`) replaces the overloads of `LocalServer.start` and `RemoteServer.start`; records are plain objects with camelCase fields; amounts, counts and heights are `number`s (safe integers); times are `Date`s; durations are milliseconds; scripts, transactions and PSBTs are `Uint8Array`s; transaction ids are lower-case hex strings; enumerations are string literals with their wire names (`watch_only`, `bip322-simple`); a nullable value is `null` |
| Asynchronous methods | `LoopbackRelay.start`, `RemoteServer.pair` and the `close()` of `LocalServer` and `LoopbackRelay` return Promises; `RemoteServer.close()` returns at once, as the Rust `Remote` is dropped. An open server or relay keeps the Node.js process running |
| Wallet backend in JavaScript | An object with the methods of `WalletBackend`; each may return its value or a Promise of it, and `wallet` may be left out. They are called on the main JavaScript thread while a Provider thread waits. A thrown `PwcError` keeps its code, message, details and retryable flag; any other exception, or an invalid value, is printed to standard error and gives `INTERNAL_ERROR`, or the empty answer for a method that has no error (as in the Java SDK) |
| Prompts | The prompt handler is called on the main JavaScript thread, one prompt at a time, in order; the prompt may be answered later. A handler that throws or whose Promise rejects refuses its prompt. A prompt that is never answered is refused when it is garbage-collected; a second answer throws |
| Errors | `PwcError` (`code`, `message`, `details`, `retryable`), `EndpointError` (`kind`, `path`), `RemoteError` (`kind`), `StateError` (`kind`), with the kinds of the Java SDK; `TypeError` or `RangeError` for invalid arguments |
| Native library | `pwc_provider_node.node`, in the package directory `natives/<os>-<arch>/`, with `<os>` one of `linux`, `macos`, `windows` and `<arch>` one of `x86_64`, `aarch64`. The environment variable `PWC_PROVIDER_NODE_LIBRARY`, a path to the library, takes precedence |
| Platforms in the published package | linux-x86_64, linux-aarch64, macos-aarch64, windows-x86_64, as in the Java SDK |
| Publishing | One npm package with the four native libraries on GitHub Packages, `https://npm.pkg.github.com`. CI publishes on a tag `pwc-provider-node-v<version>`, with the token of the Java SDK's publishing job |
| Demo program | `dist/demo.js`, also the package's `pwc-provider-node-demo` command, with the options and messages of the Rust demo binary |
| Behavior | Exactly that of the Rust library: the binding and the TypeScript layer add no protocol logic |
| Method | Test first (`node:test`) |

## 3. Out of scope

- Everything out of scope for the Rust Provider (section 3 of the first part) and the Java SDK.
- Rust modules that are not part of the host interface (`methods`, `psbt`, `message`, `balance`, `types`).
- Platforms other than the four above; Bun and Deno; browsers.
- Code signing of the native libraries.

## 4. Acceptance

- In `pwc-provider-node/`, `npm ci`, the type check and `npm test` pass on the four platforms. The tests cover every class and method of the interface, the JavaScript backend callbacks for all backend methods, the five prompt kinds, the delegator pairing with `remote_peer --delegator` through a loopback relay started from Node.js, and the demo program.
- The Node.js demo program in automatic-approval mode passes `pwc-testkit/local_runner.py --pair --allow-destructive` with no failure (macOS and Linux).
- `cargo fmt --check` and `cargo clippy -D warnings` are clean for the binding crate.
- The assembled package contains the four native libraries, its compiled JavaScript and its type declarations, and depends on no other package.
- CI has jobs for the Node.js SDK: build and tests on the four platforms, the package, and publishing on the tag.
- No file outside `pwc-provider-node/`, the documents and the CI workflow changes.

# React Native Provider SDK

Added after the Node.js Provider SDK. It builds on `pwc-provider/` and changes nothing in it, in the other SDKs or in the Clients. The protocol, every Core method, REMOTE and delegation are those of the Rust library; this SDK adds none of its own.

## 1. Goal

Let a React Native wallet on iOS and Android embed the Rust Provider and serve it over REMOTE, with an interface designed for React Native:

- create a Provider with a configuration, or from a saved state; save its state;
- serve it over REMOTE, delegator pairings included; pair Clients from a pairing URI; stop serving;
- receive the four kinds of approval prompt of a REMOTE Provider (pairing, permissions, PSBT signing, message signing) and answer them;
- implement the wallet backend in TypeScript, or use the in-memory backend and its simulation controls;
- list paired Clients, grants and the delegated principals of a delegator; revoke a grant or a delegated principal, unpair a Client, report wallet changes as events.

## 2. Decisions

| Item | Decision |
|---|---|
| Form | A UniFFI binding of the Rust library, and a TypeScript layer over it that is the package's interface |
| Location | `pwc-provider-rn/`; the binding crate is `pwc-provider-rn/rust/` and depends on `pwc-provider/` by path |
| Generator | uniffi-bindgen-react-native (`ubrn`) 0.31.0-8 with UniFFI 0.31, both pinned. React Native uses its `jsi2` flavor: the package carries no C++, Java or Objective-C to compile, only TypeScript, `libpwc_provider_rn.so` for each Android ABI and an iOS xcframework, loaded by the player `@ubjs/react-native`, which the app installs. The tests use its `napi` flavor, which runs the same bindings on Node.js through `@ubjs/node` |
| Generated code | `src/generated/`, the Android build files and the podspec are written by `ubrn` and not committed: the `napi` flavor for the tests, the `jsi2` flavor for the package |
| React Native | 0.83 or later, the new architecture and Hermes, as `@ubjs/react-native` 0.31.0-8 requires |
| Platforms | Android arm64-v8a, armeabi-v7a and x86_64, minimum SDK 24; iOS 15.1 or later, devices (arm64) and simulators (arm64, x86_64) |
| Transport | REMOTE only. The LOCAL transport and the loopback relay are not offered: on a phone no Client reaches a Unix socket, a named pipe or a relay on the wallet's loopback interface |
| Package | `@bitcoinpurity/pwc-provider-rn`, version 0.1.0, MIT. TypeScript compiled to ES modules in `dist/` with declarations. Dependency `@ubjs/core`; peer dependency `@ubjs/react-native`; both 0.31.0-8 |
| Interface | Designed for React Native (§2.1) |
| Threads | The JavaScript thread never waits for the wallet backend: Core requests run on the Provider's threads, which wait for the backend; `pair` is a Promise. Backend methods and prompts are called on the JavaScript thread. The host's calls on the Provider return at once |
| Behavior | Exactly that of the Rust library. The binding and the TypeScript layer convert values and errors only |
| Publishing | One npm package with the native libraries of every ABI and the xcframework, on GitHub Packages (`https://npm.pkg.github.com`). CI publishes on a tag `pwc-provider-rn-v<version>`, with the token of the other SDKs' publishing jobs |
| Method | Test first (`node:test`) |

### 2.1 Interface

| Item | Decision |
|---|---|
| Entry | `Provider.create({ backend, onPrompt, config?, state? })`: one options object instead of a constructor and a restore function. `config` is partial; what it leaves out takes the Rust defaults |
| Configuration | Only the items that act on a REMOTE Provider: `providerName`, `providerVersion`, `limits`, `pairingTimeoutMs`, `approvalTimeoutMs`, `reservationTtlMs`, `promptLimit`, `eventBuffer`, `delegation`. The LOCAL items keep their Rust defaults |
| State | `saveState()` returns the snapshot as a string, the JSON text of the Rust library, for the platform's secure storage (Keychain, Keystore); `state` restores it |
| Prompts | `onPrompt(prompt)` is called for each prompt on the JavaScript thread, one at a time, in order. A prompt is a union discriminated by `kind` (`remotePairing`, `permission`, `psbtSign`, `messageSign`) whose request fields are the prompt's own properties; it may be answered later. A prompt never answered is refused when it is garbage-collected; a second answer throws |
| REMOTE | `RemoteServer.start(provider, { relays, providerId? })`; `pair(uri)` resolves with the paired Client; `close()` stops serving |
| Absent values | `undefined`, as optional properties; never `null` |
| Values | Amounts, counts and heights are `number`s (safe integers); times are `Date`s; durations are milliseconds; scripts, transactions and PSBTs are `Uint8Array`s; transaction ids are lower-case hex strings; enumerations are string literals with their wire names |
| Backend | An object with the methods of the Rust `WalletBackend`; each may return its value or a Promise of it; `wallet` may be left out. A value of another type than the declared one, which the TypeScript types rule out, is not checked |
| Errors | `PwcError` (`code`, `message`, `details`, `retryable`), `RemoteError` (`kind`), `StateError` (`kind`); `TypeError` for invalid arguments; `Error("closed")` after `close()` |
| Runtime | The sources compile with the TypeScript library `ES2022` only, without `DOM` and without Node.js types |

## 3. Out of scope

- Everything out of scope for the Rust Provider and the other SDKs.
- LOCAL, the loopback relay and a demo program.
- The MOBILE transport (`wake_url`, the `return` parameter).
- An example app, and tests on Android or iOS devices, simulators or Hermes.
- React Native before 0.83, and the old architecture.
- Serving while the app is in the background: the operating system suspends it, and its relay connections reconnect when it returns.
- `provider.platform` of `pwc.getCapabilities`, which the Rust library reports as `desktop` (§5).
- Code signing of the native libraries.

## 4. Acceptance

- In `pwc-provider-rn/`: `cargo fmt --check` and `cargo clippy -D warnings` are clean for the binding crate; `npm ci`, the generation of the `napi` bindings, the type check and `npm test` pass on Linux.
- The tests cover every class and method of the interface, a TypeScript backend for every backend method, the four prompt kinds, and delegation, end to end with `pwc-client-js` as the Client through a loopback relay.
- CI builds the release library with `ubrn build jsi2` for the three Android ABIs and for iOS devices and simulators, and assembles one package that contains `dist/` with the `jsi2` bindings, the libraries of the three ABIs, the xcframework, the podspec and the Android build files, and that depends on `@ubjs/core` only.
- CI has jobs for the React Native SDK: Linux tests, the Android and iOS libraries, the package, and publishing on the tag.
- No file outside `pwc-provider-rn/`, the documents, `README.md` and the CI workflow changes.

## 5. Open question

| ID | Question | Proposal |
|---|---|---|
| RN-1 | `pwc.getCapabilities` reports `provider.platform` `desktop`, also from a phone | Add a `platform` item to the Rust `Config` (default `desktop`) and set it to `mobile` from this SDK. That changes `pwc-provider` and the construction of `Config` in the Java and Node.js bindings, so it waits for a decision; Core says that the platform name is not a capability (Core §11) |
