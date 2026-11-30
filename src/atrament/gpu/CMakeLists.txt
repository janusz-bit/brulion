# The GPU side of Atrament (docs/ATRAMENT.md "The GPU renderer"): a Scene as instanced batches
# (GpuFrameBuilder, shared by every GPU renderer — the Qt host's QRhi one and the standalone
# WebGPU one). No Qt (D2).
brulion_add_atrament_module(gpu
    SOURCES gpuframe.cpp gpuframe.h environment.h gpulog.h
    DEPS scene)

# The standalone WebGPU renderer (webgpurenderer.h), wherever a webgpu.h implementation is:
# Emscripten's emdawnwebgpu port in the browser; natively wgpu-native (the dev shell's, nixpkgs'
# wgpu-native) or Dawn (libwebgpu_dawn), found as BRULION_WEBGPU_INCLUDE_DIR and
# BRULION_WEBGPU_LIBRARY. None: no renderer (the platforms draw with the CPU renderer).
# (In the browser behind BRULION_ATRAMENT_WEBGPU_WEB until the web platform uses it: the
# emdawnwebgpu port fetches Dawn's browser bindings when first built.)
option(BRULION_ATRAMENT_WEBGPU_WEB "Build Atrament's WebGPU renderer in the browser build (emdawnwebgpu)" OFF)
if(EMSCRIPTEN)
    set(_webgpu_found ${BRULION_ATRAMENT_WEBGPU_WEB})
else()
    find_path(BRULION_WEBGPU_INCLUDE_DIR webgpu/webgpu.h)
    find_library(BRULION_WEBGPU_LIBRARY NAMES wgpu_native webgpu_dawn)
    set(_webgpu_found OFF)
    if(BRULION_WEBGPU_INCLUDE_DIR AND BRULION_WEBGPU_LIBRARY)
        set(_webgpu_found ON)
    endif()
endif()
# The WebGL2 renderer (webgl2renderer.h): in the browser's GPU build, the browsers without WebGPU
# (the GPU presenter falls back to it); natively wherever EGL and GLES 3 are (Linux: its test on
# Mesa, tests/atrament/gpu/tst_atrament_webgl2).
set(_glsl ${CMAKE_CURRENT_SOURCE_DIR}/shaders/atrament.glsl)
set(_glsl_cpp ${CMAKE_CURRENT_BINARY_DIR}/atramentglsl.cpp)
set(_webgl2_libs "")
set(_webgl2_found OFF)
if(EMSCRIPTEN)
    set(_webgl2_found ${BRULION_ATRAMENT_WEBGPU_WEB})
elseif(UNIX AND NOT APPLE AND NOT ANDROID)
    find_package(PkgConfig QUIET)
    if(PkgConfig_FOUND)
        pkg_check_modules(ATRAMENT_GLES3 QUIET IMPORTED_TARGET glesv2 egl)
    endif()
    if(ATRAMENT_GLES3_FOUND)
        set(_webgl2_found ON)
        set(_webgl2_libs PkgConfig::ATRAMENT_GLES3)
    endif()
endif()
if(_webgl2_found)
    add_custom_command(OUTPUT ${_glsl_cpp}
        COMMAND ${CMAKE_COMMAND} -DIN=${_glsl} -DOUT=${_glsl_cpp} -DNAME=kAtramentGlsl
                -P ${CMAKE_CURRENT_SOURCE_DIR}/embedwgsl.cmake
        DEPENDS ${_glsl} ${CMAKE_CURRENT_SOURCE_DIR}/embedwgsl.cmake VERBATIM)
    brulion_add_atrament_module(webgl2
        SOURCES webgl2renderer.cpp webgl2renderer.h pagesync.h shaders/atrament.glsl ${_glsl_cpp}
        DEPS gpu LIBS ${_webgl2_libs})
    if(EMSCRIPTEN)
        target_link_options(brulion_atrament_webgl2 PUBLIC -sMIN_WEBGL_VERSION=2 -sMAX_WEBGL_VERSION=2)
    endif()
endif()

