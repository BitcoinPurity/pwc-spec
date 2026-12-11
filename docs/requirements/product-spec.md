# Product specification: pwc-provider and pwc-provider-java

Kept consistent with `input/requirements.md`. The specifications in `specs/` are authoritative; this document records only this implementation's choices.

## 1. Deliverables

| Deliverable | Description |
|---|---|
| Library `pwc_provider` | For embedding in a host wallet: protocol layer, LOCAL transport, the Provider side of the REMOTE transport, backend trait, in-memory backend, state save and load |
| Demo binary `pwc-provider` | Runs a LOCAL Provider on the in-memory backend, and with `--relay` a REMOTE one, for Client development and conformance testing |
| Example `remote_peer` | A relay and a REMOTE Client in one process, the ones of the tests, to try a Provider by hand (`cargo run --example remote_peer`). With `--relay URL` the Client uses that relay, for example a public one, instead |

## 2. Features

### 2.1 LOCAL transport

- The endpoint directory is chosen as in LOCAL §3.2, or given with `--dir`. It must belong to the current user and grant no permission to group or others, or the Provider refuses to start. The socket file has mode 0600.
- If the socket path is longer than the operating system allows, the Provider refuses to start and does not fall back to another location.
- If a socket file exists, the Provider tries to connect to it. A refused connection means a stale file, which is replaced; an accepted one means another instance is running, and the Provider refuses to start.
- On Windows the endpoint is the named pipe `\\.\pipe\pwc-<sid>-pwc-provider` (LOCAL §3.3), whose DACL grants the user's SID only, and `--dir` is not accepted. If the name exists, the Provider checks the SID of its server process: the same SID means another instance is running, any other SID that the name is taken. In both cases it refuses to start.
- Every connection is checked for the peer's operating-system user and closed at once if it is another user. The peer's process id and executable are recorded on Linux, macOS and Windows.
- Frames: one JSON-RPC 2.0 object per line; `max_frame_bytes` is 1048576.
- Handshake: `local.hello`, then `local.pair` or `local.authenticate`, within 10 and 60 seconds. `local.hello` reports the `provider_id` the endpoint was bound with, which is also the socket's file name or the last part of the pipe name.
- The pairing code has 6 digits. A pairing prompt unanswered for 300 seconds fails with `OPERATION_EXPIRED`; if the connection closes, the prompt is withdrawn and no credential is created.
- Failed authentications are rate-limited per peer process and answered after a delay.
- `local.unpair` deletes the credential, revokes all of the Client's grants and closes all of its connections.
- Event push: a Client holding `events:read` receives `pwc.event` notifications on each authenticated connection. A connection whose Client reads too slowly for its output buffer is closed.
- A backend call that waits holds up only the Core requests that need the backend. The handshake, pairing, `local.unpair`, the answers to prompts and the host's calls go on; `notify` returns at once and may be called from inside a backend method. Backend methods never run concurrently.
- A panic while handling a Core request is answered with `INTERNAL_ERROR`, and the Provider keeps serving.

### 2.2 Core methods

All 24 methods; see the method table of `docs/api-contract.md`. Requests are evaluated in the ten-step order of checks of Core §8.

### 2.3 In-memory backend

- One simulated chain per network, isolated from the others.
- Two wallets per network:
  - a software wallet with one P2WPKH and one P2PKH account, both able to sign;
  - a watch-only wallet with one P2WPKH account that cannot sign.
- Each account starts with confirmed UTXOs.
- The simulated chain supports broadcast (inputs must exist, be unspent and carry valid signatures), mining, reorganizations, replacement, an offline switch, and spends made by the User in the wallet itself.
- Wallets can be switched between `ready`, `locked` and `unavailable`.

### 2.4 User approval

The five kinds of User decision reach the host through the `Prompt` channel: LOCAL pairing, REMOTE pairing, permission requests, PSBT signing and message signing. The prompts of a REMOTE Client show its transport key and relays in place of a process. A host that drops the reply refuses the request; the Provider withdraws a prompt by dropping its receiving end.

Demo binary:

- `--approve ask` (default): prints the prompt on the terminal and reads y/n.
- `--approve auto`: approves after `--approve-delay-ms` (default 300 ms) and prints a warning on standard error at startup. A permission request is granted as requested; without a requested network it is granted on `regtest`, and without requested wallets on every wallet of that network.
- `--relay URL`, repeatable: also starts the REMOTE transport on these relays. A line on standard input that starts with `pwc-remote://` is then a pairing URI; every other line answers a prompt.
- `--delegation`: sets `Config.delegation`, so that REMOTE Clients may pair as delegators ("Web pages through a browser extension", section 2.1).
- `--loopback-relay`: runs the loopback relay on `127.0.0.1`, port 27180, or with `--loopback-relay-port N` on port N (0 for any free port), and adds its URL to the REMOTE relays, so that REMOTE starts without `--relay` too. A taken port is reported and the program stops ("Web pages through a browser extension", section 2.2).

### 2.5 State save and load

