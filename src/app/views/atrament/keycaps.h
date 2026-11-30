// A shortcut's keys drawn as BKbd draws them: a key cap each ("Ctrl", "K") — its fill, a frame
// heavier at the bottom (a key cap's edge), the key in small medium words —, a few pixels apart, told to screen readers
// as the sequence
// ("Ctrl+K"). The settings' shortcut rows (settingsview.h) and the status bar's palette key
// (statusbar.h) draw them.
#pragma once

#include "ui/atrament.h"

#include <QString>

#include <vector>

namespace brulion::views::atr {

struct KeyCapLook {
    atrament::Color fill;
    atrament::Color frame;
    atrament::Color words;
    float height = 18;   // BKbd's (small: 16)
    float textSize = 11; // Theme.textXs (small: one less)
    float paddingX = 5;  // its key's sides, its frame's pixel in them as BKbd's (small: 4)
};

atrament::Div keyCaps(const std::vector<QString> &keys, const KeyCapLook &look);

} // namespace brulion::views::atr
