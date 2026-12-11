# TASK-RN-001: Package scaffold, binding crate and in-memory backend

## Goal

`pwc-provider-rn/` exists as an ES module package with its UniFFI binding crate; `npm run generate` writes the `napi` bindings; the in-memory backend and its simulation controls work from TypeScript; the sources compile without `DOM` and Node.js types.

## Tests written first

- `test/package.test.ts`: the package depends on `@ubjs/core` only and has `@ubjs/react-native` as its peer; its entry imports `@ubjs/react-native` before the interface
- `test/memory.test.ts`: inventory, balances, addresses, UTXOs, transactions, every simulation control, PSBTs, messages and broadcast; `PwcError` codes; `TypeError` for invalid arguments; a simulation control given an unknown identifier throws `Error` and leaves the backend unusable; a closed backend

## Implementation

- `package.json`, `package-lock.json`, `.npmrc`, `tsconfig.json`, `tsconfig.build.json`, `ubrn.config.yaml`, `.gitignore`
- `rust/`: `Cargo.toml`, `Cargo.lock`, `uniffi.toml`, `src/lib.rs`, `src/error.rs`, `src/convert.rs`, `src/records.rs`, `src/memory.rs`
- `src/globals.d.ts`, `src/types.ts`, `src/errors.ts`, `src/memory.ts`, `src/api.ts`, `src/index.ts`

## Acceptance criteria

- `input/requirements.md`, "React Native Provider SDK", §2 and §4
