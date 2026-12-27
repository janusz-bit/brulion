package io.github.januszbit.brulion.mobile

import androidx.compose.ui.text.font.FontFamily

actual fun loadBrulionFontFamilies(): BrulionFontFamilies =
    BrulionFontFamilies(
        ui = FontFamily.SansSerif,
        reading = FontFamily.Serif,
        mono = FontFamily.Monospace,
    )
