# Atrament on Win32 without Qt (docs/ATRAMENT.md "M4, Win32"): windows drawn by the CPU renderer
# into a DIB, the mouse and the keyboard from the window's messages, the loop's tasks and timers,
# the clipboard, per-monitor DPI. Windows only (MSVC in CI; mingw-w64 in the cross build,
# scripts/atrament-win32-cross.sh).
if(NOT WIN32)
    return()
endif()
brulion_add_atrament_module(win32
    SOURCES win32accessibility.cpp win32accessibility.h win32dragdrop.cpp win32dragdrop.h win32input.cpp win32input.h win32platform.cpp win32system.cpp win32tsf.cpp
            win32tsf.h
            win32platform.h win32system.h win32window_p.h
    DEPS ui raster gpupresent
    LIBS user32 gdi32 imm32 dwmapi advapi32 uiautomationcore ole32 oleaut32 uuid shell32 shlwapi windowscodecs)
# (The Windows headers: no min / max macros, no rarely used parts, Unicode, Windows 10 — Qt 6's too.)
target_compile_definitions(brulion_atrament_win32 PUBLIC NOMINMAX WIN32_LEAN_AND_MEAN UNICODE _UNICODE _WIN32_WINNT=0x0A00)
