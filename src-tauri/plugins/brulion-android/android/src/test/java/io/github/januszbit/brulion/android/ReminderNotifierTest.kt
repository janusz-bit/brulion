// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** Pure JVM unit tests verifying reminder and alarm notification redaction under App Lock. */
class ReminderNotifierTest {
  private fun sampleReminder(alarm: Boolean = false) =
    Reminder(
      id = 42,
      title = "Tajne spotkanie ąćęłńóśźż",
      body = "Ważna treść żółw 09:15",
      at = 1_796_652_000_000L,
      alarm = alarm,
      path = "Sekret/Notatka.md",
      line = 7
    )

  @Test
  fun redactsReminderNotificationWhenLocked() {
    val copy =
      ReminderRedaction.resolve(
        reminder = sampleReminder(alarm = false),
        locked = true,
        missed = false,
        silencedAlarm = false,
        timeText = "09:15",
        defaultTitle = "Reminder",
        missedLabel = "Missed · 09:15",
        missedAlarmLabel = "Missed alarm · 09:15",
        lockedReminderText = "Przypomnienie — odblokuj Brulion, aby zobaczyć",
        lockedAlarmText = "Alarm — odblokuj Brulion, aby zobaczyć"
      )
    assertTrue(copy.redacted)
    assertEquals("Brulion", copy.title)
    assertEquals("Przypomnienie — odblokuj Brulion, aby zobaczyć", copy.text)
    assertFalse(copy.title.contains("Tajne"))
    assertFalse(copy.text.contains("ąćęłńóśźż"))
    assertFalse(copy.text.contains("Ważna"))
    assertFalse(copy.text.contains("09:15"))
    assertFalse(ReminderRedaction.shouldAttachNoteExtras(locked = true))
  }

  @Test
  fun redactsAlarmMissedAndSilencedAlarmNotificationsWhenLocked() {
    val alarm = sampleReminder(alarm = true)
    val lockedAlarm =
      ReminderRedaction.resolve(
        reminder = alarm,
        locked = true,
        missed = false,
        silencedAlarm = false,
        timeText = "09:15",
        defaultTitle = "Reminder",
        missedLabel = "Missed · 09:15",
        missedAlarmLabel = "Missed alarm · 09:15",
        lockedReminderText = "Reminder — unlock Brulion to view",
        lockedAlarmText = "Alarm — unlock Brulion to view"
      )
    assertTrue(lockedAlarm.redacted)
    assertEquals("Brulion", lockedAlarm.title)
    assertEquals("Alarm — unlock Brulion to view", lockedAlarm.text)

    val missedLocked =
      ReminderRedaction.resolve(
        reminder = sampleReminder(alarm = false),
        locked = true,
        missed = true,
        silencedAlarm = false,
        timeText = "09:15",
        defaultTitle = "Erinnerung",
        missedLabel = "Verpasst · 09:15",
        missedAlarmLabel = "Verpasster Wecker · 09:15",
        lockedReminderText = "Erinnerung — Brulion entsperren, um anzuzeigen",
        lockedAlarmText = "Wecker — Brulion entsperren, um anzuzeigen"
      )
    assertTrue(missedLocked.redacted)
    assertEquals("Brulion", missedLocked.title)
    assertEquals("Erinnerung — Brulion entsperren, um anzuzeigen", missedLocked.text)

    val silencedLocked =
      ReminderRedaction.resolve(
        reminder = alarm,
        locked = true,
        missed = false,
        silencedAlarm = true,
        timeText = "09:15",
        defaultTitle = "Erinnerung",
        missedLabel = "Verpasst · 09:15",
        missedAlarmLabel = "Verpasster Wecker · 09:15",
        lockedReminderText = "Erinnerung — Brulion entsperren, um anzuzeigen",
        lockedAlarmText = "Wecker — Brulion entsperren, um anzuzeigen"
      )
    assertTrue(silencedLocked.redacted)
    assertEquals("Brulion", silencedLocked.title)
    assertEquals("Wecker — Brulion entsperren, um anzuzeigen", silencedLocked.text)
  }

  @Test
  fun preservesFullTitleAndBodyWhenUnlocked() {
    val reminder = sampleReminder(alarm = false)
    val copy =
      ReminderRedaction.resolve(
        reminder = reminder,
        locked = false,
        missed = false,
        silencedAlarm = false,
        timeText = "09:15",
        defaultTitle = "Przypomnienie",
        missedLabel = "Przegapione · 09:15",
        missedAlarmLabel = "Przegapiony alarm · 09:15",
        lockedReminderText = "Przypomnienie — odblokuj Brulion, aby zobaczyć",
        lockedAlarmText = "Alarm — odblokuj Brulion, aby zobaczyć"
      )
    assertFalse(copy.redacted)
    assertEquals("Tajne spotkanie ąćęłńóśźż", copy.title)
    assertEquals("Ważna treść żółw 09:15", copy.text)
    assertTrue(ReminderRedaction.shouldAttachNoteExtras(locked = false))

    val missedCopy =
      ReminderRedaction.resolve(
        reminder = reminder,
        locked = false,
        missed = true,
        silencedAlarm = false,
        timeText = "09:15",
        defaultTitle = "Przypomnienie",
        missedLabel = "Przegapione · 09:15",
        missedAlarmLabel = "Przegapiony alarm · 09:15",
        lockedReminderText = "Przypomnienie — odblokuj Brulion, aby zobaczyć",
        lockedAlarmText = "Alarm — odblokuj Brulion, aby zobaczyć"
      )
    assertFalse(missedCopy.redacted)
    assertEquals("Przegapione · 09:15 · Ważna treść żółw 09:15", missedCopy.text)
  }

  @Test
  fun alarmScreenCopyRedactsWhenLockedAndHidesDuplicateBodyWhenUnlocked() {
    val alarm = sampleReminder(alarm = true)
    val (lockedTitle, lockedBody) =
      ReminderRedaction.alarmScreenCopy(
        reminder = alarm,
        locked = true,
        defaultTitle = "Reminder",
        lockedAlarmText = "Alarm — unlock Brulion to view"
      )
    assertEquals("Brulion", lockedTitle)
    assertEquals("Alarm — unlock Brulion to view", lockedBody)

    val (unlockedTitle, unlockedBody) =
      ReminderRedaction.alarmScreenCopy(
        reminder = alarm,
        locked = false,
        defaultTitle = "Reminder",
        lockedAlarmText = "Alarm — unlock Brulion to view"
      )
    assertEquals("Tajne spotkanie ąćęłńóśźż", unlockedTitle)
    assertEquals("Ważna treść żółw 09:15", unlockedBody)

    val (_, dupBody) =
      ReminderRedaction.alarmScreenCopy(
        reminder = alarm.copy(body = alarm.title),
        locked = false,
        defaultTitle = "Reminder",
        lockedAlarmText = "Alarm — unlock Brulion to view"
      )
    assertEquals("", dupBody)
  }
}
