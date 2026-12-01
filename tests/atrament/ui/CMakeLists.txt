brulion_add_test(tst_atrament_ui SOURCES tst_atrament_ui.cpp LIBS brulion_atrament_ui)
target_compile_definitions(tst_atrament_ui PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
brulion_add_test(tst_atrament_textinput SOURCES tst_atrament_textinput.cpp LIBS brulion_atrament_ui)
target_compile_definitions(tst_atrament_textinput PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
brulion_add_test(tst_atrament_accessibility SOURCES tst_atrament_accessibility.cpp LIBS brulion_atrament_ui)
target_compile_definitions(tst_atrament_accessibility PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
brulion_add_test(tst_atrament_touch SOURCES tst_atrament_touch.cpp LIBS brulion_atrament_ui brulion_atrament_galleryview)
target_compile_definitions(tst_atrament_touch PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
brulion_add_test(tst_atrament_list SOURCES tst_atrament_list.cpp LIBS brulion_atrament_ui)
target_compile_definitions(tst_atrament_list PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
# The layout memo checked in every frame (layout/memo.h; tests/atrament/editor/CMakeLists.txt).
set_tests_properties(tst_atrament_list PROPERTIES ENVIRONMENT "ATRAMENT_LAYOUT_MEMO_CHECK=1")
brulion_add_test(tst_atrament_links SOURCES tst_atrament_links.cpp LIBS brulion_atrament_ui)
target_compile_definitions(tst_atrament_links PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
brulion_add_test(tst_atrament_inline SOURCES tst_atrament_inline.cpp LIBS brulion_atrament_ui)
target_compile_definitions(tst_atrament_inline PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
brulion_add_test(tst_atrament_vectorpaint SOURCES tst_atrament_vectorpaint.cpp LIBS brulion_atrament_ui)
target_compile_definitions(tst_atrament_vectorpaint PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
brulion_add_test(tst_atrament_drag SOURCES tst_atrament_drag.cpp LIBS brulion_atrament_ui)
target_compile_definitions(tst_atrament_drag PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
brulion_add_test(tst_atrament_align SOURCES tst_atrament_align.cpp LIBS brulion_atrament_ui)
target_compile_definitions(tst_atrament_align PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
# A scroll view's thumbs dragged with the mouse.
brulion_add_test(tst_atrament_scrollbars SOURCES tst_atrament_scrollbars.cpp LIBS brulion_atrament_ui)
target_compile_definitions(tst_atrament_scrollbars PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
# Controls (controls.h): a switch, a segmented choice and a slider — their look, clicks, keys, the
# slider's drag and steps, what screen readers are told and can do.
brulion_add_test(tst_atrament_controls SOURCES tst_atrament_controls.cpp LIBS brulion_atrament_ui)
target_compile_definitions(tst_atrament_controls PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
# The frame profiler: each frame's phases and present, collected while tracing is on.
brulion_add_test(tst_atrament_frametiming SOURCES tst_atrament_frametiming.cpp LIBS brulion_atrament_ui)
# The platforms' queue of posted tasks and timers (taskqueue.h).
brulion_add_test(tst_atrament_taskqueue SOURCES tst_atrament_taskqueue.cpp LIBS brulion_atrament_ui)
brulion_add_test(tst_atrament_platform_services SOURCES tst_atrament_platform_services.cpp LIBS brulion_atrament_ui)
