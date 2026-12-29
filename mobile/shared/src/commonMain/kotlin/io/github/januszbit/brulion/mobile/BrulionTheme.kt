package io.github.januszbit.brulion.mobile

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlin.math.max
import kotlin.math.min
import kotlin.math.pow

@Immutable
data class BrulionFontFamilies(
    val ui: FontFamily,
    val reading: FontFamily,
    val mono: FontFamily,
)

expect fun loadBrulionFontFamilies(): BrulionFontFamilies

/**
 * Normative Nocny 2 (dark) and Papier 2 (light) color roles matching `DESIGN.md`
 * and `blood/native-clients/kotlin/BrulionDesignTokens.kt`.
 */
@Immutable
data class BrulionPalette(
    val dark: Boolean,
    val ground: Color,
    val layer0: Color,
    val layer1: Color,
    val layer2: Color,
    val layer3: Color,
    val layer4: Color,
    val border: Color,
    val borderSubtle: Color,
    val borderStrong: Color,
    val ink: Color,
    val inkMuted: Color,
    val inkFaint: Color,
    val coral: Color,
    val coralText: Color,
    val onCoral: Color,
    val coralTint: Color,
    val amber: Color,
    val amberTint: Color,
    val crimson: Color,
    val crimsonText: Color,
    val crimsonTint: Color,
    val violet: Color,
    val violetTint: Color,
    val linkBlue: Color,
    val green: Color,
    val greenTint: Color,
    val focusBlue: Color,
    val scrimModal: Color,
    val scrimDrawer: Color,
)

object BrulionMobileMetrics {
    val PhoneMaxExclusive = 600.dp
    val PhoneLandscapeHeightMaxExclusive = 500.dp
    val TabletMaxExclusive = 900.dp
    val AppBarHeight = 56.dp
    val NavPillHeight = 60.dp
    val NavPillMargin = 12.dp
    val MinTouchTarget = 44.dp
    val ComfortableTouchTarget = 48.dp
    val RailWidth = 188.dp
    val TreeWidth = 248.dp
    val TreeWidthCompact = 220.dp
    val RadiusSm = 7.dp
    val RadiusMd = 10.dp
    val RadiusLg = 14.dp
    val RadiusXl = 22.dp
    val RadiusSheet = 28.dp
}

/**
 * Responsive shell classifier matching `.claude/rules/design.md` and `mobile-qa`:
 * phones stay in [PhoneShell] in BOTH portrait (`< 600 dp` wide) AND landscape (`< 500 dp` tall)
 * so landscape phones never collapse into a cramped 3-pane tablet shell.
 */
object BrulionLayoutClassifier {
    fun usesPhoneShell(maxWidth: Dp, maxHeight: Dp): Boolean =
        maxWidth < BrulionMobileMetrics.PhoneMaxExclusive ||
            maxHeight < BrulionMobileMetrics.PhoneLandscapeHeightMaxExclusive
}

/** WCAG 2.1 contrast calculator & palette compliance verifier (`>= 4.5:1` AA normal text). */
object BrulionContrast {
    private fun linearizeChannel(v: Float): Double {
        val d = v.toDouble().coerceIn(0.0, 1.0)
        return if (d <= 0.03928) d / 12.92 else ((d + 0.055) / 1.055).pow(2.4)
    }

    fun relativeLuminance(c: Color): Double =
        0.2126 * linearizeChannel(c.red) +
            0.7152 * linearizeChannel(c.green) +
            0.0722 * linearizeChannel(c.blue)

    fun contrastRatio(fg: Color, bg: Color): Double {
        val opaqueFg = if (fg.alpha < 1f) fg.compositeOver(bg) else fg
        val l1 = relativeLuminance(opaqueFg)
        val l2 = relativeLuminance(bg)
        return (max(l1, l2) + 0.05) / (min(l1, l2) + 0.05)
    }

