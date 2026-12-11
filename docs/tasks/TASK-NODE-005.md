# TASK-NODE-005: Demo program, package and CI

## Goal

The demo program has the options of the Rust demo binary and passes the LOCAL conformance runner; CI builds and tests the SDK on the four platforms, packs one package with the four native libraries, and publishes it on a tag.

## Tests written first

- `test/demo.test.ts`: `pwc-testkit/local_runner.py --pair --allow-destructive` against the demo in automatic-approval mode reports 16 passes and no failure; a pairing URI on standard input; a delegator through the demo's loopback relay; a taken loopback relay port; an unknown option

## Implementation

- `src/demo.ts`; the `bin` entry `pwc-provider-node-demo`
- `ci/node.sh`, `ci/build.sh`, `ci/assemble.sh`
- Jobs `node-sdk`, `node-sdk-package` and `node-sdk-publish` in `.github/workflows/ci.yml`
- The Node.js SDK sections of `docs/requirements/product-spec.md`, `docs/architecture.md`, `docs/api-contract.md`, and `README.md`

## Acceptance criteria

- `input/requirements.md`, "Node.js Provider SDK", §4
