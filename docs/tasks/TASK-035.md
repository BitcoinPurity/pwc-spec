# TASK-035: Delegated principals in the host interface and the saved state

Milestone: M31

## Goal

The host lists and revokes a delegator's origins, and non-private delegated principals survive a restart.

## Tests written first

- `pwc-provider/tests/remote_delegation.rs`:
  - `delegated_principals` lists a delegator's principals, private ones marked; `PairedClient.delegator` is set
  - R-28: `revoke_delegated` deletes the origin's grants and ends its sessions after `session.expired`; `remote.delegated` then gives `UNAUTHENTICATED`; other origins keep theirs
  - R-29: `remote.unpair` and `unpair_client` of a delegator delete all of its principals and their grants
  - R-20 after a restart: a Provider restored from `save_state` gives the same `client_id` to the same origin, with its grant
  - private principals and open delegated sessions are not in the snapshot
  - a snapshot made before this task loads

## Implementation

- `src/provider/mod.rs`: `delegated_principals`, `revoke_delegated`, the cascade of `unpair_client`, the `delegation` record in the snapshot
- `docs/api-contract.md` and `docs/architecture.md`: the planned parts become the description of what was built

## Acceptance criteria

- `input/requirements.md`, "Web pages through a browser extension over REMOTE", §2.2 and §5.2
