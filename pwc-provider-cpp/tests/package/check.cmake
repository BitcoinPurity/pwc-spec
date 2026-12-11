# Builds and runs the program of this directory against a package found with find_package.
# cmake [-DPWC_BUILD=<build> -DPWC_CONFIG=<config>] -DPWC_PREFIX=<package> -DPWC_WORK=<dir> [-DPWC_GENERATOR=<generator>]
#   -P check.cmake
# With PWC_BUILD, first installs that build into PWC_PREFIX.

function(run)
    execute_process(COMMAND ${ARGV} RESULT_VARIABLE status OUTPUT_VARIABLE out ERROR_VARIABLE out)
    if(NOT status EQUAL 0)
        message(FATAL_ERROR "${ARGV}\n${out}")
    endif()
    set(output "${out}" PARENT_SCOPE)
endfunction()

if(NOT PWC_CONFIG)
    set(PWC_CONFIG Release)
endif()
if(DEFINED PWC_BUILD)
    file(REMOVE_RECURSE "${PWC_PREFIX}")
    run("${CMAKE_COMMAND}" --install "${PWC_BUILD}" --config "${PWC_CONFIG}" --prefix "${PWC_PREFIX}")
endif()

file(REMOVE_RECURSE "${PWC_WORK}")
set(generator)
if(PWC_GENERATOR)
    set(generator -G "${PWC_GENERATOR}")
endif()
run("${CMAKE_COMMAND}" -S "${CMAKE_CURRENT_LIST_DIR}" -B "${PWC_WORK}" ${generator}
    "-DCMAKE_PREFIX_PATH=${PWC_PREFIX}" "-DCMAKE_BUILD_TYPE=${PWC_CONFIG}")
run("${CMAKE_COMMAND}" --build "${PWC_WORK}" --config "${PWC_CONFIG}")

set(program)
foreach(candidate "${PWC_WORK}/package_check" "${PWC_WORK}/package_check.exe" "${PWC_WORK}/${PWC_CONFIG}/package_check.exe")
    if(EXISTS "${candidate}")
        set(program "${candidate}")
    endif()
endforeach()
if(NOT program)
    message(FATAL_ERROR "package_check was not built in ${PWC_WORK}")
endif()
run("${program}")
if(NOT output MATCHES "pwc-provider-cpp package works")
    message(FATAL_ERROR "package_check printed: ${output}")
endif()
message(STATUS "package_check works against ${PWC_PREFIX}")
