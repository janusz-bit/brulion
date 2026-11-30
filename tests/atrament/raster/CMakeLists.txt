# Qt6::Gui only for QImage: a failing test writes its frame as a PNG (the renderer never sees Qt).
brulion_add_test(tst_atrament_raster SOURCES tst_atrament_raster.cpp LIBS brulion_atrament_raster Qt6::Gui)
# SVG documents (scene/svgdocument.h) drawn by the CPU renderer against goldens/svg-*.png.
brulion_add_test(tst_atrament_svgdocument SOURCES tst_atrament_svgdocument.cpp LIBS brulion_atrament_raster Qt6::Gui)
target_compile_definitions(tst_atrament_svgdocument PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
