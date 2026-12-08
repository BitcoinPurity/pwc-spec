# TASK-JS-002: Events, parts and relay connections

Milestone: M34

## Goal

The Client side of REMOTE §5.2 to §5.6 in `pwc-client-js`.

## Tests written first

- `test/wire.test.ts`:
  - the split vectors of `pwc-testkit/vectors/misc.json`; parts put together in any order; a message above 16777216 bytes refused
  - events from another key, to another key, with other tags, of another kind, with a wrong `id` or `sig`, more than 300 seconds off, or seen in the last 600 seconds are dropped
- `test/relay.test.ts`, against relays scripted in the test:
  - reconnection after 1 second, doubling to 60
  - NIP-42 authentication, and the subscription and refused events sent again once
  - one event at a time; the pauses after a refusal as rate-limited
- `test/uri.test.ts`: the pairing URI with `delegator=1`; R-33 (Client side): `ws://127.0.0.1:<port>` and `ws://[::1]:<port>` accepted, `ws://relay.example.com` refused

## Implementation

- `src/wire.ts`, `src/relay.ts`, `src/uri.ts`

## Acceptance criteria

- `input/requirements.md`, "Web pages through a browser extension over REMOTE", §2.5