- `Provider::save_state()` exports a JSON snapshot: paired Clients (including `client_secret`, and for a REMOTE pairing its transport private key, the Client's key and relays, the Provider's relays and the `session_id`), grants, Operations, idempotency records, reservations and the cursor key. A delegated principal that is not private is kept as a Client with its delegator and origin; private ones are left out. The version is 1; a snapshot made before REMOTE or delegation existed loads.
- `Provider::with_state(...)` restores one, and fails on an unknown version or corrupt content.
- The snapshot contains secrets. The host chooses where to store it and protects it at least as well as its wallet files (LOCAL §7).
- On load, Operations still waiting for approval become `failed` with `INTERNAL_ERROR` and `retryable: true`; records past their retention are dropped.

### 2.6 REMOTE transport

The Provider side of REMOTE v0.2.0: Clients on other devices, through Nostr relays. Delegator pairings and their delegated sessions are described in "Web pages through a browser extension", section 2.1.

- The host starts it with the Provider's relays and calls `pair` with the `pwc-remote:` URI the User scanned or opened. LOCAL and REMOTE can serve one Provider at the same time.
- Relays are `wss:` URLs; `ws:` is accepted to a loopback host only, for tests and local development. A list has at most 8 relays. A URI of another version, with a malformed key or secret, or without a usable relay is refused before any prompt.
- Pairing: a fresh transport key per pairing. The prompt shows the claimed name, the Client's relays, its transport key and the 6-digit SAS of REMOTE §4.4, and waits `pairing_timeout`. On approval the Provider first waits until one of its relays has the subscription, because the Client answers there at once; `remote.paired` then goes to the Client's relays. The pairing exists once one of them accepted it (`OK` true); if that does not happen within 10 seconds, `pair` fails and nothing is kept. On refusal `remote.pairingRejected` is sent once.
- Events are of kind 27180, signed, encrypted with NIP-44 version 2, and carry one `p` tag. An event is dropped without an answer if it is not from the paired Client's key, has other tags, fails verification or decryption, is more than 300 seconds from the Provider's clock, or has an id seen in the last 600 seconds (REMOTE §5.4, §5.5).
- A message above 8192 bytes is sent in parts of at most 6000 bytes. Incoming parts are put together in any order, dropped when a message is not complete after 120 seconds, and refused when a message would exceed `max_message_bytes`, 1048576; the parts held for one pairing never exceed that together.
- `remote.ping`, `remote.updateRelays` and `remote.unpair` are implemented. `remote.unpair` and the host's `unpair_client` delete the pairing and revoke the Client's grants.
- One session per pairing, with the `session_id` of `remote.paired`; it is open while the transport runs, also across restarts with a saved state. Requests of one pairing run concurrently, at most 16 at a time in its own session and in each delegated session, and 64 for the pairing together; one more gets `RATE_LIMITED`.
- A Client holding `events:read` receives `pwc.event`. An event that does not fit a pairing's output buffer is dropped, and the pairing stays.
- Each pairing has its own connection to each of its relays, so that a relay cannot link two pairings through one subscription. A lost connection is made again after 1 second, doubling to at most 60; a connection silent for 90 seconds is replaced. A connection that is no longer used, after `remote.unpair`, a refusal or a change of relays, waits up to 2 seconds for the relay's `OK` to what it sent before it closes, because a relay may drop what arrived just before the close. A pairing keeps listening on the Provider relays it announced, also after a restart with other relays.
- A connection sends one event at a time: the next goes out after the relay answered the one before with `OK`, or after 2 seconds without an answer. A relay that limits writes then refuses one event and not several.
- An event is signed once, when its message is handed to the connections, and has one id on all relays. An event that a connection sends more than 30 seconds later is not sent when another relay of the pairing has accepted it; otherwise it is signed again with the current time, because relays refuse old ephemeral events.
- When a relay refuses an event with `OK` false and a reason that starts with `rate-limited`, its connection sends nothing for 30 seconds. It then sends the refused events again, the oldest first and one at a time, each after the relay answered the one before; the events that came in the meantime follow. An event refused a second time makes the connection wait 60 seconds, and an event refused a third time is given up. Other refusals are not repeated. A connection that is no longer used does not wait for a pause.
- A relay that asks for NIP-42 authentication is answered with the pairing's transport key; the subscription and the events it refused are then sent again, once.
- The process opens no TCP or UDP listener; it connects out to the relays. The demo binary with `--loopback-relay` has one listener, the relay's, on `127.0.0.1`.

## 3. Capabilities

| Field | Value |
|---|---|
| `profiles` | `pwc-core-read-v1`, `pwc-psbt-signer-v1` |
| `supported_networks` | `mainnet`, `signet`, `regtest` |
| `features` | `coin_control`, `watch_only`, `event_push` |
| `script_types` | `p2wpkh`, `p2pkh` |
| `message_formats` | `bip322-simple`, `legacy` |

The `limits` values are in `docs/api-contract.md`.

## 4. Continuous integration

