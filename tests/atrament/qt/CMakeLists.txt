# The GPU renderer of the Qt host against the CPU renderer (offscreen QRhi: Vulkan from the loader,
# OpenGL where the platform plugin has it; skipped where neither can be created), AtramentItem's
# render node inside Qt Quick (a QQuickRenderControl on that QRhi), and the host's CPU fallback.
# Fonts come from the source tree (assets/fonts).
find_package(Qt6 REQUIRED COMPONENTS GuiPrivate)
foreach(_test tst_atrament_qt tst_atrament_qt_item)
    brulion_add_test(${_test} SOURCES ${_test}.cpp qtfixtures.h ../gpucases.h
        LIBS brulion_atrament_qt brulion_atrament_raster Qt6::GuiPrivate Qt6::Quick)
    target_include_directories(${_test} PRIVATE ${CMAKE_CURRENT_SOURCE_DIR}/..)
    target_compile_definitions(${_test} PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
endforeach()
# The Qt host's accessibility bridge, through Qt's own QAccessible API (an offscreen window).
brulion_add_test(tst_atrament_qt_accessibility SOURCES tst_atrament_qt_accessibility.cpp
    LIBS brulion_atrament_qt Qt6::Quick)
target_compile_definitions(tst_atrament_qt_accessibility PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
# The Qt host's input-method bridge: Qt's queries and QInputMethodEvents (the sequences of Qt's
# Android input context for Gboard, a desktop preedit) against Atrament's text inputs; what the
# item takes of the mouse and a touchpad's pinch (QWindowSystemInterface: Qt6::GuiPrivate).
brulion_add_test(tst_atrament_qt_input SOURCES tst_atrament_qt_input.cpp
    LIBS brulion_atrament_qt Qt6::Quick Qt6::GuiPrivate)
target_compile_definitions(tst_atrament_qt_input PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
# The Qt host's touch: QTouchEvents as Atrament's finger, a cancel and a grab taken away.
brulion_add_test(tst_atrament_qt_touch SOURCES tst_atrament_qt_touch.cpp
    LIBS brulion_atrament_qt Qt6::Quick Qt6::GuiPrivate)
target_compile_definitions(tst_atrament_qt_touch PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
# The Qt host's side of the platform's hints: the appearance from QStyleHints, the safe area from
# the window's margins over the item, no share sheet, the fling's limits.
brulion_add_test(tst_atrament_qt_platform SOURCES tst_atrament_qt_platform.cpp
    LIBS brulion_atrament_qt Qt6::Quick)
target_compile_definitions(tst_atrament_qt_platform PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