# The platforms' hook (gpupresenter.h): always built; with the WebGPU renderer where it is.
brulion_add_atrament_module(gpupresent
    SOURCES gpupresenter.cpp gpupresenter.h unavailablememory.cpp unavailablememory.h
    DEPS scene)
if(NOT _webgpu_found)
    message(STATUS "Atrament: no webgpu.h implementation (wgpu-native or Dawn): no standalone GPU renderer")
    return()
endif()
# The shaders compiled in: atrament.wgsl as a string.
set(_wgsl ${CMAKE_CURRENT_SOURCE_DIR}/shaders/atrament.wgsl)
set(_wgsl_cpp ${CMAKE_CURRENT_BINARY_DIR}/atramentwgsl.cpp)
add_custom_command(OUTPUT ${_wgsl_cpp}
    COMMAND ${CMAKE_COMMAND} -DIN=${_wgsl} -DOUT=${_wgsl_cpp} -P ${CMAKE_CURRENT_SOURCE_DIR}/embedwgsl.cmake
    DEPENDS ${_wgsl} ${CMAKE_CURRENT_SOURCE_DIR}/embedwgsl.cmake VERBATIM)
brulion_add_atrament_module(webgpu
    SOURCES webgpurenderer.cpp webgpurenderer.h shaders/atrament.wgsl ${_wgsl_cpp}
    DEPS gpu)
if(EMSCRIPTEN)
    target_compile_options(brulion_atrament_webgpu PUBLIC --use-port=emdawnwebgpu)
    target_link_options(brulion_atrament_webgpu PUBLIC --use-port=emdawnwebgpu)
else()
    target_include_directories(brulion_atrament_webgpu SYSTEM PUBLIC ${BRULION_WEBGPU_INCLUDE_DIR})
    target_link_libraries(brulion_atrament_webgpu PUBLIC ${BRULION_WEBGPU_LIBRARY})
    if(ANDROID)
        # (gpu/gpulog.h: logcat)
        target_link_libraries(brulion_atrament_webgpu PUBLIC log)
        # wgpu-native's OpenGL ES backend (scripts/wgpu-native-android.sh with
        # BRULION_WGPU_BACKENDS=vulkan,gles) sizes the window's buffers: ANativeWindow_* of libandroid.
        target_link_libraries(brulion_atrament_webgpu PUBLIC android)
    endif()
    # wgpu-native and Dawn open the Vulkan loader with dlopen("libvulkan.so.1"), which searches
    # their own RUNPATH (not the program's): a program that links the loader itself (always, not
    # as needed) has it loaded already, found by its name wherever it lives (Nix's store).
    if(UNIX AND NOT APPLE AND NOT ANDROID)
        find_library(BRULION_VULKAN_LOADER NAMES vulkan)
        if(BRULION_VULKAN_LOADER)
            target_link_libraries(brulion_atrament_webgpu PUBLIC
                "-Wl,--push-state,--no-as-needed" ${BRULION_VULKAN_LOADER} "-Wl,--pop-state")
        endif()
    endif()
endif()
target_link_libraries(brulion_atrament_gpupresent PRIVATE brulion_atrament_webgpu)
target_compile_definitions(brulion_atrament_gpupresent PRIVATE ATRAMENT_HAS_WEBGPU)
# In the browser, WebGL2 where WebGPU is not (or ?renderer=webgl2).
if(EMSCRIPTEN AND TARGET brulion_atrament_webgl2)
    target_link_libraries(brulion_atrament_gpupresent PRIVATE brulion_atrament_webgl2)
    target_compile_definitions(brulion_atrament_gpupresent PRIVATE ATRAMENT_HAS_WEBGL2)
endif()
# The renderer against the CPU renderer on this machine's adapter, without Qt (the platforms' own
# builds: CI's Win32 runner with WARP, Android, the Nix sandbox).
add_executable(atrament-gpu-check gpucheck.cpp)
target_link_libraries(atrament-gpu-check PRIVATE brulion_atrament_webgpu brulion_atrament_raster)
set_target_properties(atrament-gpu-check PROPERTIES AUTOMOC OFF AUTOUIC OFF AUTORCC OFF)
brulion_set_warning_flags(atrament-gpu-check)
