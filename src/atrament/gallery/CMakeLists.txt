# atrament-gallery: every Atrament element, for developing the framework (docs/ATRAMENT.md M0).
# A developer tool: not installed, not translated (its texts are sample content).

# The gallery's views, Qt-free: the developer apps below and the Brulion app's `--atrament` page
# (src/app/ui/atramentview.h) show them.
add_library(brulion_atrament_galleryview STATIC gallery.cpp gallery.h standalone.h)
target_include_directories(brulion_atrament_galleryview PUBLIC ${CMAKE_CURRENT_SOURCE_DIR})
target_link_libraries(brulion_atrament_galleryview PUBLIC brulion_atrament_ui)
set_target_properties(brulion_atrament_galleryview PROPERTIES AUTOMOC OFF AUTOUIC OFF AUTORCC OFF)
brulion_set_warning_flags(brulion_atrament_galleryview)

# On Wayland with no Qt loaded (M4's gate for Linux: docs/ATRAMENT.md "M4, step 1").
if(TARGET brulion_atrament_wayland)
    add_executable(atrament-gallery-wayland waylandmain.cpp)
    target_link_libraries(atrament-gallery-wayland PRIVATE brulion_atrament_galleryview brulion_atrament_wayland)
    target_compile_definitions(atrament-gallery-wayland PRIVATE BRULION_ATRAMENT_FONTS="${PROJECT_SOURCE_DIR}/assets/fonts")
    set_target_properties(atrament-gallery-wayland PROPERTIES AUTOMOC OFF AUTOUIC OFF AUTORCC OFF)
    brulion_set_warning_flags(atrament-gallery-wayland)
endif()
if(TARGET brulion_atrament_x11)
    add_executable(atrament-gallery-x11 x11main.cpp)
    target_link_libraries(atrament-gallery-x11 PRIVATE brulion_atrament_galleryview brulion_atrament_x11)
    target_compile_definitions(atrament-gallery-x11 PRIVATE BRULION_ATRAMENT_FONTS="${PROJECT_SOURCE_DIR}/assets/fonts")
    set_target_properties(atrament-gallery-x11 PROPERTIES AUTOMOC OFF AUTOUIC OFF AUTORCC OFF)
    brulion_set_warning_flags(atrament-gallery-x11)
endif()

# On Windows with no Qt loaded (docs/ATRAMENT.md "M4, Win32").
if(TARGET brulion_atrament_win32)
    add_executable(atrament-gallery-win32 win32main.cpp)
    target_link_libraries(atrament-gallery-win32 PRIVATE brulion_atrament_galleryview brulion_atrament_win32)
    target_compile_definitions(atrament-gallery-win32 PRIVATE BRULION_ATRAMENT_FONTS="${PROJECT_SOURCE_DIR}/assets/fonts")
    set_target_properties(atrament-gallery-win32 PROPERTIES AUTOMOC OFF AUTOUIC OFF AUTORCC OFF)
    brulion_set_warning_flags(atrament-gallery-win32)
endif()

# In the browser with no Qt (docs/ATRAMENT.md "M4, the browser"): the program, its page and the
# fonts preloaded into its file system (build-dir/atrament/gallery/web/ is the site).
if(TARGET brulion_atrament_webplatform)
    add_executable(atrament-gallery-web webmain.cpp)
    target_link_libraries(atrament-gallery-web PRIVATE brulion_atrament_galleryview brulion_atrament_webplatform)
    set(_web ${CMAKE_CURRENT_BINARY_DIR}/web)
    set_target_properties(atrament-gallery-web PROPERTIES AUTOMOC OFF AUTOUIC OFF AUTORCC OFF
        SUFFIX ".js" RUNTIME_OUTPUT_DIRECTORY ${_web})
    target_link_options(atrament-gallery-web PRIVATE
        "SHELL:--preload-file ${PROJECT_SOURCE_DIR}/assets/fonts@/fonts"
        "SHELL:--exclude-file *.txt" "SHELL:--exclude-file *.md"
        -sALLOW_MEMORY_GROWTH=1 -sENVIRONMENT=web -sEXIT_RUNTIME=0)
    brulion_set_warning_flags(atrament-gallery-web)
    configure_file(web/index.html ${_web}/index.html COPYONLY)
    configure_file(web/sw.js ${_web}/sw.js COPYONLY)
endif()

if(NOT TARGET brulion_atrament_qt)
    return()
endif()
# Its fonts from Qt resources, for the Qt apps.
qt_add_library(brulion_atrament_gallery STATIC galleryfonts.cpp galleryfonts.h)
target_include_directories(brulion_atrament_gallery PUBLIC ${CMAKE_CURRENT_SOURCE_DIR})
target_link_libraries(brulion_atrament_gallery PUBLIC brulion_atrament_galleryview brulion_atrament_qt Qt6::Quick)
brulion_set_warnings(brulion_atrament_gallery)
set_target_properties(brulion_atrament_gallery PROPERTIES QT_EXCLUDE_FROM_TRANSLATION ON)

# The developer app: desktop only (the phone and the browser show the gallery in Brulion itself,
# `--atrament`). Its finalizer walks the host's private Qt modules: they are known here too.
if(ANDROID OR EMSCRIPTEN)
    return()
endif()
set(QT_NO_PRIVATE_MODULE_WARNING ON)
find_package(Qt6 REQUIRED COMPONENTS GuiPrivate QuickPrivate)
qt_add_executable(atrament-gallery main.cpp)
target_link_libraries(atrament-gallery PRIVATE brulion_atrament_gallery Qt6::Quick)
# (--screenshot --renderer gpu: the standalone WebGPU renderer, where the build has it.)
if(TARGET brulion_atrament_webgpu)
    target_link_libraries(atrament-gallery PRIVATE brulion_atrament_webgpu)
    target_compile_definitions(atrament-gallery PRIVATE BRULION_GALLERY_WEBGPU)
endif()
file(GLOB _atrament_gallery_fonts CONFIGURE_DEPENDS ${PROJECT_SOURCE_DIR}/assets/fonts/ui/*.ttf)
qt_add_resources(atrament-gallery atrament_gallery_fonts
    PREFIX /atrament/fonts/ui
    BASE ${PROJECT_SOURCE_DIR}/assets/fonts/ui
    FILES ${_atrament_gallery_fonts}
    OPTIONS --no-compress)
qt_add_resources(atrament-gallery atrament_gallery_fallback_fonts
    PREFIX /atrament/fonts
    BASE ${PROJECT_SOURCE_DIR}/assets/fonts
    FILES ${PROJECT_SOURCE_DIR}/assets/fonts/BrulionEmoji.ttf ${PROJECT_SOURCE_DIR}/assets/fonts/BrulionMath.otf
    OPTIONS --no-compress)
brulion_set_warnings(atrament-gallery)
set_target_properties(atrament-gallery PROPERTIES QT_EXCLUDE_FROM_TRANSLATION ON)