`.github/workflows/ci.yml` runs on every push to any branch and on manual dispatch; Buildkite executes it, and it receives only `push` events. It has three jobs: specification checks (`check_schema.py`, `run_vectors.py`, `check_family.py`); the Rust Provider (`cargo fmt --check`, `cargo clippy -D warnings` and `cargo test`, which includes running `local_runner.py` against the demo binary); and coverage, which runs the same tests under `cargo-llvm-cov` and writes the per-file coverage table to the job summary (`$GITHUB_STEP_SUMMARY`) and the log. Coverage is reported only and never fails the build. The Rust toolchain is pinned to 1.97.0.

## 5. Known limitations

- Keeping state across restarts depends on the host calling the save and load functions. The demo binary must be paired again after a restart.
- `mainnet` and `signet` are in-memory simulations too.
- There is no official runner for the Core C-xx tests; this project's integration tests cover them, which is not a claim of official conformance.
- No Taproot or multisignature. Delegation exists over REMOTE only; LOCAL v0.2.0 has none. `psbt.combine` returns `PSBT_CONFLICT` for conflicting Taproot signature fields without verifying them.
- REMOTE: an event that a relay refuses as rate-limited three times is given up, and so is one refused for another reason, or one whose connection was lost or closed before the relay took it; its message is lost, and the Client retries the request (REMOTE §8). While a relay limits a connection, that pairing's messages through it are late by 30 seconds or more. `remote.paired` refused as rate-limited makes the pairing fail, because the 10 seconds for it pass first. A message of many parts takes one answer of the relay per part longer. A Client with several relays can receive a message twice when all of them were late by more than 30 seconds, because the events signed again have other ids. Relays that limit writes to a few events per minute do not suit messages of many parts.
- REMOTE: the Provider side only. A host cannot change the relays of an existing pairing (`remote.relaysChanged` is not sent). Pairings and delegated sessions that stay unused are not ended; `session.expired` is sent only to the delegated sessions of an origin the User revokes. `wake_url` and the rest of MOBILE are not implemented. There is no REMOTE conformance runner; this project's tests cover the Provider tests R-03, R-05 to R-12, R-14, R-15, R-18 to R-25, R-27 to R-32 and the Provider side of R-33, the tests of `pwc-loopback-relay/` cover R-34 to R-38, and the others are Client tests.

## 6. Java Provider SDK

Kept consistent with `input/requirements.md` §5 to §9 and, for version 0.4.0, "Web pages through a browser extension over REMOTE" §2.4. Version 0.4.0. The Java SDK is a JNI binding of the library above: every protocol behavior, value and limit in sections 2 to 5 applies unchanged.

### 6.1 Deliverables

| Deliverable | Description |
|---|---|
| Java library `pwc-provider-java` | JPMS module and package `org.bitcoinpurity.pwc.provider`: Provider, LOCAL server, REMOTE server, prompts, backend interface, in-memory backend. No dependencies. The published jar contains the native library `pwc_provider_jni` for linux-x86_64, linux-aarch64, macos-aarch64 and windows-x86_64; a local build contains that of the build platform |
| Maven artifact | `org.bitcoinpurity.pwc:pwc-provider-java` on GitHub Packages (`https://maven.pkg.github.com/BitcoinPurity/pwc-spec`), published by CI from a tag `pwc-provider-java-v<version>` |
| JNI crate `pwc-provider-jni` | `pwc-provider-java/native/`, a `cdylib` over `pwc-provider/` |
| Demo program | `org.bitcoinpurity.pwc.provider.demo.Main`, with the options of the Rust demo binary; `./gradlew run` or the `installDist` start script |

### 6.2 Features

- **Provider**: created from a `WalletBackend`, a `Config` and a `PromptHandler`, or restored from a snapshot. `saveState`, `pairedClients`, `grants`, `revokeGrant`, `unpairClient`, `notify`, `delegatedPrincipals` and `revokeDelegated` behave as their Rust counterparts.
- **Config**: `Config.defaults()` returns the Rust `Config::default()` values, read from the native library; a builder changes single fields.
- **LOCAL server**: `LocalServer.start` binds the endpoint as in section 2.1 and serves in the background; `close` stops accepting and removes the socket file. Connections already open keep running until the Client closes them, as in Rust.
- **REMOTE server**: `RemoteServer.start` serves the Provider's REMOTE pairings as in section 2.6; `pair` takes a pairing URI, blocks while the User decides, and returns the `PairedClient` or throws a `RemoteException` that tells why not. `close` closes the relay connections and ends the calls of `pair` that are waiting; the pairings stay in the Provider's state.
- **Delegation and loopback relay**: as section 2.3 of "Web pages through a browser extension".
- **Prompts**: each prompt reaches the `PromptHandler` on one dedicated thread, in order. The handler may answer at once or later, from any thread. `isWithdrawn()` tells whether the Provider withdrew it. A prompt that is never answered is refused when it is garbage-collected; a handler that throws refuses its prompt.
- **Java backend**: a host implements `WalletBackend` in Java with Java types, byte arrays and hex strings. An exception thrown by a backend method that can fail becomes the request's error: `PwcException` keeps its code, message, details and `retryable`; any other exception gives `INTERNAL_ERROR`. A method that cannot fail in the Rust trait (`wallets`, `account`, `addresses`, `ownsScript`, `isUnspent`, `feeEstimate`, `ownedOutput`) is treated as returning nothing when it throws, and the exception is printed.
- **In-memory backend**: `MemoryBackend.demo()` and all the simulation controls of section 2.3. It implements `WalletBackend`, so a host can wrap it; passed to a Provider directly, it is used without Java callbacks.
- **Resources**: `Provider`, `LocalServer`, `RemoteServer`, `LoopbackRelay` and `MemoryBackend` are `AutoCloseable`; native memory is also released when they are garbage-collected.

