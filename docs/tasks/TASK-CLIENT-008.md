# TASK-CLIENT-008: Core over REMOTE end to end against the Rust Provider

## Goal

Show that the Core workflow of LOCAL works unchanged over REMOTE, against the Rust Provider served by `pwc_provider::remote::start` through the relay of the Provider's tests.

## Tests first (`tests/remote_provider.rs`)

The test starts a Provider on the in-memory demo wallet and a relay inside the test process, hands the Client's pairing URI to the Provider, and answers its prompts after 200 ms. The SAS of the pairing prompt is what the User compares.

- Pair and keep the pairing; restore it as after a restart. Capabilities; `PERMISSION_REQUIRED` before a grant; a grant; balance and UTXOs; create, sign, finalize and broadcast a transaction; the Operation's event; an `account.balanceChanged` event.
- `wait_operation` ends on the Operation's event, well before the next poll.
- A pairing the User refuses gives `USER_REJECTED`, and the wallet keeps no Client.
- R-12: a request sent while the wallet is closed fails with `PROVIDER_UNAVAILABLE`; repeated with the same `idempotency_key` once the wallet is open, it gives one Operation and one prompt.
- A relay connection that is lost is made again on both sides.
- `unpair` removes the Client from the wallet.

## Implementation

Tests only.

## Done when

`cargo test --test remote_provider` passes, and the `client` job passes.
