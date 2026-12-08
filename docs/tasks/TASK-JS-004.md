# TASK-JS-004: Delegator operations, end to end against the Rust Provider, and CI

Milestone: M34

## Goal

A browser extension can be built on `pwc-client-js`: a delegator pairing, delegated sessions per website, all shown working against the Rust Provider.

## Tests written first

- `test/delegation.test.ts`, against the scripted Provider:
  - R-26: a delegator invitation answered without `delegator: true` gives `not_delegator`, sends `remote.unpair` and keeps nothing
  - `openDelegate`, `delegated`, `closeDelegate`, delegated events; open delegated sessions are kept in the storage and resumed
  - `UNAUTHENTICATED` for a `delegate_id` is reported, and the session is forgotten
- `test/e2e.test.ts`, against the Rust demo binary started with `--approve auto --delegation --loopback-relay-port 0`, through its loopback relay:
  - pairing with the SAS of its prompt, Core methods, events, unpairing
  - a delegator pairing; two origins with their own grants; the origin in the prompt; a private principal; a delegated session that ended seen as `UNAUTHENTICATED`. Revocation of an origin by the User has no command in the demo binary; `pwc-provider/tests/remote_delegation.rs` shows that it gives `session.expired`, then `UNAUTHENTICATED`
  - a restart from the storage, and a request repeated with the same `idempotency_key` giving one Operation

## Implementation

- `src/pairing.ts`: the delegator operations
- `.github/workflows/ci.yml`: a `client-js` job with Node.js 22: `npm ci`, the type check, the build of the Rust demo binary, `npm test`

## Acceptance criteria

- `input/requirements.md`, "Web pages through a browser extension over REMOTE", §2.5 and §5.5
