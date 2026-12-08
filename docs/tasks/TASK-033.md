# TASK-033: Remove the LOCAL delegation stubs

Milestone: M31

Only if decision P-3 removes LOCAL §5.8.

## Goal

Nothing in the repository answers or expects the delegation of LOCAL v0.1.0, which LOCAL v0.2.0 removed.

## Tests written first

- `pwc-provider/tests/local_transport.rs`: `local.hello` has no `delegation` member; `local.pair` with `delegator` pairs as any Client, the member being unknown and ignored; `local.openDelegate`, `local.delegated` and `local.closeDelegate` give `UNSUPPORTED_METHOD`
- `pwc-client/tests/local_transport.rs`: a `local.hello` result without `delegation` is accepted, and so is one with it (from a Provider of v0.1.0)

## Implementation

- `pwc-provider/src/local.rs`: `delegation` in `local.hello`, the handling of `delegator` and the answers to the three methods are removed; `tests/core_access.rs` loses its check of `local.openDelegate`
- `pwc-client`: `HelloInfo.delegation` and its Python binding are removed; the fake Provider of the tests stops sending it
- `pwc-testkit/`: the mock Provider, the minimal Client and the runner stop sending, reading and testing `delegation` and `delegator`
- `docs/`: the `delegation` row and the three methods in `docs/api-contract.md`; "LOCAL v0.2.0" where the documents name the LOCAL version of the implementation

## Acceptance criteria

- The output of the Provider validates against `pwc-schema/pwc-transport-local-0.2.0.schema.json`
- `local_runner.py` passes against the demo binary
- The jobs of CI pass
