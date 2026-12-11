# TASK-RN-002: Provider, configuration, state and prompt delivery

## Goal

A React Native host creates a Provider from an options object, restores it from a saved state, calls the host methods, reports wallet events, and receives prompts in order until it closes the Provider.

## Tests written first

- `test/provider.test.ts`: `defaultConfig()` holds the Rust defaults of the REMOTE items and is a new object at each call; a partial configuration and partial limits are merged; invalid options throw `TypeError`; `saveState` and `state` restore grants and paired Clients; a corrupt state and a state of another version throw `StateError`; `notify` with valid and invalid events; the host methods on an empty Provider; `close` refuses the prompts that wait, ends the delivery, and later calls throw `Error("closed")`

## Implementation

- `rust/src/provider.rs`, `rust/src/prompts.rs`
- `src/config.ts`, `src/provider.ts`, `src/prompts.ts`

## Acceptance criteria

- `input/requirements.md`, "React Native Provider SDK", §2 and §4
