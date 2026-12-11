# TASK-RN-004: TypeScript wallet backends and delegation

## Goal

A React Native wallet implements the backend in TypeScript, synchronously or with Promises, and serves delegators that act for websites.

## Tests written first

- `test/ts-backend.test.ts`: a synchronous and an asynchronous TypeScript backend over the in-memory one serve every backend method through Core requests of a `pwc-client-js` Client, a signed and broadcast transaction included; a thrown `PwcError` keeps its code, message, details and `retryable`; another exception and an invalid value give `INTERNAL_ERROR` and are printed; a method that cannot fail answers nothing when it throws; `wallet` left out
- `test/delegation.test.ts`: a delegator pairing with `isDelegator`, two websites with the origin in their permission prompts, `delegatedPrincipals` and `revokeDelegated`, unpairing the delegator; delegation switched off gives `DELEGATION_DISABLED`

## Implementation

- `rust/src/backend.rs`
- `src/backend.ts`

## Acceptance criteria

- `input/requirements.md`, "React Native Provider SDK", §2 and §4
