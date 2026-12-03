# The Linux desktop's input shared by Atrament's Wayland and X11 platforms (docs/ATRAMENT.md):
# keys through xkbcommon, buttons, wheels, clicks, touch, ARGB8888 pixels. Built where xkbcommon is
# found (Linux desktops; Qt's own platform plugins need it too).
if(ANDROID OR EMSCRIPTEN OR WIN32 OR APPLE)
    return()
endif()
find_package(PkgConfig QUIET)
if(NOT PKG_CONFIG_FOUND)
    return()
endif()
pkg_check_modules(ATRAMENT_XKB QUIET IMPORTED_TARGET xkbcommon)
if(NOT ATRAMENT_XKB_FOUND)
    message(STATUS "Atrament: no freedesktop input (xkbcommon missing)")
    return()
endif()
brulion_add_atrament_module(freedesktop
    SOURCES appearance.cpp appearance.h eventloop.cpp eventloop.h imagedecode.cpp imagedecode.h imeedit.cpp imeedit.h launch.cpp launch.h loopplatform.h mimedata.cpp mimedata.h xkbinput.cpp xkbinput.h
    DEPS ui raster
    LIBS PkgConfig::ATRAMENT_XKB)
# Pictures decoded by the system's libpng, libjpeg(-turbo) and libwebp (imagedecode.h: the
# platforms' decodeImage), each where it is found — Qt's image plugins use the same libraries.
foreach(_lib png:libpng jpeg:libjpeg webp:libwebp)
    string(REPLACE ":" ";" _pair "${_lib}")
    list(GET _pair 0 _name)
    list(GET _pair 1 _module)
    string(TOUPPER "${_name}" _upper)
    pkg_check_modules(ATRAMENT_${_upper} QUIET IMPORTED_TARGET ${_module})
    if(ATRAMENT_${_upper}_FOUND)
        target_link_libraries(brulion_atrament_freedesktop PRIVATE PkgConfig::ATRAMENT_${_upper})
        target_compile_definitions(brulion_atrament_freedesktop PRIVATE ATRAMENT_${_upper})
    else()
        message(STATUS "Atrament: no ${_module}: its pictures are not decoded by the Linux platforms")
    endif()
endforeach()
# The desktop's appearance from xdg-desktop-portal's settings, where libdbus is found (else the
# defaults: appearance.h).
pkg_check_modules(ATRAMENT_DBUS QUIET IMPORTED_TARGET dbus-1)
# The same libdbus speaks AT-SPI on the accessibility bus (atspi.h): ATRAMENT_ATSPI for the
# platforms that expose their windows' trees.
if(ATRAMENT_DBUS_FOUND)
    target_sources(brulion_atrament_freedesktop PRIVATE atspi.cpp atspi.h ibus.cpp ibus.h sessionbus.h)
    target_link_libraries(brulion_atrament_freedesktop PRIVATE PkgConfig::ATRAMENT_DBUS)
    # (ATRAMENT_DBUS public: what links the module knows whether the portal is read at all.)
    target_compile_definitions(brulion_atrament_freedesktop PUBLIC ATRAMENT_DBUS ATRAMENT_ATSPI)
endif()
# The module's loop as the one Qt's dispatcher rides (qtloophost.h, qtloop/qtdispatcher.h): for the
# app's entry, whose C++ is QtCore's while its window is a Wayland or X11 platform's — apart from
# the Qt-free module, and linked only by the app's entries (never by the platforms' libraries).
if(TARGET brulion_atrament_qtloop)
    add_library(brulion_atrament_qtloophost STATIC qtloophost.cpp qtloophost.h)
    target_link_libraries(brulion_atrament_qtloophost PUBLIC brulion_atrament_freedesktop brulion_atrament_qtloop)
    brulion_set_warnings(brulion_atrament_qtloophost)
endif()
