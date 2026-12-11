# Purity Wallet Connect (PWC)

Purity Wallet Connect is a family of specifications that lets applications use a Bitcoin Purity wallet without ever holding its keys. An application asks; the wallet shows the User exactly what would happen, computed from the transaction itself; the User decides.

**Status:** review drafts. Nothing here is a deployed standard yet, and incompatible changes are still possible.

## Repository layout

| Folder | Contents |
|---|---|
| [`specs/`](specs/) | The specification documents |
| [`pwc-schema/`](pwc-schema/) | JSON Schemas (2020-12), the machine-readable registry and their generators |
| [`pwc-testkit/`](pwc-testkit/) | Test vectors, PSBT fixtures, the LOCAL conformance runner, a mock Provider and a minimal Client |
| [`pwc-provider/`](pwc-provider/) | A Rust Provider implementing Core, LOCAL and the Provider side of REMOTE, delegator pairings included, with an in-memory demo wallet (requirements in [`input/`](input/), design in [`docs/`](docs/)) |
| [`pwc-loopback-relay/`](pwc-loopback-relay/) | The loopback relay of REMOTE v0.2.0 §5.7: a relay on `127.0.0.1` that a desktop Provider runs for Clients on the same computer, such as a browser extension |
| [`pwc-provider-java/`](pwc-provider-java/) | The Java Provider SDK: a JNI binding of `pwc-provider/` for Java host wallets, with a demo program |
| [`pwc-provider-node/`](pwc-provider-node/) | The Node.js Provider SDK: a Node-API binding of `pwc-provider/` for Node.js host wallets, in TypeScript, with a demo program |
| [`pwc-provider-rn/`](pwc-provider-rn/) | The React Native Provider SDK: a UniFFI binding of `pwc-provider/` over REMOTE for React Native wallets on Android and iOS, in TypeScript, generated with uniffi-bindgen-react-native |
| [`pwc-client/`](pwc-client/) | A Rust Client library: Core v0.2.1 over LOCAL and REMOTE v0.1.0; see [`docs/api-contract.md`](docs/api-contract.md) |
| [`pwc-client-ffi/`](pwc-client-ffi/) | Bindings of `pwc-client/` for other languages, generated with UniFFI; Python first |
| [`pwc-client-js/`](pwc-client-js/) | A REMOTE Client in TypeScript, delegator pairings included, for web pages, Manifest V3 service workers (browser extensions) and Node.js; not published |

## Documents

Start with the [Overview](specs/PWC-Overview-v0.2.0-EN.md), which explains how the documents depend on each other and which ones each kind of product implements.

| Document | Version | Purpose |
|---|---|---|
| [PWC-CORE-001](specs/PWC-Core-v0.2.1-EN.md) | 0.2.1 | Data types, methods, permissions, Operations, errors and events, independent of any platform |
| [PWC-TRANSPORT-LOCAL-001](specs/PWC-Transport-Local-v0.2.0-EN.md) | 0.2.0 | Native applications on the same computer |
| [PWC-TRANSPORT-BROWSER-001](specs/PWC-Transport-Browser-v0.2.0-EN.md) | 0.2.0 | Web pages through a browser extension |
| [PWC-TRANSPORT-REMOTE-001](specs/PWC-Transport-Remote-v0.2.0-EN.md) | 0.2.0 | Different devices over Nostr relays |
| [PWC-TRANSPORT-MOBILE-001](specs/PWC-Transport-Mobile-v0.1.0-EN.md) | 0.1.0 | Applications on the same phone |
| [PWC-CONFORMANCE-001](specs/PWC-Conformance-v0.2.0-EN.md) | 0.2.0 | Conformance classes, test kit and report format |
| [PWC-REGISTRY-001](specs/PWC-Registry-v0.2.0-EN.md) | 0.2.0 | Every name and identifier the family defines |
| [PWC-GOVERNANCE-001](specs/PWC-Governance-v0.1.0-EN.md) | 0.1.0 | License, roles, change process, security reports |
| [PWC-SECURITY-001](specs/PWC-Security-v0.2.0-EN.md) | 0.2.0 | Threat model and audit checklist (informative) |
| [PWC-UX-001](specs/PWC-UX-Guidelines-v0.1.1-EN.md) | 0.1.1 | Approval interface guidelines (informative) |
| [PWC-CLIENT-GUIDE-001](specs/PWC-Client-Guide-v0.2.0-EN.md) | 0.2.0 | Building a Client (informative) |
| [PWC-OVERVIEW-001](specs/PWC-Overview-v0.2.0-EN.md) | 0.2.0 | Map of the family (informative) |

