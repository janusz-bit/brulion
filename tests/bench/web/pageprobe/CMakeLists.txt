# The app's page in the browser without Qt Quick (docs/ATRAMENT.md "M5 in the browser", step 2):
# the core as a notebook's opening reaches it, the editor's model and PageView drawn by Atrament's
# web platform, in one wasm with QtCore, QtNetwork and QtGui — what the linker keeps of them when
# the app's page reaches them, its functions named (--profiling-funcs) for a breakdown by library.
# A measurement, configured only with -DBRULION_WEB_PAGE_PROBE=ON in a Qt for WebAssembly build
# with BRULION_BUILD_APP=OFF and BRULION_ATRAMENT=ON (scripts/web-page-probe.sh).
if(NOT TARGET brulion_core_probe_reach)
    add_subdirectory(${PROJECT_SOURCE_DIR}/tests/bench/web/coreprobe ${CMAKE_BINARY_DIR}/coreprobe)
endif()
qt_add_executable(brulion-page-probe page.cpp)
target_link_libraries(brulion-page-probe PRIVATE brulion_core_probe_reach brulion_editor_atrament
    brulion_atrament_webplatform)
target_link_options(brulion-page-probe PRIVATE --profiling-funcs -sALLOW_MEMORY_GROWTH=1
    "SHELL:--preload-file ${PROJECT_SOURCE_DIR}/assets/fonts@/fonts"
    "SHELL:--exclude-file *.txt" "SHELL:--exclude-file *.md")
# No Qt image or icon plugin (Qt Svg, libjpeg…): the browser decodes pictures, Atrament draws SVG.
qt_import_plugins(brulion-page-probe EXCLUDE_BY_TYPE imageformats iconengines)
brulion_set_warnings(brulion-page-probe)
# The page: Atrament's canvas, Qt's loader (tests/atrament/web/atrament-web.mjs --page-probe opens it).
configure_file(web/index.html ${CMAKE_CURRENT_BINARY_DIR}/index.html COPYONLY)
configure_file(${PROJECT_SOURCE_DIR}/src/atrament/gallery/web/sw.js ${CMAKE_CURRENT_BINARY_DIR}/sw.js COPYONLY)
