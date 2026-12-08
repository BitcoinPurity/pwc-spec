# TASK-032: Specifications for delegation over REMOTE and loopback relays

Milestone: M30

## Goal

Step 1 of "Web pages through a browser extension over REMOTE" in `input/requirements.md`: the specification drafts, their schemas and registry, and the documents of this repository, before any implementation.

## Changes

- REMOTE 0.2.0: §4.6 delegator pairing, §5.2 relay URLs (`ws:` to loopback hosts only), §5.7 loopback relays, §6.2 delegated principals, §12.4 examples, tests R-19 to R-38
- BROWSER 0.2.0: bridge mode is a REMOTE delegator Client (§7); the native messaging host and B-16 are removed; B-19 to B-21
- LOCAL 0.2.0: §5.8, `delegation`, `delegator` and L-29 to L-34 are removed
- OVERVIEW, REGISTRY, CONFORMANCE, SECURITY and CLIENT-GUIDE 0.2.0; UX 0.1.1; each with a change history
- `pwc-schema/`: `gen_schema.py`, `gen_registry.py` and `check_schema.py`, and the generated schemas and registry of version 0.2.0
- `pwc-testkit/check_family.py`, CI, `README.md`, and the schema paths of the Rust tests: the new file names

## Checks

- `check_schema.py` validates the six JSON examples of REMOTE §12, the loopback relays and `delegator` in `remote.paired`, and refuses a `file:` origin and an inner `remote.*` method
- `run_vectors.py` and `check_family.py` pass

## Acceptance criteria

- `input/requirements.md`, "Web pages through a browser extension over REMOTE", §5.1
- The Specification Owner adopted P-1 to P-5 of its §3 on 2026-12-08
