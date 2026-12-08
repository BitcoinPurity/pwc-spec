# Purity Wallet Connect (PWC)
## Transport Profile REMOTE: Cross-Device Connections over Nostr Relays

**Specification:** PWC-TRANSPORT-REMOTE-001  
**Version:** 0.2.0 (review draft; not a deployed standard)  
**Date:** 2026-12-08  
**Language:** English (normative draft)  
**License:** CC BY 4.0  
**Requires:** PWC-CORE-001 v0.2.1; PWC-TRANSPORT-LOCAL-001 v0.2.0 §4.2 and §4.3 (message format only)  
**Status:** Proposed specification, subject to owner review and security audit

> **Scope rule:** This profile defines how a Client and a Provider on **different devices** exchange PWC messages through Nostr relays: pairing by QR code or link, key handling, encryption, the event format, splitting of large messages, replay protection, availability, delegated principals for browser extensions, and loopback relays. It changes no Core semantics. Relays are untrusted carriers.

## 0. Decisions, status and interpretation

### 0.1 Decisions adopted

- Messages travel as ephemeral Nostr events of kind `27180`, signed with NIP-01 Schnorr signatures and encrypted with NIP-44 version 2.
- Each side uses a fresh secp256k1 *transport key* for each pairing. Transport keys are never wallet keys and never a User's Nostr identity.
- The Client starts pairing with a `pwc-remote:` URI, shown as a QR code or passed as a link. Both devices then display a 6-digit short authentication string (SAS), which the User compares.
- The plaintext of every message is a JSON-RPC 2.0 object with the rules of LOCAL §4.2 and §4.3. Messages larger than 8,192 bytes are split into parts.
- A pairing is one Core session. Grants and Operations belong to the `client_id` assigned at pairing.
- A Client paired as a *delegator*, such as a browser extension, can open delegated principals that act for websites, each with its own `client_id` and grants (§4.6, §6.2). Added in v0.2.0.
- A Provider can run a *loopback relay* on its computer, reached with a `ws:` URL, so that a Client on the same computer needs no public relay (§5.7). Added in v0.2.0.

The present version remains a **review draft**. Open questions are listed in Appendix A.

### 0.2 Normative vocabulary

Requirement keywords have the meanings given in PWC-CORE-001 §0.4. Core terms and semantic types are used as defined there. "Core §n" points into PWC-CORE-001 v0.2.1, and "LOCAL §n" into PWC-TRANSPORT-LOCAL-001 v0.2.0, and "BROWSER §n" into PWC-TRANSPORT-BROWSER-001 v0.2.0. "NIP-n" refers to the Nostr Implementation Possibilities in the `nostr-protocol/nips` repository.

## 1. Scope

### 1.1 Covered

A Client and a Provider that run on different devices, for example a web or desktop application with a wallet on a phone, and that can each open WebSocket connections to Nostr relays.

This includes a browser extension that forwards the requests of web pages to a wallet as a delegator (BROWSER §7), also when the wallet runs on the same computer: the two then meet on the wallet's loopback relay (§5.7).

### 1.2 Not covered

- Two native applications on the same computer: use LOCAL. A browser extension cannot reach LOCAL endpoints and uses this profile (§1.1).
- Web pages reaching an extension: use BROWSER.
- Two applications on the same phone: MOBILE, which builds on this profile.
- Waking a Provider that is not running. Core excludes push services (Core §1.2), so a Provider receives messages only while it is connected to its relays (§8).

## 2. Threat model

| Attacker | Protected | Mechanism |
|---|---|---|
| Relay operator or network observer reading messages | Yes | NIP-44 encryption (§5.3) |
| Relay or third party forging or altering messages | Yes | Signatures by the pinned peer key (§5.4) |
| Replay of a captured event | Yes | Event ids, time window and duplicate suppression (§5.5) |
| Linking a pairing to a User's identity | Partly | Fresh transport keys per pairing (§3). Relays still see timing, approximate sizes and the IP address of each side |
| Someone who photographs the pairing QR code and pairs their own wallet with the Client | Yes, if the User compares the SAS | SAS confirmation on the Client (§4.4) |
| Relay withholding or delaying messages | **No** | Availability is not guaranteed; Core idempotency makes retries safe (§8) |
| Malicious code on either device | **No** | Out of scope; Core per-action approval (Core §9.2) remains |
| Delegator reporting false website origins | **No** | Delegator pairing is a high-trust decision that the prompt states (§4.6); each origin still needs its own grants (§6.2) |
| Web page connecting to a loopback relay | Yes | The relay refuses web origins (§5.7) |
| Other process or user on the computer of a loopback relay | As a relay operator | End-to-end encryption and signatures (§5.3, §5.4); it learns what a relay learns (§10, item 1) |

