# Purity Wallet Connect (PWC)
## Transport Profile MOBILE: Applications on the Same Phone

**Specification:** PWC-TRANSPORT-MOBILE-001  
**Version:** 0.2.0 (review draft; not a deployed standard)  
**Date:** 2026-12-03  
**Language:** English (normative draft)  
**License:** CC BY 4.0  
**Requires:** PWC-CORE-001 v0.2.1; PWC-TRANSPORT-REMOTE-001 v0.1.0  
**Status:** Proposed specification, subject to owner review and security audit

> **Scope rule:** This profile covers a Client and a wallet application on the **same phone or tablet**. The Client is an application or a web page in the phone's browser. Every message is a signed and encrypted event in the format of PWC-TRANSPORT-REMOTE. This profile defines how such events travel on one device, through relays, through links between the two applications or through an Android service, and adds what a mobile operating system needs: pairing by opening a link, a link that brings the wallet to the foreground, a link that returns the User to the Client, and rules for applications that the system suspends.

## 0. Decisions, status and interpretation

### 0.1 Decisions adopted in v0.2.0

- A pairing has one or more *channels*: the relay channel of v0.1.0, and two *local channels* that need no relay and no Internet access, the link channel and the Android service channel (§1.2, §7).
- Local channels carry the events of REMOTE unchanged. Authentication, encryption and replay protection are those of REMOTE; only the carrier differs (§7.1).
- A link may now carry one encrypted event in the parameter `pwc_event`. Links still carry no request, result or account data in plain form (§3).
- Local pairing uses the new pairing URI `pwc-mobile:`, which names a return URL and need not name a relay (§7.2).
- On the link channel one link may carry a batch of up to 16 requests, so that one switch to the wallet and back answers them all (§7.3).

### 0.2 Decisions kept from v0.1.0

- Pairing opens a pairing URI as a link; SAS comparison (REMOTE §4.4) remains mandatory.
- The Provider gives the Client a `wake_url` at pairing. The Client opens it to bring the wallet to the foreground before an approval is needed.
- The Client registers a `return` URL at pairing. The Provider returns the User only to that URL.
- Verified links (iOS Universal Links, Android App Links) are preferred over custom URL schemes.

The present version remains a **review draft**. Open questions are listed in Appendix A, and the changes from v0.1.0 in Appendix B.

### 0.3 Normative vocabulary

Requirement keywords have the meanings given in PWC-CORE-001 §0.4. "REMOTE §n" points into PWC-TRANSPORT-REMOTE-001 v0.1.0, "LOCAL §n" into PWC-TRANSPORT-LOCAL-001 v0.1.0, and "Core §n" into PWC-CORE-001 v0.2.1.

## 1. Scope

### 1.1 Covered

A Client and a Provider application on the same mobile device. The Client is an Android application, an iOS application, or a web page in a browser or web view on that device.

### 1.2 Channels

Mobile operating systems offer no general, two-way channel between applications of different developers. This profile therefore defines three channels and lets a pairing use the ones its platform offers:

| Channel | Carrier | Clients | Needs a relay | Largest message | `pwc.event` |
|---|---|---|---|---|---|
| Relay | Nostr relays, as REMOTE | All | Yes | As REMOTE §5.6 | Yes |
| Link | Wake and return links (§7.3) | All | No | 8,192 bytes | No |
| Android service | A bound service of the wallet (§7.4) | Android applications | No | As REMOTE §5.6 | Yes |

The link channel and the Android service channel are the *local channels*. Every channel carries the same events (§7.1), so a pairing can use several channels at once.

### 1.3 Not covered

- Channels between iOS applications other than links. iOS suspends a wallet shortly after it leaves the foreground and offers no channel to an application of another developer (Appendix A, MA-01).
- A loopback TCP, UDP or WebSocket endpoint in the wallet. Every application on the device could reach it. A Provider MUST NOT accept PWC messages on a network socket.
- Messages larger than 8,192 bytes over the link channel (§7.3).

## 2. Threat model