### 6.3 Requirements on the host

- Java 25 or later. Run with `--enable-native-access=ALL-UNNAMED` to avoid the JVM's native-access warning.
- The native library is loaded from `java.library.path` when it is there, for example installed next to a packaged application so that it can be signed; otherwise the jar's copy is extracted to a temporary file and loaded.
- As a module, enable native access with `--enable-native-access=org.bitcoinpurity.pwc.provider`, or the name of the module it is merged into.

### 6.4 Known limitations

- Platforms other than the four of the published jar are not supported. Intel Macs (macos-x86_64) are not among them: there is no build agent for them.
- The library does not create PSBTs or signatures for a Java backend; a Java backend does that itself.

# PWC Client (Rust)

## 1. Deliverable

| Deliverable | Description |
|---|---|
| Library `pwc_client` | For applications and for future language SDKs: the LOCAL and REMOTE transports (Client side), typed Core methods, credential store interface, an encrypted REMOTE pairing store, helpers |

## 2. Features

### 2.1 Discovery and connection

- `endpoint_directory()` gives the endpoint directory of LOCAL §3.2; `discover(dir)` lists the `*.sock` files in it as endpoints.
- Before connecting, the endpoint directory must belong to the current user and grant nothing to group or others; otherwise the library does not connect.
- `Connection::open` connects and sends `local.hello`. The Provider's name, version and `max_frame_bytes` are available from the connection. A `delegation` member sent by a Provider of LOCAL v0.1.0 is ignored.

### 2.2 Pairing and authentication

- `pairing_code()` returns 6 random decimal digits. The application shows the code, then calls `pair`, which returns when the User decides in the wallet.
- `authenticate` sends a fresh nonce and the client proof, and compares the server proof in constant time. On a mismatch it closes the connection without sending anything further.
- `Client::connect` and `Client::pair` do the same using a `CredentialStore`: `connect` fails with `NotPaired` when the store holds no credential for the Provider; `pair` saves the new credential; `unpair` deletes it.
- `FileCredentialStore` keeps one file per `provider_id`, created with mode 0600.
- The library never logs or prints a secret, proof or nonce.

### 2.3 Requests

- Any number of requests may be outstanding on a connection; responses are matched by `id`.
- A request larger than the Provider's `max_frame_bytes` is refused locally.
- One typed function per Core method (see `docs/api-contract.md`), and `request(method, params)` for anything else.
- A completed Operation's result is read with a typed accessor for its method. An Operation that ended in another terminal state gives its `PwcError`.

### 2.4 Helpers

- `idempotency_key()` returns a new random `Id`.
- `wait_operation` returns the Operation once it is terminal. It wakes on the Operation's `operation.stateChanged` event and otherwise polls once per second, until a caller-given time limit.
- `list_all_addresses`, `list_all_utxos` and `list_all_transactions` follow `next_cursor` to the last page.
- `subscribe_events` returns a stream that the application reads by pulling. A reader that falls more than 256 events behind is told that events were missed.

### 2.5 REMOTE transport (PWC-TRANSPORT-REMOTE-001 v0.1.0, Client side)

A Client on another device than the wallet reaches it through Nostr relays. After pairing, the typed Core methods, `request`, the Operation accessors, the helpers and the event stream work as over LOCAL.

Pairing:

- `RemotePairing::start(name, relays)` makes a new transport key and `secret`, subscribes on the given relays (1 to 8 `wss:` URLs; `ws:` only for a loopback address), and gives the pairing URI `pwc-remote://…`. The application shows the URI as a QR code or a link; the library does not draw it.
- `wait()` returns when the wallet answers, with the 6-digit SAS. A pairing refused in the wallet gives `USER_REJECTED`; an invitation older than 10 minutes gives `Timeout`. Dropping the invitation, or cancelling `wait`, ends it.
- The application shows the SAS and asks the User whether the wallet shows the same digits, then passes the answer to `confirm(matches)` or `confirm_persisted(matches, store)`. A mismatch gives `ProviderAuthFailed` and discards the key; the application tells the User to remove the pairing in the wallet. No request can be sent before the confirmation.
- An answer that does not carry the invitation's `secret`, or that arrives after the first one, is ignored.

Using a pairing:

