cmake_minimum_required(VERSION 3.24)

project(Brulion
    VERSION 0.39.1
    DESCRIPTION "Offline-first Markdown notes: outliner + journals, calendar, reminders, calculations"
    HOMEPAGE_URL "https://github.com/janusz-bit/brulion"
    LANGUAGES C CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)
set(CMAKE_EXPORT_COMPILE_COMMANDS ON)

option(BRULION_WERROR "Treat compiler warnings in Brulion's own code as errors" OFF)
# OFF: only the core libraries and the command line brulion-cli (src/cli), without Qt Quick, QML,
# SVG or Wayland — for headless machines (nix: packages.<system>.brulion-cli). Desktop only.
option(BRULION_BUILD_APP "Build the app (Qt Quick); OFF builds the core libraries and brulion-cli only" ON)
# OFF: the app never asks GitHub for a newer version (src/app/shell/appupdates.h) and has neither
# the message about one nor its switch in the settings — for builds that a store updates (F-Droid,
# IzzyOnDroid; docs/ANDROID.md). Android and Windows only ask with ON (the default).
option(BRULION_UPDATE_CHECK "Ask GitHub for a newer version (Android, Windows); OFF for store builds" ON)
# ON: the Android app for Google Play (docs/GOOGLE_PLAY.md) — the package
# io.github.januszbit.brulion.play, without the permissions Play keeps for other kinds of apps (all
# files access, USE_EXACT_ALARM: android/play/AndroidManifest.xml), without the check for a newer
# version; the notebook folder is a folder picked in the system's dialog, kept in sync with the
# app's own copy (docs/ANDROID.md "A folder picked in the system's dialog").
option(BRULION_PLAY "Build the Android app for Google Play" OFF)
if(BRULION_PLAY)
    if(NOT ANDROID)
        message(FATAL_ERROR "BRULION_PLAY=ON builds the Android app for Google Play: an Android build only")
    endif()
    if(BRULION_UPDATE_CHECK)
        message(STATUS "Brulion: BRULION_PLAY=ON turns BRULION_UPDATE_CHECK off (Google Play updates the app)")
        set(BRULION_UPDATE_CHECK OFF CACHE BOOL "Ask GitHub for a newer version (Android, Windows); OFF for store builds" FORCE)
    endif()
endif()

# "Report response" (docs/UI.md "AI chat"): an email address the reports of AI answers go to — a
# mailto: link with the report, which the user sends in their mail app. Empty (the default): a new
# issue of the repository on GitHub, prefilled, which the user sends there (public).
set(BRULION_AI_REPORT_EMAIL "" CACHE STRING "Email address for reports of AI responses (empty: a GitHub issue)")
string(STRIP "${BRULION_AI_REPORT_EMAIL}" BRULION_AI_REPORT_EMAIL)
if(NOT BRULION_AI_REPORT_EMAIL STREQUAL ""
   AND NOT BRULION_AI_REPORT_EMAIL MATCHES "^[A-Za-z0-9._+-]+@[A-Za-z0-9-]+(\\.[A-Za-z0-9-]+)+$")
    message(FATAL_ERROR "BRULION_AI_REPORT_EMAIL is no plain email address (name@example.com): ${BRULION_AI_REPORT_EMAIL}")
endif()

if(BRULION_BUILD_APP)
    # 6.12: the QML uses Item.mutabilityGroup (the renderer keeps text that changes often out of
    # the batches of the rest: docs/PERFORMANCE.md "The model on the device"). brulion-cli alone
    # builds with 6.8.
    find_package(Qt6 6.12 REQUIRED COMPONENTS Core Gui Network Qml Quick QuickControls2 Svg LinguistTools)
else()
    # LinguistTools: brulion-cli's Polish messages (src/cli/CMakeLists.txt); without it English.
    find_package(Qt6 6.8 REQUIRED COMPONENTS Core Gui Network OPTIONAL_COMPONENTS LinguistTools)
