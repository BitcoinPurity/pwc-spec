# TASK-RN-005: Android and iOS libraries, the package and CI

## Goal

CI builds the release library for the three Android ABIs and for iOS devices and simulators, assembles one npm package with the `jsi2` bindings, and publishes it on a tag.

## Tests written first

- `ci/assemble.sh` checks the packed package: `dist/` with the `jsi2` bindings and their declarations, `libpwc_provider_rn.so` of each ABI, the xcframework with its device and simulator slices, `PwcProviderRn.podspec`, `android/build.gradle`, and `@ubjs/core` as its only dependency

## Implementation

- `ci/test.sh`, `ci/android.sh`, `ci/ios.sh`, `ci/assemble.sh`, and `ci/common.sh`, which they source
- `ubrn.config.yaml`: the iOS targets; `package.json`: `author` and `homepage`, which the generated podspec reads
- `src/index.ts`: without its check of `globalThis.uniffi`, which never ran first: the bindings open the library when `./api` is evaluated, before the entry's body, and `@ubjs/react-native` already throws when its native module is not linked
- The jobs `rn-sdk`, `rn-sdk-android`, `rn-sdk-ios`, `rn-sdk-package` and `rn-sdk-publish` of `.github/workflows/ci.yml`
- `README.md`

## Acceptance criteria

- `input/requirements.md`, "React Native Provider SDK", §2 and §4
