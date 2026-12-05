# brulion_add_test(<name> SOURCES ... [LIBS ...]) — one QtTest executable per test file.
# Link only the module(s) under test (e.g. LIBS brulion_core_dates) so a broken module never
# blocks other modules' tests.
# Sanitizer builds (CI: ASan + UBSan) run many times slower, with larger stack frames: tests
# multiply their wall-clock limits and worker-thread stack sizes by BRULION_TEST_SLOWDOWN. An
# unoptimised build (Debug at -O0: scripts/dev-build.sh) too, less so: a level of a nested LaTeX
# formula takes 10.8 KB of stack there against 2.8 KB at -O2, and the small stacks the tests give
# their parsers (half an Android thread's) would overflow before the parsers' depth limits.
string(TOUPPER "${CMAKE_BUILD_TYPE}" _brulion_build_type)
if(CMAKE_CXX_FLAGS MATCHES "-fsanitize=")
    set(BRULION_TEST_SLOWDOWN 25)
elseif(_brulion_build_type STREQUAL "DEBUG"
       AND NOT "${CMAKE_CXX_FLAGS} ${CMAKE_CXX_FLAGS_DEBUG}" MATCHES "(^| )[-/]O[1-3sgz]?( |$)")
    set(BRULION_TEST_SLOWDOWN 4)
else()
    set(BRULION_TEST_SLOWDOWN 1)
endif()

# No QT_TESTCASE_BUILDDIR / QT_TESTCASE_SOURCEDIR (the test's folders, for QFINDTESTDATA, which no
# test uses): absolute paths on every compile of a test would keep ccache from sharing it between
# checkouts (cmake/BrulionCcache.cmake). Initialises the property of every target below.
set(QT_SKIP_DEFAULT_TESTCASE_DIRS ON)

# Time in tests that a stalled runner cannot fail (tests/common/testtiming.h): the thread's CPU
# time, kept out of the headers (<windows.h>).
add_library(brulion_test_timing STATIC common/testtiming.cpp)
target_link_libraries(brulion_test_timing PUBLIC Qt6::Core)
target_include_directories(brulion_test_timing PUBLIC ${PROJECT_SOURCE_DIR}/tests/common)
target_compile_definitions(brulion_test_timing PRIVATE BRULION_TEST_SLOWDOWN=${BRULION_TEST_SLOWDOWN})
brulion_set_warnings(brulion_test_timing)

