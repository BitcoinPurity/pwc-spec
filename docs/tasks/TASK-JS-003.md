# TASK-JS-003: Invitation, pairing, requests, events and resume

Milestone: M34

## Goal

An application pairs with a wallet, calls Core methods, receives events and continues after its process was ended.

## Tests written first

`test/pairing.test.ts`, against a Provider scripted in the test, through relays scripted in the test:

- R-01: an answer with a wrong `secret` is ignored
- R-02: of two `remote.paired`, only the first is accepted and pinned
- R-04: `confirm(false)` discards the pairing and sends nothing
- R-13: no answer in 30 seconds gives `PROVIDER_UNAVAILABLE`, `retryable` true
- R-16: an answer to an invitation older than 10 minutes is not accepted
- R-17: after `remote.relaysChanged` the Client publishes to the new relays
- storage: the URI is returned after the invitation was saved, the pairing after it was saved; a storage that fails stops the step; nothing is written outside the storage
- resume: an invitation and a pairing ended at each step continue from the storage; the event ids seen are kept
- `remote.ping`, `remote.updateRelays`, `remote.unpair`; `session.expired` ends the pairing and deletes it from the storage

## Implementation

- `src/invitation.ts`, `src/pairing.ts`, `src/index.ts`

## Acceptance criteria

- `input/requirements.md`, "Web pages through a browser extension over REMOTE", §2.5
