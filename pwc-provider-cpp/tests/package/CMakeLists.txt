# A program built against an installed tree or the release package, as a host wallet builds; run by check.cmake.
cmake_minimum_required(VERSION 3.21)
project(pwc_package_check LANGUAGES CXX)

find_package(pwc_provider_cpp 0.1 REQUIRED)

add_executable(package_check main.cpp)
target_link_libraries(package_check PRIVATE pwc::provider)
if(WIN32)
    add_custom_command(TARGET package_check POST_BUILD
        COMMAND "${CMAKE_COMMAND}" -E copy_if_different $<TARGET_RUNTIME_DLLS:package_check> $<TARGET_FILE_DIR:package_check>
        COMMAND_EXPAND_LISTS)
endif()