    fun verifyPaletteWcagAa(p: BrulionPalette): Boolean {
        val minAa = 4.5
        val pairs = listOf(
            p.ink to p.ground,
            p.ink to p.layer0,
            p.ink to p.layer1,
            p.ink to p.layer2,
            p.ink to p.layer3,
            p.ink to p.layer4,
            p.inkMuted to p.ground,
            p.inkMuted to p.layer0,
            p.inkMuted to p.layer1,
            p.inkMuted to p.layer2,
            p.inkMuted to p.layer3,
            p.inkFaint to p.ground,
            p.inkFaint to p.layer0,
            p.inkFaint to p.layer1,
            p.inkFaint to p.layer2,
            p.inkFaint to p.layer3,
            p.onCoral to p.coral,
            p.coralText to p.layer4,
            p.coralText to p.coralTint.compositeOver(p.layer1),
            p.amber to p.amberTint.compositeOver(p.ground),
            p.amber to p.amberTint.compositeOver(p.layer1),
            p.amber to p.amberTint.compositeOver(p.layer2),
            p.crimsonText to p.crimsonTint.compositeOver(p.ground),
            p.crimsonText to p.crimsonTint.compositeOver(p.layer2),
            p.crimsonText to p.crimsonTint.compositeOver(p.layer3),
            p.crimsonText to p.crimsonTint.compositeOver(p.layer4),
            p.violet to p.violetTint.compositeOver(p.ground),
            p.violet to p.violetTint.compositeOver(p.layer2),
            p.green to p.greenTint.compositeOver(p.ground),
            p.green to p.greenTint.compositeOver(p.layer0),
            p.green to p.greenTint.compositeOver(p.layer1),
            p.green to p.greenTint.compositeOver(p.layer2),
            p.linkBlue to p.layer2,
            p.linkBlue to p.layer3,
        )
        return pairs.all { (fg, bg) -> contrastRatio(fg, bg) >= minAa }
    }
}

val Nocny2Palette = BrulionPalette(
    dark = true,
    ground = Color(0xFF000000),
    layer0 = Color(0xFF08080A),
    layer1 = Color(0xFF0E0E11),
    layer2 = Color(0xFF141417),
    layer3 = Color(0xFF1C1C20),
    layer4 = Color(0xFF26262B),
    border = Color(0xFF26262B),
    borderSubtle = Color(0xFF1C1C20),
    borderStrong = Color(0xFF3A3A42),
    ink = Color(0xFFEDEDF0),
    inkMuted = Color(0xFFA9A9B1),
    inkFaint = Color(0xFF94949C),
    coral = Color(0xFFFF7A66),
    coralText = Color(0xFFFF8A78),
    onCoral = Color(0xFF1A0703),
    coralTint = Color(0x24FF7A66),
    amber = Color(0xFFF2B33D),
    amberTint = Color(0x24F2B33D),
    crimson = Color(0xFFFF5D7A),
    crimsonText = Color(0xFFFF7A92),
    crimsonTint = Color(0x29FF5D7A),
    violet = Color(0xFFB9A2FF),
    violetTint = Color(0x24B9A2FF),
    linkBlue = Color(0xFF86B7FF),
    green = Color(0xFF7FD1A8),
    greenTint = Color(0x247FD1A8),
    focusBlue = Color(0xFF9FC3E6),
    scrimModal = Color(0x99080A10),
    scrimDrawer = Color(0xB8000000),
)

val Papier2Palette = BrulionPalette(
    dark = false,
    ground = Color(0xFFFBFCFD),
    layer0 = Color(0xFFE9ECF0),
    layer1 = Color(0xFFF0F2F5),
    layer2 = Color(0xFFF0F2F5),
    layer3 = Color(0xFFFFFFFF),
    layer4 = Color(0xFFD8DDE4),
    border = Color(0xFFD8DDE4),
    borderSubtle = Color(0xFFE3E7EC),
    borderStrong = Color(0xFFC3C9D2),
    ink = Color(0xFF1F2430),
    inkMuted = Color(0xFF4C5361),
    inkFaint = Color(0xFF5B616E),
    coral = Color(0xFFB8461C),
    coralText = Color(0xFF9C3813),
    onCoral = Color(0xFFFFFFFF),
    coralTint = Color(0x1FB8461C),
    amber = Color(0xFF744800),
    amberTint = Color(0x24744800),
    crimson = Color(0xFFC01F43),
    crimsonText = Color(0xFFA81637),
    crimsonTint = Color(0x1CC01F43),
    violet = Color(0xFF5536BA),
    violetTint = Color(0x1A5536BA),
    linkBlue = Color(0xFF2A5FC0),
    green = Color(0xFF15633C),
    greenTint = Color(0x1A15633C),
    focusBlue = Color(0xFF2F6FD0),
    scrimModal = Color(0x8ACBCCD0),
    scrimDrawer = Color(0x991F2430),
)

