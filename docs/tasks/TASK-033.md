# TASK-033: Remove the LOCAL delegation stubs

Milestone: M31

## Goal

Nothing in the repository answers or expects the delegation of LOCAL v0.1.0, which LOCAL v0.2.0 removed.

## Tests written first

- `pwc-provider/tests/local_transport.rs`: `local.hello` has no `delegation` member; `local.pair` with `delegator` gets `INVALID_ARGUMENT` without a prompt, as any unknown member does; `local.openDelegate`, `local.delegated` and `local.closeDelegate` give `UNSUPPORTED_METHOD`
- `pwc-client`: the end-to-end tests accept a `local.hello` result without `delegation`; the fake Provider of the tests still sends it, as a Provider of v0.1.0 does, and it is ignored

## Implementation

- `pwc-provider/src/local.rs`: `delegation` in `local.hello`, the handling of `delegator` and the answers to the three methods are removed; `tests/core_access.rs` checks that the three methods are unknown
- `pwc-client`: `HelloInfo.delegation` and its Python binding are removed; the fake Provider of the tests stops sending it
- `pwc-testkit/`: the mock Provider, the minimal Client and the runner stop sending, reading and testing `delegation` and `delegator`
- `docs/`: the `delegation` row and the three methods in `docs/api-contract.md`; "LOCAL v0.2.0" where the documents name the LOCAL version of the implementation

## Acceptance criteria

- The output of the Provider validates against `pwc-schema/pwc-transport-local-0.2.0.schema.json`
- `local_runner.py` passes against the demo binary
- The jobs of CI pass