- `remote_ping()` (`remote.ping`) tells whether the wallet answers.
- A request that is not answered in 30 seconds fails with `PROVIDER_UNAVAILABLE` (retryable). The wallet may still have received it: repeat it with the same `idempotency_key`.
- A lost relay connection is made again without the application's help.
- `remote_update_relays(relays)` (`remote.updateRelays`) replaces the relays the Client listens on. When the Provider announces new relays of its own (`remote.relaysChanged`), the library follows them.
- `unpair()` sends `remote.unpair` and closes. `close()` keeps a kept pairing.
- Messages over 8192 bytes are split and reassembled (REMOTE §5.6); events are checked for signature, recipient, time window and replay (REMOTE §5.5).

Keeping a pairing:

- `RemotePairingStore::new(directory, wrapping_key)` keeps one pairing in a directory of the application, encrypted and authenticated under a 32-byte key that the application keeps in the platform's key store. Losing the key means pairing again.
- `confirm_persisted` saves the pairing; `restore()` reconnects with it after a restart and checks `client_id` and `session_id` with the wallet. Relay changes are saved as they happen.
- A successful `unpair()`, or a `session.expired` event for the session, deletes it. `forget()` deletes it without the wallet, for a wallet that is gone.
- While a pairing is open, its store is locked; a second `restore` of the same directory fails.
- The library never logs or prints the transport key, the wrapping key, the `secret` or a decrypted message.

## 3. Tests and continuous integration

- Unit and integration tests run against a scripted Provider inside the tests, against the test kit's mock Provider, and end to end against the Rust Provider of `pwc-provider/` with its in-memory wallet.
- The REMOTE tests use the relay of the Provider's tests (`pwc-provider/tests/common/remote.rs`), with a scripted Provider and with the Rust Provider. They cover the Client-side conformance tests R-01, R-02, R-04, R-13, R-16 and R-17, and R-12 end to end.
- The `client` job of `.github/workflows/ci.yml` runs `cargo fmt --check`, `cargo clippy -D warnings` and `cargo test` for `pwc-client`.

## 4. Known limitations

- No automatic reconnection over LOCAL.
- The end-to-end tests use the Provider's in-memory wallet; no test runs against a wallet connected to a real node, or over a public relay.
- REMOTE: the MOBILE additions (`return`, `wake_url`) are not implemented; a `remote.paired` sent in parts is not accepted.
- macOS and Linux only.

# Python binding of the Client (pwc-client-ffi)

## 1. Deliverables

| Deliverable | Description |
|---|---|
| Feature `uniffi` of `pwc_client` | The UniFFI annotations of the public interface and the few adapters a binding needs |
| Library `pwc_client_ffi` | The C dynamic library that the generated bindings load |
| Program `uniffi-bindgen` | Generates the bindings from the built library |

## 2. Using it from Python

- Build and generate as `pwc-client-ffi/README.md` says. The result is `pwc_client.py` and the shared library in one directory; put that directory on the Python path and `import pwc_client`.
- Every method that is `async` in Rust is a coroutine; call it with `await` inside an `asyncio` event loop.
- Records are Python data classes with the Rust field names. Amounts are `int`. Enumerations are Python enumerations; an enumeration whose variants carry data, such as `FeePolicy` and `ErrorCode`, has one class per variant.
- A failure raises `pwc_client.Error`; each variant is a subclass, such as `Error.Pwc`, `Error.NotPaired` and `Error.ConnectionClosed`. `Error.Pwc` carries the `PwcError` as `e[0]`; its `code` is an `ErrorCode`.
- `CredentialStore` is a base class with `load`, `save` and `delete`. An exception raised by an implementation that is not a `pwc_client.Error` becomes `Error.Io` with the exception's text.
- The result of a terminal Operation is read with the methods of `Operation`, as in Rust.
- REMOTE: `await RemoteInvitation.start(name, relays)`, `invitation.uri()`, `await invitation.wait()` giving a `RemoteComparison`, `comparison.sas()`, `await comparison.confirm(matches)` or `await comparison.confirm_persisted(matches, store)`. `RemotePairingStore(directory, wrapping_key)` takes the key as `bytes`; `await store.restore()`, `store.forget()`. `await client.remote_ping()` and `await client.remote_update_relays(relays)`. Cancelling the task that awaits `wait()` ends the invitation.

## 3. Known limitations

- No wheel: the application ships the generated module and the shared library itself.
- macOS and Linux only.

# Web pages through a browser extension

Kept consistent with `input/requirements.md`, "Web pages through a browser extension over REMOTE". Milestones 1 to 5 are implemented. A web page uses a wallet through a browser extension, which is a REMOTE Client paired as a delegator (PWC-TRANSPORT-BROWSER-001 v0.2.0 §7). The extension itself is not a deliverable of this repository.

## 1. Deliverables