| Attacker | Protected | Mechanism |
|---|---|---|
| Another application that registers the same custom URL scheme and receives a pairing link | Yes, if the User compares the SAS | REMOTE §4.4. The impostor cannot show the SAS in the real wallet |
| An application that opens the wake link to bring the wallet to the foreground | Harmless | The wallet shows nothing until an event signed by a paired Client arrives (§4, §7.3) |
| An application that crafts a return link or an open-redirect through the wallet | Yes | The Provider returns only to the URL bound at pairing (§5) |
| Leakage through URLs, which systems may log, and an application that receives a link meant for another | Yes | A link carries no data in plain form; `pwc_event` is encrypted to the recipient's transport key (§3, §7.1) |
| An application that opens a wake or return link with a forged, altered or replayed event | Yes | Signature by the pinned key, time window and duplicate suppression (REMOTE §5.4, §5.5) |
| An application that withholds or delays a link it received | **No** | As for a relay: availability is not guaranteed, and Core idempotency makes retries safe (REMOTE §8) |
| An application that binds to the wallet's service | Yes | The service accepts only events signed by a paired Client and returns nothing else (§7.4) |
| Malicious code on the device with elevated rights | **No** | Out of scope |

## 3. Links

Four kinds of link are used, and none of them may carry anything beyond the parameters listed:

| Link | Opened by | Target | Parameters |
|---|---|---|---|
| Relay pairing link | Client | Any wallet that handles `pwc-remote:` | The REMOTE pairing URI (REMOTE §4.1), optionally with `return` |
| Local pairing link | Client | Any wallet that handles `pwc-mobile:` | The local pairing URI (§7.2) |
| Wake link | Client | The paired wallet | `wake_url` from pairing, plus `pwc_session` and optionally `pwc_event` |
| Return link | Provider | The paired Client | `return` from pairing, plus `pwc_session` and optionally `pwc_event` |

`pwc_session` is the `session_id` of the pairing, percent-encoded, added to the query of the URL. `pwc_event` is one event (§7.1) and is added as the fragment `#pwc_event=<value>`, so that a web server behind an `https:` URL never receives it.

Links MUST NOT carry PSBTs, transactions, messages to sign, addresses, balances or any other request or result data in plain form. The only such data a link may carry is the encrypted content of the event in `pwc_event`.

## 4. Pairing and waking

A Client pairs with a relay pairing link (§4.1) or with a local pairing link (§7.2). The first gives a pairing with the relay channel only, as in v0.1.0. The second gives a pairing with the link channel and, where both sides support them, the Android service channel and the relay channel.

### 4.1 Pairing on one device

The Client builds the pairing URI and opens it as a link instead of showing a QR code. A REMOTE pairing URI MAY carry `return` (§5). The following rules apply to both kinds of pairing link:

- On Android the system lets the User choose an application if several handle the scheme. The Client SHOULD NOT bypass that choice.
- On iOS the system decides which application receives a custom scheme. The SAS comparison is therefore the only defense against an impostor, and the Client MUST NOT treat the pairing as established before the User confirms the SAS (REMOTE §4.4).
- To compare the SAS, the User switches between the two applications. Both SHOULD keep the SAS visible until the User confirms or cancels.
- The Client MAY also show a REMOTE pairing URI as a QR code, so that a wallet on another device can pair instead (REMOTE).

### 4.2 `wake_url`

A Provider that supports this profile includes `wake_url` in `remote.paired` (REMOTE §4.3) and in `mobile.paired` (§7.2). The following rules apply:

- `wake_url` SHOULD be a verified link (an iOS Universal Link or an Android App Link) on a domain controlled by the wallet's publisher. It MAY be a URL with a custom scheme registered by the wallet.
- It MUST NOT contain secrets or a fragment. It identifies the wallet application, not the pairing.
- To wake the wallet, the Client opens `wake_url` with the parameter `pwc_session` added.

When the wallet opens through its wake link, it connects to the relays of its pairings that have any and processes incoming requests. If `pwc_session` does not name one of its pairings, it ignores the parameter. A wake link that carries `pwc_event` is handled under §7.3.

### 4.3 When to wake

