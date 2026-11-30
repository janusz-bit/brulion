# The gallery's APK, its native part (docs/ATRAMENT.md "M4, step 2"): a CMake project of its own
# that Gradle's externalNativeBuild runs with the NDK — the vendored HarfBuzz and Atrament's
# Qt-free areas, no Qt and no Brulion core. libatramentgallery.so holds AtramentView's natives.
cmake_minimum_required(VERSION 3.22)
project(atrament_gallery LANGUAGES C CXX)
set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

get_filename_component(BRULION_ROOT ${CMAKE_CURRENT_SOURCE_DIR}/../../../.. ABSOLUTE)
# (Atrament's areas include src/atrament relative to the project's source directory: Brulion's.)
set(PROJECT_SOURCE_DIR ${BRULION_ROOT})
set(BRULION_WERROR ON)
include(${BRULION_ROOT}/cmake/BrulionWarnings.cmake)
add_subdirectory(${BRULION_ROOT}/3rdparty/harfbuzz harfbuzz)
add_subdirectory(${BRULION_ROOT}/src/atrament atrament)

add_library(atramentgallery SHARED galleryandroid.cpp)
target_link_libraries(atramentgallery PRIVATE brulion_atrament_android_ndk brulion_atrament_galleryview)
brulion_set_warning_flags(atramentgallery)
# Only JNI's entry points leave the library; the rest is garbage-collected.
target_link_options(atramentgallery PRIVATE -Wl,--gc-sections -Wl,--exclude-libs,ALL)
