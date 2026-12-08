# TASK-039: JavaScript in the Client guide, and the conformance counts

Milestone: M35

## Goal

The documents describe what milestones 1 to 4 built.

## Tests written first

- `pwc-client-js/test/guide.test.ts`:
  - runs `pwc-client-js/examples/guide.ts` against the Rust demo binary: a delegator pairing confirmed with the SAS of the wallet's prompt, a permission requested and used by a document, a restart from the storage without pairing again, a second document of the same origin in a session of its own, a session the wallet no longer knows opened again after `UNAUTHENTICATED`, and the sessions closed when their documents end
  - checks that PWC-CLIENT-GUIDE-001 §5.2 quotes the example as it is
- `pwc-client-js/test/build.test.ts`: the examples compile with the sources

## Implementation

- PWC-CLIENT-GUIDE-001: §5 is split into §5.1, the web page, and §5.2, a browser extension over REMOTE that quotes `examples/guide.ts`; added to the change-history entry of 0.2.0
- PWC-CONFORMANCE-001: §3 lists the demo Provider and the example with its test, §4 how to run them; the counts of the LOCAL runner, 16 automated and 12 manual, were checked against the mock Provider and stay; same change-history entry
- `docs/`: the planned parts become the description of what was built

## Acceptance criteria

- `input/requirements.md`, "Web pages through a browser extension over REMOTE", §2.6 and §5.6
