# The Rust half of Brulion (docs/RUST.md): Cargo builds the workspace rust/ into the one static
# library a binary links (R9) — `brulion_rust`, the crate brulion-bridge — and writes the C++ half
# of its #[cxx::bridge]s, which brulion_core_bridge (src/core/bridge) compiles with the C++ of the
# build.
#
#   brulion_add_rust_bridge(<target>)   (src/core/bridge) the Cargo build, brulion_rust, the
#                                       generated C++ into <target>
#   brulion_add_core_module(… RUST)     (src/core/CMakeLists.txt) a module whose implementation is
#                                       Rust links the bridge
#   brulion_add_rust_test(<crate>)      (tests/rust) one crate's `cargo test` as one ctest entry
#
# No Corrosion: one custom command calling Cargo does every target the same way — Linux, Android
# (the NDK's Clang), Windows (MSVC), the browser (Emscripten, where Corrosion falls short) — and
# needs nothing but cargo and rustc, from the flake (nix develop, the Nix packages) or rustup (CI,
# F-Droid; rust/rust-toolchain.toml picks the version). Cargo always runs (it decides what is out of
# date); its build script rewrites a generated file only when its text changes.
#
# Options:
#   BRULION_RUST_TARGET    Rust's target (default: the one matching CMake's — Linux x86_64/aarch64,
#                          Android's ABI, Windows MSVC, Emscripten)
#   BRULION_RUST_OFFLINE   Cargo without the network (crates from Cargo's cache or vendored; the
#                          Nix builds vendor them: rustPlatform.cargoSetupHook)
#   BRULION_RUST_CHECKS    AUTO (default): ctest runs clippy, rustfmt and cargo-deny where they are
#                          found; ON: a missing one is an error (the Nix checks, CI); OFF: none
include_guard(GLOBAL)

set(BRULION_RUST_DIR "${PROJECT_SOURCE_DIR}/rust")
set(BRULION_RUST_BUILD_DIR "${CMAKE_BINARY_DIR}/rust")
set(BRULION_CARGO_TARGET_DIR "${BRULION_RUST_BUILD_DIR}/target")
set(BRULION_CXXBRIDGE_DIR "${BRULION_RUST_BUILD_DIR}/cxxbridge")

option(BRULION_RUST_OFFLINE "Run Cargo without the network (crates cached or vendored)" OFF)
set(BRULION_RUST_CHECKS AUTO CACHE STRING "ctest runs clippy, rustfmt and cargo-deny: AUTO, ON or OFF")
set_property(CACHE BRULION_RUST_CHECKS PROPERTY STRINGS AUTO ON OFF)

# cargo and rustc: the flake's (on PATH) or rustup's proxies, which read rust/rust-toolchain.toml
# when run in rust/ (every command here does).
set(_brulion_rust_hints "$ENV{CARGO_HOME}/bin" "$ENV{HOME}/.cargo/bin" "$ENV{USERPROFILE}/.cargo/bin")
find_program(BRULION_CARGO cargo HINTS ${_brulion_rust_hints} REQUIRED)
find_program(BRULION_RUSTC rustc HINTS ${_brulion_rust_hints} REQUIRED)

execute_process(COMMAND "${BRULION_RUSTC}" --version
    WORKING_DIRECTORY "${BRULION_RUST_DIR}"
    OUTPUT_VARIABLE _brulion_rustc_version OUTPUT_STRIP_TRAILING_WHITESPACE
    RESULT_VARIABLE _brulion_rustc_result)
if(NOT _brulion_rustc_result EQUAL 0)
    message(FATAL_ERROR "Brulion: ${BRULION_RUSTC} --version failed — is the Rust of rust/rust-toolchain.toml "
        "installed? (rustup toolchain install, or nix develop)")
