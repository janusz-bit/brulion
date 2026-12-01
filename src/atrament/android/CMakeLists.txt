# Atrament on Android without Qt (docs/ATRAMENT.md "M4, step 2"). The pure parts — the input
# method's InputConnection over an InputHandler, MotionEvents and KeyEvents as Atrament's events —
# are built everywhere, so the desktop's tests run them; the platform over the NDK (ALooper,
# AChoreographer, ANativeWindow) and its JNI only for Android.
brulion_add_atrament_module(android
    SOURCES androidinput.cpp androidinput.h imeconnection.cpp imeconnection.h androidaccessibility.cpp androidaccessibility.h
            androidframe.cpp androidframe.h
    DEPS ui raster)

# (The platform implements qtloop/loophost.h, Qt-free, in androidlooper.h; brulion_atrament_qtloop
# itself is linked only by the app's entry, never by these libraries.)
if(NOT ANDROID)
    return()
endif()
# The platform over the NDK and AtramentView's natives: objects, so a program's shared library
# keeps every JNI entry point (a static library's unreferenced objects would be left out). The
# program defines what the view shows (androidprogram.h).
add_library(brulion_atrament_android_ndk OBJECT androidplatform.cpp androidplatform.h androidlooper.cpp androidlooper.h androidassets.cpp androidassets.h jni.cpp androidprogram.h)
# (The GPU renderer through gpu/'s GpuPresenter, always built: it draws only when the build has
# WebGPU and debug.atrament.renderer=gpu asks for it, else the CPU renderer draws.)
target_link_libraries(brulion_atrament_android_ndk PUBLIC brulion_atrament_android brulion_atrament_gpupresent android jnigraphics log)
set_target_properties(brulion_atrament_android_ndk PROPERTIES AUTOMOC OFF AUTOUIC OFF AUTORCC OFF
    POSITION_INDEPENDENT_CODE ON)
brulion_set_warning_flags(brulion_atrament_android_ndk)
