# API contract: pwc-provider

This document states the interface of this implementation and the values it chooses where the specifications leave a choice. Field definitions, types and error-code meanings are those of `specs/PWC-Core-v0.2.1-EN.md`, `specs/PWC-Transport-Local-v0.2.0-EN.md`, `specs/PWC-Transport-Remote-v0.2.0-EN.md` and `pwc-schema/`, and are not repeated here.

## 1. Transport

| Item | Value |
|---|---|
| Transport | LOCAL v0.2.0, protocol `pwc-local/1` |
| `provider_id` | The id passed to `local::bind` or `local::bind_pipe`, reported by `local.hello`; `PROVIDER_ID` (`pwc-provider`) for the demo binary |
| Endpoint | macOS and Linux: `<endpoint directory>/pwc-provider.sock`; directory 0700, socket 0600. Windows: `\\.\pipe\pwc-<sid>-pwc-provider`, first instance with `FILE_FLAG_FIRST_PIPE_INSTANCE`, `PIPE_REJECT_REMOTE_CLIENTS`, byte mode, DACL `D:P(A;;GA;;;<sid>)` |
| `max_frame_bytes` | 1048576 |
| JSON-RPC errors | `-32700` for a parse error; `-32600` for an invalid request, a batch or a duplicate outstanding id; `1000` for everything else, with the complete `PwcError` as `data` and `message` equal to `data.message` |

### 1.1 `local.*` methods

| Method | Connection state | Notes |
|---|---|---|
| `local.hello` | New | Must be the first request. Without a common protocol: `UNSUPPORTED_OPERATION`, then close. Malformed parameters: `INVALID_ARGUMENT`, connection kept |
| `local.pair` | After hello | One pairing prompt per connection; a second request gets `RATE_LIMITED`. An unknown member, such as `delegator` of LOCAL v0.1.0, gets `INVALID_ARGUMENT` without a prompt |
| `local.authenticate` | After hello | One attempt per connection. Failure: `UNAUTHENTICATED` with fixed content, answered after 100 ms, then close. Malformed parameters: `INVALID_ARGUMENT`, then close |
| `local.unpair` | Authenticated | Answers `{"unpaired": true}`, then closes every connection of the Client |

Other rules:

- First request on a new connection is not `local.hello`: `UNAUTHENTICATED`, then close.
- A Core method after hello but before authentication: `UNAUTHENTICATED`, connection kept.
- `local.hello` again, or `local.pair` or `local.authenticate` after authentication: `UNSUPPORTED_OPERATION`, connection kept.
- `local.authenticate` while pairing is in progress: `UNSUPPORTED_OPERATION`.
- An unknown `local.*` method after authentication: `UNSUPPORTED_METHOD`.
- A frame longer than `max_frame_bytes`: `PAYLOAD_TOO_LARGE` with `id` `null`, then close.
- Rate limits:
  - pairing prompts per peer process: at most 10 per 60 seconds;
  - failed authentications per peer process: at most 10 per 60 seconds;
  - over the limit: `RATE_LIMITED`; for authentication the connection is also closed.

### 1.2 REMOTE

| Item | Value |
|---|---|
| Transport | REMOTE v0.2.0, pairing URI version 1, the Provider side. Delegation: "Web pages through a browser extension", section 1 |
| `provider_id` | The id passed to `remote::start`, reported in `remote.paired` |
| Relays | `wss:` URLs; `ws:` only to `localhost` or a loopback address. 1 to 8 in a list, after duplicates are removed. `remote.paired` announces the relays given to `remote::start` |
| Event | Kind 27180, tags exactly `[["p", <recipient>]]`, `created_at` the current time, content NIP-44 version 2 |
| `max_message_bytes` | 1048576 |
| Splitting | A message above 8192 bytes goes out in parts of at most 6000 bytes |
| JSON-RPC errors | As for LOCAL in section 1 |

Pairing, `Remote::pair(uri)`:

| Outcome | Result | Sent to the Client |
|---|---|---|
| The URI is malformed, of another version, or its relay list is not accepted | `RemoteError::InvalidUri`, no prompt | Nothing |
| The User refuses | `RemoteError::Refused` | `remote.pairingRejected`, once, without waiting for a relay |
| No answer within `pairing_timeout` (300 seconds) | `RemoteError::Expired` | Nothing |
| The User approves; within 10 seconds a relay of the Provider confirms the subscription (`EOSE`) and then a relay of the Client accepts the event (`OK` true) | The `PairedClient` | `remote.paired` |
| The User approves, and that does not happen in time: no relay is reached, or the Client's relays refuse the event | `RemoteError::RelayUnavailable`; no pairing is kept | Nothing, or a `remote.paired` that no pairing stands behind |

The `return` parameter of the URI and unknown parameters are ignored.

Events that are dropped without an answer: another kind; a `pubkey` that is not the paired Client's; tags other than the one `p` tag with the pairing's key; `created_at` more than 300 seconds from the Provider's clock; an invalid id or signature; an id seen in the last 600 seconds; content that does not decrypt.

Parts: a part is dropped when it is malformed, when its `count` differs from the first part's, or when its `index` was already received. A message is forgotten when it is not complete 120 seconds after its first part, or when one more part would bring the parts held for the pairing above `max_message_bytes`.

| Method | Notes |
|---|---|
| `remote.ping` | Answers `{}` |
| `remote.updateRelays` | Replaces the Client's relays for this pairing and answers `{}` on the new relays. A list that is not accepted: `INVALID_ARGUMENT`, and the relays stay |
| `remote.unpair` | Deletes the pairing and revokes the Client's grants, answers `{"unpaired": true}`, then stops listening |
| Core methods | As in section 3, in the pairing's session |
| `remote.openDelegate`, `remote.delegated`, `remote.closeDelegate` | "Web pages through a browser extension", section 1 |
| `local.*` and unknown `remote.*` methods | `UNSUPPORTED_METHOD` |

Other rules:

- A request while 16 requests of its session, the pairing's own or a delegated one, or 64 requests of the pairing are unanswered: `RATE_LIMITED`. A request with the id of an unanswered request: `-32600`.
- A plaintext that is not JSON: `-32700` with `id` `null`. A batch or a message that is not a request: `-32600`. A notification from the Client is ignored.
- `pwc.event` is sent to a Client holding `events:read`. When the pairing's output buffer (`event_buffer`) is full, the event is dropped.
- Relay connections: one per pairing and relay. Reconnection after 1 second, doubling to at most 60. A ping every 30 seconds; a connection silent for 90 seconds is replaced, and so is one on which a relay message above 262144 bytes arrives. A connection that is no longer used waits up to 2 seconds for the relay's `OK` to the events it sent, then closes.
- An `EVENT` is sent after the relay's `OK` to the one before, of either value, or 2 seconds after that one was sent.
- An event sent more than 30 seconds after it was signed is signed again, with a new `created_at` and `id`, unless another relay of the pairing answered it with `OK` true; then it is not sent.
- After the relay refused an event with `OK` false and a reason that starts with `rate-limited`, the connection sends nothing for 30 seconds. Then it sends the refused events again, the oldest first, each after the relay's `OK` to the one before, and after them the events that waited. A second refusal of an event makes the pause 60 seconds; after a third the event is given up. An event refused for another reason, `banned` included, is not sent again, except after NIP-42 authentication.
- NIP-42: an `AUTH` challenge is answered with an event signed by the pairing's transport key; the subscription is then sent again, and each event the relay refused with `auth-required` once more.

## 2. Capabilities (`pwc.getCapabilities`)

| Field | Value |
|---|---|
| `pwc_version` | `0.2.1` |
| `provider` | `{"name":"PWC Provider","version":"<crate version>","platform":"desktop"}` |
| `profiles` | `pwc-core-read-v1`, `pwc-psbt-signer-v1` |
| `supported_networks` | `mainnet`, `signet`, `regtest` |
| `methods` | The 24 methods of section 3 |
| `features` | `coin_control`, `watch_only`, `event_push` |
| `scopes` | All 11 scopes of Core §6 |
| `script_types` | `p2wpkh`, `p2pkh` |
| `message_formats` | `bip322-simple`, `legacy` |
| `limits.max_page_size` | 100 |
| `limits.max_psbt_bytes` | 100000 |
| `limits.max_combine_psbts` | 5 |
| `limits.max_raw_transaction_bytes` | 400000 |
| `limits.max_message_bytes` | 65536 |
| `limits.max_concurrent_operations` | 8 |
| `limits.operation_retention_seconds` | 86400 |
| `limits.high_fee_rate` | `"500000"` (500 sat/vB) |

## 3. Methods

