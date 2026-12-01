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
# The first frame's fonts are preloaded at /fonts (the module's .data): Inter Regular and Bold (the
# page's text and its headings), Brulion Emoji and Brulion Math (fallbacks). The others are the
# site's fonts/ (copied next to the page), fetched once the page runs (page.cpp, App::addFonts).
set(_fonts ${PROJECT_SOURCE_DIR}/assets/fonts)
set(_first_fonts ui/BrulionInter-Regular.ttf ui/BrulionInter-Bold.ttf BrulionEmoji.ttf BrulionMath.otf)
set(_later_fonts ui/BrulionInter-Medium.ttf ui/BrulionInter-SemiBold.ttf ui/BrulionInter-Italic.ttf
    ui/BrulionInter-BoldItalic.ttf ui/BrulionLiterata-Regular.ttf ui/BrulionLiterata-Bold.ttf
    ui/BrulionLiterata-Italic.ttf ui/BrulionLiterata-BoldItalic.ttf ui/BrulionJetBrainsMono-Regular.ttf
    ui/BrulionJetBrainsMono-Bold.ttf)
set(_preload)
foreach(_font IN LISTS _first_fonts)
    list(APPEND _preload "SHELL:--preload-file ${_fonts}/${_font}@/fonts/${_font}")
endforeach()
foreach(_font IN LISTS _later_fonts)
    configure_file(${_fonts}/${_font} ${CMAKE_CURRENT_BINARY_DIR}/fonts/${_font} COPYONLY)
endforeach()
list(JOIN _later_fonts "," _later_list)
target_compile_definitions(brulion-page-probe PRIVATE BRULION_LATER_FONTS="${_later_list}")
target_link_options(brulion-page-probe PRIVATE --profiling-funcs -sALLOW_MEMORY_GROWTH=1 ${_preload})
# No Qt image or icon plugin (Qt Svg, libjpeg…): the browser decodes pictures, Atrament draws SVG.
qt_import_plugins(brulion-page-probe EXCLUDE_BY_TYPE imageformats iconengines)
brulion_set_warnings(brulion-page-probe)
# The page: Atrament's canvas, Qt's loader (tests/atrament/web/atrament-web.mjs --page-probe opens it).
# (Its service worker caches the later fonts too: their list is filled in.)
list(TRANSFORM _later_fonts PREPEND "fonts/" OUTPUT_VARIABLE _later_files)
list(JOIN _later_files "," BRULION_LATER_FONT_FILES)
configure_file(web/index.html ${CMAKE_CURRENT_BINARY_DIR}/index.html @ONLY)
configure_file(${PROJECT_SOURCE_DIR}/src/atrament/gallery/web/sw.js ${CMAKE_CURRENT_BINARY_DIR}/sw.js COPYONLY)
