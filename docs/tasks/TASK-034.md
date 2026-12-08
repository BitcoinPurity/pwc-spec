# TASK-034: Delegator pairing and delegated sessions

Milestone: M31

## Goal

The Rust library serves REMOTE delegated principals (REMOTE v0.2.0 §4.6, §6.2), switched on by `Config.delegation`.

## Tests written first

- `pwc-provider/tests/common/remote.rs`: the REMOTE Client of the tests pairs as a delegator and opens, uses and closes delegated sessions; it validates every plaintext of the Provider against `pwc-schema/pwc-transport-remote-0.2.0.schema.json`
- `pwc-provider/tests/remote_delegation.rs`:
  - delegation off: a URI with `delegator=1` is refused without a prompt, with `remote.pairingRejected` and `RemoteError::DelegationDisabled`; `remote.openDelegate` gives `UNSUPPORTED_OPERATION`
  - R-19: `remote.openDelegate` on an ordinary pairing gives `UNSUPPORTED_OPERATION`
  - R-20: the same origin opened twice with `private: false` gets the same `client_id`
  - R-21: closing a `private` delegated session deletes its `client_id` and grants
  - R-22: an inner `remote.*` or `local.*` method gives `INVALID_ARGUMENT`
  - R-23: `file:`, `null` and a plain-`http` remote origin give `INVALID_ARGUMENT`
  - R-24: a grant of one origin is not usable by another origin or by the delegator
  - R-25: the delegator's prompt has `delegator` true and the SAS; `remote.paired` carries `delegator: true`
  - R-27: a delegated prompt carries the origin and the delegator's `client_id` and claimed name
  - R-30: `remote.delegatedEvent` only with the principal's `events:read`, never `pwc.event`
  - R-31: the 65th open delegated session gives `RATE_LIMITED`
  - R-32: an unknown or closed `delegate_id` gives `UNAUTHENTICATED`
  - the 17th unanswered request of a principal and the 65th of a pairing give `RATE_LIMITED`
  - the prompt rate across all delegated principals of one delegator
  - R-33 (Provider side): `ws://127.0.0.1:<port>` and `ws://[::1]:<port>` are accepted in a URI and in `remote.updateRelays`, `ws://relay.example.com` is refused

## Implementation

- `src/remote.rs` and the new `src/remote/delegate.rs`: the `delegator` parameter, the three methods and the notification, the limits
- `src/provider/mod.rs`: delegated principals, their sessions and the prompt rate
- `src/prompt.rs`: `RemotePairingRequest.delegator`, `Requester.delegation`
- `src/main.rs`: `--delegation`

## Acceptance criteria

- `input/requirements.md`, "Web pages through a browser extension over REMOTE", §2.2 and §5.2
