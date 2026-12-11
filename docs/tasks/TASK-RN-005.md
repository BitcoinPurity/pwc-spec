# TASK-RN-005: Android and iOS libraries, the package and CI

## Goal

CI builds the release library for the three Android ABIs and for iOS devices and simulators, assembles one npm package with the `jsi2` bindings, and publishes it on a tag.

## Tests written first

- `ci/assemble.sh` checks the packed package: `dist/` with the `jsi2` bindings and their declarations, `libpwc_provider_rn.so` of each ABI, the xcframework with its device and simulator slices, `PwcProviderRn.podspec`, `android/build.gradle`, and `@ubjs/core` as its only dependency

## Implementation

- `ci/test.sh`, `ci/android.sh`, `ci/ios.sh`, `ci/assemble.sh`
- The jobs `rn-sdk`, `rn-sdk-android`, `rn-sdk-ios`, `rn-sdk-package` and `rn-sdk-publish` of `.github/workflows/ci.yml`
- `README.md`

## Acceptance criteria

- `input/requirements.md`, "React Native Provider SDK", §2 and §4