function(brulion_add_test name)
    cmake_parse_arguments(ARG "" "" "SOURCES;LIBS" ${ARGN})
    qt_add_executable(${name} ${ARG_SOURCES})
    target_link_libraries(${name} PRIVATE Qt6::Test brulion_test_timing ${ARG_LIBS})
    # Helpers shared by tests (tests/common: centraleuropeantime.h, filesystemtraits.h).
    target_include_directories(${name} PRIVATE ${PROJECT_SOURCE_DIR}/tests/common)
    target_compile_definitions(${name} PRIVATE BRULION_TEST_SLOWDOWN=${BRULION_TEST_SLOWDOWN})
    # The folder of the test data only on the sources that name it: an absolute path in a
    # definition keeps ccache from sharing a compile between checkouts (cmake/BrulionCcache.cmake).
    foreach(_source IN LISTS ARG_SOURCES)
        get_filename_component(_path "${_source}" ABSOLUTE)
        if(_path MATCHES "\\.(cpp|cc|cxx)$" AND EXISTS "${_path}")
            file(STRINGS "${_path}" _uses REGEX "BRULION_TEST_DATA" LIMIT_COUNT 1)
            if(_uses)
                set_property(SOURCE "${_path}" APPEND PROPERTY COMPILE_DEFINITIONS
                    BRULION_TEST_DATA="${PROJECT_SOURCE_DIR}/tests/data")
            endif()
        endif()
    endforeach()
    brulion_set_warnings(${name})
    # The app's file calls for the vault's own writes (tests/common/testfilesync.cpp), where the
    # directory asks for them (tests/app: BRULION_TEST_FILE_SYNC).
    if(BRULION_TEST_FILE_SYNC AND TARGET brulion_test_filesync)
        target_link_libraries(${name} PRIVATE brulion_test_filesync)
    endif()
    add_test(NAME ${name} COMMAND ${name})
    # QtTest stops a single test function after QTEST_FUNCTION_TIMEOUT (300 s by default) on its
    # own, before ctest's TIMEOUT: scale it too, so only ctest's limit applies.
    math(EXPR _function_timeout_ms "300000 * ${BRULION_TEST_SLOWDOWN}")
    set_tests_properties(${name} PROPERTIES
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QTEST_FUNCTION_TIMEOUT=${_function_timeout_ms}")
endfunction()

# brulion_test_profile(<var> <name>) — the app's own runs in a test (the QML self-tests, the
# journey) keep out of the user's settings and notebooks with a private home of XDG folders. On
# Windows these do not move QStandardPaths: there such a run uses a separate profile instead
# (BRULION_PROFILE=test-<name>, src/ipc/profile.h). Sets <var> to the environment entries to append
# to the test's ENVIRONMENT (";BRULION_PROFILE=…" on Windows, "" elsewhere) and <var>_DIRS to the
# profile's folders, for the fixture that removes them before the run.
function(brulion_test_profile var name)
    # (A profile's name is at most 32 characters — src/ipc/profile.cpp —: a longer one would be no
    # profile, the run in the default one shared with every other — so it is shortened, kept apart
    # by a hash of the whole.)
    string(LENGTH "test-${name}" _length)
    if(_length GREATER 32)
        string(MD5 _hash "${name}")
        string(SUBSTRING "${_hash}" 0 8 _hash)
        string(SUBSTRING "${name}" 0 18 _start)
        set(name "${_start}-${_hash}")
    endif()
    if(WIN32)
        file(TO_CMAKE_PATH "$ENV{APPDATA}" _roaming)
        file(TO_CMAKE_PATH "$ENV{LOCALAPPDATA}" _local)
        set(${var} ";BRULION_PROFILE=test-${name}" PARENT_SCOPE)
        set(${var}_DIRS "${_roaming}/Brulion-test-${name}" "${_local}/Brulion-test-${name}" PARENT_SCOPE)
    else()
        set(${var} "" PARENT_SCOPE)
        set(${var}_DIRS "" PARENT_SCOPE)
    endif()
endfunction()

# The app's file calls for the vault's own writes, installed before main() by an object linked
# into a test (BRULION_TEST_FILE_SYNC, brulion_add_test()): src/platform/filesync.h.
if(TARGET brulion_platform)
    add_library(brulion_test_filesync OBJECT common/testfilesync.cpp)
    target_link_libraries(brulion_test_filesync PUBLIC brulion_platform)
    brulion_set_warnings(brulion_test_filesync)
endif()

# The QML modules of the uninstalled app's tests — the app's and Atrament's views' self-tests, so set
# before both (their ENVIRONMENT sets QML_IMPORT_PATH to it, so the environment's own paths never
# reach them): Qt's folder of QML modules (qtdeclarative's) and, where Qt Multimedia lives in a
# folder of its own (Nix: a store path per Qt module), its QtMultimedia module too — else an app
# with players in its QML loads nothing in the Nix sandbox.
get_filename_component(BRULION_TEST_QML_IMPORT_PATH "${Qt6Qml_DIR}/../../../${QT6_INSTALL_QML}" ABSOLUTE)
if(Qt6Multimedia_DIR)
    get_filename_component(_brulion_multimedia_qml "${Qt6Multimedia_DIR}/../../../${QT6_INSTALL_QML}" ABSOLUTE)
    if(NOT WIN32 AND EXISTS "${_brulion_multimedia_qml}/QtMultimedia"
       AND NOT _brulion_multimedia_qml STREQUAL BRULION_TEST_QML_IMPORT_PATH)
        string(APPEND BRULION_TEST_QML_IMPORT_PATH ":${_brulion_multimedia_qml}")
    endif()
endif()
add_subdirectory(core)
# The Rust half (rust/, docs/RUST.md): the crates' tests and the workspace's checks.
add_subdirectory(rust)
# Atrament, the own UI framework (src/atrament, docs/ATRAMENT.md).
if(BRULION_ATRAMENT)
    add_subdirectory(atrament)
endif()
# The app's areas (src/app): design system helpers, the editor, the shell, the views, the QML.
if(BRULION_BUILD_APP)
    add_subdirectory(app)
endif()
# OS integration (src/platform): the pure parts of autostart and the Windows app identity.
if(TARGET brulion_platform)
    add_subdirectory(platform)
endif()
# The desktop's single-instance socket (src/ipc) and the command line brulion-cli (src/cli).
if(TARGET brulion_ipc)
    add_subdirectory(ipc)
endif()
if(TARGET brulion-cli)
    add_subdirectory(cli)
endif()
# The semantic search benchmark tool, when the model runner is built (src/core/semantic).
if(TARGET brulion_semantic_llama)
    add_subdirectory(searchbench)
endif()
# The AI assistant's bench (docs/FINETUNE.md): its tasks played by their own solutions, and
# brulion-assistantbench for the model on the device.
add_subdirectory(assistantbench)
# Shell scripts from scripts/ (release.sh, appimage-update-check.sh); bash scripts for Linux, not
# run on Windows (tests/scripts/CMakeLists.txt).
add_subdirectory(scripts)

# Every test keeps the QML views (the app's default since 2026-11-30 draws them with Atrament:
# AppSettings::viewsAtrament): the suite was written over them, and the views drawn by Atrament
# have their own self-tests, on the desktop and on a phone, which ask for them (`--atrament-views`
# wins over this). Appended last, to the tests of every directory added above.
function(brulion_tests_keep_qml_views dir)
    get_property(_tests DIRECTORY "${dir}" PROPERTY TESTS)
    foreach(_test IN LISTS _tests)
        set_property(TEST "${_test}" DIRECTORY "${dir}" APPEND PROPERTY ENVIRONMENT "BRULION_TEST_QML_VIEWS=1")
        # (Nor this machine's tailscaled: the app asks it for the user's computers in the tailnet
        # and asks them — a test that wants one starts its own, FakeTailscaled, and says where.)
        set_property(TEST "${_test}" DIRECTORY "${dir}" APPEND PROPERTY ENVIRONMENT
                     "BRULION_TAILSCALE_SOCKET=${CMAKE_BINARY_DIR}/no-tailscaled.sock;BRULION_TAILSCALE_PROGRAM=")
    endforeach()
    get_property(_subdirs DIRECTORY "${dir}" PROPERTY SUBDIRECTORIES)
    foreach(_subdir IN LISTS _subdirs)
        brulion_tests_keep_qml_views("${_subdir}")
    endforeach()
endfunction()
brulion_tests_keep_qml_views("${CMAKE_CURRENT_SOURCE_DIR}")

# The longest tests start first: ctest orders a parallel run by the timings of the earlier runs
# in Testing/Temporary/CTestCostData.txt, which a fresh build (CI) does not have, so it starts
# with ctest-costs.txt (seconds in the sanitizer build on a CI runner). Without it the tests run
# in the order they were added, and a long one that starts late runs alone at the end.
if(NOT EXISTS "${CMAKE_BINARY_DIR}/Testing/Temporary/CTestCostData.txt")
    configure_file(ctest-costs.txt "${CMAKE_BINARY_DIR}/Testing/Temporary/CTestCostData.txt" COPYONLY)
endif()
# QBENCHMARK suites (tests/bench, run with scripts/bench.sh); off by default so CI and Nix stay fast.
option(BRULION_BUILD_BENCHMARKS "Build the benchmark suites in tests/bench (scripts/bench.sh)" OFF)
if(BRULION_BUILD_BENCHMARKS AND BRULION_BUILD_APP)
    add_subdirectory(bench)
endif()