| Method | Scope | Returns | Notes |
|---|---|---|---|
| `pwc.getCapabilities` | — | Synchronous | |
| `session.getInfo` | — | Synchronous | |
| `session.requestPermissions` | — | Operation | Always prompts; no prompt-free shortcut. Unknown wallet or account ids are ignored silently |
| `session.getPermissions` | — | Synchronous | Every grant, including revoked and expired ones |
| `session.revokePermissions` | — | Synchronous, idempotent | |
| `wallet.list` | `wallets:read` | Synchronous | |
| `account.list` | `wallets:read` | Synchronous | |
| `account.getBalance` | `balances:read` | Synchronous | |
| `address.getReceiveAddress` | `addresses:read` | Synchronous | The first unused receive address |
| `address.create` | `addresses:create` | Synchronous, idempotent | |
| `address.list` | `addresses:read` | Synchronous, paginated | |
| `utxo.list` | `utxos:read` | Synchronous, paginated | |
| `transaction.list` | `transactions:read` | Synchronous, paginated | Newest first |
| `transaction.get` | `transactions:read` | Synchronous | |
| `psbt.create` | `psbt:create` | Operation, completed synchronously | Reserves the inputs for 10 minutes |
| `psbt.releaseReservation` | `psbt:create` | Synchronous, idempotent | |
| `psbt.sign` | `psbt:sign` | Operation | Approval of every transaction |
| `psbt.combine` | — | Synchronous | |
| `psbt.finalize` | — | Synchronous | |
| `transaction.broadcast` | `transactions:broadcast` | Operation, completed synchronously | |
| `message.sign` | `messages:sign` | Operation | Approval of every message |
| `message.verify` | — | Synchronous | |
| `operation.get` | — | Synchronous | |
| `operation.cancel` | — | Synchronous, idempotent | |

Methods in each account's `AccountSummary.methods`:

| Account | Unsupported methods |
|---|---|
| P2WPKH signing account | None |
| P2PKH signing account | `psbt.create`, `psbt.releaseReservation`, `psbt.sign` |
| P2WPKH watch-only account (`can_sign: false`) | `psbt.sign`, `message.sign` |

A method an account does not support fails with `UNSUPPORTED_OPERATION`.

## 4. Choices left open by the specifications

| Open point | Choice | Reference |
|---|---|---|
| Unknown parameter members | Rejected with `INVALID_ARGUMENT` | Core §3.1 |
| Operation-returning methods on a locked wallet | `WALLET_LOCKED` directly; `awaiting_unlock` is not used | Core §8 |
| Fee rate above `high_fee_rate`, undeterminable fee, nondefault sighash | `POLICY_VIOLATION` | Core §8.3 |
| Fee rate below the minimum of 1000 sat/kvB | `POLICY_VIOLATION` | Core §3.4 |
| `wallet_estimate` | The backend supplies a rate for `target_blocks`; `STATE_UNAVAILABLE` if it has no estimate | Core §8.3 |
| Method-specific check failures | Direct error, no Operation. Exceptions: a broadcast refused by the backend or an unreachable backend gives a `failed` Operation, and so does a failure after approval | Core §9.1 |
| Approval prompt rate | At most 10 per Client per 60 seconds, checked at check 9 | Core §12, item 13 |
| Approval time limit | 300 seconds | Core §9.1 |
| Pagination cursors | Stateless: an offset with an HMAC binding method, account and Client; misuse gives `INVALID_ARGUMENT` | Core §8 |
| Revoked and expired grants | Retained, so that `PERMISSION_REVOKED` can be told apart | Core §8, check 6 |
| Reservations | Implemented for 10 minutes; reserved UTXOs are reported as `locked` | Core §8.3 |
| A grant choice with no scope | Treated as a refusal; the Operation becomes `rejected` | — |
| A grant choice on another network than requested | Treated as a refusal | Core §8.1 |
| Operations awaiting approval when a snapshot is loaded | `failed`, `INTERNAL_ERROR`, `retryable: true` | — |
| Unfinished Operations when their grant is revoked or expires | `failed` with `PERMISSION_REVOKED` at once; the prompt is withdrawn | Core §7, step 6 |
| Unfinished Operations at `local.unpair` | The same, including `session.requestPermissions` | LOCAL §5.7 |
| Unfinished Operations at `remote.unpair` | The same | REMOTE §6 |
| Transport keys of a REMOTE pairing | The Client's key is pinned at pairing; the Provider's is new for each pairing | REMOTE §3 |
| Requests of one REMOTE pairing | Run concurrently, at most 16 unanswered | REMOTE §8 |
| Idle REMOTE pairings | Never ended by the Provider | REMOTE §7 |

## 5. Signing and messages

### 5.1 Order of checks of `psbt.sign`

Before the order of Core §8.3, the account's support for `psbt.sign` is checked:

1. The account does not support `psbt.sign`: `UNSUPPORTED_OPERATION`
2. PSBT version other than 0: `UNSUPPORTED_PSBT_VERSION`; unparsable: `PSBT_VALIDATION_FAILED`
3. `input_indexes` duplicated or out of range: `INVALID_ARGUMENT`
4. A target input is not an output of the account on its network: `UNSUPPORTED_OPERATION`
5. Script other than P2WPKH, or a nonstandard sighash value: `UNSUPPORTED_SCRIPT`
6. Previous-output data in the PSBT differs from the wallet's, or outputs exceed inputs: `PSBT_VALIDATION_FAILED`
7. Net outflow above `max_amount_sats_per_request`: `GRANT_CONSTRAINT_VIOLATED`
8. Fee rate too high, undeterminable fee, or a sighash other than `SIGHASH_ALL`: `POLICY_VIOLATION`

Inputs that already carry the account's signature are not signed again. If only such inputs are targeted, the result is a success with an empty `signed_input_indexes`.

### 5.2 Message signatures

| Format | Address type | Signature encoding |
|---|---|---|
| `bip322-simple` | P2WPKH | BIP-322 simple: the consensus-encoded witness stack, in base64 |
| `legacy` | P2PKH | The 65-byte compact signature in base64, with the prefix `Bitcoin Signed Message:\n` |

Order of checks of `message.sign`: account support → address parses (else `INVALID_ARGUMENT`) → address network (else `NETWORK_MISMATCH`) → format supported and matching the address type (else `UNSUPPORTED_OPERATION`) → address owned by the account (else `INVALID_ARGUMENT`).

Order of checks of `message.verify`: network supported (else `UNSUPPORTED_OPERATION`) → address parses → address network → format and address type → signature decodes (else `INVALID_ARGUMENT`) → `valid`.

## 6. Demo data

`MemoryBackend::demo()` creates, for each network `<net>` (`mainnet`, `signet`, `regtest`):

| Wallet | Account | Script | Can sign | Initial confirmed funds |
|---|---|---|---|---|
| `w-<net>-main`, software | `a-<net>-wpkh` | P2WPKH | Yes | Two UTXOs of 1000000 and 500000 sat |
| | `a-<net>-pkh` | P2PKH | Yes | 200000 sat |
| `w-<net>-watch`, watch-only | `a-<net>-watch` | P2WPKH | No | 300000 sat |

Each chain is at height 1000, and the `wallet_estimate` fee rate is 2000 sat/kvB (changed with `MemoryBackend::set_fee_estimate`). Keys derive from fixed seeds and are for testing only.

## 7. Library interface

```rust
let (provider, prompts) = Provider::new(backend, Config::default());
let (provider, prompts) = Provider::with_state(backend, Config::default(), &snapshot)?;
let snapshot: Vec<u8> = provider.save_state();

let endpoint = local::bind(&dir, "pwc-provider")?;
local::serve(provider.clone(), endpoint).await;

provider.notify(BackendEvent::BalanceChanged { account_id });   // the host reports a wallet change; queued, returns at once
provider.revoke_grant(&grant_id);                                // the User revokes a grant in the wallet
provider.unpair_client(&client_id);                              // the User unpairs a Client in the wallet
provider.paired_clients();                                       // the list of paired Clients (LOCAL §5.7)

let remote = remote::start(provider.clone(), "pwc-provider", &relays)?;   // inside a Tokio runtime; serves the stored pairings
let client: PairedClient = remote.pair("pwc-remote://…").await?;          // prompts the User, then sends remote.paired
drop(remote);                                                             // closes the relay connections; the pairings stay in the state
```

`remote::start` fails with `RemoteError::InvalidRelay` for an empty list, more than 8 relays or a URL that is not accepted. Keep at most one `Remote` per Provider. `PairedClient.remote` and `Requester.remote` hold the Client's transport key and relays for a REMOTE pairing and are `None` for a LOCAL one; a REMOTE pairing has an empty `peer`. `remote::sas(client_key, provider_key, secret)` computes the code of REMOTE §4.4.

Backend methods are never called concurrently with each other. They are called without the Provider's state lock: while one waits, the handshake, pairing, `local.unpair`, prompt answers and the host's calls above go on, and a backend method may call `notify`. A panic while handling a Core request is answered with `INTERNAL_ERROR`.

## 8. Java Provider SDK

Module and package `org.bitcoinpurity.pwc.provider`, version 0.4.0. Sections 1 to 7 apply unchanged; delegation and the loopback relay are in section 3 of "Web pages through a browser extension" below. "Nullable" means the field is `null` when the Rust field is `None`.

### 8.1 Provider and server