endif()
string(REGEX MATCH "[0-9]+\\.[0-9]+\\.[0-9]+" BRULION_RUSTC_VERSION "${_brulion_rustc_version}")
file(STRINGS "${BRULION_RUST_DIR}/Cargo.toml" _brulion_rust_msrv REGEX "^rust-version *=")
string(REGEX MATCH "[0-9]+\\.[0-9]+(\\.[0-9]+)?" _brulion_rust_msrv "${_brulion_rust_msrv}")
if(BRULION_RUSTC_VERSION VERSION_LESS _brulion_rust_msrv)
    message(FATAL_ERROR "Brulion: Rust ${BRULION_RUSTC_VERSION} is older than the workspace's rust-version "
        "${_brulion_rust_msrv} (rust/rust-toolchain.toml names the one to use)")
endif()

# Rust's name of the target CMake builds for.
function(_brulion_rust_default_target out)
    string(TOLOWER "${CMAKE_SYSTEM_PROCESSOR}" _cpu)
    if(ANDROID)
        set(_abi "${CMAKE_ANDROID_ARCH_ABI}")
        if(NOT _abi)
            set(_abi "${ANDROID_ABI}")
        endif()
        set(_map_arm64-v8a aarch64-linux-android)
        set(_map_armeabi-v7a armv7-linux-androideabi)
        set(_map_x86_64 x86_64-linux-android)
        set(_map_x86 i686-linux-android)
        set(_target "${_map_${_abi}}")
    elseif(EMSCRIPTEN)
        set(_target wasm32-unknown-emscripten)
    elseif(WIN32)
        if(_cpu MATCHES "^(arm64|aarch64)$" OR CMAKE_CXX_COMPILER_ARCHITECTURE_ID STREQUAL "ARM64")
            set(_arch aarch64)
        else()
            set(_arch x86_64)
        endif()
        if(MSVC)
            set(_target ${_arch}-pc-windows-msvc)
        else()
            set(_target ${_arch}-pc-windows-gnu)
        endif()
    elseif(APPLE)
        if(_cpu MATCHES "^(arm64|aarch64)$")
            set(_target aarch64-apple-darwin)
        else()
            set(_target x86_64-apple-darwin)
        endif()
    elseif(CMAKE_SYSTEM_NAME STREQUAL "Linux")
        if(_cpu MATCHES "^(x86_64|amd64)$")
            set(_target x86_64-unknown-linux-gnu)
        elseif(_cpu MATCHES "^(aarch64|arm64)$")
            set(_target aarch64-unknown-linux-gnu)
        endif()
    endif()
    if(NOT _target)
        message(FATAL_ERROR "Brulion: no Rust target known for ${CMAKE_SYSTEM_NAME} on ${CMAKE_SYSTEM_PROCESSOR}: "
            "set BRULION_RUST_TARGET")
    endif()
    set(${out} ${_target} PARENT_SCOPE)
endfunction()

_brulion_rust_default_target(_brulion_rust_default)
set(BRULION_RUST_TARGET "${_brulion_rust_default}" CACHE STRING "Rust's target (rustc --print target-list)")

# Debug builds take Cargo's dev profile, every other the release one (rust/Cargo.toml: thin LTO,
# panic = "abort" in both).
if(CMAKE_BUILD_TYPE STREQUAL "Debug")
    set(BRULION_RUST_PROFILE dev)
    set(BRULION_RUST_PROFILE_DIR debug)
else()
    set(BRULION_RUST_PROFILE release)
    set(BRULION_RUST_PROFILE_DIR release)
endif()

if(BRULION_RUST_TARGET MATCHES "-windows-msvc$")
    set(BRULION_RUST_LIBRARY
        "${BRULION_CARGO_TARGET_DIR}/${BRULION_RUST_TARGET}/${BRULION_RUST_PROFILE_DIR}/brulion_bridge.lib")
else()
    set(BRULION_RUST_LIBRARY
        "${BRULION_CARGO_TARGET_DIR}/${BRULION_RUST_TARGET}/${BRULION_RUST_PROFILE_DIR}/libbrulion_bridge.a")
