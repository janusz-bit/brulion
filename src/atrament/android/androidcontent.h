#pragma once
// What an AtramentView shows: defined by the program the platform is linked into (the gallery's
// APK: apk/galleryandroid.cpp). jni.cpp calls it when a view starts, on the main thread.
#include "ui/atrament.h"

#include <functional>
#include <memory>
#include <string>
#include <string_view>

struct AAssetManager;

namespace brulion::atrament::droid {

// The program's App over the view's platform (its fonts from the APK's assets, say).
std::unique_ptr<App> makeAndroidApp(std::shared_ptr<Platform> platform, AAssetManager *assets);
// The program's root view in the view's window, and what it wants back when Android starts it again
// after its process was ended in the background (onSaveInstanceState): its state as text, handed
// to openAndroidContent as `savedState` (empty the first time).
struct AndroidContent {
    Window *window = nullptr;
    std::function<std::string()> saveState;
};
AndroidContent openAndroidContent(App &app, PlatformWindow &window, std::string_view savedState);

} // namespace brulion::atrament::droid
