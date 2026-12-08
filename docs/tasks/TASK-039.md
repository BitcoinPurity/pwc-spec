# TASK-039: JavaScript in the Client guide, and the conformance counts

Milestone: M35

## Goal

The documents describe what milestones 1 to 4 built.

## Tests written first

- `pwc-client-js/test/guide.test.ts`: runs `pwc-client-js/examples/guide.ts` against the Rust demo binary

## Implementation

- PWC-CLIENT-GUIDE-001: a section on JavaScript over REMOTE that quotes `examples/guide.ts`, added to the change-history entry of 0.2.0
- PWC-CONFORMANCE-001: §3 lists the new test files, §4 how to run them, and the numbers of automated and manual tests are updated; same change-history entry
- `README.md`, `docs/`: the planned parts become the description of what was built

## Acceptance criteria

- `input/requirements.md`, "Web pages through a browser extension over REMOTE", §2.6 and §5.6
