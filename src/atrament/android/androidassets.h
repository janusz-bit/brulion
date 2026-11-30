#pragma once
// The APK's assets for a program (androidprogram.h): its fonts.
#include "ui/atrament.h"

#include <string>

struct AAssetManager;

namespace brulion::atrament::droid {

// Every .ttf / .otf directly in the assets' `dir` ("fonts/ui"), added to `fonts`.
void addFontsFromAssets(FontCollection &fonts, AAssetManager *assets, const std::string &dir);

} // namespace brulion::atrament::droid
