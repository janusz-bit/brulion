package io.github.januszbit.brulion.mobile.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class AndroidPlatformServicesTest {
    @Test
    fun normalizeLanguageMatchesBrulionAndroidRules() {
        assertEquals("pl", AndroidPlatformServices.normalizeLanguage("pl-PL"))
        assertEquals("de", AndroidPlatformServices.normalizeLanguage(" DE_AT "))
        assertEquals("en", AndroidPlatformServices.normalizeLanguage("en"))
        assertNull(AndroidPlatformServices.normalizeLanguage("fr"))
        assertNull(AndroidPlatformServices.normalizeLanguage("pl-"))
        assertNull(AndroidPlatformServices.normalizeLanguage(null))
    }

    @Test
    fun filterUpcomingRemindersKeepsOnlyFutureSortedAndCapped() {
        val now = 1_766_840_000_000L
        val items = listOf(
            NativeReminder(id = 3, title = "Past", atEpochMs = now - 10_000L, alarm = false, path = "a.md", line = 1),
            NativeReminder(id = 2, title = "Later", atEpochMs = now + 60_000L, alarm = true, path = "b.md", line = 2),
            NativeReminder(id = 1, title = "Soon", atEpochMs = now + 10_000L, alarm = false, path = "c.md", line = 3),
        )
        val planned = AndroidPlatformServices.filterUpcomingReminders(items, now)
        assertEquals(2, planned.size)
        assertEquals(1, planned[0].id)
        assertEquals(2, planned[1].id)
        assertEquals("Soon", planned[0].toJson().getString("title"))
    }

    @Test
    fun redactForLockHidesReminderTitleAndPathWhenLocked() {
        val raw = listOf(
            NativeReminder(id = 7, title = "Spotkanie w Łodzi", atEpochMs = 1_800_000_000_000L, alarm = true, path = "Notes/Secret.md", line = 2),
        )
        val unlocked = AndroidPlatformServices.redactForLock(raw, appLocked = false)
        assertEquals("Spotkanie w Łodzi", unlocked[0].toJson().getString("title"))
        assertEquals("Notes/Secret.md", unlocked[0].toJson().getString("path"))
        assertEquals(false, unlocked[0].toJson().getBoolean("redacted"))

        val locked = AndroidPlatformServices.redactForLock(raw, appLocked = true)
        assertEquals("Locked", locked[0].toJson().getString("title"))
        assertEquals("", locked[0].toJson().getString("path"))
        assertEquals(true, locked[0].toJson().getBoolean("redacted"))
    }

    @Test
    fun androidManifestExcludesForbiddenPermissions() {
        val manifestFile = java.io.File("src/main/AndroidManifest.xml")
        val content = manifestFile.readText()
        val forbidden = listOf(
            "android.permission.RECORD_AUDIO",
            "android.permission.MODIFY_AUDIO_SETTINGS",
            "android.permission.CAMERA",
            "android.permission.ACCESS_NETWORK_STATE",
        )
        for (perm in forbidden) {
            org.junit.Assert.assertFalse("Forbidden permission present in AndroidManifest.xml: $perm", content.contains(perm))
        }
        org.junit.Assert.assertTrue(
            "BrulionAlarmReceiver must be registered in AndroidManifest.xml",
            content.contains("android:name=\".BrulionAlarmReceiver\""),
        )
        org.junit.Assert.assertTrue(
            "BrulionGlanceWidgetProvider must be registered in AndroidManifest.xml",
            content.contains("android:name=\".BrulionGlanceWidgetProvider\""),
        )
        org.junit.Assert.assertTrue(
            "APPWIDGET_UPDATE intent-filter must be registered for widget provider",
            content.contains("android.appwidget.action.APPWIDGET_UPDATE"),
        )
    }
}