| Member | Rust counterpart | Notes |
|---|---|---|
| `Provider.create(WalletBackend, Config, PromptHandler)` | `Provider::new` | |
| `Provider.withState(WalletBackend, Config, PromptHandler, byte[])` | `Provider::with_state` | Throws `StateException` with kind `CORRUPT` or `UNSUPPORTED_VERSION` |
| `byte[] saveState()` | `save_state` | |
| `Config config()` | `config` | |
| `List<PairedClient> pairedClients()` | `paired_clients` | |
| `List<Grant> grants()` | `grants` | |
| `boolean revokeGrant(String grantId)` | `revoke_grant` | |
| `void unpairClient(String clientId)` | `unpair_client` | |
| `void notify(BackendEvent)` | `notify` | |
| `void close()` | dropping the `Arc` | Releases this handle; servers and connections keep their own references |
| `LocalServer.PROVIDER_ID` | `PROVIDER_ID` | `"pwc-provider"` |
| `Optional<Path> LocalServer.defaultDirectory()` | `local::default_directory` | Empty on Windows |
| `LocalServer.start(Provider)`, `start(Provider, String providerId)` | `local::bind` in the default directory, or `local::bind_pipe` on Windows; then `local::serve` | `local.hello` reports `providerId`, or `PROVIDER_ID` without it |
| `LocalServer.start(Provider, Path dir)`, `start(Provider, Path dir, String providerId)` | `local::bind` and `local::serve` | macOS and Linux; `UnsupportedOperationException` on Windows |
| `EndpointException` | `EndpointError` | Kind `UNSAFE_DIRECTORY`, `PATH_TOO_LONG`, `ALREADY_RUNNING`, `NAME_TAKEN` (Windows) or `IO`, and the path or pipe name |
| `Path path()`, `void close()` | `Endpoint::path`, dropping `serve` | The socket path or pipe name; `close` returns after the socket file is removed |
| `RemoteServer.start(Provider, List<String> relays)`, `start(Provider, String providerId, List<String> relays)` | `remote::start` | `PROVIDER_ID` without `providerId`. `wss:` URLs, or `ws:` URLs on a loopback host. Throws `RemoteException` with kind `INVALID_RELAY` |
| `PairedClient pair(String uri)` | `Remote::pair` | Blocks until the pairing is made or fails. Throws `RemoteException`; `IllegalStateException` when the server is closed, also while the call waits |
| `void close()` of `RemoteServer` | dropping the `Remote` | Closes the relay connections; the pairings stay in the Provider's state |
| `RemoteException` | `RemoteError` | Kind `INVALID_RELAY`, `INVALID_URI`, `REFUSED`, `EXPIRED`, `RELAY_UNAVAILABLE` or `DELEGATION_DISABLED` |

`Config` (record, `Config.defaults()`, `toBuilder()`): `providerName`, `providerVersion`, `limits`, `helloTimeout`, `authTimeout`, `pairingTimeout`, `approvalTimeout`, `reservationTtl` (`Duration`), `pairingLimit`, `authFailureLimit` (`RateLimit(int max, Duration window)`), `authFailureDelay`, `promptLimit`, `eventBuffer` (`int`), `delegation` (`boolean`). `Limits` (record, `Limits.defaults()`, `toBuilder()`): `maxPageSize`, `maxPsbtBytes`, `maxCombinePsbts`, `maxRawTransactionBytes`, `maxMessageBytes`, `maxConcurrentOperations`, `operationRetentionSeconds`, `highFeeRate` (`long`, sat/kvB).

`PairedClient(clientId, claimedName, claimedDescription nullable, Instant pairedAt, Instant lastConnectedAt, PeerInfo peer, RemotePeer remote nullable, boolean isDelegator)`; `RemotePeer(String clientKey, List<String> relays)` is set for a REMOTE pairing, whose `peer` has two nulls. `Grant(grantId, clientId, network, List<String> scopes, walletIds, accountIds, Instant createdAt, Instant expiresAt nullable, GrantStatus status, GrantConstraints constraints nullable)`; `GrantStatus`: `ACTIVE`, `REVOKED`, `EXPIRED`.

### 8.2 Prompts

`PromptHandler.onPrompt(Prompt)` is called on the thread `pwc-prompts`, one prompt at a time.

| Class | `request()` | Answer |
|---|---|---|
| `PairingPrompt` | `PairingRequest(claimedName, claimedDescription nullable, pairingCode, PeerInfo peer)` | `approve()`, `reject()` |
| `RemotePairingPrompt` | `RemotePairingRequest(claimedName, List<String> relays, sas, clientKey)` | `approve()`, `reject()` |
| `PermissionPrompt` | `PermissionRequest(Requester requester, List<String> scopes, network nullable, walletIds, accountIds, Instant expiresAt nullable, GrantConstraints constraints nullable)` | `grant(GrantChoice)`, `reject()` |
| `PsbtSignPrompt` | `PsbtSignRequest(requester, accountId, network, List<Integer> inputsToSign, int inputCount, List<OutputSummary> outputs, long feeSats, long feeRateSatPerKvb, byte[] psbt)` | `approve()`, `reject()` |
| `MessageSignPrompt` | `MessageSignRequest(requester, accountId, network, address, message, MessageFormat format)` | `approve()`, `reject()` |

- Every prompt: `boolean isWithdrawn()`; `toString()` is the Rust `Display` text.
- A second answer throws `IllegalStateException`. An answer to a withdrawn prompt has no effect.
- `PeerInfo(Integer pid nullable, Path executable nullable)`, `Requester(clientId, claimedName, PeerInfo peer, RemotePeer remote nullable, Delegation delegation nullable)`, `GrantConstraints(Long maxAmountSatsPerRequest nullable, Instant validUntil nullable)`, `GrantChoice(network, List<String> scopes, walletIds, accountIds, Instant expiresAt nullable, GrantConstraints constraints nullable)`, `OutputSummary(address nullable, String scriptPubKey hex, long amountSats, boolean toThisAccount)`.

### 8.3 Backend

`WalletBackend`, one method per method of the Rust trait. The methods are never called concurrently with each other, and may call `Provider.notify`.

| Java | Rust |
|---|---|
| `List<WalletInfo> wallets()` | `wallets` |
| `Optional<AccountInfo> account(String accountId)` | `account` |
| `Balance balance(String accountId, Set<OutPoint> reserved) throws PwcException` | `balance` |
| `AddressRecord receiveAddress(String accountId) throws PwcException` | `receive_address` |
| `AddressRecord createAddress(String accountId, String label) throws PwcException` | `create_address`; `label` nullable |
| `List<AddressRecord> addresses(String accountId)` | `addresses` |
| `List<Utxo> utxos(String accountId, Set<OutPoint> reserved) throws PwcException` | `utxos` |
| `List<TransactionRecord> transactions(String accountId) throws PwcException` | `transactions` |
| `boolean ownsScript(String accountId, byte[] scriptPubKey)` | `owns_script` |
| `boolean isUnspent(String accountId, OutPoint outpoint)` | `is_unspent` |
| `OptionalLong feeEstimate(String network, long targetBlocks)` | `fee_estimate` |
| `CreatedPsbt createPsbt(String accountId, CreateRequest request, Set<OutPoint> excluded) throws PwcException` | `create_psbt` |
| `Optional<TxOut> ownedOutput(String accountId, OutPoint outpoint)` | `owned_output` |
| `SignedPsbt signPsbt(String accountId, byte[] psbt, List<Integer> inputs) throws PwcException` | `sign_psbt` |
| `byte[] signMessage(String accountId, byte[] scriptPubKey, String message, MessageFormat format) throws PwcException` | `sign_message` |
| `String broadcast(String network, byte[] transaction) throws PwcException` | `broadcast`; returns the txid |
| `default Optional<WalletInfo> wallet(String walletId)` | `wallet` |

Value types: `OutPoint(String txid, int vout)` and `TxOut(long valueSats, byte[] scriptPubKey)`; transaction ids are lower-case hex strings in display order. Records holding `byte[]` compare it by reference.

Records: `WalletInfo(walletId, displayName, network, WalletKind kind, WalletState state, List<String> accountIds)`, `AccountInfo(accountId, walletId, displayName, network, boolean canSign, ScriptType scriptType, List<String> methods)`, `Balance(accountId, network, BalanceComponents components, Instant updatedAt, SyncStatus sync)`, `BalanceComponents(confirmedSats, pendingSelfSats, pendingExternalSats, pendingOutgoingSats, unconfirmedDeltaSats, spendableSats, lockedSats, immatureSats)` (all `long`), `SyncStatus(SyncState state, Integer tipHeight nullable)`, `AddressRecord(accountId, network, address, AddressRole role, AddressState state, label nullable)`, `Utxo(String txid, int vout, accountId, network, long valueSats, int confirmations, Integer blockHeight nullable, address, byte[] scriptPubKey, boolean spendable, List<UtxoRestriction> restrictions, boolean isChange)`, `TransactionRecord(accountId, network, String txid, TransactionStatus status, int confirmations, Integer blockHeight, Instant firstSeenAt, Instant confirmedAt, long netChangeSats, Long feeSats, String replacedByTxid)` (the last six nullable except `netChangeSats`), `CreateRequest(List<TxOut> outputs, long feeRate, List<OutPoint> selected nullable, boolean replaceable)`, `CreatedPsbt(byte[] psbt, long fee, long vsize, List<Integer> changeOutputIndexes, List<OutPoint> inputs)`, `SignedPsbt(byte[] psbt, List<Integer> signedInputs)`.

