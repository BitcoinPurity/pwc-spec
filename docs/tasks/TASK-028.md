# TASK-028: Events refused as rate-limited are sent again with backoff

Milestone: M26

## Goal

A relay that limits writes, as relay.damus.io does with `["OK", id, false, "rate-limited: …"]`, no longer makes the Provider lose the event at the first refusal.

## Tests written first

- `pwc-provider/tests/common/remote.rs`: a relay that refuses each event twice as rate-limited and then accepts it
- `pwc-provider/tests/remote_transport.rs`: through that relay the pairing is made, and the answer to `remote.ping` arrives at least 3 seconds after the request, with one accepted event for each message

## Implementation

- `src/remote/relay.rs`: an event refused with a reason that starts with `rate-limited` is sent again on the same connection after 1 second, then after 2, 4, 8 and 16 seconds, and counts as refused after that. When the connection keeps 32 events, an answered one makes room before an unanswered one

## Acceptance criteria

- `input/requirements.md` §9.4, the item on rate limits
