# TASK-NODE-001: Package scaffold, native library and in-memory backend

## Goal

`pwc-provider-node/` exists as an ES module package with its Node-API binding crate; the native library loads from the package or from `PWC_PROVIDER_NODE_LIBRARY`; the configuration defaults and the in-memory backend work from JavaScript.

## Tests written first

- `test/native.test.ts`: the platform is one of the four of the package; the library loads from `natives/<os>-<arch>/` by default and from `PWC_PROVIDER_NODE_LIBRARY` when set; the package depends on no other package
- `test/config.test.ts`: `defaultConfig()` and `defaultLimits()` are the Rust defaults, a new object at each call
- `test/memory.test.ts`: inventory, balances, addresses, UTXOs, transactions, every simulation control, PSBTs, messages and broadcast; `PwcError` codes; `TypeError` for invalid arguments; a closed backend

## Implementation

- `package.json`, `tsconfig.json`, `tsconfig.build.json`, `package-lock.json`, `scripts/native.ts`
- `native/`: `Cargo.toml`, `build.rs`, `src/lib.rs`, `src/convert.rs`, `src/records.rs`, `src/memory.rs`
- `src/native.ts`, `src/types.ts`, `src/errors.ts`, `src/memory.ts`

## Acceptance criteria

- `input/requirements.md`, "Node.js Provider SDK", §2 and §4
