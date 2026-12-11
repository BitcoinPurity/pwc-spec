# TASK-RN-002: Provider, configuration, state and prompt delivery

## Goal

A React Native host creates a Provider from an options object, restores it from a saved state, calls the host methods, reports wallet events, and receives prompts in order until it closes the Provider.

## Tests written first

- `test/harness.ts`: a Provider on the in-memory backend and the queue of its prompts
- `test/provider.test.ts`: `defaultConfig()` holds the Rust defaults of the REMOTE items and is a new object at each call; a partial configuration and partial limits are merged; invalid options throw `TypeError`; `saveState` and `state` restore the configuration given; a corrupt state and a state of another version throw `StateError`; `notify` with valid and invalid events; the host methods on an empty Provider; after `close` later calls throw `Error("closed")`
- Prompts need a Client: their delivery, and a state that restores grants and paired Clients, are tested in TASK-RN-003

## Implementation

- `rust/src/provider.rs`; the runtime in `rust/src/lib.rs`
- `src/provider.ts`, with `defaultConfig`; the prompt pump

## Acceptance criteria

- `input/requirements.md`, "React Native Provider SDK", §2 and §4
