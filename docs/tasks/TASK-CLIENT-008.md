# TASK-CLIENT-008: REMOTE end to end against the Rust Provider

## Goal

Run the REMOTE Client against the Rust Provider of `pwc-provider/`, served by `pwc_provider::remote::start` through the relay of the Provider's tests.

## Tests first (`tests/remote_provider.rs`)

The test starts a Provider on the in-memory demo wallet and a relay inside the test process, hands the Client's pairing URI to the Provider, and answers the Provider's prompts. The SAS of the pairing prompt is kept for the comparison.

- Pair: the SAS of `wait` equals the one of the wallet's prompt. Connect again from the store with `connect_remote`. Obtain a grant, read the account, create, sign, finalize and broadcast a transaction, and receive the Operation's event.
- A pairing the User refuses gives `USER_REJECTED`.
- R-12: a request that is lost while the wallet is closed fails with `PROVIDER_UNAVAILABLE`; repeated with the same `idempotency_key` it gives one Operation.
- `update_relays`: the Provider's messages arrive on the Client's new relay.
- A relay connection that is lost is made again, and requests work after it.
- `unpair` ends the pairing on both sides: the store is empty and the Provider no longer knows the Client.

## Implementation

No code besides the tests; `bitcoin` is a development dependency for the included relay.

## Done when

`cargo test --test remote_provider` passes, and the `client` job passes.
