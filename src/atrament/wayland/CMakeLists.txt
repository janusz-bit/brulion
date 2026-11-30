# Atrament on Wayland without Qt (docs/ATRAMENT.md "M4, step 1"): windows as xdg-shell toplevels
# drawn by the CPU renderer into wl_shm buffers, the pointer and the keyboard (xkbcommon), the
# loop's tasks and timers. Built where wayland-client, xkbcommon, wayland-protocols and
# wayland-scanner are found (Linux desktops; Qt's own Wayland plugin needs them too).
if(ANDROID OR EMSCRIPTEN OR WIN32 OR APPLE)
    return()
endif()
find_package(PkgConfig QUIET)
if(NOT PKG_CONFIG_FOUND)
    return()
endif()
pkg_check_modules(ATRAMENT_WAYLAND QUIET IMPORTED_TARGET wayland-client xkbcommon)
pkg_get_variable(_atrament_wayland_protocols wayland-protocols pkgdatadir)
find_program(ATRAMENT_WAYLAND_SCANNER wayland-scanner)
if(NOT ATRAMENT_WAYLAND_FOUND OR NOT _atrament_wayland_protocols OR NOT ATRAMENT_WAYLAND_SCANNER)
    message(STATUS "Atrament: no Wayland platform (wayland-client, xkbcommon, wayland-protocols or wayland-scanner missing)")
    return()
endif()

# xdg-shell's client code (the stable protocol of wayland-protocols).
set(_xdg ${_atrament_wayland_protocols}/stable/xdg-shell/xdg-shell.xml)
set(_gen ${CMAKE_CURRENT_BINARY_DIR}/protocols)
file(MAKE_DIRECTORY ${_gen})
add_custom_command(OUTPUT ${_gen}/xdg-shell-client-protocol.h
    COMMAND ${ATRAMENT_WAYLAND_SCANNER} client-header ${_xdg} ${_gen}/xdg-shell-client-protocol.h
    DEPENDS ${_xdg} VERBATIM)
add_custom_command(OUTPUT ${_gen}/xdg-shell-protocol.c
    COMMAND ${ATRAMENT_WAYLAND_SCANNER} private-code ${_xdg} ${_gen}/xdg-shell-protocol.c
    DEPENDS ${_xdg} VERBATIM)
# (Generated: compiled as it is, without the project's warnings.)
set_source_files_properties(${_gen}/xdg-shell-protocol.c PROPERTIES COMPILE_OPTIONS "-w" SKIP_PRECOMPILE_HEADERS ON)

brulion_add_atrament_module(wayland
    SOURCES waylandinput.cpp waylandinput.h waylandplatform.cpp waylandplatform.h
            ${_gen}/xdg-shell-client-protocol.h ${_gen}/xdg-shell-protocol.c
    DEPS ui raster
    LIBS PkgConfig::ATRAMENT_WAYLAND)
# (As a system header: the generated C casts.)
target_include_directories(brulion_atrament_wayland SYSTEM PRIVATE ${_gen})
# The standalone GPU renderer for the windows, where the build has it (gpu/): used when
# BRULION_ATRAMENT_RENDERER=gpu, the CPU renderer otherwise.
if(TARGET brulion_atrament_webgpu)
    target_link_libraries(brulion_atrament_wayland PUBLIC brulion_atrament_webgpu)
    target_compile_definitions(brulion_atrament_wayland PRIVATE ATRAMENT_WAYLAND_WEBGPU)
endif()
