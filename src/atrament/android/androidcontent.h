#pragma once
// What an AtramentView shows: defined by the program the platform is linked into (the gallery's
// APK: apk/galleryandroid.cpp). jni.cpp calls it when a view starts, on the main thread.
#include "ui/atrament.h"

#include <memory>

struct AAssetManager;

namespace brulion::atrament::droid {

// The program's App over the view's platform (its fonts from the APK's assets, say).
std::unique_ptr<App> makeAndroidApp(std::shared_ptr<Platform> platform, AAssetManager *assets);
// Opens the program's root view in the view's window.
Window &openAndroidContent(App &app, PlatformWindow &window);

} // namespace brulion::atrament::droid
