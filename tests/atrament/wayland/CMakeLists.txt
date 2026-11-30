# Atrament on Wayland without Qt (src/atrament/wayland): keysyms, buttons, wheels and shm pixels
# without a compositor; a window on a headless weston where `weston` is on PATH (skipped without).
brulion_add_test(tst_atrament_wayland SOURCES tst_atrament_wayland.cpp LIBS brulion_atrament_wayland)
target_compile_definitions(tst_atrament_wayland PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
# (The gallery with no Qt, run on the headless weston: atrament-gallery-wayland.)
if(TARGET atrament-gallery-wayland)
    add_dependencies(tst_atrament_wayland atrament-gallery-wayland)
    target_compile_definitions(tst_atrament_wayland PRIVATE ATRAMENT_GALLERY_WAYLAND="$<TARGET_FILE:atrament-gallery-wayland>")
endif()
# (The window presenting through the WebGPU renderer, where the build has it.)
if(TARGET brulion_atrament_webgpu)
    target_compile_definitions(tst_atrament_wayland PRIVATE ATRAMENT_WAYLAND_WEBGPU)
endif()