endif()

# The system libraries Rust's standard library needs in the final link (rustc names them:
# --print native-static-libs of an empty static library), e.g. gcc_s, pthread, dl on Linux,
# ws2_32, userenv, ntdll on Windows. Also checks that the target's standard library is installed.
function(_brulion_rust_native_libraries out)
    set(_dir "${BRULION_RUST_BUILD_DIR}/probe")
    file(MAKE_DIRECTORY "${_dir}")
    file(WRITE "${_dir}/probe.rs" "")
    execute_process(
        COMMAND "${BRULION_RUSTC}" --target "${BRULION_RUST_TARGET}" --crate-type staticlib
                --crate-name brulion_probe --edition 2024 --print native-static-libs
                -o "${_dir}/brulion_probe.lib" "${_dir}/probe.rs"
        WORKING_DIRECTORY "${BRULION_RUST_DIR}"
        RESULT_VARIABLE _result
        OUTPUT_VARIABLE _output
        ERROR_VARIABLE _output)
    if(NOT _result EQUAL 0)
        message(FATAL_ERROR "Brulion: rustc cannot build for ${BRULION_RUST_TARGET} — its standard library "
            "missing? (rustup target add ${BRULION_RUST_TARGET}; the flake's dev shell has every target)\n${_output}")
    endif()
    string(REGEX MATCH "native-static-libs: ([^\r\n]*)" _line "${_output}")
    separate_arguments(_flags UNIX_COMMAND "${CMAKE_MATCH_1}")
    set(_libraries "")
    foreach(_flag IN LISTS _flags)
        if(_flag MATCHES "^-l(static=|dylib=)?(.+)$")
            list(APPEND _libraries "${CMAKE_MATCH_2}")
        elseif(_flag MATCHES "^([A-Za-z0-9_.-]+)\\.lib$")
            list(APPEND _libraries "${CMAKE_MATCH_1}")
        endif()
        # (/defaultlib:msvcrt and the like: the C runtime every MSVC program links anyway.)
    endforeach()
    list(REMOVE_DUPLICATES _libraries)
    set(${out} "${_libraries}" PARENT_SCOPE)
endfunction()
_brulion_rust_native_libraries(BRULION_RUST_NATIVE_LIBRARIES)

# The environment of every Cargo run of the build.
function(_brulion_cargo_environment out)
    string(REPLACE "-" "_" _lower "${BRULION_RUST_TARGET}")
    set(_env
        "CARGO_TARGET_DIR=${BRULION_CARGO_TARGET_DIR}"
        "BRULION_CXXBRIDGE_DIR=${BRULION_CXXBRIDGE_DIR}")
    # The C++ that crates compile (cxx's own cxx.cc) with the compiler of this build: the NDK's
    # Clang, em++, cl.exe — and, but with MSVC, the checkout's and Cargo's folders mapped away from
    # its __FILE__ as from Rust's paths (below): the same APK from any folder.
    list(APPEND _env "CC_${_lower}=${CMAKE_C_COMPILER}" "CXX_${_lower}=${CMAKE_CXX_COMPILER}")
    if(CMAKE_AR AND NOT MSVC)
        list(APPEND _env "AR_${_lower}=${CMAKE_AR}")
    endif()
    _brulion_cargo_home(_cargo_home)
    if(NOT MSVC AND NOT "${PROJECT_SOURCE_DIR}${_cargo_home}" MATCHES " ")
        set(_maps "-ffile-prefix-map=${PROJECT_SOURCE_DIR}=/brulion -ffile-prefix-map=${_cargo_home}=/cargo")
        list(APPEND _env "CFLAGS_${_lower}=${_maps}" "CXXFLAGS_${_lower}=${_maps}")
    endif()
    set(${out} "${_env}" PARENT_SCOPE)
endfunction()

