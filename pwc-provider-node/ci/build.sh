#!/usr/bin/env bash
# Builds and tests the Node.js SDK on this agent; its native library is then in natives/<platform>/.
# Usage, from pwc-provider-node/: ci/build.sh <platform>, with <platform> as in platform() of src/native.ts.
set -euo pipefail
platform="$1"
. "$(dirname "$0")/node.sh"

(cd native && cargo fmt --check && cargo clippy --all-targets --locked -- -D warnings)
node_install
npm ci
npm run native
[ -f "natives/$platform/$LIBRARY" ] || { echo "no natives/$platform/$LIBRARY" >&2; exit 1; }
npm run typecheck
# The tests run local_runner.py of pwc-testkit with python3, and build remote_peer of pwc-provider with cargo.
npm test
npm run build
