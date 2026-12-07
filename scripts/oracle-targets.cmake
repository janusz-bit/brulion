# The C++ oracles of the Rust differential tests as CMake targets (docs/RUST.md, R6), for
# .github/workflows/oracle.yml. Not part of the project: the workflow hands it to the configure
# step as -DCMAKE_PROJECT_TOP_LEVEL_INCLUDES, and -DBRULION_ORACLE_CALLS names the file that
# `scripts/oracle.py plan` generated (one brulion_oracle(…) call per program). The calls run when
# the top directory is complete, so every target of the project exists and the oracle links
# through the project's own CMake (the Rust bridge, Qt's modules, the sanitizers' flags).

function(_brulion_oracle_collect dir out)
    get_property(targets DIRECTORY "${dir}" PROPERTY BUILDSYSTEM_TARGETS)
    get_property(subdirs DIRECTORY "${dir}" PROPERTY SUBDIRECTORIES)
    foreach(sub IN LISTS subdirs)
        _brulion_oracle_collect("${sub}" more)
        list(APPEND targets ${more})
    endforeach()
    set(${out} "${targets}" PARENT_SCOPE)
endfunction()

# brulion_oracle(<name> SOURCES … INCLUDES … DEFINITIONS … LIBRARIES <regex>… QT <module>…)
# A LIBRARIES regex is matched against "<folder the library is built in, relative to the build
# folder>/lib<target>.a" of every static library target, as the recipe's `build-clang/…/*.a` names
# the file.
function(brulion_oracle name)
    cmake_parse_arguments(PARSE_ARGV 1 O "" "" "SOURCES;INCLUDES;DEFINITIONS;LIBRARIES;QT")
    _brulion_oracle_collect("${CMAKE_SOURCE_DIR}" all_targets)
    set(libraries "")
    foreach(regex IN LISTS O_LIBRARIES)
        set(matched FALSE)
        foreach(target IN LISTS all_targets)
            get_target_property(type ${target} TYPE)
            if(NOT type STREQUAL "STATIC_LIBRARY")
                continue()
            endif()
            get_target_property(bindir ${target} BINARY_DIR)
            file(RELATIVE_PATH relative "${CMAKE_BINARY_DIR}" "${bindir}")
            if("${relative}/lib${target}.a" MATCHES "${regex}")
                list(APPEND libraries ${target})
                set(matched TRUE)
            endif()
        endforeach()
        if(NOT matched)
            message(FATAL_ERROR "oracle ${name}: no static library target for the recipe's ${regex}")
        endif()
    endforeach()
    list(REMOVE_DUPLICATES libraries)
    set(qt "")
    foreach(module IN LISTS O_QT)
        list(APPEND qt Qt6::${module})
    endforeach()

    add_executable(${name} EXCLUDE_FROM_ALL ${O_SOURCES})
    target_include_directories(${name} PRIVATE ${O_INCLUDES})
    target_compile_definitions(${name} PRIVATE ${O_DEFINITIONS})
    target_link_libraries(${name} PRIVATE ${libraries} ${qt})
    set_target_properties(${name} PROPERTIES RUNTIME_OUTPUT_DIRECTORY "${CMAKE_BINARY_DIR}/oracle")
endfunction()

if(NOT BRULION_ORACLE_CALLS)
    message(FATAL_ERROR "scripts/oracle-targets.cmake: set BRULION_ORACLE_CALLS (the file scripts/oracle.py plan wrote)")
endif()
cmake_language(DEFER DIRECTORY "${CMAKE_SOURCE_DIR}" CALL include "${BRULION_ORACLE_CALLS}")
