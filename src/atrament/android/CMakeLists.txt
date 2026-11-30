# Atrament on Android without Qt (docs/ATRAMENT.md "M4, step 2"). The pure parts — the input
# method's InputConnection over an InputHandler, MotionEvents and KeyEvents as Atrament's events —
# are built everywhere, so the desktop's tests run them; the platform over the NDK (ALooper,
# AChoreographer, ANativeWindow) and its JNI only for Android.
brulion_add_atrament_module(android
    SOURCES androidinput.cpp androidinput.h imeconnection.cpp imeconnection.h
    DEPS ui)
