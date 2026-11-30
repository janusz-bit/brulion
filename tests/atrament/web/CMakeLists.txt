# Atrament in the browser (src/atrament/web): its pure parts natively — the DOM's keys, buttons,
# wheels, cursors and pixels, WebInput delivering the page's events into a TextInput, the tree as
# the page's hidden DOM; the gallery's Qt-free programs' fonts and options.
brulion_add_test(tst_atrament_web SOURCES tst_atrament_web.cpp LIBS brulion_atrament_web brulion_atrament_galleryview)
target_compile_definitions(tst_atrament_web PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
