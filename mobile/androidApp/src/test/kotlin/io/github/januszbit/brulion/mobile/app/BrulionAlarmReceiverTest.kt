package io.github.januszbit.brulion.mobile.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class BrulionAlarmReceiverTest {

    @Test
    fun unlockedAlarmPreservesPolishTitleBodyAndPath() {
        val entry = ScheduledAlarmEntry(
            id = 42,
            title = "Spotkanie w Łodzi",
            body = "Przejrzeć zażółć gęślą jaźń",
            atEpochMs = 1_766_840_600_000L,
            alarm = true,
            path = "Projekty/Łódź.md",
            line = 12,
        )

        val content = BrulionAlarmReceiver.buildNotificationContent(entry, appLocked = false)
        assertFalse(content.redacted)
        assertEquals(42, content.id)
        assertEquals("Spotkanie w Łodzi", content.title)
        assertEquals("Przejrzeć zażółć gęślą jaźń", content.body)
        assertEquals("Projekty/Łódź.md", content.path)
        assertEquals(12, content.line)
        assertTrue(content.alarm)
    }

    @Test
    fun lockedAlarmStrictlyRedactsTitleBodyPathAndLine() {
        val entry = ScheduledAlarmEntry(
            id = 7,
            title = "Tajna notatka Łódź",
            body = "Hasło 1234",
            atEpochMs = 1_766_840_600_000L,
            alarm = true,
            path = "Secret/Pin.mdenc",
            line = 3,
        )

        val content = BrulionAlarmReceiver.buildNotificationContent(entry, appLocked = true)
        assertTrue(content.redacted)
        assertEquals(BrulionAlarmScheduler.LOCKED_TITLE, content.title)
        assertEquals("", content.body)
        assertEquals("", content.path)
        assertEquals(0, content.line)
    }

    @Test
    fun alreadyRedactedEntryNeverUnredactsWhenAppUnlocked() {
        val preRedacted = ScheduledAlarmEntry(
            id = 9,
            title = "ShouldNotLeak",
            body = "Secret",
            atEpochMs = 1_766_840_600_000L,
            alarm = false,
            path = "Notes/Private.md",
            line = 5,
            redacted = true,
        )

        val content = BrulionAlarmReceiver.buildNotificationContent(preRedacted, appLocked = false)
        assertTrue(content.redacted)
        assertEquals(BrulionAlarmScheduler.LOCKED_TITLE, content.title)
        assertEquals("", content.body)
        assertEquals("", content.path)
        assertEquals(0, content.line)
    }

    @Test
    fun blankUnlockedTitleFallsBackToReadableLabel() {
        val entry = ScheduledAlarmEntry(
            id = 11,
            title = "   ",
            body = "",
            atEpochMs = 1_766_840_600_000L,
            alarm = false,
            path = "a.md",
            line = 1,
        )
        val content = BrulionAlarmReceiver.buildNotificationContent(entry, appLocked = false)
        assertFalse(content.redacted)
        assertEquals("Brulion Reminder", content.title)
    }
}