Enums: `WalletKind`, `WalletState`, `ScriptType`, `MessageFormat` (`BIP322_SIMPLE`, `BIP322_FULL`, `LEGACY`), `SyncState`, `AddressRole`, `AddressState`, `UtxoRestriction`, `TransactionStatus`, with the values of the strict schema; `ErrorCode` with the 36 codes of Core §10.

`BackendEvent` (sealed): `WalletLocked(walletId)`, `WalletUnlocked(walletId)`, `WalletSyncChanged(walletId)`, `BalanceChanged(accountId)`, `TransactionChanged(accountId, String txid, TransactionStatus status)`.

`PwcException(ErrorCode code, String message)` and `(code, message, String details nullable JSON text, Boolean retryable nullable)`.

`MemoryBackend` (`demo()`): `addWallet`, `addAccount`, `setWalletState`, `receive`, `receiveCoinbase`, `receiveConflicting`, `replace`, `dropPending`, `mine`, `reorg`, `setOffline`, `setFeeEstimate(String, OptionalLong)`, `spendByUser`, `tip`, plus `WalletBackend`. An unknown identifier throws `IllegalStateException` and leaves the in-memory backend unusable, as the Rust `expect` would.

### 8.4 Demo program

`java --enable-native-access=ALL-UNNAMED -cp <classpath> org.bitcoinpurity.pwc.provider.demo.Main [--dir DIR] [--approve ask|auto] [--approve-delay-ms N] [--relay URL]... [--loopback-relay | --loopback-relay-port N] [--delegation]`, with the behavior of section 2.4 of the product specification, including pairing URIs on standard input. `./gradlew run --args="--approve auto"` runs it; `./gradlew installDist` writes the start script `build/install/pwc-provider-java/bin/pwc-provider-java`, which uses `JAVA_HOME`.

# PWC Client (Rust)

This section states the public interface of `pwc-client` and the values it chooses where the specifications leave a choice. Field definitions, types and error-code meanings are those of `specs/PWC-Core-v0.2.1-EN.md`, `specs/PWC-Transport-Local-v0.2.0-EN.md`, `specs/PWC-Transport-Remote-v0.2.0-EN.md` and `pwc-schema/`, and are not repeated here. Section 7 holds the signatures, errors and choices of REMOTE.

## 1. Discovery and handshake

| Item | Signature | Notes |
|---|---|---|
| Endpoint directory | `endpoint_directory() -> Result<PathBuf>` | LOCAL §3.2 |
| Discovery | `discover(dir) -> Result<Vec<Endpoint>>` | `Endpoint { provider_id, path }`, sorted by `provider_id`; a missing directory gives an empty list |
| Open | `Connection::open(path) -> Result<Connection>` | Directory check, connect, `local.hello` with `pwc-local/1` |
| Provider information | `Connection::hello() -> HelloInfo` | Unauthenticated until `authenticate` succeeds |
| Pairing code | `pairing_code() -> String` | 6 decimal digits |
| Pair | `Connection::pair(PairParams) -> Result<(Client, Credential)>` | Returns when the User decides |
| Authenticate | `Connection::authenticate(&Credential) -> Result<Client>` | One attempt per connection |

`Connection::open` fails with `Protocol` if the Provider chooses another protocol, sends a malformed `server_nonce`, or reports a `provider_id` different from the socket's file name.

### REMOTE pairing

Call `RemotePairing::start(name, &relays).await` and show `uri()` as a link or QR code. The Client subscribes before returning the URI. The invitation expires after ten minutes. Call `wait().await` to receive the first authenticated pairing offer echoing the secret. Display its six-digit `sas()` and ask the user whether the wallet shows the same digits. Pass that decision to `confirm(matches)`. A mismatch discards the key. Ask the user to remove that pairing in the wallet.

The returned `Client` supports the same Core calls and event streams as LOCAL. Use `remote_ping()` for availability, `remote_update_relays(urls)` to replace the Client’s relays, and `unpair()` to revoke the pairing. The Client follows authenticated `remote.relaysChanged` notifications. Relay connections reconnect automatically. After an outage, re-query authoritative state and reuse the original idempotency key for any retried action. A request unanswered after 30 seconds returns `Error::Pwc` with code `ProviderUnavailable`.

For an in-memory session use `confirm(matches)`. To resume across application launches, create a `RemotePairingStore::new(directory, &wrapping_key)` and call `confirm_persisted(matches, &store)` on the confirmation. Use a dedicated directory under the application's private data directory for each pairing. Generate a separate random 32-byte wrapping key per pairing and retain it in the platform's secure key store. Losing it requires pairing again. The library encrypts and authenticates the entire record with AES-256-GCM, writes it atomically with owner-only permissions, and takes an exclusive lock while the pairing is open.

After restarting, reopen the store with the same key and call `store.restore().await`. It subscribes on the saved relays, uses the original transport key and pinned wallet key, and verifies the wallet's `client_id` and `session_id`. Ordinary close preserves the record. A successful `unpair()` deletes the saved transport key and closes the session. If the wallet was independently unpaired or permanently lost, close the Client and use `store.forget()` to delete local credentials. This offline operation only affects this device. After successful deletion, the application can also remove that pairing’s wrapping key from its keychain to protect any older backups. The UniFFI interface exposes the same store, confirmation, restore and forget operations. The relay list accepts up to eight secure WebSocket URLs, with plain WebSocket allowed on loopback for development.

## 2. Credential store

```rust
pub trait CredentialStore: Send + Sync {
    fn load(&self, provider_id: &str) -> Result<Option<Credential>, Error>;
    fn save(&self, credential: &Credential) -> Result<(), Error>;   // replaces
    fn delete(&self, provider_id: &str) -> Result<(), Error>;
}
```

| Item | Signature | Notes |
|---|---|---|
| Connect | `Client::connect(&Endpoint, Arc<dyn CredentialStore>) -> Result<Client>` | `NotPaired` without a stored credential, before anything is sent |
| Pair | `Client::pair(&Endpoint, Arc<dyn CredentialStore>, PairParams) -> Result<Client>` | Saves the credential |
| Unpair | `Client::unpair() -> Result<()>` | `local.unpair`, then deletes the stored credential |
| File store | `FileCredentialStore::new(dir)` | `<dir>/<provider_id>.json`, file 0600, directory 0700 |

`Credential { provider_id, client_id, client_secret }`; `client_secret` is 64 hexadecimal characters and is hidden in `Debug` output.

## 3. Core methods

Every function is `async`, takes `&self` and returns `Result<_, Error>`.

| Method | Function | Returns |
|---|---|---|
| `pwc.getCapabilities` | `get_capabilities()` | `Capabilities` |
| `session.getInfo` | `get_session_info()` | `SessionInfo` |
| `session.requestPermissions` | `request_permissions(RequestPermissionsParams)` | `Operation` |
| `session.getPermissions` | `get_permissions()` | `Vec<Grant>` |
| `session.revokePermissions` | `revoke_permissions(grant_id, idempotency_key)` | `bool` |
| `wallet.list` | `list_wallets()` | `Vec<WalletSummary>` |
| `account.list` | `list_accounts(wallet_id)` | `Vec<AccountSummary>` |
| `account.getBalance` | `get_balance(account_id)` | `Balance` |
| `address.getReceiveAddress` | `get_receive_address(account_id)` | `AddressRecord` |
| `address.create` | `create_address(account_id, label, idempotency_key)` | `AddressRecord` |
| `address.list` | `list_addresses(account_id, cursor, page_size)` | `AddressPage` |
| `utxo.list` | `list_utxos(account_id, cursor, page_size)` | `UtxoPage` |
| `transaction.list` | `list_transactions(account_id, cursor, page_size)` | `TransactionPage` |
| `transaction.get` | `get_transaction(account_id, txid)` | `TransactionRecord` |
| `psbt.create` | `create_psbt(CreatePsbtParams)` | `Operation` |
| `psbt.releaseReservation` | `release_reservation(account_id, reservation_id, idempotency_key)` | `bool` |
| `psbt.sign` | `sign_psbt(SignPsbtParams)` | `Operation` |
| `psbt.combine` | `combine_psbts(psbts)` | `PsbtObject` |
| `psbt.finalize` | `finalize_psbt(psbt)` | `FinalizePsbtResult` |
| `transaction.broadcast` | `broadcast_transaction(account_id, raw_transaction, idempotency_key)` | `Operation` |
| `message.sign` | `sign_message(SignMessageParams)` | `Operation` |
| `message.verify` | `verify_message(VerifyMessageParams)` | `bool` |
| `operation.get` | `get_operation(operation_id)` | `Operation` |
| `operation.cancel` | `cancel_operation(operation_id, idempotency_key)` | `Operation` |