## 3. Keys

Each side generates a new secp256k1 key pair for each pairing, its *transport key*, and MUST NOT use it for anything else. The Provider learns the Client's transport public key from the pairing URI, and the Client learns the Provider's from the first signed event of the pairing (§4.3). From then on each side accepts events only from the peer key it pinned. Public keys are 32-byte x-only keys as in NIP-01, written as 64 lowercase hex characters.

Each side MUST store its transport private key where other users and applications cannot read it, SHOULD use the platform's secure key storage, and MUST delete it when the pairing ends.

## 4. Pairing

### 4.1 Pairing URI

The Client generates its transport key and a 16-byte random `secret`, and displays:

```text
pwc-remote://<client-pubkey>?v=1&secret=<32 hex>&relay=<url>[&relay=<url>…]&name=<client name>[&delegator=1]
```

| Parameter | Required | Meaning |
|---|---|---|
| `<client-pubkey>` | Yes | The Client's transport public key, 64 lowercase hex characters |
| `v` | Yes | Protocol version; `1` for `pwc-remote/1` |
| `secret` | Yes | 16 random bytes, 32 lowercase hex characters; single use |
| `relay` | Yes, one or more | URL of a relay the Client listens on (§5.2) |
| `name` | Yes | Claimed Client name, a `Text`; untrusted |
| `delegator` | No | `1` asks for delegator pairing (§4.6); no other value is defined |
| `return` | No | The Client's return URL, used only by PWC-TRANSPORT-MOBILE §5 |

Query values are percent-encoded. The URI is valid for at most 10 minutes; after that the Client stops listening for pairing responses for this `secret`. The Client SHOULD display the URI as a QR code and SHOULD also offer it as a link for MOBILE (PWC-TRANSPORT-MOBILE).

### 4.2 Provider prompt

When the User scans or opens a pairing URI, the Provider generates its own transport key and computes the SAS (§4.4). It then shows a pairing prompt with:

- the claimed `name`, marked as unverified;
- the relays;
- the SAS;
- for a delegator pairing, the statements of §4.6.

If the User refuses, the Provider MAY send `remote.pairingRejected` (§4.3) and discards the keys.

### 4.3 Pairing messages

On approval, the Provider creates a `client_id` and a `session_id` and sends a `remote.paired` notification to the Client's relays (§5.2):

```typescript
type RemotePairedParams = {
  secret: Hex;                        // echoed from the URI
  client_id: Id;
  session_id: Id;
  pwc_version: string;                // e.g. "0.2.1"
  provider_id: string;                // [a-z0-9-]{1,32}
  provider: { name: Text; version: Text };
  relays: string[];                   // relay URLs (§5.2) the Provider listens on; at least one
  max_message_bytes: PositiveInteger; // largest reassembled message the Provider accepts; at least 1,048,576
  wake_url?: string;                  // PWC-TRANSPORT-MOBILE §4; present only for a Provider that supports it
  delegator?: true;                   // present only for a delegator pairing (§4.6)
};
type RemotePairingRejectedParams = { secret: Hex };
```

The Client accepts the first `remote.paired` whose `secret` matches, and pins the event's author key as the Provider's key. It ignores every other pairing response for that `secret`.

### 4.4 Short authentication string

Both sides compute the SAS from the 32-byte Client key `C`, the 32-byte Provider key `P` and the 16-byte `secret` `S`:

```text
h   = SHA-256("PWC-REMOTE-1 sas" ‖ 0x00 ‖ C ‖ P ‖ S)
SAS = decimal of (first 4 bytes of h, as a big-endian unsigned integer) mod 1,000,000, zero-padded to 6 digits
```

After accepting `remote.paired`, the Client MUST show the SAS and ask the User to confirm that the Provider shows the same digits. Only after confirmation does the Client treat the pairing as established and send requests. If the User reports a mismatch, the Client MUST discard the pairing and SHOULD tell the User to remove it from the wallet.

*Informative:* the `secret` proves that the Provider saw the URI, and the SAS proves that the Provider the User is looking at is the one that answered. Without the SAS, someone who photographed the QR code could answer first and pose as the User's wallet, for example handing out their own receive addresses.

### 4.5 After pairing

