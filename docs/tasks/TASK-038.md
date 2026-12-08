# TASK-038: Delegation and the loopback relay in the Java Provider SDK 0.4.0

Milestone: M33

## Goal

A Java host wallet switches delegation on, shows delegator pairings and delegated requests, manages delegated origins, and runs a loopback relay.

## Tests written first

- `pwc-provider-java`, with `remote_peer --delegator` as a process:
  - `RemoteServerTest`: through a `LoopbackRelay` started from Java, a delegator pairing whose `RemotePairingPrompt.isDelegator()` is true; `PairedClient.isDelegator()`; a delegated permission request whose `Requester.delegation()` carries the origin and the delegator; `delegatedPrincipals` lists the origin and `revokeDelegated` removes it
  - delegation off: `pair` throws `RemoteException` of reason `DELEGATION_DISABLED`
  - `LoopbackRelay`: `url()`, `close()`, a taken port throws `EndpointException`
  - the demo program with `--loopback-relay-port` and `--delegation` pairs from a URI on its standard input

## Implementation

- `Config`, `RemotePairingPrompt`, `Requester`, `PairedClient`, `Provider`, `RemoteException`; new `Delegation`, `DelegatedPrincipal`, `LoopbackRelay`
- `native/src/`: the new calls, and `loopback.rs`
- `demo/Main.java`: `--delegation`, `--loopback-relay`, `--loopback-relay-port`
- `build.gradle.kts`: version 0.4.0

## Acceptance criteria

- `input/requirements.md`, "Web pages through a browser extension over REMOTE", §2.4 and §5.4