# Cargo's home: where it keeps the crates it downloads.
function(_brulion_cargo_home out)
    set(_cargo_home "$ENV{CARGO_HOME}")
    if(NOT _cargo_home)
        if(DEFINED ENV{USERPROFILE} AND WIN32)
            set(_cargo_home "$ENV{USERPROFILE}/.cargo")
        else()
            set(_cargo_home "$ENV{HOME}/.cargo")
        endif()
    endif()
    set(${out} "${_cargo_home}" PARENT_SCOPE)
endfunction()

function(_brulion_cargo_config out)
    _brulion_cargo_home(_cargo_home)
    file(TO_NATIVE_PATH "${PROJECT_SOURCE_DIR}" _source)
    file(TO_NATIVE_PATH "${_cargo_home}" _cargo_home)
    set(_flags "'--remap-path-prefix=${_source}=/brulion', '--remap-path-prefix=${_cargo_home}=/cargo'")
    # Windows' Control Flow Guard over Rust's code too, as /guard:cf gives the C++
    # (cmake/BrulionHardening.cmake). (Intel CET's marks on Linux have no stable Rust option:
    # docs/RUST.md P15.)
    if(BRULION_HARDENING AND BRULION_RUST_TARGET MATCHES "-windows-msvc$" AND NOT CMAKE_BUILD_TYPE STREQUAL "Debug")
        string(APPEND _flags ", '-Ccontrol-flow-guard=checks'")
    endif()
    set(${out} --config "target.${BRULION_RUST_TARGET}.rustflags=[${_flags}]" PARENT_SCOPE)
endfunction()

message(STATUS "Brulion: Rust ${BRULION_RUSTC_VERSION} for ${BRULION_RUST_TARGET} (${BRULION_RUST_PROFILE}), "
    "system libraries: ${BRULION_RUST_NATIVE_LIBRARIES}")

# The bridges: the files directly in brulion-bridge/src with a line starting "#[cxx::bridge" (the
# same rule as the crate's build.rs).
function(_brulion_rust_bridges out)
    file(GLOB _files CONFIGURE_DEPENDS "${BRULION_RUST_DIR}/crates/brulion-bridge/src/*.rs")
    list(SORT _files)
    set(_names "")
    foreach(_file IN LISTS _files)
        file(STRINGS "${_file}" _lines REGEX "^[ \t]*#\\[cxx::bridge")
        if(_lines)
            get_filename_component(_name "${_file}" NAME_WE)
            list(APPEND _names ${_name})
        endif()
    endforeach()
    set(${out} "${_names}" PARENT_SCOPE)
endfunction()

