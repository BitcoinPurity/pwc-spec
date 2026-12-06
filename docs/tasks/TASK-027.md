# TASK-027: Relay answers: subscription before `remote.paired`, `OK` before closing

Milestone: M25

## Goal

Two losses seen against public relays (relay.damus.io, nos.lol, relay.primal.net) no longer happen:

- The answer to `remote.unpair`, and `remote.pairingRejected`, were lost when the relay had not handled the event before the Provider closed the connection.
- The first request of a Client was lost when the Provider's relay got the subscription later than the Client got `remote.paired` through its own relay.

A pairing also no longer counts as made when the event was only written to a socket.

## Tests written first

- `pwc-provider/tests/common/remote.rs`: a slow relay, which handles an event 300 ms and a subscription 600 ms after it arrived and drops what a closed connection sent; a relay that refuses every event
- `pwc-provider/tests/remote_transport.rs`:
  - through a slow relay, a refused Client receives `remote.pairingRejected`, and a Client receives the answer to `remote.unpair`
  - with a slow relay of the Provider and a fast one of the Client, the request sent right after `remote.paired` is answered
  - when the Client's relay refuses `remote.paired`, `pair` fails with `RelayUnavailable` and no pairing is kept

## Implementation

- `src/remote/relay.rs`: `EOSE` notifies that the relay has the subscription; `OK` marks an event as answered and, when true, as accepted; a released connection waits up to 2 seconds for the answers
- `src/remote.rs`: `Remote::pair` waits for the subscription, sends `remote.paired`, and waits for a relay to accept it, within 10 seconds together
- `examples/remote_peer.rs`: `--relay URL`

## Acceptance criteria

- `input/requirements.md` §9.4, the item on slow relays