A suspended wallet is not connected to its relays, and requests sent to it are lost (REMOTE §8). On the relay channel and on the Android service channel, a Client therefore follows this sequence for every request that may need the User's attention, which includes `session.requestPermissions`, `psbt.sign` and `message.sign`:

1. Open the wake link.
2. Call `remote.ping` until it succeeds, for at most 30 seconds.
3. Send the request.
4. If the request receives no response, retry it with the same `idempotency_key` (Core §9.3).

For other requests a Client MAY first send the request and wake the wallet only if `remote.ping` fails. On the link channel the wake link itself carries the request (§7.3), and this sequence is not used.

## 5. Returning to the Client

A Client that wants the User returned after an approval includes `return` in its pairing URI. In a local pairing URI `return` is required (§7.2). The following rules apply:

- `return` SHOULD be a verified link of the Client. For a web page it is an `https:` URL of that page's origin. It MUST be an `https:` URL or a URL with a custom scheme, and MUST NOT contain secrets or a fragment.
- The Provider stores `return` with the pairing. It never accepts a return address from any other source, such as a request parameter.
- After the User has acted on a prompt that a request of that pairing caused, the Provider MAY open `return` with `pwc_session` added. On the link channel it opens `return` to deliver a response (§7.3). It MUST NOT open it in any other situation.
- The Client, when opened through a return link without `pwc_event`, fetches the outcome with `operation.get`. Such a link says nothing about the outcome.

## 6. Application lifecycle

- A Provider SHOULD stay connected to its relays while it is in the foreground, and MAY keep the connection for as long as the operating system allows in the background.
- A Provider MUST NOT show an approval prompt for a request it received while in the background until the User brings it to the foreground. This includes requests received through the Android service channel. It MAY post a local notification, generated on the device, that leads the User to the prompt. Remote push delivery is outside Core (Core §1.2).
- A Client MUST be prepared for the wallet to be suspended at any time, and relies on `remote.ping`, the wake link and idempotent retries.
- A Client, in particular a web page, may itself be unloaded while the wallet is in front. Before it opens a link it SHOULD store what it needs to continue: its transport key, the pinned Provider key and its outstanding requests.
- When the system ends either application, the pairing survives. The pairing state and transport keys are stored as REMOTE §3 requires.

## 7. Local channels

### 7.1 Events

Every message on a local channel is an event exactly as REMOTE defines it:

- the event format of REMOTE §5.1, with kind `27180` and one `p` tag;
- the plaintext and NIP-44 encryption of REMOTE §5.3;
- the checks of REMOTE §5.4 against the pinned peer key;
- the time window and duplicate suppression of REMOTE §5.5.

A local channel replaces the relays as the carrier and changes nothing else. On a local channel an event is passed as its NIP-01 JSON object, serialized compactly in UTF-8. In a link, these bytes are encoded in base64url without padding (RFC 4648 §5).

The same event may reach its recipient over more than one channel. The recipient processes it once, as REMOTE §5.5 requires, and a Provider answers a request on the channel where the request first arrived.

Transport keys are generated, stored and deleted as REMOTE §3 requires. The methods and notifications of REMOTE §6 apply to every pairing of this profile, and the session binding of REMOTE §7 applies with `mobile.paired` in place of `remote.paired`.

### 7.2 Local pairing

The Client generates its transport key and a 16-byte random `secret`, and opens:

```text
pwc-mobile://<client-pubkey>?v=1&secret=<32 hex>&name=<client name>&return=<url>[&relay=<url>…]
```

| Parameter | Required | Meaning |
|---|---|---|
| `<client-pubkey>` | Yes | The Client's transport public key, 64 lowercase hex characters |
| `v` | Yes | Protocol version; `1` for `pwc-mobile/1` |
| `secret` | Yes | 16 random bytes, 32 lowercase hex characters; single use |
| `name` | Yes | Claimed Client name, a `Text`; untrusted |
| `return` | Yes | The Client's return URL (§5) |
| `relay` | No, any number | `wss:` URL of a relay the Client listens on; gives the pairing a relay channel |

