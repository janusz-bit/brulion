# Atrament alone, without Qt and without the app (docs/ATRAMENT.md "M4, Win32"): its Qt-free areas,
# the vendored HarfBuzz and the Win32 platform with its gallery and tests — for a cross-compiler
# (scripts/atrament-win32-cross.sh: mingw-w64 from Nix, the programs run under Wine) and for the
# quick MSVC workflow (.github/workflows/atrament-win32.yml), neither of which has Qt.
cmake_minimum_required(VERSION 3.21)
project(atrament_cross LANGUAGES C CXX)
set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
get_filename_component(_root ${CMAKE_CURRENT_SOURCE_DIR}/../.. ABSOLUTE)
set(PROJECT_SOURCE_DIR ${_root})
include(${_root}/cmake/BrulionWarnings.cmake)
if(MSVC)
    # (As the app's build: UTF-8 sources, standard C++.)
    add_compile_options(/utf-8 /permissive- /Zc:__cplusplus /bigobj)
endif()
add_subdirectory(${_root}/3rdparty/harfbuzz harfbuzz)
add_subdirectory(${_root}/src/atrament atrament)
# Atrament's tests that need no Qt: the Win32 platform's.
enable_testing()
add_subdirectory(${_root}/tests/atrament/win32 tests/win32)
