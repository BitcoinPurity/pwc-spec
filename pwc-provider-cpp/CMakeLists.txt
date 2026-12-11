cmake_minimum_required(VERSION 3.21)
project(pwc_provider_cpp VERSION 0.1.0 LANGUAGES CXX)

option(PWC_PROVIDER_CPP_TESTS "Build the tests and the demo program" ${PROJECT_IS_TOP_LEVEL})

# CARGO overrides the cargo found on PATH.
if(DEFINED ENV{CARGO})
    set(CARGO "$ENV{CARGO}")
else()
    find_program(CARGO cargo REQUIRED)
endif()

# ------------------------------------------------------------------------------------------------------------------
# The C crate, built by cargo

set(cargo_target_dir "${CMAKE_CURRENT_BINARY_DIR}/cargo")
set(native_dir "${cargo_target_dir}/release")
if(WIN32)
    set(native_library "${native_dir}/pwc_provider_c.dll")
    set(native_byproducts "${native_library}" "${native_dir}/pwc_provider_c.dll.lib")
elseif(APPLE)
    set(native_library "${native_dir}/libpwc_provider_c.dylib")
    set(native_byproducts "${native_library}")
else()
    set(native_library "${native_dir}/libpwc_provider_c.so")
    set(native_byproducts "${native_library}")
endif()

# Runs on every build; cargo decides what to rebuild.
add_custom_target(pwc_provider_c_cargo
    COMMAND "${CARGO}" build --release --locked --target-dir "${cargo_target_dir}"
    WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}/native"
    BYPRODUCTS ${native_byproducts}
    COMMENT "Building pwc-provider-c with cargo"
    USES_TERMINAL)

add_library(pwc_provider_c SHARED IMPORTED GLOBAL)
set_target_properties(pwc_provider_c PROPERTIES
    IMPORTED_LOCATION "${native_library}"
    INTERFACE_INCLUDE_DIRECTORIES "${CMAKE_CURRENT_SOURCE_DIR}/include")
if(WIN32)
    set_target_properties(pwc_provider_c PROPERTIES IMPORTED_IMPLIB "${native_dir}/pwc_provider_c.dll.lib")
elseif(APPLE)
    # The install name set by native/build.rs; CMake adds an rpath to the programs only when it knows it.
    set_target_properties(pwc_provider_c PROPERTIES IMPORTED_SONAME "@rpath/libpwc_provider_c.dylib")
endif()
add_dependencies(pwc_provider_c pwc_provider_c_cargo)

# ------------------------------------------------------------------------------------------------------------------
# The C++ library

# Warnings are errors in this project's own build only, not when a host adds it with add_subdirectory.
function(pwc_warnings target)
    if(MSVC)
        target_compile_options(${target} PRIVATE /W4 /utf-8)
    else()
        target_compile_options(${target} PRIVATE -Wall -Wextra -Wpedantic)
        if(PROJECT_IS_TOP_LEVEL)
            target_compile_options(${target} PRIVATE -Werror)
        endif()
    endif()
endfunction()

set(pwc_provider_cpp_sources
    src/backend.cpp
    src/convert.cpp
    src/errors.cpp
    src/memory.cpp
    src/prompts.cpp
    src/provider.cpp
    src/servers.cpp)
add_library(pwc_provider_cpp STATIC ${pwc_provider_cpp_sources})
add_library(pwc::provider ALIAS pwc_provider_cpp)
target_include_directories(pwc_provider_cpp PUBLIC "${CMAKE_CURRENT_SOURCE_DIR}/include")
target_compile_features(pwc_provider_cpp PUBLIC cxx_std_17)
target_link_libraries(pwc_provider_cpp PUBLIC pwc_provider_c)
pwc_warnings(pwc_provider_cpp)

# On Windows a program finds the DLL next to itself.
function(pwc_copy_dll target)
    if(WIN32)
        add_custom_command(TARGET ${target} POST_BUILD
            COMMAND "${CMAKE_COMMAND}" -E copy_if_different $<TARGET_RUNTIME_DLLS:${target}> $<TARGET_FILE_DIR:${target}>
            COMMAND_EXPAND_LISTS)
    endif()
endfunction()

# ------------------------------------------------------------------------------------------------------------------
# Install rules: the layout of the release package, with the C library of this platform in lib/<platform>/

include(cmake/pwc_provider_cpp_platform.cmake)
pwc_provider_cpp_platform(pwc_platform)
if(PROJECT_IS_TOP_LEVEL AND pwc_platform)
    include(CMakePackageConfigHelpers)
    write_basic_package_version_file("${CMAKE_CURRENT_BINARY_DIR}/pwc_provider_cppConfigVersion.cmake"
        COMPATIBILITY SameMinorVersion ARCH_INDEPENDENT)
    install(DIRECTORY include/ DESTINATION include)
    install(FILES ${pwc_provider_cpp_sources} src/convert.hpp src/internal.hpp DESTINATION src)
    install(FILES ${native_byproducts} DESTINATION "lib/${pwc_platform}")
    install(FILES cmake/pwc_provider_cppConfig.cmake cmake/pwc_provider_cpp_platform.cmake
        "${CMAKE_CURRENT_BINARY_DIR}/pwc_provider_cppConfigVersion.cmake" DESTINATION cmake)
    install(FILES ../LICENSE DESTINATION .)