val LocalBrulionPalette = staticCompositionLocalOf { Nocny2Palette }
val LocalBrulionFonts = staticCompositionLocalOf {
    BrulionFontFamilies(FontFamily.SansSerif, FontFamily.Serif, FontFamily.Monospace)
}

@Composable
fun BrulionMobileTheme(
    darkTheme: Boolean = true,
    content: @Composable () -> Unit,
) {
    val palette = if (darkTheme) Nocny2Palette else Papier2Palette
    val fonts = loadBrulionFontFamilies()

    val scheme = if (darkTheme) {
        darkColorScheme(
            primary = palette.coral,
            onPrimary = palette.onCoral,
            secondary = palette.violet,
            background = palette.ground,
            onBackground = palette.ink,
            surface = palette.layer1,
            onSurface = palette.ink,
            surfaceVariant = palette.layer2,
            onSurfaceVariant = palette.inkMuted,
            outline = palette.border,
            error = palette.crimson,
            onError = Color(0xFF1A0307),
        )
    } else {
        lightColorScheme(
            primary = palette.coral,
            onPrimary = palette.onCoral,
            secondary = palette.violet,
            background = palette.ground,
            onBackground = palette.ink,
            surface = palette.layer1,
            onSurface = palette.ink,
            surfaceVariant = palette.layer3,
            onSurfaceVariant = palette.inkMuted,
            outline = palette.border,
            error = palette.crimson,
            onError = Color.White,
        )
    }

    val typography = Typography(
        headlineMedium = TextStyle(
            fontFamily = fonts.reading,
            fontWeight = FontWeight.Bold,
            fontSize = 26.sp,
            lineHeight = 32.sp,
            letterSpacing = (-0.25).sp,
        ),
        headlineSmall = TextStyle(
            fontFamily = fonts.ui,
            fontWeight = FontWeight.SemiBold,
            fontSize = 21.sp,
            lineHeight = 26.sp,
            letterSpacing = (-0.2).sp,
        ),
        titleLarge = TextStyle(
            fontFamily = fonts.ui,
            fontWeight = FontWeight.SemiBold,
            fontSize = 18.sp,
            lineHeight = 23.sp,
        ),
        titleMedium = TextStyle(
            fontFamily = fonts.ui,
            fontWeight = FontWeight.SemiBold,
            fontSize = 16.sp,
            lineHeight = 21.sp,
        ),
        bodyLarge = TextStyle(
            fontFamily = fonts.reading,
            fontWeight = FontWeight.Normal,
            fontSize = 17.sp,
            lineHeight = 27.sp,
        ),
        bodyMedium = TextStyle(
            fontFamily = fonts.ui,
            fontWeight = FontWeight.Normal,
            fontSize = 15.sp,
            lineHeight = 22.sp,
        ),
        labelLarge = TextStyle(
            fontFamily = fonts.ui,
            fontWeight = FontWeight.Medium,
            fontSize = 14.sp,
            lineHeight = 19.sp,
        ),
        labelMedium = TextStyle(
            fontFamily = fonts.ui,
            fontWeight = FontWeight.Medium,
            fontSize = 13.sp,
            lineHeight = 17.sp,
        ),
        labelSmall = TextStyle(
            fontFamily = fonts.mono,
            fontWeight = FontWeight.Normal,
            fontSize = 12.sp,
            lineHeight = 16.sp,
            fontFeatureSettings = "tnum",
        ),
    )

    CompositionLocalProvider(
        LocalBrulionPalette provides palette,
        LocalBrulionFonts provides fonts,
    ) {
        MaterialTheme(
            colorScheme = scheme,
            typography = typography,
            content = content,
        )
    }
}