Query values are percent-encoded. The URI is valid for at most 10 minutes; after that the Client accepts no pairing response for this `secret`.

A Provider that opens a local pairing URI whose `return` is absent or does not meet §5 shows no pairing prompt. Otherwise it generates its own transport key, computes the SAS exactly as in REMOTE §4.4, and shows a pairing prompt with:

- the claimed `name`, marked as unverified;
- the host of an `https:` `return`, or the scheme of any other `return`;
- the relays, if any;
- the SAS.

On approval the Provider creates a `client_id` and a `session_id`, stores `return` with the pairing, and sends a `mobile.paired` notification as an event (§7.1) by opening the return link with `pwc_session` and `pwc_event`. If the URI named relays, it MAY also publish the same event to them.

```typescript
type MobilePairedParams = {
  secret: Hex;                        // echoed from the URI
  client_id: Id;
  session_id: Id;
  pwc_version: string;                // e.g. "0.2.1"
  provider_id: string;                // [a-z0-9-]{1,32}
  provider: { name: Text; version: Text };
  wake_url: string;                   // §4.2
  relays: string[];                   // wss: URLs the Provider listens on; empty if the pairing has no relay channel
  max_message_bytes: PositiveInteger; // largest reassembled message the Provider accepts; at least 1,048,576
  android_service?: { package: string }; // §7.4; present only for a Provider that offers the service channel
};
type MobilePairingRejectedParams = { secret: Hex };
```

If the User refuses, the Provider discards its keys and MAY send `mobile.pairingRejected` in the same way.

The Client accepts the first `mobile.paired` whose `secret` matches, and pins the event's author key as the Provider's key. It then MUST show the SAS and obtain the User's confirmation as REMOTE §4.4 requires, and treats the pairing as established only after that. If the User reports a mismatch, the Client MUST discard the pairing.

The pairing has a relay channel only if both the URI and `relays` name at least one relay. As in REMOTE §4.5, pairing grants no scope.

### 7.3 Link channel

Every pairing made with a local pairing link has the link channel. A link carries one whole message, or one batch, in one event. The UTF-8 encoding of the plaintext MUST NOT exceed 8,192 bytes, and the parts of REMOTE §5.6 are not used in links.

**Client to Provider.** The Client opens `wake_url` with `pwc_session` and with its request in `pwc_event`. A Client does not need `remote.ping` on this channel.

**Provider.** A Provider opened through a wake link with `pwc_event` applies the checks of §7.1 to the event. If the event fails a check, the Provider drops it, shows no prompt because of it, and does not open the return link. Otherwise the following rules apply:

- The Provider processes the request and sends the response by opening `return` with `pwc_session` and with the response in `pwc_event`. It opens the return link at most once for each request.
- For a method that returns an Operation that needs the User's attention, the Provider SHOULD show the prompt at once. It SHOULD send the response only when the Operation has reached a terminal state, so that the response carries the outcome. If the User leaves the prompt undecided, the Provider MAY return a response whose Operation is not terminal, and the Client later calls `operation.get`.
- If the response would exceed 8,192 bytes, the Provider answers the request with the error `PAYLOAD_TOO_LARGE` instead. An Operation the request created is not affected, and the Client can read it over another channel of the pairing.
- The Provider sends no notification over this channel other than `mobile.paired` and `mobile.pairingRejected`. Clients re-query state instead of relying on `pwc.event` (Core §8.6).

**Client on return.** A Client opened through a return link with `pwc_event` applies the checks of §7.1 and matches the response to its outstanding request by the JSON-RPC `id`. It drops an event that fails a check or matches no outstanding request.

**Retries.** If no return link arrives, for example because the User stayed in the wallet, the Client treats the request as unanswered under REMOTE §8 and retries it with the same `idempotency_key` (Core §9.3).

**Large messages.** A Client that needs to send a message above the limit uses another channel of the pairing. If the pairing has none, the Client's library reports `PAYLOAD_TOO_LARGE` to the application without opening a link.

