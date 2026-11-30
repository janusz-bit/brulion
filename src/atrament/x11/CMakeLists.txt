# Atrament on X11 without Qt (docs/ATRAMENT.md "M4: X11"): windows drawn by the CPU renderer and
# put as images, the pointer, the keyboard through xkbcommon-x11, the theme's cursors. Built where
# xcb, xcb-xkb, xcb-cursor and xkbcommon-x11 are found (Linux desktops; Qt's xcb plugin needs them).
if(ANDROID OR EMSCRIPTEN OR WIN32 OR APPLE OR NOT TARGET brulion_atrament_freedesktop)
    return()
endif()
find_package(PkgConfig QUIET)
pkg_check_modules(ATRAMENT_X11 QUIET IMPORTED_TARGET xcb xcb-xkb xcb-cursor xkbcommon-x11)
if(NOT ATRAMENT_X11_FOUND)
    message(STATUS "Atrament: no X11 platform (xcb, xcb-xkb, xcb-cursor or xkbcommon-x11 missing)")
    return()
endif()
brulion_add_atrament_module(x11
    SOURCES x11clipboard.cpp x11clipboard.h x11input.cpp x11input.h x11platform.cpp x11platform.h xdnd.cpp xdnd.h xdndmessages.cpp xdndmessages.h
    DEPS ui raster freedesktop
    LIBS PkgConfig::ATRAMENT_X11)
