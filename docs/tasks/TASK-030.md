# TASK-030: A connection sends one event at a time

Milestone: M28

## Goal

With the pause of TASK-029 alone, answers sent at once still brought the ban of relay.damus.io: its `OK` takes a quarter of a second, and three events sent 0.1 seconds apart were refused before the first refusal arrived.

## Tests written first

- `pwc-provider/tests/common/remote.rs`: the rate-limiting relay answers an event after 200 ms
- `pwc-provider/tests/remote_transport.rs`: the test of the pause sends its three requests at once, and the relay still refuses one event only

## Implementation

- `src/remote/relay.rs`: after an event the connection takes the next from its queue when the relay answered with `OK`, or 2 seconds later

## Acceptance criteria

- `input/requirements.md` §9.4, the item on several events sent at once
- Against relay.damus.io, through relay.primal.net for the Provider, 12 requests 0.1 seconds apart: no ban. 4 answers arrived at once, 2 after 30 seconds and 2 after 60. The last 4 were refused with `invalid: ephemeral event expired` when their turn came after 90 seconds, and were lost
