# Atrament on Wayland without Qt (src/atrament/wayland): keysyms, buttons, wheels and shm pixels
# without a compositor; a window on a headless weston where `weston` is on PATH (skipped without).
brulion_add_test(tst_atrament_wayland SOURCES tst_atrament_wayland.cpp LIBS brulion_atrament_wayland)
target_compile_definitions(tst_atrament_wayland PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
# (The gallery with no Qt, run on the headless weston: atrament-gallery-wayland.)
if(TARGET atrament-gallery-wayland)
    add_dependencies(tst_atrament_wayland atrament-gallery-wayland)
    target_compile_definitions(tst_atrament_wayland PRIVATE ATRAMENT_GALLERY_WAYLAND="$<TARGET_FILE:atrament-gallery-wayland>")
endif()
# (The window presenting through the WebGPU renderer, where the build has it.)
if(TARGET brulion_atrament_webgpu)
    target_compile_definitions(tst_atrament_wayland PRIVATE ATRAMENT_WAYLAND_WEBGPU)
endif()

# On a headless sway with a seat (headlesssway.h): a virtual pointer, a virtual keyboard and an
# input method as the test's own client (protocols/: wlroots' XML, MIT); skipped without `sway`.
# (The platform's imported target is its directory's: the test client finds the libraries again.)
find_package(PkgConfig REQUIRED)
pkg_check_modules(ATRAMENT_WAYLAND_TEST REQUIRED IMPORTED_TARGET wayland-client xkbcommon)
set(_seat_protocols)
foreach(_xml wlr-virtual-pointer-unstable-v1 virtual-keyboard-unstable-v1 input-method-unstable-v2
             wlr-screencopy-unstable-v1)
    atrament_wayland_protocol(_seat_protocols ${CMAKE_CURRENT_SOURCE_DIR}/protocols/${_xml}.xml)
endforeach()
brulion_add_test(tst_atrament_wayland_sway
    SOURCES tst_atrament_wayland_sway.cpp headlesssway.cpp headlesssway.h testfonts.h ${_seat_protocols}
    LIBS brulion_atrament_wayland PkgConfig::ATRAMENT_WAYLAND_TEST Qt6::Gui)
target_compile_definitions(tst_atrament_wayland_sway PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
target_include_directories(tst_atrament_wayland_sway SYSTEM PRIVATE ${CMAKE_CURRENT_BINARY_DIR}/protocols
    ${PROJECT_BINARY_DIR}/src/atrament/wayland/protocols)


# M4's gate on Linux (docs/ATRAMENT.md "M4's gate … split"): the app's entry (brulion-atrament,
# src/app/entry) on a headless sway maps no libQt6Gui / libQt6Quick, and ends cleanly on SIGTERM —
# the maps expected to fail until the gate is passed (ATRAMENT_M4_GATE=enforce makes it fail).
if(TARGET brulion-atrament)
    brulion_add_test(tst_atrament_m4gate SOURCES tst_atrament_m4gate.cpp headlesssway.cpp headlesssway.h
        ${_seat_protocols} LIBS PkgConfig::ATRAMENT_WAYLAND_TEST Qt6::Gui)
    add_dependencies(tst_atrament_m4gate brulion-atrament)
    target_compile_definitions(tst_atrament_m4gate PRIVATE BRULION_APP="$<TARGET_FILE:brulion-atrament>")
    target_include_directories(tst_atrament_m4gate SYSTEM PRIVATE ${CMAKE_CURRENT_BINARY_DIR}/protocols)
endif()