endif()
qt_standard_project_setup(REQUIRES 6.8
    I18N_SOURCE_LANGUAGE en
    I18N_TRANSLATED_LANGUAGES pl de)
if(BRULION_BUILD_APP)
    qt_policy(SET QTP0004 NEW)
endif()

include(cmake/BrulionWarnings.cmake)
include(cmake/BrulionWindows.cmake)
# Exploit mitigations for every target below, the vendored libraries included
# (-DBRULION_HARDENING=OFF builds without them).
include(cmake/BrulionHardening.cmake)
brulion_enable_hardening()
# Smaller programs in optimised builds: unused code dropped, identical code folded (lld), packed
# relocations where asked for (-DBRULION_PACK_RELOCATIONS=ON: the Nix package).
include(cmake/BrulionSize.cmake)
brulion_enable_size_options()
include(cmake/BrulionLocalAi.cmake)
include(cmake/BrulionSpeech.cmake)
include(cmake/BrulionMultimedia.cmake)
include(cmake/BrulionPch.cmake)
# The Rust half (docs/RUST.md): Cargo builds rust/ into brulion_rust for src/core/bridge.
include(cmake/BrulionRust.cmake)
# ccache shared by every checkout (git worktrees): paths relative to the build directory.
include(cmake/BrulionCcache.cmake)
brulion_enable_ccache_sharing()
brulion_enable_split_dwarf()

# The desktop (Linux and Windows): the system tray, one instance per session, the command line
# brulion-cli and the self-tests of the real app (BRULION_DESKTOP_INTEGRATION in the code).
if(NOT ANDROID AND NOT EMSCRIPTEN AND (WIN32 OR (UNIX AND NOT APPLE)))
    set(BRULION_DESKTOP ON)
else()
    set(BRULION_DESKTOP OFF)
endif()

# Windows (MSVC), every target including 3rdparty: UTF-8 sources (Polish string literals), the
# standard's rules and a correct __cplusplus, more sections per object file than the default
# (generated QML type registrations, big test files), no min/max macros from <windows.h>.
if(MSVC)
    add_compile_options(/utf-8 /permissive- /Zc:__cplusplus /bigobj)
    add_compile_definitions(NOMINMAX)
endif()

# Android: the same sources give the same APK in any directory (reproducible builds — F-Droid
# compares its build with the published APK, docs/ANDROID.md): the NDK compiles with -g, so the
# paths of the checkout, the build directory, the NDK and Qt would end up in the debug info (and
# through it in the libraries' build ID, which stays after Gradle strips them).
if(ANDROID)
    set(_brulion_path_maps "${PROJECT_SOURCE_DIR}=/brulion" "${PROJECT_BINARY_DIR}=/brulion-build")
    if(CMAKE_ANDROID_NDK)
        list(APPEND _brulion_path_maps "${CMAKE_ANDROID_NDK}=/ndk")
    elseif(ANDROID_NDK)
        list(APPEND _brulion_path_maps "${ANDROID_NDK}=/ndk")
    endif()
    if(QT6_INSTALL_PREFIX)
        list(APPEND _brulion_path_maps "${QT6_INSTALL_PREFIX}=/qt")
    endif()
    if(QT_HOST_PATH)
        list(APPEND _brulion_path_maps "${QT_HOST_PATH}=/qt-host")
    endif()
    # Each path also as its real path (the compiler sees the NDK through the real path of its
    # clang, e.g. in a symlinked SDK).
    foreach(_map IN LISTS _brulion_path_maps)
        string(REGEX MATCH "^(.*)=([^=]*)$" _match "${_map}")
        set(_from "${CMAKE_MATCH_1}")
        set(_to "${CMAKE_MATCH_2}")
        file(REAL_PATH "${_from}" _real)
        add_compile_options("-ffile-prefix-map=${_from}=${_to}")
        if(NOT _real STREQUAL _from)
            add_compile_options("-ffile-prefix-map=${_real}=${_to}")
        endif()
    endforeach()