**Batches.** Every request on this channel brings the wallet to the foreground and the Client back. To answer several requests in one such switch, the plaintext of a request event MAY be a JSON array of 2 to 16 request objects, a *batch*. This is an exception to LOCAL §4.2, which forbids batches, and it holds on the link channel only. The following rules apply:

- The requests of a batch have different `id` values, and at most one of them is for a method that returns an Operation.
- The Provider answers a plaintext array that breaks these rules with one `-32600` error (LOCAL §4.3) whose `id` is `null`, and processes none of its requests.
- The Provider processes the requests in the order of the array, each one as if it had arrived alone, with all checks of Core §8. It does not wait for an Operation that an earlier request created before it processes the later ones, so a batch cannot use a grant that it requests itself.
- The Provider sends one response event, whose plaintext is an array with one response for each request, in the order of the requests. If the batch created an Operation that needs the User's attention, the rule above on when to send the response applies to the whole batch.
- If the response array would exceed 8,192 bytes, the Provider replaces results by the error `PAYLOAD_TOO_LARGE`, the last response first, until the array fits.
- The Client matches each response to its outstanding request by `id` and ignores a response that matches none. It retries unanswered requests alone or in a new batch.

On the relay channel and on the Android service channel a plaintext array receives a `-32600` error, as LOCAL §4.2 requires.

### 7.4 Android service channel

An Android Provider MAY offer a bound service. It announces it with `android_service` in `mobile.paired`, where `package` is the wallet's application id.

The service is exported and answers the intent action `org.bitcoinpurity.pwc.mobile.SERVICE`. The Client binds to it with an explicit intent that names `package`. The interface is the following AIDL, with the methods in this order:

```text
// org/bitcoinpurity/pwc/mobile/IPwcMobileCallback.aidl
package org.bitcoinpurity.pwc.mobile;
oneway interface IPwcMobileCallback {
    void onEvent(String event);
}

// org/bitcoinpurity/pwc/mobile/IPwcMobileService.aidl
package org.bitcoinpurity.pwc.mobile;
import org.bitcoinpurity.pwc.mobile.IPwcMobileCallback;
oneway interface IPwcMobileService {
    void attach(IPwcMobileCallback callback);
    void send(String event);
}
```

Each `event` is one event as a JSON string (§7.1). The following rules apply:

- The Client calls `attach` once after binding and then passes each of its events to `send`.
- The Provider applies the checks of §7.1 to every event and drops an event that fails one, without reply.
- The Provider passes the responses and notifications of a pairing to the callback of the connection on which it last accepted an event of that pairing. A Client with `events:read` that wants `pwc.event` notifications therefore sends `remote.ping` after binding.
- Messages above 8,192 bytes are split and reassembled as in REMOTE §5.6, with one part in each call.
- The Provider MUST NOT show a prompt or start an activity because of a call to the service. For a request that needs the User's attention, the Client follows §4.3.
- The Provider MAY show the operating-system-reported application of the calling process in its prompts, in addition to the claimed name. It MUST NOT treat that application as authenticated: only the event's signature authenticates the Client.
- The system may end the service at any time. The Client then binds again, and retries unanswered requests under REMOTE §8.

*Informative:* on Android 11 and later the Client declares the wallet's package or the intent action in the `queries` element of its manifest, or the bind fails.

### 7.5 Choosing a channel

A Provider MUST accept requests on every channel of a pairing. A Client MAY send each request on any channel of the pairing, and SHOULD prefer them in this order:

1. The Android service channel.
2. The relay channel, for a request that needs no attention from the User, while both sides can reach their relays.
3. The link channel.

## 8. Mapping of Core obligations

On the relay channel all Core obligations are met by REMOTE (REMOTE §9). On the local channels they are met by the same sections of REMOTE through §7.1. This profile adds:

| Concern | Section |
|---|---|
| Pairing without a second device | §4.1, §7.2 |
| Reaching a suspended Provider | §4.2, §4.3, §7.3 |
| Returning the User without an open redirect | §5 |
| No request data in plain form in URLs (Core §12, item 10) | §3 |
| Use without a relay or Internet access | §7 |
| Event delivery (Core §8.6) | Relay and Android service channels; none on the link channel (§7.3) |