endif()

if(NOT PWC_PROVIDER_CPP_TESTS)
    return()
endif()

# ------------------------------------------------------------------------------------------------------------------
# Demo program and tests

find_package(Threads REQUIRED)

add_executable(pwc-provider-cpp-demo demo/main.cpp)
target_link_libraries(pwc-provider-cpp-demo PRIVATE pwc::provider Threads::Threads)
pwc_warnings(pwc-provider-cpp-demo)
pwc_copy_dll(pwc-provider-cpp-demo)

include(FetchContent)
FetchContent_Declare(googletest
    URL https://github.com/google/googletest/releases/download/v1.17.0/googletest-1.17.0.tar.gz
    URL_HASH SHA256=65fab701d9829d38cb77c14acdc431d2108bfdbf8979e40eb8ae567edf10b27c
    DOWNLOAD_EXTRACT_TIMESTAMP TRUE)
FetchContent_Declare(nlohmann_json
    URL https://github.com/nlohmann/json/releases/download/v3.12.0/json.tar.xz
    URL_HASH SHA256=42f6e95cad6ec532fd372391373363b62a14af6d771056dbfc86160e6dfff7aa
    DOWNLOAD_EXTRACT_TIMESTAMP TRUE)
# The C runtime of the tests, also on Windows.
set(gtest_force_shared_crt ON CACHE BOOL "" FORCE)
set(INSTALL_GTEST OFF CACHE BOOL "" FORCE)
set(BUILD_GMOCK OFF CACHE BOOL "" FORCE)
FetchContent_MakeAvailable(googletest nlohmann_json)

# The relay and REMOTE Client of the Rust tests, which the REMOTE tests pair with.
set(provider_dir "${CMAKE_CURRENT_SOURCE_DIR}/../pwc-provider")
set(remote_peer "${provider_dir}/target/debug/examples/remote_peer${CMAKE_EXECUTABLE_SUFFIX}")
add_custom_target(remote_peer
    COMMAND "${CARGO}" build --locked --example remote_peer
    WORKING_DIRECTORY "${provider_dir}"
    BYPRODUCTS "${remote_peer}"
    COMMENT "Building remote_peer of pwc-provider with cargo"
    USES_TERMINAL)

if(NOT WIN32)
    find_package(Python3 REQUIRED COMPONENTS Interpreter)
endif()

add_executable(pwc_provider_cpp_tests
    tests/support/harness.cpp
    tests/support/local_client.cpp
    tests/support/process.cpp
    tests/support/sha256.cpp
    tests/config_test.cpp
    tests/cpp_backend_test.cpp
    tests/demo_test.cpp
    tests/events_test.cpp
    tests/local_server_test.cpp
    tests/loopback_relay_test.cpp
    tests/memory_backend_test.cpp
    tests/pairing_test.cpp
    tests/permissions_test.cpp
    tests/remote_server_test.cpp
    tests/signing_test.cpp
    tests/state_test.cpp)
target_include_directories(pwc_provider_cpp_tests PRIVATE tests)
target_link_libraries(pwc_provider_cpp_tests PRIVATE
    pwc::provider GTest::gtest_main nlohmann_json::nlohmann_json Threads::Threads)
target_compile_definitions(pwc_provider_cpp_tests PRIVATE
    "PWC_REMOTE_PEER=\"${remote_peer}\""
    "PWC_TESTKIT=\"${CMAKE_CURRENT_SOURCE_DIR}/../pwc-testkit\""
    "PWC_DEMO=\"$<TARGET_FILE:pwc-provider-cpp-demo>\""
    "PWC_PYTHON=\"${Python3_EXECUTABLE}\"")
if(WIN32)
    target_compile_definitions(pwc_provider_cpp_tests PRIVATE NOMINMAX WIN32_LEAN_AND_MEAN)
    target_link_libraries(pwc_provider_cpp_tests PRIVATE ws2_32)
endif()
add_dependencies(pwc_provider_cpp_tests remote_peer pwc-provider-cpp-demo)
pwc_warnings(pwc_provider_cpp_tests)
pwc_copy_dll(pwc_provider_cpp_tests)

enable_testing()
include(GoogleTest)
gtest_discover_tests(pwc_provider_cpp_tests DISCOVERY_MODE PRE_TEST PROPERTIES TIMEOUT 300)

# Installs this build, then builds and runs a program against it with find_package, as a host does with the release
# package.
if(pwc_platform)
    add_test(NAME PackageTest
        COMMAND "${CMAKE_COMMAND}" "-DPWC_BUILD=${CMAKE_BINARY_DIR}" "-DPWC_CONFIG=$<CONFIG>"
            "-DPWC_PREFIX=${CMAKE_BINARY_DIR}/package-test/prefix" "-DPWC_WORK=${CMAKE_BINARY_DIR}/package-test/work"
            "-DPWC_GENERATOR=${CMAKE_GENERATOR}" -P "${CMAKE_CURRENT_SOURCE_DIR}/tests/package/check.cmake")
    set_tests_properties(PackageTest PROPERTIES TIMEOUT 600)
endif()
