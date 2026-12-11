#!/usr/bin/env bash
# Checks the C crate, then builds the C++ SDK, its demo program and its tests on this agent and runs the tests.
# Installs the build into build/stage/, the tree of this platform that ci/package.sh merges into the release package.
# Usage, from pwc-provider-cpp/: ci/build.sh
set -euo pipefail

case "$(uname -s)" in
    MINGW* | MSYS* | CYGWIN*) ;;
    *)
        # The absolute path bash resolves, because CMake does not expand entries such as ~/.cargo/bin in PATH.
        CARGO="$(command -v cargo)"
        export CARGO
        ;;
esac

(cd native && cargo fmt --check && cargo clippy --all-targets --locked -- -D warnings)
cmake -S . -B build -DCMAKE_BUILD_TYPE=Release
cmake --build build --config Release --parallel
ctest --test-dir build -C Release --output-on-failure
cmake --install build --config Release --prefix build/stage
