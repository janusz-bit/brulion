# A CMake toolchain for mingw-w64's GCC (x86_64-w64-mingw32-*, on PATH).
set(CMAKE_SYSTEM_NAME Windows)
set(CMAKE_SYSTEM_PROCESSOR x86_64)
set(CMAKE_C_COMPILER x86_64-w64-mingw32-gcc)
set(CMAKE_CXX_COMPILER x86_64-w64-mingw32-g++)
set(CMAKE_RC_COMPILER x86_64-w64-mingw32-windres)
set(CMAKE_FIND_ROOT_PATH_MODE_PROGRAM NEVER)
set(CMAKE_FIND_ROOT_PATH_MODE_LIBRARY ONLY)
set(CMAKE_FIND_ROOT_PATH_MODE_INCLUDE ONLY)
# Atrament alone, no Qt: an area that builds on Qt when there is one (qtloop) never finds the
# host's, which is Linux's.
set(CMAKE_DISABLE_FIND_PACKAGE_Qt6 ON)
# Tests run under Wine (ctest; scripts/atrament-win32-cross.sh gives it a display and a prefix).
set(CMAKE_CROSSCOMPILING_EMULATOR wine)
