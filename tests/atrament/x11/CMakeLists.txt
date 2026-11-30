# Atrament on X11 without Qt (src/atrament/x11): buttons, the wheel, cursors' names, Xft.dpi without
# a server; a window, XTEST's input, the cursor, a close and the gallery on Xvfb where it is on PATH.
find_package(PkgConfig REQUIRED)
pkg_check_modules(ATRAMENT_X11_TEST REQUIRED IMPORTED_TARGET xcb xcb-xtest)
brulion_add_test(tst_atrament_x11 SOURCES tst_atrament_x11.cpp LIBS brulion_atrament_x11 PkgConfig::ATRAMENT_X11_TEST)
target_compile_definitions(tst_atrament_x11 PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
if(TARGET atrament-gallery-x11)
    add_dependencies(tst_atrament_x11 atrament-gallery-x11)
    target_compile_definitions(tst_atrament_x11 PRIVATE ATRAMENT_GALLERY_X11="$<TARGET_FILE:atrament-gallery-x11>")
endif()