| Deliverable | Milestone | Description |
|---|---|---|
| Delegation in `pwc_provider` | 1 | The Provider side of delegated principals over REMOTE (PWC-TRANSPORT-REMOTE-001 v0.2.0 §4.6, §6.2), switched on by `Config.delegation` |
| Library `pwc_loopback_relay` | 2 | `pwc-loopback-relay/`: a relay that a desktop Provider runs on `127.0.0.1` for Clients on the same computer (REMOTE §5.7) |
| Demo binary option `--delegation` | 1 | Sets `Config.delegation` |
| Demo binary options | 2 | `--loopback-relay` and `--loopback-relay-port N` |
| Java Provider SDK 0.4.0 | 3 | Milestones 1 and 2 from Java |
| Package `pwc-client-js` | 4 | `pwc-client-js/`: a REMOTE Client in TypeScript, delegator operations included, for web pages, Manifest V3 service workers and Node.js 22 or later. Marked `private`, not published |
| Documents | 5 | PWC-CLIENT-GUIDE-001 §5.2, a browser extension over REMOTE, quoting `pwc-client-js/examples/guide.ts`; the demo Provider and that example in the test kit of PWC-CONFORMANCE-001 §3 and §4 |

## 2. Features

### 2.1 Delegation in the Provider

- Off by default. Off, a pairing URI with `delegator=1` is refused before any prompt, and `remote.openDelegate` gives `UNSUPPORTED_OPERATION`.
- The delegator's pairing prompt shows, next to the SAS, that the application will act on behalf of websites, that the wallet will trust the website identities it reports, and that each website still needs its own permission.
- `remote.openDelegate` opens a delegated session for an origin. The pair (delegator, origin) keeps one delegated `client_id`, with its own grants; a `private` principal is deleted with its grants when its session ends. `remote.delegated` carries one Core request of a delegated session; `remote.delegatedEvent` carries its events; `remote.closeDelegate` ends it.
- Prompts of a delegated request show the origin as the requester and the delegator as the path the request came through.
- Limits: 64 open delegated sessions per pairing; 16 unanswered requests per principal and 64 per pairing. `prompt_limit` applies to each delegated principal, and once more to all of one delegator's principals together.
- The host lists a delegator's origins and revokes them one by one; revoking ends the origin's open sessions after `session.expired`. Unpairing a delegator deletes all of its principals.
- The saved state keeps the non-private delegated principals and their grants. Open delegated sessions and private principals are not saved.

### 2.2 Loopback relay

- Listens on `127.0.0.1`, port 27180 by default; the host may choose another, or 0 for any free port.
- Forwards events of kind 27180 to the subscriptions open at that moment and stores nothing. A subscription must name kind 27180 and at least one `#p` key.
- At most 128 connections, 8 subscriptions per connection and 262144 bytes per message.
- Refuses with HTTP 403 a WebSocket handshake whose `Origin` is `null` or an `http` or `https` origin, so that web pages cannot use it; native applications and browser extensions are accepted.
- The process opens a TCP listener only when the relay is started.

### 2.3 Java Provider SDK 0.4.0

The delegation switch, the delegator flag of the pairing prompt, the origin and path in prompts, listing and revoking delegated origins, and starting and stopping the loopback relay. The demo program takes the new options of the Rust demo binary.

### 2.4 `pwc-client-js`

- Invitation, SAS and confirmation; Core requests; events; `remote.ping`, `remote.updateRelays` and `remote.unpair`; and for a delegator pairing `openDelegate`, `delegated`, `closeDelegate` and delegated events.
- Protocol behavior as `pwc-client` (section 2.5 of "PWC Client (Rust)"): signatures, NIP-44 version 2, parts, replay checks, reconnection, NIP-42, one event at a time, pauses after rate-limit refusals, 30 seconds per request.
- Uses no DOM and no Node.js interface. All state goes through a storage interface the caller supplies, saved before it takes effect outside; `resume(storage)` continues after the process was ended.
- Never logs a key, the `secret` or a decrypted message.
- `close()` stops an invitation or a pairing without deleting it, as when the process ends.

## 3. Tests and continuous integration

- Milestone 1: tests R-19 to R-25, R-27 to R-32 and the Provider side of R-33, driven by the REMOTE Client of the Provider's tests, and a test for each rule of section 2.1.
- Milestone 2: R-34 to R-38, and pairing and requests between `pwc-client` and `pwc-provider` through the relay. The tests that used the plain test relay, and `remote_peer`, use the loopback relay; a recording relay of the tests remains for those that look at what a relay accepted. A new CI job `loopback-relay`.
- Milestone 3: the Java tests start and stop a loopback relay and pair through it with `remote_peer --delegator`, which opens a delegated session, has a permission request prompted with its origin, and closes it; every new method of the SDK; the demo program with `--delegation` and `--loopback-relay-port`. The existing `java-sdk` jobs run them on the four platforms; the tests that start the demo program are skipped on Windows, where it has no `--dir`.
- Milestone 4: the test kit's vectors, the official NIP-44 vectors, the Client tests R-01, R-02, R-04, R-13, R-16, R-17, R-26 and the Client side of R-33, and end-to-end tests through the loopback relay against the Rust demo binary. A new CI job `client-js`.
- Milestone 5: the example of PWC-CLIENT-GUIDE-001 §5.2 runs against the Rust demo binary in the `client-js` job, which also checks that the guide quotes it as it is.
- BROWSER tests B-01 to B-21 need a browser and an extension and are not run here.

# Node.js Provider SDK

