#!/usr/bin/env bash
# Builds the release library for the Android ABIs into android-libs.tgz, which holds
# android/src/main/jniLibs/<abi>/libpwc_provider_rn.so. Needs the Rust targets of the ABIs and the agent's
# Android NDK, in $ANDROID_NDK_HOME or, as GitHub's Ubuntu images set it, $ANDROID_NDK_LATEST_HOME.
# Usage, from pwc-provider-rn/: ci/android.sh
set -euo pipefail
. "$(dirname "$0")/common.sh"

export ANDROID_NDK_HOME="${ANDROID_NDK_HOME:-${ANDROID_NDK_LATEST_HOME:?no Android NDK}}"
# ubrn builds through cargo-ndk, which links with the NDK's clang.
cargo install cargo-ndk --version 4.1.2 --locked
node_install
npm ci
npx ubrn build jsi2 android --config ubrn.config.yaml --release
for abi in $ABIS; do
    [ -f "android/src/main/jniLibs/$abi/$LIBRARY" ] || { echo "no $LIBRARY for $abi" >&2; exit 1; }
done
tar -czf android-libs.tgz android/src/main/jniLibs