endif()

# Tests are built on desktop only (not for Android/WebAssembly cross builds).
if(NOT ANDROID AND NOT EMSCRIPTEN)
    include(CTest)
else()
    set(BUILD_TESTING OFF)
endif()

add_subdirectory(src/core)
# Atrament, Brulion's own UI framework (docs/ATRAMENT.md): built with the app on every platform
# (Linux, Windows, Android, the browser), over the vendored HarfBuzz (3rdparty/harfbuzz). Its Qt
# host (src/atrament/qt) shows its views in the app's QML (AtramentView).
option(BRULION_ATRAMENT "Build Atrament, the own UI framework (docs/ATRAMENT.md)" ${BRULION_BUILD_APP})
if(BRULION_ATRAMENT)
    add_subdirectory(3rdparty/harfbuzz)
    add_subdirectory(src/atrament)
endif()
# llama.cpp for the model on the device and search by meaning (BRULION_LOCAL_AI, 3rdparty/llama):
# after the core modules, whose runners and plugins (src/core/ai, speech, semantic) it gives the
# names of its processor plugins and its output folder.
if(BRULION_LOCAL_AI_ENABLED)
    add_subdirectory(3rdparty/llama)
endif()
# whisper.cpp over that ggml for speech recognition (BRULION_SPEECH, 3rdparty/whisper).
if(BRULION_SPEECH_ENABLED)
    add_subdirectory(3rdparty/whisper)
endif()
# The desktop (Linux, Windows): the single-instance socket and the command line for scripts and AI
# agents (brulion-cli, docs/CLI.md); the app hands `brulion cli …` over to it. Android takes the
# remote control's protocol from src/ipc too (no socket listens there: an AI agent on another
# computer is answered in process).
if(NOT EMSCRIPTEN)
    add_subdirectory(src/ipc)
endif()
include(src/platform/pty.cmake)
# A measurement (docs/ATRAMENT.md "M5 in the browser"): the core alone in the browser, no app.
option(BRULION_WEB_CORE_PROBE "Build brulion-core-probe: the core alone in wasm, to measure (with BRULION_BUILD_APP=OFF)" OFF)
# Step 2: the core with the editor's model and PageView drawn by Atrament's web platform, no Qt Quick
# (with BRULION_BUILD_APP=OFF and BRULION_ATRAMENT=ON).
option(BRULION_WEB_PAGE_PROBE "Build brulion-page-probe: the core and PageView in wasm without Qt Quick, to measure" OFF)
if(NOT ANDROID AND NOT EMSCRIPTEN)
    add_subdirectory(src/cli)
elseif(NOT BRULION_BUILD_APP AND NOT BRULION_WEB_CORE_PROBE AND NOT BRULION_WEB_PAGE_PROBE)
    message(FATAL_ERROR "BRULION_BUILD_APP=OFF builds brulion-cli, which is for the desktop only")
endif()
if(BRULION_WEB_CORE_PROBE AND EMSCRIPTEN)
    add_subdirectory(tests/bench/web/coreprobe)
endif()
if(BRULION_WEB_PAGE_PROBE AND EMSCRIPTEN AND NOT BRULION_BUILD_APP)
    add_subdirectory(src/platform)
    add_subdirectory(src/app/editor)
    add_subdirectory(tests/bench/web/pageprobe)
endif()
if(BRULION_BUILD_APP)
    add_subdirectory(src/platform)
    add_subdirectory(src/app)
    include(cmake/BrulionInstall.cmake)
endif()

if(BUILD_TESTING)
    find_package(Qt6 REQUIRED COMPONENTS Test)
    add_subdirectory(tests)
endif()

# Precompiled headers for the targets above that have enough sources (cmake/BrulionPch.cmake).
brulion_precompile_headers()