`request(method, params) -> Result<Value>` sends any method, including `vendor.*` extensions. `params` must be a JSON object.

Result of a terminal Operation:

| Method of the Operation | Accessor | Returns |
|---|---|---|
| `session.requestPermissions` | `permissions_result()` | `Vec<Grant>` |
| `psbt.create` | `create_psbt_result()` | `CreatePsbtResult` |
| `psbt.sign` | `sign_psbt_result()` | `SignPsbtResult` |
| `transaction.broadcast` | `broadcast_result()` | `String` (txid) |
| `message.sign` | `sign_message_result()` | `SignMessageResult` |

An accessor returns `Pwc(error)` for an Operation in state `rejected`, `expired`, `canceled` or `failed`, `OperationPending` for a nonterminal one, and `ResultUnavailable` for a completed one whose result the Provider withholds (Core §4.8).

## 4. Helpers

| Item | Signature | Notes |
|---|---|---|
| Idempotency key | `idempotency_key() -> String` | 32 hexadecimal characters from 16 random bytes |
| Wait | `wait_operation(operation_id, timeout) -> Result<Operation>` | `Timeout` at the limit; any error of `operation.get` is returned |
| Events | `subscribe_events() -> EventStream`; `EventStream::next() -> Result<PwcEvent>` | Events from the time of subscription |
| All pages | `list_all_addresses`, `list_all_utxos`, `list_all_transactions` `(account_id)` | Default page size; `CURSOR_EXPIRED` is returned to the caller |
| Close | `close()` | Later requests fail with `ConnectionClosed` |

## 5. Errors

| `Error` | Meaning |
|---|---|
| `Pwc(PwcError)` | The Provider's error (JSON-RPC code `1000`), or the error of a terminal Operation |
| `Rpc { code, message }` | `-32700` or `-32600` |
| `UnsafeEndpoint` | The endpoint directory failed the check of LOCAL §3.2, or `HOME` is not set |
| `NotPaired` | No stored credential |
| `ProviderAuthFailed` | Wrong `server_proof`; the connection was closed |
| `ConnectionClosed` | The connection ended; outstanding requests get this error |
| `FrameTooLarge` | The request exceeds `max_frame_bytes`; nothing was sent |
| `Protocol` | A response that does not have the specified shape; `params` that is not an object |
| `Io` | Socket or credential file error |
| `Timeout`, `OperationPending`, `ResultUnavailable`, `EventsMissed` | See sections 3 and 4 |

`ErrorCode` has the 36 codes of Core §10 and `Other(String)` for any other code.

## 6. Choices left open by the specifications

| Open point | Choice | Reference |
|---|---|---|
| JSON-RPC `id` | Integers from 1, counted per connection | LOCAL §4.2 |
| Largest frame accepted from the Provider | `max_frame_bytes` (1048576 before `local.hello` is answered); a longer frame closes the connection | LOCAL §4.1 |
| A frame that is not JSON | Closes the connection | LOCAL §4.1 |
| A response whose `id` matches no outstanding request, including `id` `null` | Ignored | LOCAL §4.3 |
| Notifications other than `pwc.event` | Ignored | LOCAL §5.8 |
| Event buffer | 256 events per stream; a slower reader gets `EventsMissed` and continues with the newest 256 | LOCAL §8 |
| Polling interval of `wait_operation` | 1 second, or at once on the Operation's `operation.stateChanged` event | LOCAL §8, Client Guide §3 |
| Request time limit | None; `local.pair` waits for the User | LOCAL §5.3 |
| Amounts in a result that are not canonical | The result is refused with `Protocol` | Core §3.2 |
| Timestamps | Kept as text; not parsed | Core §3.2 |

## 7. REMOTE transport

### 7.1 Signatures

| Item | Signature | Notes |
|---|---|---|
| Invitation | `RemotePairing::start(name, &relays) -> Result<RemotePairing>` | `name`: 1 to 256 characters, no control characters |
| URI | `RemotePairing::uri() -> &str` | `pwc-remote://<key>?v=1&secret=<hex>&relay=<url>…&name=<name>`, percent-encoded |
| Answer | `RemotePairing::wait(self) -> Result<RemoteConfirmation>` | Consumes the invitation; dropping it, or the future, ends the invitation |
| SAS | `RemoteConfirmation::sas() -> &str` | 6 decimal digits (REMOTE §4.4) |
| Confirm | `RemoteConfirmation::confirm(self, matches) -> Result<Client>` | In-memory pairing |
| Confirm and keep | `RemoteConfirmation::confirm_persisted(self, matches, &RemotePairingStore) -> Result<Client>` | The store's directory must not hold a pairing |
| Store | `RemotePairingStore::new(directory, &[u8; 32])` | One pairing per directory |
| Restore | `RemotePairingStore::restore() -> Result<Client>` | Reconnects and checks `session.getInfo` against the kept identifiers |
| Forget | `RemotePairingStore::forget() -> Result<()>` | Deletes the kept pairing without the wallet; nothing kept is not an error |
| Ping | `Client::remote_ping() -> Result<()>` | `remote.ping` |
| Change relays | `Client::remote_update_relays(relays) -> Result<()>` | `remote.updateRelays` |
| Unpair | `Client::unpair() -> Result<()>` | `remote.unpair`; deletes a kept pairing and closes |

`Client::hello()` over REMOTE: `protocol` is `pwc-remote/1`, `max_frame_bytes` is the Provider's `max_message_bytes`. `client_id()` and `session_id()` are those of `remote.paired`. Sections 3 and 4 hold unchanged.

### 7.2 Errors

| Situation | `Error` |
|---|---|
| An invalid `name` or relay list | `Protocol` |
| No relay has the subscription in 30 seconds | `Pwc` with `PROVIDER_UNAVAILABLE` |
| The pairing was refused in the wallet | `Pwc` with `USER_REJECTED` |
| The invitation is older than 10 minutes | `Timeout` |
| `confirm` or `confirm_persisted` with `matches` false | `ProviderAuthFailed`; nothing is kept |
| `restore` with nothing kept | `NotPaired` |
| `restore` with another wrapping key, a changed record, a record or directory not private to the user, or a pairing open elsewhere; `confirm_persisted` into a directory that holds a pairing | `Io` |
| `restore` when the wallet reports other identifiers | `ProviderAuthFailed` |
| No response in 30 seconds | `Pwc` with `PROVIDER_UNAVAILABLE`, `retryable` true, generated by the library |
| A request larger than the Provider's `max_message_bytes` | `FrameTooLarge`; nothing was sent |
| A request after `close`, `unpair` or `session.expired` | `ConnectionClosed`, or the error that closed the link, such as a failed save of the kept pairing |

### 7.3 Choices left open by the specification

| Open point | Choice | Reference |
|---|---|---|
| JSON-RPC `id` | 32 random hexadecimal characters per request | REMOTE §5.4 |
| Number of relays | 1 to 8 in a list; `ws:` only for a loopback host | REMOTE §5.1 |
| Which relays a request goes to | All of the Provider's, as one event with one id | REMOTE §5.2 |
| Largest message accepted from the Provider | 16777216 bytes after reassembly; at most 128 incomplete messages, each dropped after 120 seconds | REMOTE §5.6 |
| Replay memory | The ids of the last 600 seconds, kept with a kept pairing | REMOTE §5.5 |
| Pairing responses | The first `remote.paired` with the `secret` is pinned; later ones, and those with another `secret`, are ignored | REMOTE §4.3 |
| Polling interval of `wait_operation` | As over LOCAL: 1 second, or at once on the Operation's event | REMOTE §8 |
| Event buffer | As over LOCAL: 256 events per stream | Core §7 |
| `session.expired` for the Client's session | Delivered, then the kept pairing is deleted and the Client closes | Core §7 |
| Notifications other than `pwc.event` and `remote.relaysChanged` | Ignored | REMOTE §6 |

# Python binding of the Client (pwc-client-ffi)

The Python module `pwc_client` has the interface of the Client section above, with these differences.

