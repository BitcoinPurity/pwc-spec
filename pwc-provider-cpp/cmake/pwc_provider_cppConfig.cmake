# find_package(pwc_provider_cpp) for an installed tree or the release package: the prebuilt C library pwc_provider_c
# of the target platform, and the C++ library pwc::provider compiled from src/ by the host's compiler.
include("${CMAKE_CURRENT_LIST_DIR}/pwc_provider_cpp_platform.cmake")
get_filename_component(_pwc_prefix "${CMAKE_CURRENT_LIST_DIR}/.." ABSOLUTE)
pwc_provider_cpp_platform(_pwc_platform)
if(NOT _pwc_platform OR NOT IS_DIRECTORY "${_pwc_prefix}/lib/${_pwc_platform}")
    set(pwc_provider_cpp_FOUND FALSE)
    set(pwc_provider_cpp_NOT_FOUND_MESSAGE
        "no pwc_provider_c for ${CMAKE_SYSTEM_NAME} ${CMAKE_SYSTEM_PROCESSOR} in ${_pwc_prefix}/lib")
    return()
endif()
if(TARGET pwc::provider)
    return()
endif()

set(_pwc_lib "${_pwc_prefix}/lib/${_pwc_platform}")
add_library(pwc_provider_c SHARED IMPORTED GLOBAL)
set_target_properties(pwc_provider_c PROPERTIES INTERFACE_INCLUDE_DIRECTORIES "${_pwc_prefix}/include")
if(WIN32)
    set_target_properties(pwc_provider_c PROPERTIES
        IMPORTED_LOCATION "${_pwc_lib}/pwc_provider_c.dll"
        IMPORTED_IMPLIB "${_pwc_lib}/pwc_provider_c.dll.lib")
elseif(APPLE)
    set_target_properties(pwc_provider_c PROPERTIES
        IMPORTED_LOCATION "${_pwc_lib}/libpwc_provider_c.dylib"
        IMPORTED_SONAME "@rpath/libpwc_provider_c.dylib")
else()
    set_target_properties(pwc_provider_c PROPERTIES IMPORTED_LOCATION "${_pwc_lib}/libpwc_provider_c.so")
endif()

file(GLOB _pwc_sources "${_pwc_prefix}/src/*.cpp")
add_library(pwc_provider_cpp STATIC ${_pwc_sources})
add_library(pwc::provider ALIAS pwc_provider_cpp)
target_include_directories(pwc_provider_cpp PUBLIC "${_pwc_prefix}/include")
target_compile_features(pwc_provider_cpp PUBLIC cxx_std_17)
target_link_libraries(pwc_provider_cpp PUBLIC pwc_provider_c)
if(MSVC)
    target_compile_options(pwc_provider_cpp PRIVATE /utf-8)
endif()
