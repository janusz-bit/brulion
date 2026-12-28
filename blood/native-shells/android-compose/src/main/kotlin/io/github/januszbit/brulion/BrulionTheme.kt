package io.github.januszbit.brulion

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp

/**
 * All 21 canonical Brulion `DestinationKind` views shared across every native shell.
 */
enum class BrulionDestination(val key: String, val label: String) {
    Journal("journal", "Journal"),
    Calendar("calendar", "Calendar"),
    Tasks("tasks", "Tasks"),
    Flashcards("flashcards", "Flashcards"),
    Habits("habits", "Habits"),
    Gym("gym", "Gym"),
    Canvas("canvas", "Canvas"),
    Bases("bases", "Bases"),
    AllPages("allPages", "All pages"),
    Tags("tags", "Tags"),
    Graph("graph", "Graph"),
    Search("search", "Search"),
    Attachments("attachments", "Attachments"),
    Agents("agents", "Agents"),
    Projects("projects", "Projects"),
    Extensions("extensions", "Extensions"),
    Extension("extension", "Extension"),
    Settings("settings", "Settings"),
    Page("page", "Note"),
    Pdf("pdf", "PDF"),
    WebViewer("webViewer", "Web viewer"),
}

/**
 * All 6 canonical auxiliary views/dialogs shared across every native shell.
 */
enum class BrulionAuxiliaryView(val key: String, val label: String) {
    StartView("StartView", "Start"),
    IntroView("IntroView", "Introduction"),
    DrawingBoard("DrawingBoard", "Drawing board"),
    ScanView("ScanView", "Scan"),
    BackupsView("BackupsView", "Backups"),
    LogsView("LogsView", "Logs"),
}

/**
 * All 20 canonical `SettingsSectionId` sections shared across every native shell.
 */
enum class BrulionSettingsSection(val key: String, val label: String) {
    Appearance("appearance", "Appearance"),
    Editor("editor", "Editor"),
    Layout("layout", "Layout"),
    Shortcuts("shortcuts", "Shortcuts"),
    Language("language", "Language"),
    Vault("vault", "Vault"),
    Sync("sync", "Sync"),
    Ai("ai", "AI"),
    Media("media", "Media"),
    Security("security", "Security"),
    Reminders("reminders", "Reminders"),
    Backups("backups", "Backups"),
    System("system", "System"),
    About("about", "About"),
    Integrations("integrations", "Integrations"),
    Automation("automation", "Automation"),
    Io("io", "Import & export"),
    Publish("publish", "Publish"),
    Extensions("extensions", "Extensions"),
    Android("android", "Android"),
}

/**
 * Normative Nocny 2 (dark) and Papier 2 (light) Material 3 design tokens matching
 * `contracts/design-tokens.v1.json` and `DESIGN.md`.
 */
object BrulionTokens {
    // Nocny 2 (dark)
    val Nocny2Bg = Color(0xFF000000)
    val Nocny2BgRail = Color(0xFF08080A)
    val Nocny2BgPane = Color(0xFF0E0E11)
    val Nocny2BgSunken = Color(0xFF141417)
    val Nocny2BgElevated = Color(0xFF1C1C20)
    val Nocny2Border = Color(0xFF26262B)
    val Nocny2Fg = Color(0xFFEDEDF0)
    val Nocny2FgMuted = Color(0xFFA9A9B1)
    val Nocny2Accent = Color(0xFFFF7A66)
    val Nocny2AccentOn = Color(0xFF1A0703)
    val Nocny2Agent = Color(0xFFB9A2FF)
    val Nocny2Danger = Color(0xFFFF5D7A)
    val Nocny2Warning = Color(0xFFF2B33D)
    val Nocny2Success = Color(0xFF7FD1A8)

    // Papier 2 (light)
    val Papier2Bg = Color(0xFFFBFCFD)
    val Papier2BgRail = Color(0xFFE9ECF0)
    val Papier2BgPane = Color(0xFFF0F2F5)
    val Papier2BgElevated = Color(0xFFFFFFFF)
    val Papier2Border = Color(0xFFD8DDE4)
    val Papier2Fg = Color(0xFF1F2430)
    val Papier2FgMuted = Color(0xFF4C5361)
    val Papier2Accent = Color(0xFFB8461C)
    val Papier2AccentOn = Color(0xFFFFFFFF)
    val Papier2Agent = Color(0xFF5F3FC9)
    val Papier2Danger = Color(0xFFC01F43)
    val Papier2Warning = Color(0xFF7D5000)
    val Papier2Success = Color(0xFF1B7046)

    // Responsive breakpoints & WCAG/Material touch target guarantees (>= 44.dp minimum, 48.dp comfortable)
    val PhoneMaxExclusive = 600.dp
    val PhoneLandscapeHeightMaxExclusive = 500.dp
    val TabletMaxExclusive = 900.dp
    val MinTouchTarget = 44.dp
    val ComfortableTouchTarget = 48.dp
    val RailWidth = 56.dp
    val TreeWidth = 248.dp
}

private val Nocny2ColorScheme = darkColorScheme(
    primary = BrulionTokens.Nocny2Accent,
    onPrimary = BrulionTokens.Nocny2AccentOn,
    secondary = BrulionTokens.Nocny2Agent,
    background = BrulionTokens.Nocny2Bg,
    onBackground = BrulionTokens.Nocny2Fg,
    surface = BrulionTokens.Nocny2BgPane,
    onSurface = BrulionTokens.Nocny2Fg,
    surfaceVariant = BrulionTokens.Nocny2BgElevated,
    onSurfaceVariant = BrulionTokens.Nocny2FgMuted,
    outline = BrulionTokens.Nocny2Border,
    error = BrulionTokens.Nocny2Danger,
)

private val Papier2ColorScheme = lightColorScheme(
    primary = BrulionTokens.Papier2Accent,
    onPrimary = BrulionTokens.Papier2AccentOn,
    secondary = BrulionTokens.Papier2Agent,
    background = BrulionTokens.Papier2Bg,
    onBackground = BrulionTokens.Papier2Fg,
    surface = BrulionTokens.Papier2BgPane,
    onSurface = BrulionTokens.Papier2Fg,
    surfaceVariant = BrulionTokens.Papier2BgElevated,
    onSurfaceVariant = BrulionTokens.Papier2FgMuted,
    outline = BrulionTokens.Papier2Border,
    error = BrulionTokens.Papier2Danger,
)

@Composable
fun BrulionTheme(
    darkTheme: Boolean = true,
    content: @Composable () -> Unit,
) {
    MaterialTheme(
        colorScheme = if (darkTheme) Nocny2ColorScheme else Papier2ColorScheme,
        content = content,
    )
}
