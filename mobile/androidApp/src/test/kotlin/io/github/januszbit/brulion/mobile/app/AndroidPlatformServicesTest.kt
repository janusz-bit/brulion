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
}
