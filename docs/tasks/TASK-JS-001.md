# TASK-JS-001: Package scaffold, storage interface and cryptography

Milestone: M34

## Goal

`pwc-client-js/` exists as a TypeScript package that compiles for web pages, Manifest V3 service workers and Node.js, with the cryptography of REMOTE.

## Tests written first

- `test/crypto.test.ts`:
  - R-03: the SAS vectors of `pwc-testkit/vectors/misc.json`
  - the official NIP-44 version 2 vectors, kept in `test/vectors/` with their source URL and SHA-256, which the test checks first
  - event ids and BIP-340 signatures: an event signed here verifies, and an event signed by `pwc-provider` verifies here
- `test/build.test.ts`: the sources compile with the libraries `ES2022` and `WebWorker` only; no source imports a `node:` module

## Implementation

- `package.json` (`private`, ES modules), `tsconfig.json`, `package-lock.json`
- `src/crypto.ts`, `src/storage.ts`, `src/errors.ts`
- Dependencies of decision P-4

## Acceptance criteria

- `input/requirements.md`, "Web pages through a browser extension over REMOTE", §2.5
