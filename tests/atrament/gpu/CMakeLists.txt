# The standalone WebGPU renderer against the CPU renderer (tests/atrament/gpucases.h's scenes),
# where Atrament has it (a webgpu.h implementation found: src/atrament/gpu/CMakeLists.txt).
if(TARGET brulion_atrament_webgpu)
    brulion_add_test(tst_atrament_gpu SOURCES tst_atrament_gpu.cpp ../gpucases.h
        LIBS brulion_atrament_webgpu brulion_atrament_raster Qt6::Gui)
    target_include_directories(tst_atrament_gpu PRIVATE ${CMAKE_CURRENT_SOURCE_DIR}/..)
endif()
