# TASK-024: REMOTE pairing, events and methods

Milestone: M22

## Goal

The Rust library serves a Provider to a Client on another device through Nostr relays (REMOTE v0.1.0): pairing from a `pwc-remote:` URI with a SAS prompt, signed and encrypted events, replay protection, splitting of large messages, the `remote.*` methods and `pwc.event`.

## Tests written first

- `pwc-provider/tests/common/remote.rs`: a relay and a REMOTE Client for the tests. The relay forwards events to matching subscriptions and stores nothing; the Client validates every plaintext of the Provider against `pwc-schema/pwc-transport-remote-0.1.0.schema.json`
- Unit tests in `src/remote.rs`:
  - R-03: the SAS vectors of `pwc-testkit/vectors/misc.json`
  - R-09: the split vectors, and parts put together in any order
  - R-10: parts of a message not complete after 120 seconds are dropped
  - R-11: the parts held never exceed the limit
  - malformed parts, the 600-second memory of event ids, and the pairing URI
- `pwc-provider/tests/remote_transport.rs`:
  - pairing: the prompt shows the claimed name, relays, key and SAS; `remote.paired` carries the fields of REMOTE §4.3; refusal sends `remote.pairingRejected`; an unanswered prompt expires; invalid URIs and relays are refused without a prompt; no relay taking `remote.paired` fails the pairing
  - `remote.ping`, `remote.updateRelays`, `remote.unpair`, unknown methods and the JSON-RPC errors
  - R-05, R-06: an event from another key, to another key, with other tags, of another kind, with a wrong `id` or `sig`, or with content that does not decrypt is dropped
  - R-07: an event 301 seconds old or ahead is dropped
  - R-08: an event delivered twice is processed once
  - R-09, R-11: a response of more than 8192 bytes arrives in parts; a request in parts is answered; a message above the limit is dropped
  - R-12: a request lost while the Provider was offline and retried with the same key gives one Operation
  - R-14: after `remote.unpair` the grants are revoked and later events are dropped; the same when the User removes the pairing
  - R-15: every pairing has new keys
  - R-18: `pwc.event` only with `events:read`
  - prompts of a REMOTE Client show its transport key
  - requests of one pairing run concurrently; a reused outstanding id gets `-32600`; the 17th unanswered request gets `RATE_LIMITED`

## Implementation

- `src/remote.rs`: `start`, `Remote::pair`, `RemoteError`, `sas`; the pairing task with the checks of REMOTE §5.3 to §5.6
- `src/prompt.rs`: `Prompt::RemotePairing`, `RemotePairingRequest`, `RemotePeer`, and `remote` in `Requester`
- `src/provider/mod.rs`: REMOTE pairings among the paired Clients, their session, `remote` in `PairedClient`
- Dependencies: `nostr`, `percent-encoding`

## Acceptance criteria

- `input/requirements.md` §9.4, the first two items

## Not applicable

R-01, R-02, R-04, R-13, R-16 and R-17 are tests of the Client side.
