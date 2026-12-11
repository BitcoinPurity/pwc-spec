# TASK-CPP-006: Release package on GitHub Releases

Milestone: C++ SDK

## Goal

A zip with the headers, the sources of the C++ library, `pwc_provider_c` prebuilt for the four platforms and a CMake package configuration, released on GitHub Releases from a tag, so that a host wallet uses the SDK with `find_package` and without a Rust toolchain.

## Tests written first

- `PackageTest` (`tests/package/`): installs the build with `cmake --install`, then configures, builds and runs a program that finds the SDK with `find_package(pwc_provider_cpp 0.1 REQUIRED)`, links `pwc::provider`, starts a Provider over the in-memory backend and a loopback relay, and prints that the package works
- `ci/package.sh`: the same program against the extracted zip; a missing library of a platform, or a tag whose version differs from the project's, fails

## Implementation

- `cmake/pwc_provider_cpp_platform.cmake`, `cmake/pwc_provider_cppConfig.cmake`; install rules and the version file in `CMakeLists.txt`, which also sets the install name of `pwc_provider_c` on macOS as its `IMPORTED_SONAME`
- `ci/build.sh` installs into `build/stage/`; `ci/package.sh [--release <tag>]`
- `.github/workflows/ci.yml`: `cpp-sdk` uploads its tree; jobs `cpp-sdk-package` and `cpp-sdk-release`, the latter on tags `pwc-provider-cpp-v<version>` with the secret `PWC_RELEASE_TOKEN`
- `README.md` and the documents in `docs/`

## Acceptance criteria

- `input/requirements.md`, "C++ Provider SDK", §5
