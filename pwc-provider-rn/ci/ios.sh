#!/usr/bin/env bash
# Builds the release library for iOS devices and simulators into ios-xcframework.tgz, which holds
# ios/pwc_provider_rn.xcframework. Needs macOS with Xcode and the Rust targets of ios.targets in ubrn.config.yaml.
# Usage, from pwc-provider-rn/: ci/ios.sh
set -euo pipefail
. "$(dirname "$0")/common.sh"

node_install
npm ci
npx ubrn build jsi2 ios --config ubrn.config.yaml --release
tar -czf ios-xcframework.tgz ios/pwc_provider_rn.xcframework