The Provider treats the pairing as established once it has sent `remote.paired`. Pairing grants no scope: the Client then calls `session.requestPermissions` (Core §8.1). Pairing prompts are approval prompts under Core §12, item 13.

### 4.6 Delegator pairing

A *delegator* is a Client that relays requests on behalf of other principals: in this version, websites reached through a browser extension (BROWSER §7). A Provider that implements delegated principals (§6.2) offers delegator pairing. The following rules apply:

- A Client asks for it with `delegator=1` in the pairing URI.
- The Provider's pairing prompt MUST state that the application will act on behalf of websites, that the Provider will trust the website identities it reports, and that each website still needs its own permission. The SAS is shown and compared as for every pairing (§4.4).
- If the User approves, `remote.paired` carries `delegator: true`. A Provider MUST NOT send `delegator` for a pairing that did not ask for it.
- A Provider that does not offer delegator pairing either refuses the pairing, and MAY send `remote.pairingRejected`, or pairs the Client as an ordinary Client, without `delegator`.
- A Client that asked for delegator pairing and receives `remote.paired` without `delegator: true` MUST NOT forward requests of websites or of other principals through that pairing, under its own identity or otherwise. It SHOULD send `remote.unpair` and tell the User that the wallet does not accept such pairings.

A delegator pairing is otherwise an ordinary pairing. Its own `client_id` can call Core methods for itself; grants made to it are not available to its delegated principals, nor theirs to it (§6.2).

*Informative:* a delegator can claim any origin, so delegator pairing is a high-trust decision, and the pairing prompt has to say so explicitly. A Provider of v0.1.0 knows no `delegator` parameter and pairs an ordinary Client.

## 5. Messages

### 5.1 Event format

Every message is a Nostr event as defined in NIP-01, with:

| Field | Value |
|---|---|
| `kind` | `27180`, an ephemeral kind (NIP-01: kinds 20000–29999 are not expected to be stored by relays) |
| `pubkey` | The sender's transport public key |
| `tags` | Exactly one tag `["p", <recipient transport public key>]` |
| `content` | NIP-44 version 2 payload of the message plaintext (§5.3) |
| `created_at` | The sender's current time in seconds |
| `id`, `sig` | As NIP-01 |

### 5.2 Relays

The Client publishes to every relay in the Provider's `relays`, and the Provider publishes to every relay in the Client's pairing URI. Each side subscribes on its own relays with a filter for kind `27180` and its own key in `#p`.

- A relay URL is a `wss:` URL, or a `ws:` URL of a loopback relay (§5.7) whose host is `localhost`, an IPv4 address in `127.0.0.0/8` or the IPv6 address `::1`, written `[::1]`. Implementations MUST accept these `ws:` URLs wherever a relay URL appears, and MUST NOT use any other `ws:` URL or any other scheme: a Provider refuses a pairing URI that lists one without showing a prompt, `remote.updateRelays` with one fails with `INVALID_ARGUMENT`, and a Client ignores a `remote.paired` or `remote.relaysChanged` that lists one.
- Each side SHOULD choose relays that accept messages of at least 16,384 bytes (NIP-11 `max_message_length`).
- A relay may require NIP-42 authentication; each side then authenticates with its transport key.
- The Client changes its relays with `remote.updateRelays` (§6). The Provider announces a change of its relays with a `remote.relaysChanged` notification and SHOULD keep listening on the old relays for 10 minutes.

### 5.3 Plaintext and encryption

The plaintext is either a whole message or one part of a message (§5.6). A whole message is one JSON-RPC 2.0 object under LOCAL §4.2 and §4.3, serialized compactly in UTF-8:

