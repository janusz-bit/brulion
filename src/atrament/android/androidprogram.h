#pragma once
// What an AtramentView shows: the program the platform is linked into defines it (the gallery's
// APK: apk/galleryandroid.cpp; Brulion: src/app/entry/android). jni.cpp opens it when a view starts,
// on the main thread, and drops it when the view ends (before the view's window).
#include "ui/atrament.h"

#include <memory>
#include <string>

struct AAssetManager;

namespace brulion::atrament::droid {

// What the view's start gives the program.
struct AndroidStart {
    AAssetManager *assets = nullptr; // the APK's assets (fonts)
    std::string filesDir;            // the app's private files (Context.getFilesDir)
    std::string locale;              // BCP 47 (Locale.getDefault)
    // What saveState() gave before Android ended the process in the background
    // (onSaveInstanceState), else empty.
    std::string savedState;
};

class AndroidProgram {
public:
    virtual ~AndroidProgram() = default;
    // Its root's window (null: nothing shown — the program could not start).
    virtual Window *window() const = 0;
    // Its state as text, for onSaveInstanceState.
    virtual std::string saveState() const = 0;
};

// The program over the view's platform, opened in the view's window.
std::unique_ptr<AndroidProgram> openAndroidProgram(std::shared_ptr<Platform> platform, PlatformWindow &window,
                                                   const AndroidStart &start);

} // namespace brulion::atrament::droid
