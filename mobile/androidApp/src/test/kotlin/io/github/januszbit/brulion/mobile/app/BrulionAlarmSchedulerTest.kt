package io.github.januszbit.brulion.mobile.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class BrulionAlarmSchedulerTest {

    private val now = 1_766_840_000_000L

    @Test
    fun reconcileSortsFutureArmsKeepsSnoozesSurfacesMissedAndReportsExactMode() {
        val previous = listOf(
            ScheduledAlarmEntry(id = 1, title = "Missed meeting", body = "Check notes", atEpochMs = now - 60_000L, alarm = true, path = "a.md", line = 1),
            ScheduledAlarmEntry(id = 2, title = "Snoozed alarm", body = "In 10 min", atEpochMs = now + 600_000L, alarm = true, path = "b.md", line = 2, snoozed = true),
            ScheduledAlarmEntry(id = 3, title = "Cancelled old", body = "Removed", atEpochMs = now + 120_000L, alarm = false, path = "c.md", line = 3),
        )
        val incoming = listOf(
            ScheduledAlarmEntry(id = 4, title = "Zażółć gęślą jaźń", body = "Spotkanie w Łodzi", atEpochMs = now + 300_000L, alarm = true, path = "Projekty/Łódź.md", line = 5),
            ScheduledAlarmEntry(id = 5, title = "Too old", body = "Ignore", atEpochMs = now - 5_000_000L, alarm = false, path = "old.md", line = 1),
        )

        val plan = BrulionAlarmScheduler.reconcilePlan(
            previous = previous,
            incoming = incoming,
            nowEpochMs = now,
            canScheduleExact = true,
            appLocked = false,
        )

        assertEquals(AlarmScheduleMode.Exact, plan.mode)
        assertFalse(plan.appLocked)
        assertEquals(listOf(4, 2), plan.armed.map { it.id })
        assertEquals("Zażółć gęślą jaźń", plan.armed[0].title)
        assertEquals("Spotkanie w Łodzi", plan.armed[0].body)
        assertEquals("Projekty/Łódź.md", plan.armed[0].path)
        assertEquals(listOf(1), plan.missed.map { it.id })
        assertEquals(setOf(1, 3), plan.cancelledIds)
        assertTrue(1 in plan.deliveredIds)
    }

    @Test
    fun reconcileReportsInexactFallbackWhenExactPermissionRevoked() {
        val plan = BrulionAlarmScheduler.reconcilePlan(
            previous = emptyList(),
            incoming = listOf(
                ScheduledAlarmEntry(id = 10, title = "Morning", body = "Body", atEpochMs = now + 60_000L, alarm = false, path = "d.md", line = 1),
            ),
            nowEpochMs = now,
            canScheduleExact = false,
            appLocked = false,
        )
        assertEquals(AlarmScheduleMode.InexactFallback, plan.mode)
        assertEquals("InexactFallback", plan.toJson().getString("mode"))
    }

    @Test
    fun reconcileStrictlyRedactsArmedAndMissedAlarmsWhenAppLocked() {
        val previous = listOf(
            ScheduledAlarmEntry(id = 7, title = "Tajne spotkanie", body = "Hasło 1234", atEpochMs = now - 10_000L, alarm = true, path = "Secret/Pin.mdenc", line = 2),
        )
        val incoming = listOf(
            ScheduledAlarmEntry(id = 8, title = "Spotkanie w Łodzi", body = "Poufna treść ąćęłńóśźż", atEpochMs = now + 60_000L, alarm = true, path = "Notes/Private.md", line = 4),
        )

        val locked = BrulionAlarmScheduler.reconcilePlan(
            previous = previous,
            incoming = incoming,
            nowEpochMs = now,
            canScheduleExact = true,
            appLocked = true,
        )

        assertTrue(locked.appLocked)
        val jsonStr = locked.toJson().toString()
        assertFalse("Locked alarm JSON leaked Polish title!", jsonStr.contains("Łodzi"))
        assertFalse("Locked alarm JSON leaked secret body!", jsonStr.contains("Poufna"))
        assertFalse("Locked alarm JSON leaked missed title!", jsonStr.contains("Tajne"))
        assertFalse("Locked alarm JSON leaked path!", jsonStr.contains("Secret/Pin.mdenc"))

        val armedJson = locked.armed.single().toJson()
        assertEquals("Locked", armedJson.getString("title"))
        assertEquals("", armedJson.getString("body"))
        assertEquals("", armedJson.getString("path"))
        assertTrue(armedJson.getBoolean("redacted"))

        val missedJson = locked.missed.single().toJson()
        assertEquals("Locked", missedJson.getString("title"))
        assertEquals("", missedJson.getString("body"))
        assertEquals("", missedJson.getString("path"))
        assertTrue(missedJson.getBoolean("redacted"))
    }

    @Test
    fun reconcileCapsArmedAlarmsAtMaxAlarmsAndPreventsDuplicateIds() {
        val incoming = (1..80).map { i ->
            ScheduledAlarmEntry(id = i, title = "R$i", body = "B$i", atEpochMs = now + i * 1_000L, alarm = false, path = "p$i.md", line = 1)
        } + ScheduledAlarmEntry(id = 1, title = "Updated R1", body = "New", atEpochMs = now + 90_000L, alarm = true, path = "p1.md", line = 2)

        val plan = BrulionAlarmScheduler.reconcilePlan(
            previous = emptyList(),
            incoming = incoming,
            nowEpochMs = now,
            canScheduleExact = true,
            appLocked = false,
        )
        assertEquals(BrulionAlarmScheduler.MAX_ALARMS, plan.armed.size)
        assertEquals(2, plan.armed.first().id)
        assertTrue(plan.armed.none { it.id == 1 && it.title == "R1" })
    }

    @Test
    fun canScheduleExactAlarmsReturnsTrueBeforeApi31AndFalseWhenManagerMissingOnApi31Plus() {
        assertTrue(BrulionAlarmScheduler.canScheduleExactAlarms(sdkInt = 30, alarmManager = null))
        assertFalse(BrulionAlarmScheduler.canScheduleExactAlarms(sdkInt = 31, alarmManager = null))
    }
}