## Running the checks

Python 3.10 or later. The schema check needs the `jsonschema` and `referencing` packages.

```text
python3 pwc-schema/check_schema.py specs/PWC-Core-v0.2.1-EN.md specs/PWC-Transport-Local-v0.2.0-EN.md specs/PWC-Transport-Remote-v0.2.0-EN.md
python3 pwc-testkit/run_vectors.py
python3 pwc-testkit/check_family.py specs
```

The Rust Provider needs a Rust toolchain; its tests include a run of the LOCAL runner against the demo binary:

```text
cd pwc-provider && cargo test
cargo run -- --dir /tmp/pwc/run --approve auto
```

With `--relay wss://…` the demo also serves Clients on other devices (REMOTE): a line on its standard input that starts with `pwc-remote://` is the pairing URI of such a Client. `cargo run --example remote_peer` starts a relay and a Client on this computer to try it with; `cargo run --example remote_peer -- --relay wss://…` starts only the Client, on a relay that exists. With `--delegation` a Client may pair as a delegator, which acts for websites, as a browser extension does; `remote_peer --delegator` pairs so and asks for a permission on behalf of a website. With `--loopback-relay` the demo runs a relay on `127.0.0.1:27180` and pairs through it, for Clients on this computer.

The Java Provider SDK needs Java 25 and the same Rust toolchain; Gradle builds the native library and runs the tests, including the LOCAL runner against the Java demo program on macOS and Linux. The Java demo program takes the options of the Rust demo binary. It runs on Linux, macOS and Windows (over a named pipe), and is published as `org.bitcoinpurity.pwc:pwc-provider-java` on GitHub Packages with the native libraries of four platforms (Linux x86_64 and aarch64, macOS on Apple silicon, Windows x86_64):

```text
cd pwc-provider-java && ./gradlew build
./gradlew run --args="--dir /tmp/pwc/run --approve auto"
```

The Node.js Provider SDK needs Node.js 22 or later and the same Rust toolchain. `npm run native` builds the native library; the tests pair with `remote_peer` of `pwc-provider/`, which they build, and run the LOCAL runner against the Node.js demo program on macOS and Linux. It is published as `@bitcoinpurity/pwc-provider-node` on GitHub Packages with the native libraries of the four platforms of the Java SDK:

```text
cd pwc-provider-node && npm ci && npm run native && npm run typecheck && npm test
node src/demo.ts --dir /tmp/pwc/run --approve auto
```

The React Native Provider SDK needs Node.js 22 or later and the same Rust toolchain. `npm run generate` builds the binding crate and its loopback relay example and generates the Node.js bindings; the tests run on Node.js with the JavaScript Client as the Client, whose dependencies are installed first. CI builds the libraries for Android (arm64-v8a, armeabi-v7a, x86_64, with the Android NDK) and iOS (devices and simulators, with Xcode), and publishes `@bitcoinpurity/pwc-provider-rn` on GitHub Packages; an app needs React Native 0.83 or later and adds `@ubjs/react-native` as a direct dependency:

```text
cd pwc-client-js && npm ci
cd ../pwc-provider-rn && npm ci && npm run generate && npm run typecheck && npm test
```

The JavaScript Client needs Node.js 22 or later. Its end-to-end tests, and the example of PWC-CLIENT-GUIDE-001 §5.2, run against the Rust demo binary with its loopback relay, so that is built first:

```text
cd pwc-provider && cargo build --bin pwc-provider
cd ../pwc-client-js && npm ci && npm run typecheck && npm test
```

The LOCAL runner, the mock Provider and the PSBT fixture checker are described in [`pwc-testkit/README.md`](pwc-testkit/README.md) and in PWC-CONFORMANCE-001 §4.

## Contributing and security

Changes are proposed and reviewed as described in PWC-GOVERNANCE-001 §4. Report suspected vulnerabilities in a specification privately, not in public issues (PWC-GOVERNANCE-001 §7).

## License

The documents and the data files (schemas, registry, test vectors) are licensed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). All code, that is the scripts in `pwc-schema/` and `pwc-testkit/`, `pwc-provider/`, `pwc-loopback-relay/`, `pwc-provider-java/`, `pwc-provider-node/`, `pwc-provider-rn/`, `pwc-client/`, `pwc-client-ffi/` and `pwc-client-js/`, is licensed under the [MIT License](LICENSE) (PWC-GOVERNANCE-001 §2.2).