## 9. Conformance tests

M-01 to M-10 are those of v0.1.0; M-03 now allows an encrypted event.

| ID | Test | Required outcome |
|---|---|---|
| M-01 | Pairing link opened on the same device | Pairing completes over REMOTE after SAS confirmation |
| M-02 | Pairing link received by an impostor application | SAS mismatch; Client discards the pairing |
| M-03 | Any link built by the Client or Provider | Contains no request, result or account data in plain form; at most `pwc_session` and one encrypted event |
| M-04 | Wake link opened by a third application | Wallet opens; no prompt appears without a signed request |
| M-05 | Client sends `psbt.sign` over the relay channel to a suspended wallet | Client wakes the wallet, `remote.ping` succeeds, request sent once |
| M-06 | Request lost while the wallet was suspended, then retried | One Operation, thanks to the idempotency key |
| M-07 | After the User approves a prompt | Provider opens the bound `return` URL with `pwc_session` |
| M-08 | A request names a different return address | Ignored; the Provider uses only the bound `return` |
| M-09 | Pairing made without `return` | Provider never opens a return link |
| M-10 | Request received while the wallet is in the background | Prompt shown only after the wallet is in the foreground |
| M-11 | Local pairing link without `relay`, device without Internet access | Pairing completes through the return link after SAS confirmation |
| M-12 | Local pairing link without `return` | No pairing prompt; no pairing created |
| M-13 | Read request in a wake link | Provider opens the bound `return` once, with the response in `pwc_event` |
| M-14 | Wake link whose event is not signed by a paired Client, or has an invalid `sig` | Dropped; no prompt; return link not opened |
| M-15 | The same wake link opened twice | Request processed once |
| M-16 | Wake link whose event has `created_at` 301 seconds old | Dropped |
| M-17 | `psbt.sign` in a wake link, approved by the User | One return link, whose response carries the completed Operation |
| M-18 | Response larger than 8,192 bytes on the link channel | Request answered with `PAYLOAD_TOO_LARGE` |
| M-19 | Return link opened by a third application with an event not signed by the Provider | Client drops it |
| M-20 | Request sent to the Android service | Response passed to the attached callback |
| M-21 | Invalid event sent to the Android service | Dropped; no reply; no prompt |
| M-22 | `psbt.sign` sent to the Android service while the wallet is in the background | No prompt and no activity until the wallet is in the foreground |
| M-23 | Message of 20,000 bytes over the Android service | Sent as 4 parts and reassembled intact |
| M-24 | The same event delivered over two channels | Processed once; answered on the channel of first arrival |
| M-25 | Batch of three read requests in a wake link | One return link, whose event holds three responses in the order of the requests |
| M-26 | Batch with two requests for methods that return an Operation, or with a repeated `id` | One `-32600` error; no request processed; no prompt |
| M-27 | Batch whose responses together exceed 8,192 bytes | Results replaced by `PAYLOAD_TOO_LARGE` from the last response until the array fits |
| M-28 | Batch sent over the relay channel or the Android service channel | `-32600` error |

## 10. Informative examples

### 10.1 Relay channel

```text
1. Client opens:
   pwc-remote://<client-pubkey>?v=1&secret=<32 hex>&relay=wss%3A%2F%2Frelay.example.com&name=Example%20Trader&return=https%3A%2F%2Ftrader.example%2Fpwc-return
2. Wallet shows the SAS; the User approves and switches back; the Client shows the same SAS; the User confirms.
3. remote.paired carried "wake_url":"https://wallet.example/pwc-wake"
4. Before psbt.sign the Client opens https://wallet.example/pwc-wake?pwc_session=ss-41
5. remote.ping succeeds; the Client sends psbt.sign over REMOTE; the User approves in the wallet.
6. The wallet opens https://trader.example/pwc-return?pwc_session=ss-41
7. The Client calls operation.get over REMOTE and receives the signed PSBT.
```

### 10.2 Link channel, without a relay