| Rust | Python |
|---|---|
| `endpoint_directory() -> PathBuf` | `endpoint_directory() -> str` |
| `discover(&Path) -> Vec<Endpoint>` | `discover(dir: str) -> list[Endpoint]`; `Endpoint.path` is a `str` |
| `Client::connect(&endpoint, store).await` | `await Client.connect(endpoint, store)` |
| `Client::pair(&endpoint, store, params).await` | `await Client.pair(endpoint, store, params)` |
| `client.request(method, serde_json::Value)` | `await client.request(method, dict)`, returning the result as Python objects |
| `Duration` | `datetime.timedelta` |
| `Option<T>` | `T` or `None` |
| `Result<T, Error>` | Returns `T` or raises a subclass of `Error` |
| `EventStream::next().await` | `await stream.next()` |
| `impl CredentialStore for T` | A subclass of `CredentialStore` with `load(provider_id)`, `save(credential)`, `delete(provider_id)` |
| `FileCredentialStore::new(dir)` | `file_credential_store(dir)` |
| `RemotePairing::start(name, &relays).await` | `await RemoteInvitation.start(name, relays)` |
| `pairing.wait().await` | `await invitation.wait()`, returning a `RemoteComparison`; a second call raises `Error.ConnectionClosed` |
| Dropping the invitation | Cancelling the task that awaits `wait()` |
| `confirmation.confirm(matches)`, `confirm_persisted(matches, &store)` | `await comparison.confirm(matches)`, `await comparison.confirm_persisted(matches, store)`; a second call raises `Error.ConnectionClosed` |
| `RemotePairingStore::new(dir, &key)` | `RemotePairingStore(dir, key)` with `key` as 32 `bytes`; another length raises `Error.Protocol` |
| `Connection`, `client_proof`, `server_proof` | Not available |

Variants of `Error` and their values:

| Variant | Values |
|---|---|
| `Error.Pwc` | `e[0]`: the `PwcError` |
| `Error.Rpc` | `e.code`, `e.message` |
| `Error.UnsafeEndpoint`, `Error.Protocol`, `Error.Io` | `e[0]`: the text |
| The others | None |

# Web pages through a browser extension

Requirements: `input/requirements.md`, "Web pages through a browser extension over REMOTE". Field definitions are those of `specs/PWC-Transport-Remote-v0.2.0-EN.md` §4.6, §5.7 and §6.2.

## 1. Delegation in `pwc-provider`

