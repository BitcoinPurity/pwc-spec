# TASK-CPP-001: C++ SDK scaffold, C interface and configuration

Milestone: C++ SDK

## Goal

The CMake project builds the C crate with cargo and links the C++ library and the tests to it, on the four platforms of the Java SDK. `Config::defaults()` reads the Rust defaults through the C interface.

## Tests written first

- `ConfigTest`: `Config::defaults()` and `Limits::defaults()` give the values of the Rust library; `delegation` is off by default; the Provider keeps its config and announces its name, version and limits in `pwc.getCapabilities`; an `event_buffer` of 0, a negative duration, a null backend and an empty prompt handler are refused with `std::invalid_argument`
- `ErrorCodeTest`: `to_string` gives the wire name of an `ErrorCode`; `PwcError` keeps its code, message, details and `retryable`

## Implementation

- `pwc-provider-cpp/native/`: crate `pwc-provider-c` (`cdylib`), `build.rs` (soname, install name), the runtime, panic and error handling, the last error, `pwc_config_default`
- `include/pwc_provider.h`, `include/pwc/provider.hpp`
- `CMakeLists.txt`: the cargo step, the imported library `pwc_provider_c`, the library `pwc_provider_cpp` (`pwc::provider`), GoogleTest and nlohmann/json for the tests, the copy of the DLL next to the programs on Windows

## Acceptance criteria

- `input/requirements.md`, "C++ Provider SDK", §2 and §4
