package io.github.januszbit.brulion.mobile.app

import android.app.Activity
import android.app.AlarmManager
import android.content.Context
import android.os.Build
import android.view.Window
import android.view.WindowManager
import org.json.JSONObject
import java.util.Locale

/**
 * Native Android platform service bridge adapted from `src-tauri/plugins/brulion-android`
 * (`AlarmScheduler`, `Reminder`, `AppLanguage`, `WidgetSnapshot`, `AppLock`) without coupling
 * to Tauri's WebView plugin runtime (`src-tauri/` stays untouched until full parity).
 */
class AndroidPlatformServices(private val appContext: Context) {

    data class CapabilitySnapshot(
        val canScheduleExactAlarms: Boolean,
        val normalizedLanguage: String,
        val sdkInt: Int,
    )

    fun capabilities(): CapabilitySnapshot = CapabilitySnapshot(
        canScheduleExactAlarms = canScheduleExactAlarms(),
        normalizedLanguage = readStoredLanguage() ?: normalizeLanguage(Locale.getDefault().language) ?: "en",
        sdkInt = Build.VERSION.SDK_INT,
    )

    fun canScheduleExactAlarms(): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) return true
        val am = appContext.getSystemService(Context.ALARM_SERVICE) as? AlarmManager ?: return false
        return am.canScheduleExactAlarms()
    }

    fun applyWindowSecurity(window: Window, locked: Boolean) {
        if (locked) {
            window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        } else {
            window.clearFlags(WindowManager.LayoutParams.FLAG_SECURE)
        }
    }

    /** Applies both `FLAG_SECURE` and Android 13+ recents screenshot hiding consistently. */
    fun applyActivityPrivacy(activity: Activity, locked: Boolean) {
        applyWindowSecurity(activity.window, locked = locked)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            activity.setRecentsScreenshotEnabled(!locked)
        }
    }

    fun readStoredLanguage(): String? {
        val prefs = appContext.getSharedPreferences(LANG_PREFS, Context.MODE_PRIVATE)
        return normalizeLanguage(prefs.getString(KEY_LANGUAGE, null))
    }

    fun rememberLanguage(raw: String?): Boolean {
        val norm = normalizeLanguage(raw) ?: return false
        val prefs = appContext.getSharedPreferences(LANG_PREFS, Context.MODE_PRIVATE)
        if (prefs.getString(KEY_LANGUAGE, null) == norm) return false
        prefs.edit().putString(KEY_LANGUAGE, norm).apply()
        return true
    }

    companion object {
        private const val LANG_PREFS = "io.github.januszbit.brulion.android.language"
        private const val KEY_LANGUAGE = "language"
        private val SUPPORTED_LANGUAGES = setOf("en", "pl", "de")

        /** Matches `AppLanguage.normalize` from `src-tauri/plugins/brulion-android`. */
        fun normalizeLanguage(raw: String?): String? {
            val tag = raw?.trim()?.lowercase(Locale.ROOT) ?: return null
            val primary = tag.split('-', '_').firstOrNull().orEmpty()
            if (primary.isEmpty() || tag.endsWith('-') || tag.endsWith('_')) return null
            return primary.takeIf { it in SUPPORTED_LANGUAGES }
        }

        /**
         * Pure reminder planning rule adapted from `AlarmSetPlan` in
         * `src-tauri/plugins/brulion-android/.../AlarmScheduler.kt`.
         */
        fun filterUpcomingReminders(reminders: List<NativeReminder>, nowEpochMs: Long): List<NativeReminder> =
            reminders
                .filter { it.atEpochMs > nowEpochMs }
                .sortedWith(compareBy<NativeReminder> { it.atEpochMs }.thenBy { it.id })
                .take(MAX_ALARMS)

        fun redactForLock(reminders: List<NativeReminder>, appLocked: Boolean): List<NativeReminder> =
            if (!appLocked) {
                reminders
            } else {
                reminders.map { it.copy(title = "Locked", path = "", redacted = true) }
            }

        const val MAX_ALARMS = 64
    }
}

/** Native reminder record compatible with `brulion-android`'s `Reminder` JSON schema. */
data class NativeReminder(
    val id: Int,
    val title: String,
    val atEpochMs: Long,
    val alarm: Boolean,
    val path: String,
    val line: Int,
    val redacted: Boolean = false,
) {
    fun toJson(): JSONObject = JSONObject()
        .put("id", id)
        .put("title", if (redacted) "Locked" else title)
        .put("at", atEpochMs)
        .put("alarm", alarm)
        .put("path", if (redacted) "" else path)
        .put("line", line)
        .put("redacted", redacted)
}
