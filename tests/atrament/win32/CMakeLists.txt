# Atrament on Win32 without Qt (src/atrament/win32): its own runner (check.h), no QtTest, so the
# same test runs under Wine in the cross build (scripts/atrament-win32-cross.sh) and in the
# Windows job.
add_executable(tst_atrament_win32 tst_atrament_win32.cpp check.h)
target_link_libraries(tst_atrament_win32 PRIVATE brulion_atrament_win32 imm32 uuid advapi32 windowscodecs ole32)
target_compile_definitions(tst_atrament_win32 PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
set_target_properties(tst_atrament_win32 PROPERTIES AUTOMOC OFF AUTOUIC OFF AUTORCC OFF)
brulion_set_warning_flags(tst_atrament_win32)
# (The gallery with no Qt, run by the test: atrament-gallery-win32.)
if(TARGET atrament-gallery-win32)
    add_dependencies(tst_atrament_win32 atrament-gallery-win32)
    target_compile_definitions(tst_atrament_win32 PRIVATE ATRAMENT_GALLERY_WIN32="$<TARGET_FILE:atrament-gallery-win32>")
endif()
add_test(NAME tst_atrament_win32 COMMAND tst_atrament_win32)