Kept consistent with `input/requirements.md`, "Node.js Provider SDK". Version 0.1.0. The Node.js SDK is a Node-API binding of `pwc-provider` with the interface of the Java Provider SDK 0.4.0 (section 6, and section 2.3 of "Web pages through a browser extension"): every protocol behavior, value and limit of sections 2 to 5 of the first part applies unchanged.

## 1. Deliverables

| Deliverable | Description |
|---|---|
| npm package `@bitcoinpurity/pwc-provider-node` | `pwc-provider-node/`: an ES module package with type declarations: Provider, LOCAL server, REMOTE server, loopback relay, prompts, backend interface, in-memory backend, errors. No dependencies. The published package contains the native library `pwc_provider_node.node` for linux-x86_64, linux-aarch64, macos-aarch64 and windows-x86_64; a local build contains that of the build platform |
| Published package | On GitHub Packages (`https://npm.pkg.github.com`), published by CI from a tag `pwc-provider-node-v<version>` |
| Binding crate `pwc-provider-node` | `pwc-provider-node/native/`, a `cdylib` over `pwc-provider/` and `pwc-loopback-relay/`, with napi-rs 3 |
| Demo program | `dist/demo.js`, the package's `pwc-provider-node-demo` command, with the options of the Rust demo binary |

## 2. Features

- **Provider**: `Provider.create(backend, config, prompts)` or `Provider.withState(backend, config, prompts, snapshot)`. `saveState`, `config`, `pairedClients`, `grants`, `revokeGrant`, `unpairClient`, `notify`, `delegatedPrincipals` and `revokeDelegated` behave as their Rust counterparts. `close()` releases the handle; servers and their connections keep the Provider running.
- **Config**: `defaultConfig()` and `defaultLimits()` return the Rust defaults as new plain objects, changed with a spread. An invalid configuration throws `TypeError`.
- **LOCAL server**: `LocalServer.start(provider, { directory?, providerId? })` binds the endpoint as in section 2.1 and serves in the background; `close()` resolves once the socket file is removed. Connections already open keep running.
- **REMOTE server**: `RemoteServer.start(provider, relays, { providerId? })`; `pair(uri)` resolves with the `PairedClient` or rejects with a `RemoteError` that tells why not; `close()` closes the relay connections and rejects the waiting calls of `pair`.
- **Delegation and loopback relay**: as section 2.3 of "Web pages through a browser extension"; `LoopbackRelay.start(port)` resolves once the relay listens.
- **Prompts**: the handler receives each prompt on the main JavaScript thread, in order, and may answer at once or later. A handler that throws or whose Promise rejects refuses its prompt, and the error is printed. A prompt that is never answered is refused when it is garbage-collected; a second answer throws.
- **JavaScript backend**: an object with the methods of `WalletBackend`; each returns its value or a Promise of it, and `wallet` may be left out. A `PwcError` thrown by a method that can fail becomes the request's error with its code, message, details and `retryable`; any other exception, and an invalid value, is printed and gives `INTERNAL_ERROR`. A method that cannot fail in the Rust trait (`wallets`, `wallet`, `account`, `addresses`, `ownsScript`, `isUnspent`, `feeEstimate`, `ownedOutput`) is treated as answering nothing when it fails.
- **In-memory backend**: `MemoryBackend.demo()` and all the simulation controls of section 2.3 of the first part. It implements `WalletBackend`, so a host can wrap it; given to a Provider directly, it is used without JavaScript calls.
- **Process lifetime**: an open server or relay keeps the Node.js process running until it is closed.

## 3. Requirements on the host

- Node.js 22 or later, on one of the four platforms of the package.
- The native library is loaded from the package's `natives/<os>-<arch>/`, or from the path in the environment variable `PWC_PROVIDER_NODE_LIBRARY`.

## 4. Tests and continuous integration

- `node:test` tests in `pwc-provider-node/test/` cover every class and method, the backend callbacks of a synchronous and an asynchronous JavaScript backend, the five prompt kinds, REMOTE pairings with `remote_peer` of `pwc-provider/` (delegator included, through a loopback relay started from Node.js), and the demo program, which passes `pwc-testkit/local_runner.py --pair --allow-destructive` with no failure. The tests that start the demo program are skipped on Windows, where it has no `--dir`.
- CI jobs `node-sdk` (the four platforms), `node-sdk-package` and `node-sdk-publish` (on the tag).

## 5. Known limitations

- Platforms other than the four of the package are not supported; Bun, Deno and browsers are not.
- The library does not create PSBTs or signatures for a JavaScript backend; a JavaScript backend does that itself.
- A JavaScript backend method that does not answer holds up the Core requests, which wait for it on a Provider thread.

# React Native Provider SDK

Kept consistent with `input/requirements.md`, "React Native Provider SDK". Version 0.1.0. The React Native SDK is a UniFFI binding of `pwc-provider` served over REMOTE: every protocol behavior, value and limit of sections 2 to 5 of the first part, of its REMOTE transport (section 2.6) and of delegation (section 2.1 of "Web pages through a browser extension") applies unchanged.

## 1. Deliverables

