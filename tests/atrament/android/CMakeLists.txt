# Atrament's Android platform, its pure parts (src/atrament/android): the input method's
# InputConnection over a real TextInput, MotionEvents and KeyEvents — on the desktop.
brulion_add_test(tst_atrament_android SOURCES tst_atrament_android.cpp LIBS brulion_atrament_android)
target_compile_definitions(tst_atrament_android PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
