# TASK-038: Delegation and the loopback relay in the Java Provider SDK 0.4.0

Milestone: M33

## Goal

A Java host wallet switches delegation on, shows delegator pairings and delegated requests, manages delegated origins, and runs a loopback relay.

## Tests written first

- `pwc-provider-java`, with `remote_peer --delegator` as a process:
  - `RemoteServerTest`: through a `LoopbackRelay` started from Java, a delegator pairing whose `RemotePairingPrompt.isDelegator()` is true; `PairedClient.isDelegator()`; a delegated permission request whose `Requester.delegation()` carries the origin and the delegator; `delegatedPrincipals` lists the origin, `revokeDelegated` removes it with its grant and keeps the delegator
  - delegation off: `pair` throws `RemoteException` of reason `DELEGATION_DISABLED`, without a prompt
  - an ordinary pairing with delegation on is not a delegator; a `ws:` relay URL that is not on a loopback host is refused
  - the demo program with `--loopback-relay-port` and `--delegation` pairs a delegator from a URI on its standard input and has its permission request approved; with the port taken it reports it and stops
  - `LoopbackRelayTest`: `url()`, `close()` twice, a taken port throws `EndpointException` of kind `IO`, a port outside 0 to 65535 throws `IllegalArgumentException`
  - `ConfigTest`: `delegation` is off by default and set by the builder

## Implementation

- `Config`, `RemotePairingPrompt`, `Requester`, `PairedClient`, `Provider`, `RemoteException`; new `Delegation`, `DelegatedPrincipal`, `LoopbackRelay`
- `native/src/`: the new calls, and `loopback.rs`; the JNI crate depends on `pwc-loopback-relay`
- `demo/Main.java`: `--delegation`, `--loopback-relay`, `--loopback-relay-port`
- `pwc-provider/examples/remote_peer.rs`: `--delegator`
- `build.gradle.kts`: version 0.4.0

## Acceptance criteria

- `input/requirements.md`, "Web pages through a browser extension over REMOTE", §2.4 and §5.4
