package io.github.januszbit.brulion.mobile

import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.platform.Font
import java.io.File

private var cachedDesktopFonts: BrulionFontFamilies? = null

actual fun loadBrulionFontFamilies(): BrulionFontFamilies {
    cachedDesktopFonts?.let { return it }
    val dirPath = System.getProperty("brulion.fonts.dir")
        ?: listOf(
            "../assets/fonts/ui",
            "assets/fonts/ui",
        ).firstOrNull { File(it).isDirectory }
    val dir = dirPath?.let { File(it) }
    val loaded = if (dir != null && dir.isDirectory) {
        val interReg = File(dir, "BrulionInter-Regular.ttf")
        val interMed = File(dir, "BrulionInter-Medium.ttf")
        val interSemi = File(dir, "BrulionInter-SemiBold.ttf")
        val interBold = File(dir, "BrulionInter-Bold.ttf")
        val litReg = File(dir, "BrulionLiterata-Regular.ttf")
        val litBold = File(dir, "BrulionLiterata-Bold.ttf")
        val monoReg = File(dir, "BrulionJetBrainsMono-Regular.ttf")
        val monoBold = File(dir, "BrulionJetBrainsMono-Bold.ttf")

        val uiFamily = if (interReg.isFile) {
            FontFamily(
                listOfNotNull(
                    Font(interReg, FontWeight.Normal),
                    interMed.takeIf { it.isFile }?.let { Font(it, FontWeight.Medium) },
                    interSemi.takeIf { it.isFile }?.let { Font(it, FontWeight.SemiBold) },
                    interBold.takeIf { it.isFile }?.let { Font(it, FontWeight.Bold) },
                ),
            )
        } else {
            FontFamily.SansSerif
        }
        val readingFamily = if (litReg.isFile) {
            FontFamily(
                listOfNotNull(
                    Font(litReg, FontWeight.Normal),
                    litBold.takeIf { it.isFile }?.let { Font(it, FontWeight.Bold) },
                ),
            )
        } else {
            FontFamily.Serif
        }
        val monoFamily = if (monoReg.isFile) {
            FontFamily(
                listOfNotNull(
                    Font(monoReg, FontWeight.Normal),
                    monoBold.takeIf { it.isFile }?.let { Font(it, FontWeight.Bold) },
                ),
            )
        } else {
            FontFamily.Monospace
        }
        BrulionFontFamilies(ui = uiFamily, reading = readingFamily, mono = monoFamily)
    } else {
        BrulionFontFamilies(FontFamily.SansSerif, FontFamily.Serif, FontFamily.Monospace)
    }
    cachedDesktopFonts = loaded
    return loaded
}