# brulion_add_rust_bridge(<target>): Cargo builds brulion-bridge (always run: Cargo decides what
# is out of date) into the imported static library brulion_rust; <target> compiles the C++ cxx
# generates and links brulion_rust, and both depend on each other (Rust calls the C++ of
# <target>, the generated C++ calls Rust).
function(brulion_add_rust_bridge target)
    _brulion_rust_bridges(_bridges)
    set(_sources "")
    set(_headers "${BRULION_CXXBRIDGE_DIR}/include/rust/cxx.h")
    foreach(_name IN LISTS _bridges)
        list(APPEND _sources "${BRULION_CXXBRIDGE_DIR}/src/${_name}.rs.cc")
        list(APPEND _headers "${BRULION_CXXBRIDGE_DIR}/include/brulion-bridge/${_name}.rs.h")
    endforeach()
    _brulion_cargo_environment(_env)
    _brulion_cargo_config(_config)
    set(_args build ${_config} --manifest-path "${BRULION_RUST_DIR}/Cargo.toml" --package brulion-bridge
        --lib --target "${BRULION_RUST_TARGET}" --profile "${BRULION_RUST_PROFILE}" --locked)
    if(BRULION_RUST_OFFLINE)
        list(APPEND _args --offline)
    endif()
    add_custom_target(brulion_rust_cargo ALL
        COMMAND "${CMAKE_COMMAND}" -E env ${_env} "${BRULION_CARGO}" ${_args}
        BYPRODUCTS "${BRULION_RUST_LIBRARY}" ${_sources} ${_headers}
        WORKING_DIRECTORY "${BRULION_RUST_DIR}"
        COMMENT "Cargo: brulion-bridge for ${BRULION_RUST_TARGET} (${BRULION_RUST_PROFILE})"
        USES_TERMINAL
        VERBATIM)

    add_library(brulion_rust STATIC IMPORTED GLOBAL)
    set_target_properties(brulion_rust PROPERTIES
        IMPORTED_LOCATION "${BRULION_RUST_LIBRARY}"
        INTERFACE_LINK_LIBRARIES "${target};${BRULION_RUST_NATIVE_LIBRARIES}")

    target_sources(${target} PRIVATE ${_sources})
    set_source_files_properties(${_sources} ${_headers} PROPERTIES GENERATED TRUE)
    # cxx's code is not Brulion's: no warnings of its own (-Werror), no precompiled header.
    if(MSVC)
        set_source_files_properties(${_sources} PROPERTIES COMPILE_OPTIONS "/w" SKIP_PRECOMPILE_HEADERS ON)
    else()
        set_source_files_properties(${_sources} PROPERTIES COMPILE_OPTIONS "-w" SKIP_PRECOMPILE_HEADERS ON)
    endif()
    # The generated headers as system headers: their code warns nobody's build. (The folder exists
    # before Cargo writes into it: CMake checks the include folders an imported target brings.)
    file(MAKE_DIRECTORY "${BRULION_CXXBRIDGE_DIR}/include")
    target_include_directories(${target} SYSTEM PUBLIC "${BRULION_CXXBRIDGE_DIR}/include")
    add_dependencies(${target} brulion_rust_cargo)
    target_link_libraries(${target} PUBLIC brulion_rust)
endfunction()

# What a Cargo run under ctest may take of the machine: on Windows two of CI's four cores
# (compiling and the test threads), counted by ctest (PROCESSORS) so the Qt tests running beside
# it keep theirs. Unbounded there, a crate's tests compiling on every core beside the Qt tests
# (2026-12-04: rust_brulion-markdown, 107 s) starved them: tst_editor_spellcheck's
# waitUntilIdle() ran out beside it, and a run before tst_shell_qml crashed beside them, on a
# runner where both pass otherwise.
set(BRULION_RUST_TEST_ENV "CARGO_TARGET_DIR=${BRULION_CARGO_TARGET_DIR}")
set(BRULION_RUST_TEST_PROCESSORS 1)
if(WIN32)
    list(APPEND BRULION_RUST_TEST_ENV CARGO_BUILD_JOBS=2 RUST_TEST_THREADS=2)
    set(BRULION_RUST_TEST_PROCESSORS 2)
endif()

# brulion_add_rust_test(<crate>): `cargo test` of one crate of rust/crates as the ctest entry
# rust_<crate> (the host's target, Cargo's dev profile). The Cargo runs take turns
# (RESOURCE_LOCK): they share one target folder, which Cargo locks. --no-fail-fast: every test
# program of the crate runs, so one run names all that fail.
function(brulion_add_rust_test crate)
    set(_args test --package "${crate}" --locked --no-fail-fast)
    if(BRULION_RUST_OFFLINE)
        list(APPEND _args --offline)
    endif()
    add_test(NAME rust_${crate}
        COMMAND "${CMAKE_COMMAND}" -E env ${BRULION_RUST_TEST_ENV} "${BRULION_CARGO}" ${_args}
        WORKING_DIRECTORY "${BRULION_RUST_DIR}")
    set_tests_properties(rust_${crate} PROPERTIES LABELS rust RESOURCE_LOCK brulion_cargo TIMEOUT 1200
        PROCESSORS ${BRULION_RUST_TEST_PROCESSORS})
endfunction()