| Deliverable | Description |
|---|---|
| npm package `@bitcoinpurity/pwc-provider-rn` | `pwc-provider-rn/`: an ES module package with type declarations: Provider, REMOTE server, prompts, backend interface, in-memory backend, errors. It contains `libpwc_provider_rn.so` for Android arm64-v8a, armeabi-v7a and x86_64, `ios/pwc_provider_rn.xcframework` for iOS devices and simulators, the podspec `PwcProviderRn.podspec` and the Android library project that packages the `.so` files. Dependency `@ubjs/core`; the app also installs `@ubjs/react-native` |
| Published package | On GitHub Packages (`https://npm.pkg.github.com`), published by CI from a tag `pwc-provider-rn-v<version>` |
| Binding crate `pwc-provider-rn` | `pwc-provider-rn/rust/`, a `cdylib` over `pwc-provider/` with UniFFI 0.31 annotations |
| Example `loopback_relay` | `cargo run --example loopback_relay` in `pwc-provider-rn/rust/`: a loopback relay on a free port, which prints its URL; for the tests |

## 2. Features

- **Provider**: `Provider.create({ backend, onPrompt, config?, state? })` creates a Provider, or restores one from `state`, the string `saveState()` returned. `pairedClients`, `grants`, `revokeGrant`, `unpairClient`, `delegatedPrincipals`, `revokeDelegated` and `notify` behave as their Rust counterparts. `close()` refuses the prompts that are waiting and those that come later, and releases the handle; a REMOTE server keeps serving until it is closed.
- **Config**: `defaultConfig()` returns the Rust defaults of the REMOTE items as a new object. `config` of `Provider.create` gives only the items to change; `limits` is merged item by item. An invalid value throws `TypeError`.
- **REMOTE server**: `RemoteServer.start(provider, { relays, providerId? })` connects to the relays and serves the pairings the Provider has. `pair(uri)` resolves with the `PairedClient` once the User approved and the Client was told, or rejects with a `RemoteError` that tells why not; `close()` closes the relay connections and rejects the waiting calls of `pair`.
- **Delegation**: with `config.delegation` true a Client may pair as a delegator; the pairing prompt has `isDelegator`, permission prompts of a website have `requester.delegation`, and `delegatedPrincipals` and `revokeDelegated` manage its websites.
- **Prompts**: `onPrompt` receives each prompt on the JavaScript thread, in order, and the prompt may be answered at once or later. A handler that throws, or whose Promise rejects, refuses its prompt, and the error is printed with `console.error`. A prompt that is never answered is refused when it is garbage-collected; a second answer throws.
- **TypeScript backend**: an object with the methods of `WalletBackend`; each returns its value or a Promise of it, and `wallet` may be left out. A `PwcError` thrown by a method that can fail becomes the request's error with its code, message, details and `retryable`; any other exception, and an invalid value, is printed with `console.error` and gives `INTERNAL_ERROR`. A method that cannot fail in the Rust trait (`wallets`, `wallet`, `account`, `addresses`, `ownsScript`, `isUnspent`, `feeEstimate`, `ownedOutput`) is treated as answering nothing when it fails.
- **In-memory backend**: `MemoryBackend.demo()` and all the simulation controls of section 2.3 of the first part. It implements `WalletBackend`, so a host can wrap it; given to a Provider directly, it is used without JavaScript calls.

## 3. Requirements on the host

- React Native 0.83 or later with the new architecture and Hermes; `@ubjs/react-native` 0.31.0-8 as a direct dependency of the app (React Native's autolinking reads only the app's own `package.json`), then `pod install` or a Gradle sync.
- Android 7.0 (SDK 24) or later on arm64-v8a, armeabi-v7a or x86_64; iOS 15.1 or later.
- The host keeps `saveState()` in the platform's secure storage: it contains the transport private keys of the pairings, which REMOTE §3 requires to be kept where other applications cannot read them.
- The host closes the REMOTE server when the app goes to the background and starts it again when it returns, if it wants the connections to come back at once rather than after their reconnection delay (up to 60 seconds, section 2.6 of the first part).

## 4. Tests and continuous integration

- `node:test` tests in `pwc-provider-rn/test/`, on Node.js over the `napi` bindings, cover every class and method, the backend callbacks of a synchronous and an asynchronous TypeScript backend, the four prompt kinds and delegation, end to end with `pwc-client-js` as the Client through the loopback relay of the example program.
- CI jobs `rn-sdk` (Linux tests), `rn-sdk-android` and `rn-sdk-ios` (the release libraries), `rn-sdk-package` and `rn-sdk-publish` (on the tag).

## 5. Known limitations

- The tests run on Node.js, not on Hermes, a device or a simulator: CI only builds the Android and iOS libraries.
- `pwc.getCapabilities` reports `provider.platform` `desktop` (requirements, open question RN-1).
- The library does not create PSBTs or signatures for a TypeScript backend; a TypeScript backend does that itself.
- A TypeScript backend method that does not answer holds up the Core requests, which wait for it on a Provider thread.
- A backend value of another type than the declared one, such as an object for an array, cannot be converted by the generated bindings; the method then does not answer. The TypeScript types rule such a value out.
