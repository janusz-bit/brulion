# Included by the top CMakeLists.txt before src/cli and src/platform (both link it).
# A program on a pseudo-terminal (pty.h; docs/CODE-TERMINAL.md): POSIX desktops — Linux, macOS, the
# BSDs — through posix_openpt() and fork() (no libutil needed); Windows through ConPTY (Windows 10
# 1809 and later, its functions looked up at run time; nothing to link); none on Android and in the
# browser. A library of its own over QtCore alone: `brulion-cli acp serve` runs the terminals of a
# project's threads for a phone with it too (docs/CLI.md "Code mode's projects").
qt_add_library(brulion_pty STATIC ${CMAKE_CURRENT_LIST_DIR}/pty.h)
target_include_directories(brulion_pty PUBLIC ${CMAKE_CURRENT_LIST_DIR})
target_link_libraries(brulion_pty PUBLIC Qt6::Core)
brulion_set_warnings(brulion_pty)
if(WIN32)
    target_sources(brulion_pty PRIVATE ${CMAKE_CURRENT_LIST_DIR}/pty_conpty.cpp)
    set(BRULION_PTY_BACKEND_USED conpty CACHE INTERNAL "The pseudo-terminal backend of this build")
elseif(UNIX AND NOT ANDROID AND NOT EMSCRIPTEN)
    target_sources(brulion_pty PRIVATE ${CMAKE_CURRENT_LIST_DIR}/pty_posix.cpp)
    set(BRULION_PTY_BACKEND_USED posix CACHE INTERNAL "The pseudo-terminal backend of this build")
else()
    target_sources(brulion_pty PRIVATE ${CMAKE_CURRENT_LIST_DIR}/pty_none.cpp)
    set(BRULION_PTY_BACKEND_USED none CACHE INTERNAL "The pseudo-terminal backend of this build")
endif()
if(NOT WIN32)
    # Listed, not compiled: lupdate (which reads the target's sources) finds its texts on Linux too.
    target_sources(brulion_pty PRIVATE ${CMAKE_CURRENT_LIST_DIR}/pty_conpty.cpp)
    set_source_files_properties(${CMAKE_CURRENT_LIST_DIR}/pty_conpty.cpp PROPERTIES HEADER_FILE_ONLY ON SKIP_AUTOGEN ON)
endif()
