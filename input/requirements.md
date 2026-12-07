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
| Location | `pwc-provider/src/remote.rs` and `src/remote/` |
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

- The Client side of REMOTE (`pwc-client`), and the tests R-01, R-02, R-04, R-13, R-16 and R-17, which are Client tests.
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

Adds the Client side of the REMOTE transport v0.1.0 (`specs/PWC-Transport-Remote-v0.1.0-EN.md`) to `pwc-client` next to LOCAL, and to its Python binding. Where this section and the two Client sections above differ, this section applies. `pwc-provider/` is not changed.

## 1. Goal

- An application pairs with a wallet on another device: it shows a `pwc-remote:` URI as a QR code or link, receives `remote.paired`, shows the SAS, and uses the pairing only after the User confirmed it.
- The paired `Client` is the one of LOCAL: `request`, the 24 typed Core methods, the helpers and the event stream work unchanged over Nostr relays.
- The pairing is kept in a store of its own, so that the application reaches the wallet again after a restart without pairing again.
- `remote.ping`, `remote.updateRelays`, `remote.unpair` and the Provider's `remote.relaysChanged` are supported.
- The same from Python.

## 2. Decisions

| Item | Decision |
|---|---|
| Location | `pwc-client/src/remote.rs` and `src/remote/relay.rs`; LOCAL stays in `src/local.rs` |
| Nostr and relay connections | As in `pwc-provider` (`input/requirements.md` §9.2): the `nostr` crate 0.45 for events, Schnorr signatures and NIP-44 version 2; `tokio-tungstenite` 0.30 over rustls with the `ring` provider and the `webpki-roots` certificates. The library still does not depend on `pwc-provider`: the relay connection of its `src/remote/relay.rs` is copied, with its behavior: reconnection, ping, NIP-42, one event at a time, the pauses after a rate-limit refusal, and signing again an event that is sent late |
| Pairing | `RemoteOffer::open(client_name, relays)` makes a new transport key and `secret`, and subscribes on the relays before it returns. `uri()` gives the pairing URI; `wait()` returns the Provider's answer with the SAS; `confirm(store)` saves the pairing and returns the `Client`; `discard()` ends the offer, and a `wait` in progress |
| SAS | There is no way to get a `Client` without `confirm`, and the library sends no request before it (REMOTE §4.4, §10 item 3). The application shows the SAS and calls `confirm` only when the User said that the wallet shows the same digits |
| Pairing answers | The first `remote.paired` with the offer's `secret` is accepted and its author pinned; every other pairing response is ignored. `remote.pairingRejected` with the `secret`, before that, ends the offer with `USER_REJECTED`. An offer is valid for 10 minutes; after that `wait` fails with `OPERATION_EXPIRED` |
| Stored pairing | A record `RemotePairing`: `provider_id`, `client_id`, `session_id`, the Client's transport private key, the Provider's key, the relays of both sides, and what the Provider said about itself. Its `Debug` output hides the private key |
| Pairing store | An interface `RemotePairingStore` (`load`, `save`, `delete` by `provider_id`) implemented by the host, separate from `CredentialStore`, which is unchanged. The crate ships a file store (mode 0600) |
| Reconnecting | `Client::connect_remote(provider_id, store)`; `NotPaired` when the store holds no pairing. Nothing is sent: REMOTE has no handshake, every event is authenticated |
| Relay URLs | `wss:` only, except `ws:` to a loopback host, for tests and local development. 1 to 8 different relays in a list |
| Request time limit | 30 seconds; then the request fails with `PROVIDER_UNAVAILABLE`, generated by the library (REMOTE §8) |
| Largest message | A request above the Provider's `max_message_bytes` is refused locally; the Client reassembles messages of at most 16,777,216 bytes |
| `wait_operation` over REMOTE | Asks again on the Operation's event, and otherwise every 5 seconds instead of every second, because each poll is an event on public relays |
| Relay changes | `Client::update_relays(relays)` subscribes on the new relays, sends `remote.updateRelays` and saves the pairing. `remote.relaysChanged` makes the Client publish to the Provider's new relays and saves the pairing |
| Unpairing | `Client::unpair` sends `remote.unpair`, deletes the pairing from the store, the transport key with it, and closes |
| Python | The same names: `RemoteOffer`, `RemoteAnswer`, `RemotePairing`, `RemotePairingStore`, `file_remote_pairing_store`, `Client.connect_remote`, `Client.ping`, `Client.update_relays` |
| Tests | The relay of the Provider's tests (`pwc-provider/tests/common/remote.rs`) is used as it is. A scripted REMOTE Provider inside the tests sends what the Rust Provider never sends |
| Method | Test first |

## 3. Out of scope

- Changes to `pwc-provider/` and `pwc-provider-java/`.
- The `return` parameter of the URI, `wake_url` and everything else of MOBILE.
- Drawing the QR code: the application draws the URI.
- More than one stored pairing per `provider_id`.
- A `remote.paired` that arrives in parts.
- Windows; bindings for languages other than Python.

## 4. Acceptance

- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test` pass in `pwc-client/`, with and without the feature `uniffi`, and in `pwc-client-ffi/`.
- The Client tests of REMOTE §11 hold: R-01, R-02, R-04, R-13, R-16 and R-17. The tests that apply to both sides hold for the Client: R-03, R-05 to R-11 and R-15.
- Every event the library sends validates against `NostrEvent`, and every plaintext against `Plaintext`, of `pwc-schema/pwc-transport-remote-0.1.0.schema.json`.
- Against the Rust Provider served by `pwc_provider::remote::start` through the relay of the tests: pair and compare the SAS with the wallet's prompt, connect again from the store, obtain a grant, read the account, create, sign, finalize and broadcast a transaction, receive an event, change the Client's relays, retry a lost request with the same key (R-12), unpair, and a pairing the User refuses.
- A relay that requires NIP-42 authentication, and a relay connection that is lost and made again, do not stop the Client.
- The Python program of `pwc-client-ffi/` pairs over REMOTE with a pairing store written in Python, compares the SAS, connects again, obtains a grant, reads the balance and unpairs.
- The LOCAL tests of both crates pass unchanged.