| Item | Value |
|---|---|
| `Config.delegation` | `bool`, default `false` |
| Delegated sessions | At most 64 open per pairing; one more `remote.openDelegate` gets `RATE_LIMITED` |
| Unanswered requests | At most 16 per principal (the pairing's own and each delegated session) and 64 per pairing; one more gets `RATE_LIMITED` |
| Prompt rate | `prompt_limit` for each delegated principal, and once more for all delegated principals of one pairing together |

| Method | Notes |
|---|---|
| `remote.openDelegate` | An origin or `kind` that is not of REMOTE §6.2: `INVALID_ARGUMENT`. Otherwise answers `delegate_id`, the delegated `client_id` and a new `session_id` |
| `remote.delegated` | An inner `local.*` or `remote.*` method: `INVALID_ARGUMENT`. Otherwise the result or error of the inner Core request, evaluated in the delegated session |
| `remote.closeDelegate` | Answers `{"closed": true}` |
| `remote.delegatedEvent` | `pwc.event` of a delegated principal holding `events:read`, and `session.expired` to such a principal before the User's revocation of its origin ends its sessions |

All three methods give `UNSUPPORTED_OPERATION` when delegation is off or the pairing is not a delegator, and `UNAUTHENTICATED` for a `delegate_id` that is unknown or whose session has ended.

Pairing, `Remote::pair(uri)` with `delegator=1`: refused without a prompt when `Config.delegation` is `false`, with `RemoteError::DelegationDisabled` and `remote.pairingRejected` sent once; otherwise as any pairing, with `delegator: true` in the prompt and in `remote.paired`.

```rust
pub struct RemotePairingRequest { /* … */ pub delegator: bool }
pub struct Requester { /* … */ pub delegation: Option<Delegation> }
pub struct Delegation { pub origin: String, pub private: bool, pub via_client_id: Id, pub via_name: Text }
pub struct PairedClient { /* … */ pub delegator: bool }
pub struct DelegatedPrincipal { pub client_id: Id, pub origin: String, pub private: bool }

provider.delegated_principals(&delegator_client_id);   // Vec<DelegatedPrincipal>; empty for a Client that is not a delegator
provider.revoke_delegated(&delegated_client_id);       // bool: deletes the principal and its grants, ends its sessions; false if not a delegated principal
provider.unpair_client(&delegator_client_id);          // also deletes all of its delegated principals
```

## 2. `pwc-loopback-relay`

```rust
let relay = LoopbackRelay::start(LoopbackConfig::default()).await?;   // inside a Tokio runtime
relay.url();                                                           // "ws://127.0.0.1:27180"
relay.close().await;                                                   // or drop
```

| `LoopbackConfig` field | Default |
|---|---|
| `port` | 27180; 0 for any free port |
| `max_connections` | 128 |
| `max_subscriptions` | 8 per connection |
| `max_message_bytes` | 262144 |

| Situation | Answer |
|---|---|
| Handshake with `Origin` `null`, or of scheme `http` or `https` | HTTP 403 |
| Handshake over `max_connections` | HTTP 503 |
| A message above `max_message_bytes` | The connection is closed |
| `EVENT` of another kind, or not of the NIP-01 shape | `OK` false, `invalid:` reason; not forwarded |
| `REQ` with a filter without kind 27180 or without a `#p` value | `CLOSED`, reason `unsupported:` |
| `REQ` over `max_subscriptions` | `CLOSED`, reason `error:` |
| `EVENT` of kind 27180 | `OK` true; forwarded to the matching subscriptions open at that moment |
| `REQ` accepted | `EOSE` at once |
| An `EVENT` without an id, a `REQ` without a subscription id of 1 to 64 characters, or another message | `NOTICE` |

`start` fails when the port is taken; the demo binary then reports it and stops.

## 3. Java Provider SDK 0.4.0

| Rust | Java |
|---|---|
| `Config.delegation` | `Config.Builder.delegation(boolean)`, `Config.delegation()` |
| `RemotePairingRequest.delegator` | `RemotePairingPrompt.isDelegator()` |
| `Requester.delegation` | `Requester.delegation()`, nullable `Delegation(String origin, boolean isPrivate, String viaClientId, String viaName)` |
| `PairedClient.delegator` | `PairedClient.isDelegator()` |
| `delegated_principals`, `revoke_delegated` | `List<DelegatedPrincipal> Provider.delegatedPrincipals(String clientId)`, `boolean Provider.revokeDelegated(String clientId)` |
| `RemoteError::DelegationDisabled` | `RemoteException` reason `DELEGATION_DISABLED` |
| `LoopbackRelay` | `LoopbackRelay.start(int port)`, `url()`, `close()`; `AutoCloseable`. Port 0 takes any free port. A taken port throws `EndpointException` of kind `IO`, whose path is empty; a port outside 0 to 65535 throws `IllegalArgumentException`. `close` returns once the connections are closed |

Demo program: `--delegation`, `--loopback-relay` and `--loopback-relay-port N`, as the Rust demo binary.

## 4. `pwc-client-js`

```ts
interface Storage {
  get(key: string): Promise<string | undefined>;
  set(key: string, value: string): Promise<void>;
  delete(key: string): Promise<void>;
}

const invitation = await Invitation.start(storage, { name, relays, delegator: true });
invitation.uri;                                   // "pwc-remote://…", saved before it is returned
const comparison = await invitation.answer();     // the wallet's remote.paired or remote.pairingRejected
comparison.sas;                                   // 6 digits
const pairing = await comparison.confirm(true);   // saved before it resolves; false discards the key

pairing.id; pairing.clientId; pairing.sessionId; pairing.delegator; pairing.provider;   // { id, name, version }
await pairing.request(method, params);            // any Core method; also pairing.getCapabilities() and the others by name
const stop = pairing.onEvent(listener);           // pwc.event; stop() removes the listener
await pairing.ping(); await pairing.updateRelays(relays); await pairing.unpair();

const { delegateId, clientId, sessionId } = await pairing.openDelegate({ kind: "web_origin", origin, private: false });
await pairing.delegated(delegateId, method, params);
pairing.onDelegatedEvent(listener);               // (delegateId, event)
await pairing.closeDelegate(delegateId);
pairing.delegates;                                // the open delegated sessions: { delegateId, clientId, sessionId, principal }

invitation.close(); pairing.close();              // stop without deleting, as when the process ends
const { invitations, pairings } = await resume(storage);   // after the process was ended
```

The Core methods by name: `getCapabilities`, `getSessionInfo`, `requestPermissions`, `getPermissions`, `revokePermissions`, `listWallets`, `listAccounts`, `getBalance`, `getReceiveAddress`, `createAddress`, `listAddresses`, `listUtxos`, `listTransactions`, `getTransaction`, `createPsbt`, `releaseReservation`, `signPsbt`, `combinePsbts`, `finalizePsbt`, `broadcastTransaction`, `signMessage`, `verifyMessage`, `getOperation` and `cancelOperation`, each with its `params` object.

| Situation | Result |
|---|---|
| The wallet does not answer a request in 30 seconds | `PwcError` `PROVIDER_UNAVAILABLE`, `retryable` true; repeat with the same `idempotency_key` |
| The wallet refuses the pairing | `PwcError` `USER_REJECTED` from `answer()` |
| No answer to the invitation in 10 minutes | `ClientError` `timeout` |
| `confirm(false)` | `ClientError` `sas_mismatch`; nothing is kept |
| `remote.paired` without `delegator: true` to a delegator invitation | `ClientError` `not_delegator`; `remote.unpair` is sent and nothing is kept |
| A request from a pairing ended by `unpair()`, `session.expired` or `close()` | `ClientError` `closed` |
| A relay URL that is neither `wss:` nor `ws:` to a loopback host | `ClientError` `invalid_relay` |
| A name that is not a `Text`, `params` that are not an object, a request above the wallet's `max_message_bytes` | `ClientError` `invalid_argument` |
| `openDelegate` on a pairing the wallet did not accept as a delegator | `ClientError` `not_delegator`; nothing is sent |
| `UNAUTHENTICATED` from `delegated` or `closeDelegate` | That `PwcError`; the delegated session is forgotten |
| A response of the wallet that does not have the defined form | `ClientError` `invalid_response` |
| A JSON-RPC error other than a `PwcError` | `RpcError` with its `code` |
| The storage fails | Its error; the step stops. A pairing that cannot save a message it received ends as by `close()` |

Storage keys start with `pwc/`. Values are JSON text; a pairing's record holds its transport private key, which the extension keeps where BROWSER §7.3 says.

# Node.js Provider SDK

Package `@bitcoinpurity/pwc-provider-node`, version 0.1.0. Sections 1 to 7 of the first part apply unchanged. The members are those of the Java SDK 0.4.0 (section 8, and section 3 of "Web pages through a browser extension"), in the JavaScript form of this section. Records are plain objects; a nullable field is `null`.

## 1. Provider and servers

| Member | Rust counterpart | Notes |
|---|---|---|
| `Provider.create(backend, config, prompts)` | `Provider::new` | `TypeError` for an invalid `config` |
| `Provider.withState(backend, config, prompts, snapshot: Uint8Array)` | `Provider::with_state` | Throws `StateError` with kind `CORRUPT` or `UNSUPPORTED_VERSION` |
| `saveState(): Uint8Array`, `config(): Config` | `save_state`, `config` | `config()` returns a copy |
| `pairedClients()`, `grants()`, `revokeGrant(grantId)`, `unpairClient(clientId)` | `paired_clients`, `grants`, `revoke_grant`, `unpair_client` | |
| `delegatedPrincipals(clientId)`, `revokeDelegated(clientId)` | `delegated_principals`, `revoke_delegated` | |
| `notify(event: BackendEvent)` | `notify` | `TypeError` for an invalid event |
| `close()` | dropping the `Arc` | Later calls throw `Error("closed")` |
| `defaultConfig()`, `defaultLimits()` | `Config::default()`, `Limits::default()` | A new object at each call |
| `LocalServer.PROVIDER_ID`, `LocalServer.defaultDirectory(): string \| null` | `PROVIDER_ID`, `local::default_directory` | `null` on Windows |
| `LocalServer.start(provider, { directory?, providerId? })` | `local::bind` (`local::bind_pipe` on Windows), `local::serve` | `directory` defaults to `defaultDirectory()`, `providerId` to `PROVIDER_ID`; `directory` on Windows throws `Error`. Throws `EndpointError` |
| `path(): string`, `close(): Promise<void>` | `Endpoint::path`, ending `serve` | `close` resolves after the socket file is removed; twice is harmless |
| `RemoteServer.start(provider, relays, { providerId? })` | `remote::start` | Throws `RemoteError` with kind `INVALID_RELAY` |
| `pair(uri): Promise<PairedClient>` | `Remote::pair` | Rejects with `RemoteError`, or with `Error("closed")` when the server is closed, also while it waits |
| `close(): void` of `RemoteServer` | dropping the `Remote` | |
| `LoopbackRelay.start(port): Promise<LoopbackRelay>` | `LoopbackRelay::start` | Port 0 takes any free port. `RangeError` for a port that is not an integer from 0 to 65535; `EndpointError` of kind `IO`, with an empty path, for a taken port |
| `url(): string`, `close(): Promise<void>` | `url`, `close` | `ws://127.0.0.1:<port>`; `close` resolves once the connections are closed |

`Config`: `providerName`, `providerVersion`, `limits`, `helloTimeoutMs`, `authTimeoutMs`, `pairingTimeoutMs`, `approvalTimeoutMs`, `reservationTtlMs`, `pairingLimit`, `authFailureLimit` (`{ max, windowMs }`), `authFailureDelayMs`, `promptLimit`, `eventBuffer` (positive), `delegation`. `Limits`: `maxPageSize`, `maxPsbtBytes`, `maxCombinePsbts`, `maxRawTransactionBytes`, `maxMessageBytes`, `maxConcurrentOperations`, `operationRetentionSeconds`, `highFeeRate` (sat/kvB).

`PairedClient`: `clientId`, `claimedName`, `claimedDescription`, `pairedAt`, `lastConnectedAt` (`Date`), `peer` (`{ pid, executable }`), `remote` (`{ clientKey, relays }` or `null`), `isDelegator`. `Grant`: `grantId`, `clientId`, `network`, `scopes`, `walletIds`, `accountIds`, `createdAt`, `expiresAt`, `status` (`"active"`, `"revoked"`, `"expired"`), `constraints` (`{ maxAmountSatsPerRequest, validUntil }` or `null`). `DelegatedPrincipal`: `clientId`, `origin`, `isPrivate`.

`BackendEvent`: `{ type: "wallet.locked" | "wallet.unlocked" | "wallet.syncChanged", walletId }`, `{ type: "account.balanceChanged", accountId }`, `{ type: "account.transactionChanged", accountId, txid, status }`.

## 2. Prompts

`PromptHandler = (prompt: Prompt) => void | Promise<void>`, called on the main thread, one prompt at a time, in order.

| Class | `request()` | Answer |
|---|---|---|
| `PairingPrompt` | `{ claimedName, claimedDescription, pairingCode, peer }` | `approve()`, `reject()` |
| `RemotePairingPrompt` | `{ claimedName, relays, sas, clientKey }`; `isDelegator()` | `approve()`, `reject()` |
| `PermissionPrompt` | `{ requester, scopes, network, walletIds, accountIds, expiresAt, constraints }` | `grant(GrantChoice)`, `reject()` |
| `PsbtSignPrompt` | `{ requester, accountId, network, inputsToSign, inputCount, outputs, feeSats, feeRateSatPerKvb, psbt }` | `approve()`, `reject()` |
| `MessageSignPrompt` | `{ requester, accountId, network, address, message, format }` | `approve()`, `reject()` |

- Every prompt: `isWithdrawn()`; `String(prompt)` is the Rust `Display` text.
- A second answer throws `Error("the prompt was already answered")`; an answer to a withdrawn prompt has no effect. An invalid `GrantChoice` throws `TypeError` and leaves the prompt unanswered.
- `Requester`: `{ clientId, claimedName, peer, remote, delegation }`, `delegation` being `{ origin, isPrivate, viaClientId, viaName }` or `null`. `GrantChoice`: `{ network, scopes, walletIds, accountIds, expiresAt, constraints }`. `OutputSummary`: `{ address, scriptPubKey (hex), amountSats, toThisAccount }`.

## 3. Backend

`WalletBackend`: the methods of section 8.3 of the Java SDK, each returning its value or a Promise of it; `wallet(walletId)` is optional and defaults to the wallet of `wallets()` with that identifier.

| JavaScript | Java |
|---|---|
| `string[]`, `T[]` | `List<…>`, `Set<OutPoint>` |
| `T \| null` | `Optional<T>`, `OptionalLong`, nullable fields |
| `number` | `int`, `long`, `Integer`, `Long` (safe integers) |
| `Date` | `Instant` |
| `Uint8Array` | `byte[]` |
| `"software" \| "hardware" \| "multisig" \| "watch_only" \| "other"` and the other string literal types | the enums, with their wire names (`"bip322-simple"`, `"p2wpkh"`, …) |

`PwcError(code, message, details = null, retryable = null)`: `details` is a JSON value; `code` is one of the 36 codes of Core §10.

`MemoryBackend.demo()`: `addWallet`, `addAccount`, `setWalletState`, `receive`, `receiveCoinbase`, `receiveConflicting`, `replace`, `dropPending`, `mine`, `reorg`, `setOffline`, `setFeeEstimate(network, satPerKvb | null)`, `spendByUser`, `tip`, plus `WalletBackend`, all synchronous; `close()`. Invalid arguments throw `TypeError`; an unknown identifier given to a simulation control throws `Error` and leaves the in-memory backend unusable.

## 4. Errors

| Class | Fields | Thrown by |
|---|---|---|
| `PwcError` | `code`, `message`, `details`, `retryable` | `MemoryBackend` methods; thrown by a JavaScript backend to fail a request |
| `EndpointError` | `kind` (`UNSAFE_DIRECTORY`, `PATH_TOO_LONG`, `ALREADY_RUNNING`, `NAME_TAKEN`, `IO`), `message`, `path` | `LocalServer.start`, `LoopbackRelay.start` |
| `RemoteError` | `kind` (`INVALID_RELAY`, `INVALID_URI`, `REFUSED`, `EXPIRED`, `RELAY_UNAVAILABLE`, `DELEGATION_DISABLED`), `message` | `RemoteServer.start`, `pair` |
| `StateError` | `kind` (`CORRUPT`, `UNSUPPORTED_VERSION`), `message` | `Provider.withState` |

## 5. Demo program

`pwc-provider-node-demo [--dir DIR] [--approve ask|auto] [--approve-delay-ms N] [--relay URL]... [--loopback-relay | --loopback-relay-port N] [--delegation]` (or `node dist/demo.js`), with the behavior of section 2.4 of the product specification, including pairing URIs on standard input. An unknown option prints the usage and exits with status 2; a failure to start exits with status 1.

# React Native Provider SDK

Package `@bitcoinpurity/pwc-provider-rn`, version 0.1.0. Sections 1.2 to 7 of the first part, and section 1 of "Web pages through a browser extension", apply unchanged. Records are plain objects; an absent value is `undefined`, as an optional property.

## 1. Provider

| Member | Rust counterpart | Notes |
|---|---|---|
| `Provider.create(options)` | `Provider::new`, `Provider::with_state` | `options`: `backend` (`WalletBackend`, or a `MemoryBackend`, used without JavaScript calls), `onPrompt`, `config?` (`ConfigOptions`), `state?` (a string of `saveState`). Throws `TypeError` for an invalid option, `StateError` with kind `CORRUPT` or `UNSUPPORTED_VERSION` |
| `config: Config` | `config` | The effective configuration, a copy |
| `saveState(): string` | `save_state` | JSON text, with the transport private keys of the pairings |
| `pairedClients(): PairedClient[]`, `grants(): Grant[]` | `paired_clients`, `grants` | |
| `revokeGrant(grantId): boolean`, `unpairClient(clientId): void` | `revoke_grant`, `unpair_client` | |
| `delegatedPrincipals(clientId): DelegatedPrincipal[]`, `revokeDelegated(clientId): boolean` | `delegated_principals`, `revoke_delegated` | |
| `notify(event: BackendEvent): void` | `notify` | `TypeError` for an invalid event |
| `close(): void` | dropping the `Arc` | Ends the delivery of prompts; prompts not yet delivered and later ones are refused. Later calls throw `Error("closed")`; twice is harmless |
| `defaultConfig(): Config` | `Config::default()` | A new object at each call |

`Config`: `providerName`, `providerVersion`, `limits`, `pairingTimeoutMs`, `approvalTimeoutMs`, `reservationTtlMs`, `promptLimit` (`{ max, windowMs }`), `eventBuffer` (positive), `delegation`. `Limits`: `maxPageSize`, `maxPsbtBytes`, `maxCombinePsbts`, `maxRawTransactionBytes`, `maxMessageBytes`, `maxConcurrentOperations`, `operationRetentionSeconds`, `highFeeRate` (sat/kvB). `ConfigOptions` is `Config` with every item optional and `limits` a partial `Limits`. The LOCAL items of the Rust `Config` keep their defaults.

`PairedClient`: `clientId`, `claimedName`, `claimedDescription?`, `pairedAt`, `lastConnectedAt` (`Date`), `remote?` (`{ clientKey, relays }`, present for every REMOTE pairing), `isDelegator`. `Grant`: `grantId`, `clientId`, `network`, `scopes`, `walletIds`, `accountIds`, `createdAt`, `expiresAt?`, `status` (`"active"`, `"revoked"`, `"expired"`), `constraints?` (`{ maxAmountSatsPerRequest?, validUntil? }`). `DelegatedPrincipal`: `clientId`, `origin`, `isPrivate`.

`BackendEvent`: `{ type: "wallet.locked" | "wallet.unlocked" | "wallet.syncChanged", walletId }`, `{ type: "account.balanceChanged", accountId }`, `{ type: "account.transactionChanged", accountId, txid, status }`.

## 2. REMOTE server

| Member | Rust counterpart | Notes |
|---|---|---|
| `RemoteServer.start(provider, { relays, providerId? })` | `remote::start` | `providerId` defaults to `pwc-provider`. Throws `RemoteError` with kind `INVALID_RELAY`; `Error("closed")` for a closed Provider |
| `pair(uri): Promise<PairedClient>` | `Remote::pair` | Rejects with `RemoteError`, or with `Error("closed")` when the server is closed, also while it waits |
| `close(): void` | dropping the `Remote` | The pairings stay in the Provider's state for the next `start`; twice is harmless |

## 3. Prompts

`onPrompt: (prompt: Prompt) => void | Promise<void>`, called on the JavaScript thread, one prompt at a time, in order. `Prompt` is `RemotePairingPrompt | PermissionPrompt | PsbtSignPrompt | MessageSignPrompt`, discriminated by `kind`.

| Class | `kind` | Properties | Answer |
|---|---|---|---|
| `RemotePairingPrompt` | `"remotePairing"` | `claimedName`, `relays`, `sas`, `clientKey`, `isDelegator` | `approve()`, `reject()` |
| `PermissionPrompt` | `"permission"` | `requester`, `scopes`, `network?`, `walletIds`, `accountIds`, `expiresAt?`, `constraints?` | `grant(choice: GrantChoice)`, `reject()` |
| `PsbtSignPrompt` | `"psbtSign"` | `requester`, `accountId`, `network`, `inputsToSign`, `inputCount`, `outputs`, `feeSats`, `feeRateSatPerKvb`, `psbt` | `approve()`, `reject()` |
| `MessageSignPrompt` | `"messageSign"` | `requester`, `accountId`, `network`, `address`, `message`, `format` | `approve()`, `reject()` |

- Every prompt: `isWithdrawn()`; `toString()` is the Rust `Display` text.
- A second answer throws `Error("the prompt was already answered")`; an answer to a withdrawn prompt has no effect. An invalid `GrantChoice` throws `TypeError` and leaves the prompt unanswered.
- `Requester`: `{ clientId, claimedName, remote?, delegation? }`, `delegation` being `{ origin, isPrivate, viaClientId, viaName }`. `GrantChoice`: `{ network, scopes, walletIds, accountIds, expiresAt?, constraints? }`. `OutputSummary`: `{ address?, scriptPubKey (hex), amountSats, toThisAccount }`.

## 4. Backend

`WalletBackend`: the methods of section 3 of the Node.js SDK, with `undefined` for its `null`: `wallets()`, `wallet?(walletId)`, `account(accountId)`, `balance(accountId, reserved)`, `receiveAddress(accountId)`, `createAddress(accountId, label?)`, `addresses(accountId)`, `utxos(accountId, reserved)`, `transactions(accountId)`, `ownsScript(accountId, scriptPubKey)`, `isUnspent(accountId, outpoint)`, `feeEstimate(network, targetBlocks)`, `createPsbt(accountId, request, excluded)`, `ownedOutput(accountId, outpoint)`, `signPsbt(accountId, psbt, inputs)`, `signMessage(accountId, scriptPubKey, message, format)`, `broadcast(network, transaction)`. Each returns its value or a Promise of it. A value of another type than the declared one is not checked: the method does not answer.

Records: `WalletInfo`, `AccountInfo`, `Balance` (`components`, `sync: { state, tipHeight? }`), `AddressRecord` (`label?`), `Utxo` (`blockHeight?`, `scriptPubKey: Uint8Array`), `TransactionRecord` (`blockHeight?`, `firstSeenAt?`, `confirmedAt?`, `feeSats?`, `replacedByTxid?`), `OutPoint`, `TxOut`, `CreateRequest` (`selected?`), `CreatedPsbt`, `SignedPsbt`, with the fields of the Node.js SDK.

`PwcError(code, message, details?, retryable?)`: `details` is a JSON value; `code` is one of the 36 codes of Core §10.

`MemoryBackend.demo()`: `addWallet`, `addAccount`, `setWalletState`, `receive`, `receiveCoinbase`, `receiveConflicting`, `replace`, `dropPending`, `mine`, `reorg`, `setOffline`, `setFeeEstimate(network, satPerKvb?)`, `spendByUser`, `tip`, plus `WalletBackend`, all synchronous; `close()`. Invalid arguments throw `TypeError`; an unknown identifier given to a simulation control throws `Error` and leaves the in-memory backend unusable.

## 5. Errors

| Class | Fields | Thrown by |
|---|---|---|
| `PwcError` | `code`, `message`, `details?`, `retryable?` | `MemoryBackend` methods; thrown by a TypeScript backend to fail a request |
| `RemoteError` | `kind` (`INVALID_RELAY`, `INVALID_URI`, `REFUSED`, `EXPIRED`, `RELAY_UNAVAILABLE`, `DELEGATION_DISABLED`), `message` | `RemoteServer.start`, `pair` |
| `StateError` | `kind` (`CORRUPT`, `UNSUPPORTED_VERSION`), `message` | `Provider.create` with `state` |
