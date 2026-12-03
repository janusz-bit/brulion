# The Linux desktop's input without a display (src/atrament/freedesktop): keysyms, buttons, wheels,
# clicks, ARGB8888 pixels, UTF-8, the router's pointer, touch and keyboard.
brulion_add_test(tst_atrament_xkbinput SOURCES tst_atrament_xkbinput.cpp LIBS brulion_atrament_freedesktop)
# What a drag offers and a drop reads: text types, text/uri-list's files, payloads by type.
brulion_add_test(tst_atrament_mimedata SOURCES tst_atrament_mimedata.cpp LIBS brulion_atrament_freedesktop)
# The platforms' main loop: posted tasks, timers, a display's fd.
brulion_add_test(tst_atrament_eventloop SOURCES tst_atrament_eventloop.cpp LIBS brulion_atrament_freedesktop)
# Programs started detached (xdg-open for Platform::openUrl): arguments as given, no child left.
brulion_add_test(tst_atrament_launch SOURCES tst_atrament_launch.cpp LIBS brulion_atrament_freedesktop)
# Pictures decoded by the system's libraries (imagedecode.h) against QImage's decoding: QtGui in
# this test only.
find_package(Qt6 REQUIRED COMPONENTS Gui)
brulion_add_test(tst_atrament_imagedecode SOURCES tst_atrament_imagedecode.cpp LIBS brulion_atrament_freedesktop Qt6::Gui)
# Qt's loop as that loop's rounds (the app's entry): timers, socket notifiers, posted events.
if(TARGET brulion_atrament_qtloophost)
    brulion_add_test(tst_atrament_qtdispatcher SOURCES tst_atrament_qtdispatcher.cpp LIBS brulion_atrament_qtloophost)
endif()
# The desktop's appearance from xdg-desktop-portal (a fake portal on a private bus: QtDBus in the
# test only).
find_package(Qt6 REQUIRED COMPONENTS DBus)
brulion_add_test(tst_atrament_appearance SOURCES tst_atrament_appearance.cpp LIBS brulion_atrament_freedesktop Qt6::DBus)
# Atrament's tree over AT-SPI, read by pyatspi on a private accessibility bus (where libdbus is).
if(TARGET brulion_atrament_freedesktop)
    get_target_property(_atspi_sources brulion_atrament_freedesktop SOURCES)
    if("atspi.cpp" IN_LIST _atspi_sources)
        brulion_add_test(tst_atrament_atspi SOURCES tst_atrament_atspi.cpp LIBS brulion_atrament_freedesktop)
        brulion_add_test(tst_atrament_ibus SOURCES tst_atrament_ibus.cpp LIBS brulion_atrament_freedesktop)
        target_compile_definitions(tst_atrament_atspi PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
    endif()
endif()
# An input method's edits applied to a real TextInput on the test platform (imeedit.h), and IBus's
# answers as edits (ibus.h, where libdbus is).
brulion_add_test(tst_atrament_imeedit SOURCES tst_atrament_imeedit.cpp LIBS brulion_atrament_freedesktop)
target_compile_definitions(tst_atrament_imeedit PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
