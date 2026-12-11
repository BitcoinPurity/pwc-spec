# TASK-CPP-005: C++ demo program and CI

Milestone: C++ SDK

## Goal

A demo program with the options of the Rust demo binary, run by the tests, and a CI job on the four platforms.

## Tests written first

- `DemoTest` (macOS and Linux, where the demo takes `--dir`): `pwc-testkit/local_runner.py --pair --allow-destructive` against the demo in automatic-approval mode reports no failure and 16 passes; the demo pairs from a URI on its standard input; with `--delegation` and `--loopback-relay-port` it serves a delegator through its own loopback relay; with the port taken it reports it and exits with status 1; SIGTERM ends it with status 0 and removes its socket; a usage error exits with status 2

## Implementation

- `demo/main.cpp`: `--dir`, `--approve ask|auto`, `--approve-delay-ms`, `--relay`, `--loopback-relay`, `--loopback-relay-port`, `--delegation`; pairing URIs on standard input; the server is closed on SIGINT and SIGTERM
- `.github/workflows/ci.yml`: job `cpp-sdk` on linux-x86_64, linux-aarch64, macos-aarch64 and windows-x86_64, running `pwc-provider-cpp/ci/build.sh`
- `README.md` and the documents in `docs/`

## Acceptance criteria

- `input/requirements.md`, "C++ Provider SDK", §2 and §4