```text
1. Client opens:
   pwc-mobile://<client-pubkey>?v=1&secret=<32 hex>&name=Example%20Trader&return=https%3A%2F%2Ftrader.example%2Fpwc-return
2. Wallet shows the SAS; the User approves. The wallet opens:
   https://trader.example/pwc-return?pwc_session=ss-41#pwc_event=<base64url of the mobile.paired event>
3. The Client pins the Provider key and shows the same SAS; the User confirms.
4. For psbt.sign the Client opens:
   https://wallet.example/pwc-wake?pwc_session=ss-41#pwc_event=<base64url of the request event>
5. The wallet verifies the event and shows the prompt; the User approves. The wallet opens:
   https://trader.example/pwc-return?pwc_session=ss-41#pwc_event=<base64url of the response event>
6. The response carries the completed Operation with the signed PSBT.
```

### 10.3 Plaintext of a batch and its response

```json
[{"jsonrpc":"2.0","id":8,"method":"account.getBalance","params":{"account_id":"acct-01"}},{"jsonrpc":"2.0","id":9,"method":"account.getBalance","params":{"account_id":"acct-02"}}]
```

The response array has one response for each request, in the same order: first the response with `id` 8, then the one with `id` 9. Each is a `result` or an `error` as in REMOTE §12.3.

## 11. References

- PWC-CORE-001 v0.2.1; PWC-TRANSPORT-REMOTE-001 v0.1.0; PWC-TRANSPORT-LOCAL-001 v0.1.0
- RFC 4648, base64url encoding: https://www.rfc-editor.org/rfc/rfc4648
- Apple, supporting Universal Links: https://developer.apple.com/documentation/xcode/supporting-universal-links-in-your-app
- Android, App Links: https://developer.android.com/training/app-links
- Android, bound services and AIDL: https://developer.android.com/develop/background-work/services/aidl

## Appendix A. Open questions

| ID | Subject | Current draft policy |
|---|---|---|
| MA-01 | A local channel on iOS other than links | Not defined; iOS offers none between applications of different developers |
| MA-02 | Offline use on one device | Supported by the local channels (§7) |
| MA-03 | A registered default wallet for `pwc-remote:` and `pwc-mobile:` | Left to the operating system |
| MA-04 | Limit of the link channel | Fixed at 8,192 bytes, for a single message and for a batch. A larger limit announced at pairing needs tested URL length limits for each system and browser |
| MA-05 | Web page Clients | The wallet opens `return` in the system's default browser, which may differ from the browser the page runs in; a page has no secure key storage. No rule beyond §6 |
| MA-06 | `PAYLOAD_TOO_LARGE` for the link limit | Core §10 defines the code for the limits of Core §4.1. Core may need to name transport limits as well |
| MA-07 | Verifying the Android caller by package and signing certificate | Not required; events are authenticated by their signature (§7.4) |
| MA-08 | Conformance classes for the local channels | Not yet assigned; PWC-CONFORMANCE-001 and PWC-REGISTRY-001 still describe v0.1.0 |

## Appendix B. Change history

### B.1 Changes from v0.1.0

- **Channels:** added the link channel and the Android service channel beside the relay channel (§1.2, §7). A pairing can now work without a relay and without Internet access.
- **Pairing:** added the local pairing URI `pwc-mobile:`, the protocol identifier `pwc-mobile/1`, and the notifications `mobile.paired` and `mobile.pairingRejected` (§7.2).
- **Links:** added the fragment parameter `pwc_event`. The rule against request data in links now forbids data in plain form (§3). `wake_url` and `return` may no longer contain a fragment (§4.2, §5).
- **Returning:** the Provider also opens `return` to deliver a response on the link channel (§5, §7.3).
- **Scope:** web pages in a browser on the phone are named as Clients (§1.1). A network socket in the wallet is forbidden (§1.3).
- **Batches:** on the link channel a request event may hold a batch of 2 to 16 requests, answered by one response event (§7.3).
- **Tests:** M-03 and M-05 reworded; M-11 to M-28 added (§9).

---

**End of PWC-TRANSPORT-MOBILE-001 v0.2.0 English review draft.**
