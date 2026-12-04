# TASK-029: A connection pauses when a relay limits it

Milestone: M27

## Goal

The backoff of TASK-028 did not work against relay.damus.io and made things worse. Measured there:

- The relay accepts an event again between 16 and 48 seconds after it refused one as rate-limited.
- After three refusals in a row it answers `banned: too many rate-limit violations, try again later` to every event from the address, for 1 to 2 minutes.
- One refused event, sent again after 1 second and after 2 more, was the second and third refusal, and brought the ban.

A refusal now stops the whole connection for a time that fits such a relay.

## Tests written first

- `pwc-provider/tests/common/remote.rs`: the rate-limiting relay accepts one event, refuses the next and every event of a given period after it, and counts its refusals
- `pwc-provider/tests/remote_transport.rs`, which replace the test of TASK-028. They wait in real time, and the file takes about 100 seconds:
  - three answers, the first of them refused: all arrive in their order after 30 seconds, and the relay refused one event only
  - an event refused again after the pause arrives 60 seconds later, after two refusals
  - an event refused three times is given up, and the next event is sent at once

## Implementation

- `src/remote/relay.rs`: after `OK` false with a reason that starts with `rate-limited`, the connection takes no event from its queue for 30 seconds, or 60 after the second refusal of an event. Then the refused events are sent again, the oldest first, each after the answer to the one before. The third refusal gives an event up

## Acceptance criteria

- `input/requirements.md` §9.4, the item on rate limits
- Against relay.damus.io, through relay.primal.net for the Provider: the answer that the relay refused arrived 30.5 seconds after its request, with one refusal and no ban
