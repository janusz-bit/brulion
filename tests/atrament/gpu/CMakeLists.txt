# GpuFrameBuilder's batches (no GPU: everywhere, CI included).
brulion_add_test(tst_atrament_gpuframe SOURCES tst_atrament_gpuframe.cpp ../gpucases.h
    LIBS brulion_atrament_gpu brulion_atrament_raster Qt6::Gui)
target_include_directories(tst_atrament_gpuframe PRIVATE ${CMAKE_CURRENT_SOURCE_DIR}/..)
# The platforms' GPU hook (with or without the WebGPU renderer in the build).
brulion_add_test(tst_atrament_gpupresenter SOURCES tst_atrament_gpupresenter.cpp ../gpucases.h
    LIBS brulion_atrament_gpupresent brulion_atrament_raster Qt6::Gui)
target_include_directories(tst_atrament_gpupresenter PRIVATE ${CMAKE_CURRENT_SOURCE_DIR}/..)
if(TARGET brulion_atrament_webgpu)
    target_compile_definitions(tst_atrament_gpupresenter PRIVATE ATRAMENT_HAS_WEBGPU)
endif()
# The standalone WebGPU renderer against the CPU renderer (tests/atrament/gpucases.h's scenes),
# where Atrament has it (a webgpu.h implementation found: src/atrament/gpu/CMakeLists.txt).
if(TARGET brulion_atrament_webgpu)
    brulion_add_test(tst_atrament_gpu SOURCES tst_atrament_gpu.cpp framecases.h ../gpucases.h
        LIBS brulion_atrament_webgpu brulion_atrament_raster Qt6::Gui)
    target_include_directories(tst_atrament_gpu PRIVATE ${CMAKE_CURRENT_SOURCE_DIR}/..)
endif()
# The WebGL2 renderer (OpenGL ES 3.0) against the CPU renderer on a native GLES 3 context through
# EGL (Mesa's surfaceless platform), where Atrament has it (src/atrament/gpu/CMakeLists.txt).
if(TARGET brulion_atrament_webgl2 AND NOT EMSCRIPTEN)
    brulion_add_test(tst_atrament_webgl2 SOURCES tst_atrament_webgl2.cpp framecases.h ../gpucases.h
        LIBS brulion_atrament_webgl2 brulion_atrament_raster Qt6::Gui)
    target_include_directories(tst_atrament_webgl2 PRIVATE ${CMAKE_CURRENT_SOURCE_DIR}/..)
endif()
