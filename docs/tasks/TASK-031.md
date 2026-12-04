# TASK-031: Events sent late are signed again

Milestone: M29

## Goal

Against relay.damus.io, answers that waited behind pauses for more than about a minute were refused with `invalid: ephemeral event expired` and lost: an event was signed when it entered the queue, and was old when it was sent.

Signing every event when it is sent would give it another id on each relay, and a Client with several relays would take the copies for new messages (REMOTE §5.5). So only an event that is sent late is signed again, and not when another relay has it.

## Tests written first

- `pwc-provider/tests/common/remote.rs`: the rate-limiting relay refuses an event older than 20 seconds as expired
- `pwc-provider/tests/remote_transport.rs`:
  - the event sent again after the pause of 30 seconds is accepted by that relay
  - with a second relay of the Client that accepted the event, the relay that refused it gets nothing more

## Implementation

- `src/remote.rs`: an event is signed once for all relays; each connection also gets its payload and a flag shared by the connections
- `src/remote/relay.rs`: a relay's `OK` true sets the flag. An event sent more than 30 seconds after it was signed is dropped when the flag is set, and signed again otherwise

## Acceptance criteria

- `input/requirements.md` §9.4, the item on an event sent again after a pause
- Against relay.damus.io, through relay.primal.net for the Provider, 12 requests 0.1 seconds apart: all 12 answers arrived, 4 at once and then 2 after each pause of 30 seconds, the last after 121 seconds. The relay refused one event in each round as rate-limited, none as expired, and did not ban the address
