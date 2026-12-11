#!/usr/bin/env bash
# Builds the debug library of the binding crate and the relay of the tests, and writes the napi bindings that
# the tests use to src/generated/.
set -euo pipefail
cd "$(dirname "$0")/.."
(cd rust && "${CARGO:-cargo}" build --locked --lib --examples)
case "$(uname -s)" in
  Darwin) library=libpwc_provider_rn.dylib ;;
  *) library=libpwc_provider_rn.so ;;
esac
rm -rf src/generated
# ubrn reads the crate's uniffi.toml from the crate directory.
(cd rust && ../node_modules/.bin/ubrn generate napi bindings --library "$PWD/target/debug/$library" \
  --ts-dir ../src/generated --lib-absolute --no-format)
