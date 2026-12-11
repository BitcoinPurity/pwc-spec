#!/usr/bin/env bash
# Checks the binding crate and runs the tests on Node.js over the napi bindings.
# Usage, from pwc-provider-rn/: ci/test.sh
set -euo pipefail
. "$(dirname "$0")/common.sh"

(cd rust && cargo fmt --check && cargo clippy --all-targets --locked -- -D warnings)
node_install
# The tests use the Client of pwc-client-js from its sources.
(cd ../pwc-client-js && npm ci)
npm ci
npm run generate
npm run typecheck
npm test
