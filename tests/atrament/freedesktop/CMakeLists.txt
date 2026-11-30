# The Linux desktop's input without a display (src/atrament/freedesktop): keysyms, buttons, wheels,
# clicks, ARGB8888 pixels, UTF-8, the router's pointer, touch and keyboard.
brulion_add_test(tst_atrament_xkbinput SOURCES tst_atrament_xkbinput.cpp LIBS brulion_atrament_freedesktop)
# The platforms' main loop: posted tasks, timers, a display's fd.
brulion_add_test(tst_atrament_eventloop SOURCES tst_atrament_eventloop.cpp LIBS brulion_atrament_freedesktop)
# The desktop's appearance from xdg-desktop-portal (a fake portal on a private bus: QtDBus in the
# test only).
find_package(Qt6 REQUIRED COMPONENTS DBus)
brulion_add_test(tst_atrament_appearance SOURCES tst_atrament_appearance.cpp LIBS brulion_atrament_freedesktop Qt6::DBus)
