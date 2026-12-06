# TASK-026: REMOTE in the Java Provider SDK 0.3.0

Milestone: M24

## Goal

A Java host wallet starts the REMOTE transport and pairs from a URI.

## Tests written first

- `pwc-provider-java`: `RemoteServerTest`, which runs `remote_peer` of `pwc-provider/` as a process:
  - a pairing: the `RemotePairingPrompt` carries the claimed name, relays, key and SAS; the Client shows the same SAS; `pair` returns the `PairedClient` with its `remote`; the Client is answered and then unpairs itself
  - a refused pairing throws `RemoteException` of kind `REFUSED`, and the Client receives `remote.pairingRejected`
  - an invalid relay and an invalid URI throw `INVALID_RELAY` and `INVALID_URI`; `pair` on a closed server throws `IllegalStateException`
  - `close` while `pair` waits for the User ends that call with `IllegalStateException` and withdraws the prompt
  - the demo program with `--relay` pairs from a URI on its standard input

## Implementation

- `RemoteServer`, `RemotePairingPrompt`, `RemotePairingRequest`, `RemotePeer`, `RemoteException`; `remote` in `PairedClient` and `Requester`
- `native/src/provider.rs`: `remoteStart`, `remotePair`, `remoteClose`; `native/src/prompts.rs`: the fifth prompt kind
- `demo/Main.java`: `--relay`, and a thread that reads standard input for pairing URIs and prompt answers
- `build.gradle.kts`: version 0.3.0; `cargoBuildPeer` builds `remote_peer` before the tests

## Acceptance criteria

- `input/requirements.md` §9.4: `./gradlew build`