- requests from the Client to the Provider;
- responses from the Provider to the Client;
- notifications from the Provider to the Client: `pwc.event` (LOCAL §8 rules apply, with this profile's delivery) and the `remote.*` notifications of this profile.

The plaintext is encrypted with NIP-44 version 2 from the sender's transport key to the recipient's. A plaintext that fails decryption is dropped.

### 5.4 Authentication

A recipient MUST verify each event's `id` and `sig` under NIP-01, and MUST check that `pubkey` is the pinned peer key and that the `p` tag is its own key. Events that fail any check are dropped without reply. During pairing, before the Provider's key is pinned, the Client applies the rules of §4.3 instead.

### 5.5 Replay protection and duplicates

The same event can arrive through several relays, so every recipient suppresses duplicates:

- A recipient MUST drop an event whose `created_at` differs from its own clock by more than 300 seconds.
- It MUST remember the `id` of every accepted event for at least 600 seconds and MUST drop an event whose `id` it has already accepted.
- A JSON-RPC `id` MUST NOT be reused by the Client while the request is outstanding. A Provider that receives a second request with an outstanding `id` from the same Client answers it with `-32600` (LOCAL §4.3).

### 5.6 Splitting large messages

A whole message whose UTF-8 encoding exceeds 8,192 bytes is split. The sender cuts the encoded bytes into slices of at most 6,000 bytes and sends each slice as a separate event whose plaintext is:

```typescript
type RemotePart = { pwc_part: {
  message_id: Hex;     // 16 random bytes, the same for all parts of one message
  index: UInt32;       // 0-based
  count: UInt32;       // number of parts, at least 2
  data: Base64;        // the slice
} };
```

The following rules apply:

- The recipient reassembles a message once it holds every `index` from 0 to `count − 1` for one `message_id` and sender, in any order of arrival.
- It drops all parts of a message that is not complete within 120 seconds of its first part.
- It MUST drop a message whose reassembled size would exceed the limit it announced: the Provider's `max_message_bytes`, or 16,777,216 bytes for a Client.
- It MUST drop a part whose `count` differs from earlier parts of the same message.
- Senders SHOULD pace parts to respect relay rate limits.

### 5.7 Loopback relays

A Provider MAY run a *loopback relay*: a relay on its own computer that only processes on that computer can reach, so that a Client there, such as a browser extension (BROWSER §7), needs no public relay. The Provider announces it in `relays` like any other relay (§4.3), with its `ws:` URL (§5.2). A loopback relay is an untrusted carrier like every relay (§10, item 1). It MUST meet these requirements:

- It listens on loopback addresses only.
- It implements the NIP-01 messages EVENT, REQ and CLOSE from clients, and EVENT, OK, EOSE, CLOSED and NOTICE to clients.
- It accepts only events of kind `27180`, and refuses every other event with an OK message whose status is false.
- It stores no event. It sends each accepted event to the subscriptions open at that moment whose filters match it, and then forgets it; it answers every new subscription with EOSE at once.
- It refuses, with CLOSED, a subscription that has a filter without kind `27180` or without at least one `#p` value.
- It bounds the number of connections, the subscriptions per connection and the size of a message, and refuses what exceeds them.
- It refuses, with HTTP status 403, a WebSocket opening handshake whose `Origin` header (section 4.2.1 of RFC 6455) is `null` or the serialization of an `http` or `https` origin. A handshake without `Origin`, as native applications send it, or with the origin of a browser extension is accepted.

The default address of a loopback relay is `ws://127.0.0.1:27180` (PWC-REGISTRY-001). A Provider SHOULD let the User change the port, and a Client that looks for a loopback relay SHOULD use the default unless its User configured another. If the port is taken, a Provider MAY use the relay already listening there instead of its own, because every relay is untrusted (§10, item 1).

*Informative:* web pages can open WebSocket connections to loopback addresses, and browsers send the page's origin with the handshake. Without the `Origin` check any web page could detect a wallet on the computer and watch the timing of its messages. Requiring a `#p` value keeps a process that knows no transport key from watching all traffic.

## 6. Methods and notifications of this profile

### 6.1 Overview

| Name | Kind | Params | Result | Notes |
|---|---|---|---|---|
| `remote.ping` | Request | `{}` | `{}` | Availability check; needs no scope |
| `remote.updateRelays` | Request | `{ relays: string[] }` | `{}` | Replaces the Client's relay list; at least one relay URL (§5.2) |
| `remote.unpair` | Request | `{}` | `{ unpaired: true }` | Ends the pairing; effects as LOCAL §5.7 |
| `remote.openDelegate` | Request | `RemoteOpenDelegateParams` | `RemoteOpenDelegateResult` | Delegator pairings only (§6.2) |
| `remote.delegated` | Request | `RemoteDelegatedParams` | The inner result | §6.2 |
| `remote.closeDelegate` | Request | `RemoteCloseDelegateParams` | `RemoteCloseDelegateResult` | §6.2 |
| `remote.paired` | Notification | `RemotePairedParams` | — | §4.3 |
| `remote.pairingRejected` | Notification | `RemotePairingRejectedParams` | — | §4.2 |
| `remote.relaysChanged` | Notification | `{ relays: string[] }` | — | §5.2 |
| `remote.delegatedEvent` | Notification | `RemoteDelegatedEvent` | — | §6.2 |

`remote.unpair` deletes the pairing, revokes all its grants with the effects of Core §7, step 6, and makes the Provider delete the transport keys of that pairing. Unpairing a delegator also deletes its delegated principals (§6.2). Like `local.unpair` it carries no `idempotency_key`. The Provider MUST let the User list pairings and remove any of them, with the same effect.

### 6.2 Delegated principals (optional)

A Provider that implements this section offers delegator pairing (§4.6). On a delegator pairing the following methods are available; on any other pairing they fail with `UNSUPPORTED_OPERATION`.

```typescript
type DelegatePrincipal = {
  kind: "web_origin";
  origin: string;                   // serialized origin, e.g. "https://app.example"
  private: boolean;                 // true for a private-browsing context
};
type RemoteOpenDelegateParams = { principal: DelegatePrincipal };
type RemoteOpenDelegateResult = { delegate_id: Id; client_id: Id; session_id: Id };
type RemoteDelegatedParams = { delegate_id: Id; method: string; params: object };
type RemoteCloseDelegateParams = { delegate_id: Id };
type RemoteCloseDelegateResult = { closed: true };
type RemoteDelegatedEvent = { delegate_id: Id; event: PwcEvent };   // params of remote.delegatedEvent
```

The following rules apply:

- `remote.openDelegate` opens a *delegated session* for one principal. For `private: false` the Provider maps the pair (delegator `client_id`, `origin`) to a stable delegated `client_id`, created on first use, which stays the same across delegated sessions and across restarts of the Provider. For `private: true` it creates a new `client_id` that is deleted, with its grants, when the delegated session ends.
- `origin` MUST be the serialization of an `https` origin, or of an `http` origin whose host is `localhost` or a loopback address; anything else, `null` and `file:` origins included, fails with `INVALID_ARGUMENT`. Only the kind `web_origin` is defined; any other `kind` fails with `INVALID_ARGUMENT`.
- `remote.delegated` performs one Core method as the delegated principal. Its response carries the inner result, or the inner `PwcError` as in LOCAL §4.3. The inner request is evaluated with the order of checks of Core §8 for the delegated `client_id`, and its grants, Operations, idempotency records and rate limits belong to that `client_id`. An inner `method` beginning with `local.` or `remote.` fails with `INVALID_ARGUMENT`.
- A `delegate_id` that the Provider does not know, or whose delegated session has ended, fails with `UNAUTHENTICATED`. The Client then opens a new delegated session.
- Events for a delegated session are sent as `remote.delegatedEvent` notifications, under the rules of §5.3 and §8 applied to the delegated `client_id`, and never as `pwc.event` of the pairing.
- `remote.closeDelegate` ends one delegated session. A delegated session also ends when the pairing ends, when the Provider stops serving this profile, when the User revokes its origin, or when the Provider ends it, which it MAY do for a session unused for a period it chooses. Before ending a delegated session while the pairing continues, for any reason other than `remote.closeDelegate`, the Provider SHOULD send a `session.expired` event for it if its principal holds `events:read`.
- A Provider MAY limit the delegated sessions open on one pairing, and refuses further ones with `RATE_LIMITED`.
- Every prompt for a delegated principal MUST show its `origin` as the requester, and the delegator's claimed name, marked as unverified (§4.2), as the path through which the request came. A prompt for a `private` principal SHOULD say so.
- The prompt rate limit of Core §12, item 13 applies to each delegated `client_id`. A Provider SHOULD also limit the prompts of all delegated principals of one delegator together, because one website can use many origins.
- The Provider's list of pairings (§6.1) MUST show each delegator's delegated origins and let the User revoke them one by one. Revoking an origin deletes its delegated principal and its grants with the effects of Core §7, step 6, and ends its delegated sessions. Unpairing a delegator deletes all of its delegated principals and their grants.

*Informative:* the delegator determines the origin, and the Provider cannot check it. A browser extension takes it from browser APIs (BROWSER §3.1).

## 7. Sessions

| Core concept | REMOTE binding |
|---|---|
| Authenticated principal | The holder of the Client transport key pinned at pairing |
| `client_id` | Assigned by the Provider in `remote.paired` |
| Session | One pairing |
| `session_id` | Assigned in `remote.paired`; ends when the pairing ends |
| `SessionInfo.created_at` | Time of pairing |

A delegated session (§6.2) is a session of its delegated `client_id`, with the `session_id` returned by `remote.openDelegate`; its `SessionInfo.created_at` is the time it was opened.

A Provider MAY end pairings that have been unused for a period it chooses. Before ending a pairing for any reason other than `remote.unpair`, it SHOULD send a `session.expired` event if the Client holds `events:read`.

## 8. Availability and retries

A Provider receives requests only while it is connected to its relays. Ephemeral events are not stored, so a request sent while the Provider is offline is lost. The following rules apply:

- A Client SHOULD treat a request that receives no response within 30 seconds as failed, and its library reports `PROVIDER_UNAVAILABLE` to the application. This error is generated by the Client side, never sent by the Provider.
- Before retrying, a Client MAY call `remote.ping`.
- Retries of Core methods MUST reuse the original `idempotency_key` (Core §9.3), so that a request that did arrive is not performed twice.
- A Client SHOULD tell the User to open the wallet when the Provider is unavailable.
- Events are delivered only while both sides are online and are never replayed; on reconnecting, the Client re-queries state (Core §8.6).

## 9. Mapping of Core obligations

| Core requirement | Where this profile meets it |
|---|---|
| Authenticate the Client principal and bind it to the grant (Core §2) | §3, §4.3, §5.4, §7 |
| Discovery discloses no wallet data (Core §7, step 1) | §4: pairing reveals only Provider identity, and only after the User approves |
| Re-authentication and recovery (Core §7, step 7) | Every event is authenticated (§5.4); retries under §8 |
| Outer request/response envelope (Core §3.1) | §5.3 |
| Error mapping (Core §10) | LOCAL §4.3, by reference |
| Event delivery (Core §8.6) | §5.3, §8 |
| Authenticated, confidential, replay-resistant binding (Core §12, item 9) | §5.4, §5.3, §5.5 |
| Relay attacks (Core §12, item 9) | §2, §5.4, §5.5 |
| Prompt flooding (Core §12, item 13) | §4.5, §6.2 |
| Web origins as principals behind a browser extension | §4.6, §6.2 |

## 10. Security considerations

1. **Relays are untrusted.** They can drop, delay, reorder and duplicate events, and they learn transport keys, timing, approximate sizes and IP addresses. They cannot read or forge messages.
2. **Fresh keys.** Reusing a transport key across pairings would let relays link them. A wallet's keys and a User's Nostr identity MUST NOT serve as transport keys.
3. **The SAS matters.** A Client that skips SAS confirmation is exposed to the QR-photographing attack of §2. Clients MUST NOT offer a setting that skips it.
4. **Clock skew.** The 300-second window assumes roughly correct clocks. A device with a badly wrong clock will see its messages dropped rather than accepted late.
5. **Metadata.** Padding in NIP-44 only partly hides sizes. A PSBT split into many parts reveals its approximate size.
6. **Delegators speak for websites.** A delegator pairing lets the Client act for any origin it names. The prompt of §4.6 says so, and the User can revoke each origin and the delegator itself (§6.2).
7. **Loopback relays.** Every process of the computer can reach a loopback relay, including processes of other operating-system users, which can also take its port first. They learn what any relay learns and nothing more (item 1). The `Origin` check of §5.7 keeps web pages out; a native process can bypass it. A `ws:` connection has no TLS and needs none: it never leaves the computer, and every message is encrypted end to end (§5.3).

## 11. Conformance tests

| ID | Test | Required outcome |
|---|---|---|
| R-01 | Pairing URI with a wrong `secret` echoed | Client ignores the response |
| R-02 | Two `remote.paired` responses for one `secret` | Only the first accepted and pinned |
| R-03 | SAS test vector of §12.2 | `084418` |
| R-04 | User reports a SAS mismatch | Client discards the pairing and sends no request |
| R-05 | Event signed by a key other than the pinned peer | Dropped without reply |
| R-06 | Event with an invalid `sig` or `id` | Dropped |
| R-07 | Event with `created_at` 301 seconds old | Dropped |
| R-08 | Same event delivered by two relays | Processed once |
| R-09 | Message of 20,000 bytes | Sent as 4 parts and reassembled intact, in any arrival order |
| R-10 | Parts of one message not complete within 120 seconds | All parts dropped |
| R-11 | Reassembled message above the announced limit | Dropped |
| R-12 | Request sent while the Provider is offline, retried later with the same key | One Operation only |
| R-13 | No response within 30 seconds | Client library reports `PROVIDER_UNAVAILABLE` |
| R-14 | `remote.unpair` | Grants revoked; later events from the Client dropped |
| R-15 | Transport key reuse across pairings | Never: each pairing has new keys on both sides |
| R-16 | Pairing URI older than 10 minutes | Client no longer accepts a response |
| R-17 | `remote.relaysChanged` | Client publishes to the new relays |
| R-18 | Events with and without `events:read` | `pwc.event` sent only with the scope |
| R-19 | `remote.openDelegate` on a pairing that is not a delegator pairing | `UNSUPPORTED_OPERATION` |
| R-20 | Same origin opened twice with `private: false`, also after a restart of the Provider | Same delegated `client_id` each time |
| R-21 | Delegated session with `private: true` closed | Its `client_id` and grants deleted |
| R-22 | `remote.delegated` with an inner `remote.*` or `local.*` method | `INVALID_ARGUMENT` |
| R-23 | `remote.openDelegate` with a `file:` origin, `null` or a plain-`http` remote origin | `INVALID_ARGUMENT` |
| R-24 | Grant made for one delegated origin | Not usable by another origin or by the delegator itself |
| R-25 | Pairing URI with `delegator=1`, approved | Prompt states the three points of §4.6 and shows the SAS; `remote.paired` carries `delegator: true` |
| R-26 | Delegator pairing asked for; `remote.paired` without `delegator: true` | Client forwards no request of another principal |
| R-27 | Prompt for a delegated principal | Origin shown as the requester; the delegator's claimed name, marked as unverified, as the path |
| R-28 | User revokes one delegated origin | Its grants deleted and its delegated sessions ended: `remote.delegated` then gives `UNAUTHENTICATED`. Other origins unaffected |
| R-29 | Delegator unpaired, by `remote.unpair` or in the wallet | All its delegated principals and their grants deleted |
| R-30 | Events of a delegated principal with and without `events:read` | `remote.delegatedEvent` only with that principal's scope; never `pwc.event` |
| R-31 | More delegated sessions than the Provider allows | `RATE_LIMITED` |
| R-32 | `remote.delegated` with an unknown or closed `delegate_id` | `UNAUTHENTICATED` |
| R-33 | Relays `ws://127.0.0.1:<port>`, `ws://[::1]:<port>` and `ws://relay.example.com` in a pairing URI, `remote.paired` and `remote.updateRelays` | The first two accepted, the third refused as §5.2 states |
| R-34 | Listening sockets of a loopback relay | Loopback addresses only |
| R-35 | Event of another kind sent to a loopback relay | Refused with an OK message whose status is false; not delivered |
| R-36 | Subscription opened on a loopback relay after an event was published | EOSE and not the event |
| R-37 | Handshakes with `Origin` `https://site.example`, `http://localhost` and `null`; without `Origin`; with a browser extension's origin | The first three refused with 403; the last two accepted |
| R-38 | Subscription without a `#p` value; connections, subscriptions and messages above a loopback relay's limits | Refused |

## 12. Informative examples

### 12.1 Pairing URI

```text
pwc-remote://1111111111111111111111111111111111111111111111111111111111111111?v=1&secret=00112233445566778899aabbccddeeff&relay=wss%3A%2F%2Frelay.example.com&name=Example%20Trader
```

### 12.2 SAS test vector

| Input | Value |
|---|---|
| Client key `C` | `1111111111111111111111111111111111111111111111111111111111111111` |
| Provider key `P` | `2222222222222222222222222222222222222222222222222222222222222222` |
| `secret` `S` | `00112233445566778899aabbccddeeff` |
| `h` | `9644b2022d166548aa677e24c6490910c5927f6ae43a53b7209128091d0fb2d2` |
| SAS | `084418` |

The keys above are placeholders for the hash computation and are not valid points on the curve.

### 12.3 Plaintext of a request and its response

```json
{"jsonrpc":"2.0","id":7,"method":"account.getBalance","params":{"account_id":"acct-01"}}
```

```json
{"jsonrpc":"2.0","id":7,"error":{"code":1000,"message":"Scope balances:read is required","data":{"code":"PERMISSION_REQUIRED","message":"Scope balances:read is required"}}}
```

Each is encrypted with NIP-44 and carried in a kind-`27180` event as in §5.1.

### 12.4 Delegator pairing and a delegated request

A pairing URI that asks for delegator pairing and lists a loopback relay and a public relay:

```text
pwc-remote://1111111111111111111111111111111111111111111111111111111111111111?v=1&secret=00112233445566778899aabbccddeeff&relay=ws%3A%2F%2F127.0.0.1%3A27180&relay=wss%3A%2F%2Frelay.example.com&name=Example%20Extension&delegator=1
```

The plaintexts of `remote.openDelegate` and its response, of a delegated `session.requestPermissions`, and of an event for the delegated session:

```json
{"jsonrpc":"2.0","id":"a1","method":"remote.openDelegate","params":{"principal":{"kind":"web_origin","origin":"https://app.example","private":false}}}
```

```json
{"jsonrpc":"2.0","id":"a1","result":{"delegate_id":"dg-1","client_id":"cl-web-7","session_id":"ss-77"}}
```

```json
{"jsonrpc":"2.0","id":"a2","method":"remote.delegated","params":{"delegate_id":"dg-1","method":"session.requestPermissions","params":{"scopes":["wallets:read"],"idempotency_key":"grant-web-001"}}}
```

```json
{"jsonrpc":"2.0","method":"remote.delegatedEvent","params":{"delegate_id":"dg-1","event":{"event_id":"ev-12","event_type":"operation.stateChanged","occurred_at":"2026-12-08T00:00:00Z","operation_id":"op-5","payload":{"state":"completed"}}}}
```

## 13. References

- PWC-CORE-001 v0.2.1; PWC-TRANSPORT-LOCAL-001 v0.2.0; PWC-TRANSPORT-BROWSER-001 v0.2.0; PWC-REGISTRY-001 v0.2.0
- RFC 6454, The Web Origin Concept: https://www.rfc-editor.org/rfc/rfc6454
- RFC 6455, The WebSocket Protocol (the `Origin` header of the opening handshake): https://www.rfc-editor.org/rfc/rfc6455
- NIP-01, basic protocol and event kinds: https://github.com/nostr-protocol/nips/blob/master/01.md
- NIP-11, relay information document: https://github.com/nostr-protocol/nips/blob/master/11.md
- NIP-42, client authentication to relays: https://github.com/nostr-protocol/nips/blob/master/42.md
- NIP-44, versioned encryption (version 2), including its test vectors: https://github.com/nostr-protocol/nips/blob/master/44.md
- NIP-46, Nostr Connect (informative; the pairing URI of §4.1 follows its `nostrconnect://` pattern): https://github.com/nostr-protocol/nips/blob/master/46.md
- BIP-340, Schnorr signatures for secp256k1: https://github.com/bitcoin/bips/blob/master/bip-0340.mediawiki
- FIPS 180-4, SHA-256: https://csrc.nist.gov/pubs/fips/180-4/upd1/final

## Appendix A. Open questions

| ID | Subject | Current draft policy |
|---|---|---|
| RA-01 | Registration of kind `27180` | Unregistered; to be proposed to the NIP kind registry before stabilization |
| RA-02 | Provider-initiated pairing (a `bunker://`-style URI) | Not defined; only the Client starts pairing |
| RA-03 | Offline delivery | Not defined; requests to an offline Provider are lost and retried (§8) |
| RA-04 | Default relays | None defined; each implementation chooses |
| RA-05 | Transport key rotation within a pairing | Not defined; re-pair to change keys |
| RA-06 | Delegated principal kinds | Only `web_origin`; later versions may add others |
| RA-07 | Port of the loopback relay | 27180 by default (§5.7); not registered with IANA |

## Appendix B. Change history

### B.1 Changes from v0.1.0

- **Delegation:** added delegator pairing (§4.6), with the URI parameter `delegator` and the `delegator` member of `remote.paired`, and delegated principals (§6.2), with `remote.openDelegate`, `remote.delegated`, `remote.closeDelegate` and `remote.delegatedEvent`. Their rules are those of the delegated principals of LOCAL v0.1.0, section 5.8, which LOCAL v0.2.0 removes, with these additions: an unknown or ended `delegate_id` gives `UNAUTHENTICATED`; revoking an origin ends its delegated sessions; the Provider sends `session.expired` before ending a delegated session; prompts are also rate-limited across one delegator's principals.
- **Relays:** `ws:` URLs of loopback hosts are relay URLs, and every other `ws:` URL is refused (§5.2); added loopback relays and their default address (§5.7).
- **Structure:** §6 is split into §6.1 and §6.2. Added rows to the threat model (§2) and the mapping (§9), security considerations 6 and 7, tests R-19 to R-38, the example of §12.4, and open questions RA-06 and RA-07.
- **Editorial:** §0.1 lists the decisions of both versions; §1 names browser extensions; references to LOCAL and BROWSER v0.2.0.

---

**End of PWC-TRANSPORT-REMOTE-001 v0.2.0 English review draft.**
