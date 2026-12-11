# TASK-RN-004: TypeScript wallet backends and delegation

## Goal

A React Native wallet implements the backend in TypeScript, synchronously or with Promises, and serves delegators that act for websites.

## Tests written first

- `test/forwarding-backend.ts`: a TypeScript backend that forwards to the in-memory one, synchronously or with Promises, and can be made to throw or return other values; `test/client.ts` gains `connected`, a paired Client with a grant on `w-regtest-main`, and `fails`, the error code of a request; `test/harness.ts` takes the backend as a function of the in-memory one
- `test/ts-backend.test.ts`: a synchronous and an asynchronous TypeScript backend over the in-memory one serve every backend method through Core requests of a `pwc-client-js` Client, a signed and broadcast transaction included; a thrown `PwcError` keeps its code, message, details and `retryable`; another exception and an invalid value give `INTERNAL_ERROR` and are printed; a method that cannot fail answers nothing when it throws; `wallet` left out
- `test/delegation.test.ts`: a delegator pairing with `isDelegator`, two websites with the origin in their permission prompts, `delegatedPrincipals` and `revokeDelegated`, unpairing the delegator; delegation switched off gives `DELEGATION_DISABLED`

## Implementation

- `rust/src/backend.rs`
- `rust/src/records.rs`: the conversions of the backend values from TypeScript
- `rust/src/provider.rs`: the constructors `with_memory` and `with_backend`
- `src/backend.ts`
- `src/provider.ts`

## Acceptance criteria

- `input/requirements.md`, "React Native Provider SDK", §2 and §4
