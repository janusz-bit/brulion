# One ccache for every checkout of the repository (docs/PERFORMANCE.md "Build times").
#
# Each git worktree (an agent's thread, a branch checked out next to main) is a folder of its own,
# and ccache keys a compile by its command line: with the folder's absolute path in every `-I`,
# source and output, a new worktree compiled everything again although main's build had cached the
# same code minutes before. With ccache's `base_dir` the paths under it are rewritten relative to
# the compile's folder (the build directory), so two checkouts whose build directories sit at the
# same place inside them (`build-clang`) give the same command lines; `-fdebug-compilation-dir=.`
# keeps the folder out of the debug information, so ccache need not hash it (`hash_dir`) and an
# object taken from another checkout's compile names no files of that checkout.
#
# What is left is a path in a definition (`-DFOO="/home/…"`), which ccache cannot rewrite: a target
# that has one on all its sources (and so in its precompiled header) misses on every source.
# Brulion's own keep such definitions on the sources that read them (tests/CMakeLists.txt
# brulion_add_test(), BRULION_LOCALAI_BUILD_DIR), and Qt Test's QT_TESTCASE_BUILDDIR /
# QT_TESTCASE_SOURCEDIR (for QFINDTESTDATA, which no test uses) are off.
#
# The debug information names sources relative to the build directory: a debugger started there
# finds them (gdb, lldb); one started elsewhere needs `directory <build dir>` (gdb) or a source map.
#
# Only with ccache 4.8 or newer as the launcher (`-DCMAKE_CXX_COMPILER_LAUNCHER=ccache`, as
# scripts/dev-build.sh configures) and Clang; the packages (no ccache) build as before.
# BRULION_CCACHE_BASE_DIR: the folder the checkouts share (default: the home folder when the
# sources are in it, else the folder that holds the checkout).
set(BRULION_CCACHE_BASE_DIR "" CACHE PATH
    "ccache's base_dir: a folder holding every checkout whose compiles should share the cache (empty: the home folder, or the checkout's parent folder)")

function(brulion_enable_ccache_sharing)
    if(NOT CMAKE_CXX_COMPILER_ID STREQUAL "Clang")
        return()
    endif()
    set(_launcher ${CMAKE_CXX_COMPILER_LAUNCHER})
    if(NOT _launcher)
        return()
    endif()
    list(GET _launcher 0 _ccache)
    get_filename_component(_name "${_ccache}" NAME_WE)
    if(NOT _name STREQUAL "ccache")
        return()
    endif()
    execute_process(COMMAND "${_ccache}" --version OUTPUT_VARIABLE _out ERROR_QUIET)
    string(REGEX MATCH "version ([0-9]+\\.[0-9]+)" _match "${_out}")
    if(NOT CMAKE_MATCH_1 OR CMAKE_MATCH_1 VERSION_LESS 4.8)
        message(STATUS "ccache: ${CMAKE_MATCH_1} cannot be given base_dir on its command line (4.8 can); "
            "the checkouts do not share compiles")
        return()
    endif()
    set(_base "${BRULION_CCACHE_BASE_DIR}")
    if(NOT _base)
        file(REAL_PATH "$ENV{HOME}" _home)
        file(REAL_PATH "${PROJECT_SOURCE_DIR}" _source)
        string(FIND "${_source}/" "${_home}/" _in_home)
        if(_home AND NOT _home STREQUAL "/" AND _in_home EQUAL 0)
            set(_base "${_home}")
        else()
            get_filename_component(_base "${PROJECT_SOURCE_DIR}" DIRECTORY)
        endif()
    endif()
    list(FILTER _launcher EXCLUDE REGEX "^base_dir=")
    list(INSERT _launcher 1 "base_dir=${_base}")
    set(CMAKE_CXX_COMPILER_LAUNCHER "${_launcher}" PARENT_SCOPE)
    if(CMAKE_C_COMPILER_LAUNCHER AND CMAKE_C_COMPILER_ID STREQUAL "Clang")
        set(_c ${CMAKE_C_COMPILER_LAUNCHER})
        list(FILTER _c EXCLUDE REGEX "^base_dir=")
        list(INSERT _c 1 "base_dir=${_base}")
        set(CMAKE_C_COMPILER_LAUNCHER "${_c}" PARENT_SCOPE)
    endif()
    add_compile_options("$<$<COMPILE_LANG_AND_ID:CXX,Clang>:-fdebug-compilation-dir=.>"
                        "$<$<COMPILE_LANG_AND_ID:C,Clang>:-fdebug-compilation-dir=.>")
    message(STATUS "ccache: base_dir ${_base} (compiles shared by the checkouts in it)")
endfunction()

# Debug information beside the objects (`-gsplit-dwarf`: <object>.dwo), not copied into every
# program by the linker: the ~360 test programs of a Debug build each link most of the app (up to
# 350 MB apiece, three quarters of it debug information), and a link writes a quarter of that and
# takes a third of the CPU time. gdb and lldb read the .dwo files (from the build directory, where
# the debug information's relative paths point: see above). Debug builds on Linux with Clang only
# (the packages keep theirs as they were); -DBRULION_SPLIT_DWARF=OFF keeps it in the programs.
if(CMAKE_CXX_COMPILER_ID STREQUAL "Clang" AND CMAKE_SYSTEM_NAME STREQUAL "Linux")
    set(_brulion_split_dwarf_default ON)
else()
    set(_brulion_split_dwarf_default OFF)
endif()
option(BRULION_SPLIT_DWARF "Keep debug information in .dwo files beside the objects (faster links)"
    ${_brulion_split_dwarf_default})

function(brulion_enable_split_dwarf)
    if(NOT BRULION_SPLIT_DWARF)
        return()
    endif()
    string(TOUPPER "${CMAKE_BUILD_TYPE}" _type)
    if(NOT _type STREQUAL "DEBUG")
        return()
    endif()
    # -gno-pubnames: without it Clang adds .debug_gnu_pubnames/pubtypes to split objects (an index
    # for the linker's --gdb-index, which Brulion does not ask for): a quarter of the programs.
    add_compile_options("$<$<COMPILE_LANG_AND_ID:CXX,Clang>:-gsplit-dwarf;-gno-pubnames>"
                        "$<$<COMPILE_LANG_AND_ID:C,Clang>:-gsplit-dwarf;-gno-pubnames>")
endfunction()
