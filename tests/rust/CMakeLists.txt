# The Rust half (rust/, docs/RUST.md): every crate's own tests (`cargo test`, one ctest entry per
# crate: rust_<crate>), and the workspace's checks — clippy with warnings as errors, rustfmt,
# cargo-deny's licenses, bans and sources (R13), the bridge's rules (R10, R11:
# scripts/rust-bridge-check.py) and tr!'s texts in the catalogs (R12: scripts/rust-tr.py).
# brulion-bridge has no Rust tests (its C++ half tests it: tst_bridge). The workspace is Brulion's
# crates (rust/crates/brulion-*); atrament-rs (rust/atrament, rust/crates/atrament-*) is a workspace of
# its own that no binary links yet (docs/RUST.md P16): CI's atrament-rs job and its crates' own
# scripts (the windows, the GPU, the input methods) test it, not ctest.
file(GLOB _brulion_crates LIST_DIRECTORIES true CONFIGURE_DEPENDS "${BRULION_RUST_DIR}/crates/brulion-*")
list(SORT _brulion_crates)
foreach(_dir IN LISTS _brulion_crates)
    get_filename_component(_crate "${_dir}" NAME)
    if(EXISTS "${_dir}/Cargo.toml" AND NOT _crate STREQUAL "brulion-bridge")
        brulion_add_rust_test(${_crate})
    endif()
endforeach()

# A Cargo subcommand runs: `cargo <name> --version`.
function(_brulion_cargo_has name out)
    execute_process(COMMAND "${BRULION_CARGO}" ${name} --version
        WORKING_DIRECTORY "${BRULION_RUST_DIR}"
        RESULT_VARIABLE _result OUTPUT_QUIET ERROR_QUIET)
    if(_result EQUAL 0)
        set(${out} TRUE PARENT_SCOPE)
    else()
        set(${out} FALSE PARENT_SCOPE)
    endif()
endfunction()

if(NOT BRULION_RUST_CHECKS STREQUAL "OFF")
    _brulion_cargo_has(clippy _clippy)
    _brulion_cargo_has(fmt _fmt)
    _brulion_cargo_has(deny _deny)
    set(_offline "")
    if(BRULION_RUST_OFFLINE)
        set(_offline --offline)
    endif()
    set(_cargo "${CMAKE_COMMAND}" -E env ${BRULION_RUST_TEST_ENV} "${BRULION_CARGO}")
    foreach(_tool clippy fmt deny)
        if(NOT _${_tool} AND BRULION_RUST_CHECKS STREQUAL "ON")
            message(FATAL_ERROR "Brulion: BRULION_RUST_CHECKS=ON but `cargo ${_tool}` does not run "
                "(rustup component add clippy rustfmt; cargo-deny from the flake or `cargo install cargo-deny`)")
        elseif(NOT _${_tool})
            message(STATUS "Brulion: no `cargo ${_tool}`: ctest's rust_${_tool} left out")
        endif()
    endforeach()
    if(_clippy)
        add_test(NAME rust_clippy
            COMMAND ${_cargo} clippy --workspace --all-targets --locked ${_offline} -- -D warnings
            WORKING_DIRECTORY "${BRULION_RUST_DIR}")
        set_tests_properties(rust_clippy PROPERTIES LABELS rust RESOURCE_LOCK brulion_cargo TIMEOUT 1200
            PROCESSORS ${BRULION_RUST_TEST_PROCESSORS})
    endif()
    if(_fmt)
        add_test(NAME rust_fmt COMMAND "${BRULION_CARGO}" fmt --all --check WORKING_DIRECTORY "${BRULION_RUST_DIR}")
        set_tests_properties(rust_fmt PROPERTIES LABELS rust)
    endif()
    if(_deny)
        add_test(NAME rust_deny
            COMMAND "${BRULION_CARGO}" deny --locked --offline check licenses bans sources
            WORKING_DIRECTORY "${BRULION_RUST_DIR}")
        set_tests_properties(rust_deny PROPERTIES LABELS rust)
    endif()
endif()

find_package(Python3 COMPONENTS Interpreter QUIET)
if(Python3_Interpreter_FOUND)
    add_test(NAME rust_bridge_rules
        COMMAND "${Python3_EXECUTABLE}" "${PROJECT_SOURCE_DIR}/scripts/rust-bridge-check.py" "${PROJECT_SOURCE_DIR}")
    add_test(NAME rust_tr COMMAND "${Python3_EXECUTABLE}" "${PROJECT_SOURCE_DIR}/scripts/rust-tr.py" --check
        "${PROJECT_SOURCE_DIR}")
    # The script on a crate and catalogs of its own: what it finds, writes and leaves alone.
    add_test(NAME rust_tr_script COMMAND "${Python3_EXECUTABLE}" "${CMAKE_CURRENT_SOURCE_DIR}/tst_rust_tr.py"
        "${PROJECT_SOURCE_DIR}/scripts/rust-tr.py")
    set_tests_properties(rust_bridge_rules rust_tr rust_tr_script PROPERTIES LABELS rust)
endif()
