// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The app's reminder settings on the native side: the snooze length, "Show missed reminders" and
 * the Silent / Vibrate sound modes (plain JVM: no Android API is called).
 */
class ReminderSettingsTest {
  /** SharedPreferences' role, in memory. */
  private class MemoryStore(var value: ReminderSettings = ReminderSettings()) : ReminderSettingsStore {
    var writes = 0

    override fun read(): ReminderSettings = value

    override fun write(settings: ReminderSettings) {
      writes++
      value = settings
    }
  }

  private val alarm =
    Reminder(
      id = 7,
      title = "Wizyta u dentysty ąę",
      body = "Praca · jutro 10:00 · Gabinet „Uśmiech”",
      at = 1_792_000_000_000L,
      alarm = true,
      path = "calendar:2026-12-08",
      line = 0,
      ringMinutes = 25
    )

  private val ringtone =
    SoundChoice(SoundChoice.CUSTOM, "content://media/internal/audio/media/12", "Dzwonek — żółw")

  @Test
  fun untilThePageSendsAnyTheAppsDefaultsApply() {
    assertEquals(10, ReminderSettings.DEFAULT_SNOOZE_MINUTES)
    assertEquals(ReminderSettings(snoozeMinutes = 10, notifyMissed = true), ReminderSettings())
    assertEquals(ReminderSettings(), MemoryStore().read())
  }

  @Test
  fun thirtyMinuteSnoozeArmsTheReminderThirtyMinutesFromNow() {
    val now = 1_792_000_123_456L
    val next = ReminderActions.snoozed(alarm, now, 30)
    assertEquals(now + 30 * 60_000L, next.at)
    assertTrue(next.snoozed)
    // Nothing else of the reminder changes.
    assertEquals(alarm.copy(at = now + 1_800_000L, snoozed = true), next)
    // The default is the ten minutes the button used to be fixed to.
    assertEquals(now + 600_000L, ReminderActions.snoozed(alarm, now, ReminderSettings.DEFAULT_SNOOZE_MINUTES).at)
  }

  @Test
  fun snoozeLengthIsClampedToTwoHours() {
    assertEquals(120, ReminderSettings.MAX_SNOOZE_MINUTES)
    assertEquals(1, ReminderSettings.clampSnoozeMinutes(1))
    assertEquals(30, ReminderSettings.clampSnoozeMinutes(30))
    assertEquals(120, ReminderSettings.clampSnoozeMinutes(120))
    assertEquals(1, ReminderSettings.clampSnoozeMinutes(0))
    assertEquals(1, ReminderSettings.clampSnoozeMinutes(-3))
    assertEquals(120, ReminderSettings.clampSnoozeMinutes(121))
    // A Long that would wrap around as an Int still clamps to the maximum.
    assertEquals(120, ReminderSettings.clampSnoozeMinutes(1_000_000_000_000L))
    assertEquals(1, ReminderSettings.clampSnoozeMinutes(Long.MIN_VALUE))
    assertEquals(ReminderSettings.DEFAULT_SNOOZE_MINUTES, ReminderSettings.clampSnoozeMinutes(null))
    // Out-of-range lengths stored by hand are clamped when the reminder is armed again too.
    assertEquals(5_000L + 120 * 60_000L, ReminderSettings.snoozeAt(5_000L, 500))
    assertEquals(5_000L + 60_000L, ReminderSettings.snoozeAt(5_000L, 0))
    assertEquals(5_000L + 7_200_000L, ReminderActions.snoozed(alarm, 5_000L, 9_999).at)
    assertEquals(5_000L + 60_000L, ReminderActions.snoozed(alarm, 5_000L, -1).at)
  }

  @Test
  fun whatThePageSendsIsKeptAndAFieldLeftOutStays() {
    val store = MemoryStore()
    assertTrue(store.update(30L, false))
    assertEquals(ReminderSettings(snoozeMinutes = 30, notifyMissed = false), store.read())
    assertEquals(1, store.writes)

    // Nothing sent, or the same again: nothing written.
    assertFalse(store.update(null, null))
    assertFalse(store.update(30L, false))
    assertEquals(1, store.writes)

    assertTrue(store.update(null, true))
    assertEquals(ReminderSettings(snoozeMinutes = 30, notifyMissed = true), store.read())
    assertTrue(store.update(9_999L, null))
    assertEquals(ReminderSettings(snoozeMinutes = 120, notifyMissed = true), store.read())
    assertTrue(store.update(0L, null))
    assertEquals(ReminderSettings(snoozeMinutes = 1, notifyMissed = true), store.read())
    assertEquals(4, store.writes)
  }

  @Test
  fun missedRemindersAreShownOnlyWhileTheToggleIsOn() {
    val other = alarm.copy(id = 8, title = "Zażółć gęślą jaźń", alarm = false)
    val missed = listOf(alarm, other)
    assertEquals(missed, ReminderSettings.missedToShow(missed, notifyMissed = true))
    assertTrue(ReminderSettings.missedToShow(missed, notifyMissed = false).isEmpty())
    assertTrue(ReminderSettings.missedToShow(emptyList(), notifyMissed = true).isEmpty())

    // The toggle as the page sends it.
    val store = MemoryStore()
    assertEquals(missed, ReminderSettings.missedToShow(missed, store.read().notifyMissed))
    store.update(null, false)
    assertTrue(ReminderSettings.missedToShow(missed, store.read().notifyMissed).isEmpty())
  }

  @Test
  fun silentAndVibrateTakeTheSoundOffAndDefaultBringsTheRingtoneBack() {
    val silent = SoundChoice.withMode(ringtone, null, "silent")
    assertEquals(SoundModeChange(SoundChoice(SoundChoice.SILENT), ringtone), silent)
    assertFalse(silent.choice.hasSound)
    assertFalse(silent.choice.vibrates)
    // Sent again with every schedule: nothing more changes.
    assertEquals(silent, SoundChoice.withMode(silent.choice, silent.base, " SILENT "))

    val vibrate = SoundChoice.withMode(silent.choice, silent.base, "vibrate")
    assertEquals(SoundModeChange(SoundChoice(SoundChoice.VIBRATE), ringtone), vibrate)
    assertFalse(vibrate.choice.hasSound)
    assertTrue(vibrate.choice.vibrates)

    assertEquals(SoundModeChange(ringtone, null), SoundChoice.withMode(vibrate.choice, vibrate.base, "default"))
    // "Custom" on Android is the system's own channel setting: the ringtone is back as well.
    assertEquals(SoundModeChange(ringtone, null), SoundChoice.withMode(silent.choice, silent.base, "custom"))
    // With the default sound in use, that is what comes back.
    val fromDefault = SoundChoice.withMode(SoundChoice(), null, "vibrate")
    assertEquals(SoundModeChange(SoundChoice(SoundChoice.VIBRATE), SoundChoice()), fromDefault)
    assertEquals(
      SoundModeChange(SoundChoice(), null),
      SoundChoice.withMode(fromDefault.choice, fromDefault.base, "default")
    )
  }

  @Test
  fun aSilencePickedInTheRingtonePickerStays() {
    val picked = SoundChoice(SoundChoice.SILENT)
    assertEquals(SoundModeChange(picked, null), SoundChoice.withMode(picked, null, "default"))
    assertEquals(SoundModeChange(picked, null), SoundChoice.withMode(picked, null, "custom"))
    assertEquals(SoundModeChange(picked, null), SoundChoice.withMode(picked, null, "silent"))
    // Vibrate over it, and back to what was picked.
    val vibrate = SoundChoice.withMode(picked, null, "vibrate")
    assertEquals(SoundModeChange(SoundChoice(SoundChoice.VIBRATE), picked), vibrate)
    assertEquals(SoundModeChange(picked, null), SoundChoice.withMode(vibrate.choice, vibrate.base, "default"))
  }

  @Test
  fun aModeThatIsAbsentOrUnknownChangesNothing() {
    for (mode in listOf(null, "", "   ", "loud", "głośno")) {
      assertEquals(mode, SoundModeChange(ringtone, null), SoundChoice.withMode(ringtone, null, mode))
      assertEquals(
        mode,
        SoundModeChange(SoundChoice(SoundChoice.SILENT), ringtone),
        SoundChoice.withMode(SoundChoice(SoundChoice.SILENT), ringtone, mode)
      )
    }
  }

  @Test
  fun aChangedModeRotatesTheChannelSoThatAndroidAppliesIt() {
    // Android 8+ never lets an app change the sound of a channel it created: a new one is needed.
    val channel = SoundChannel(SoundKind.ALARM)
    assertEquals("alarms", channel.id)

    val toSilent = SoundChoice.withMode(channel.choice, null, "silent")
    val silent = channel.withChoice(toSilent.choice)
    assertEquals(1, silent.version)
    assertEquals("alarms-v1", silent.id)
    assertEquals(SoundChoice.SILENT, silent.choice.mode)

    // The same mode with the next schedule keeps the channel.
    val again = SoundChoice.withMode(silent.choice, toSilent.base, "silent")
    assertEquals(silent, silent.withChoice(again.choice))

    val back = silent.withChoice(SoundChoice.withMode(silent.choice, again.base, "default").choice)
    assertEquals(2, back.version)
    assertEquals("alarms-v2", back.id)
    assertEquals(SoundChoice(), back.choice)
  }

  @Test
  fun scheduleArgumentsCarryNoSettingsUnlessThePageSendsThem() {
    assertNull(ScheduleRemindersArgs().settings)
    val settings = ReminderSettingsArg()
    assertNull(settings.snoozeMinutes)
    assertNull(settings.notifyMissed)
    assertNull(settings.reminderSound)
    assertNull(settings.alarmSound)

    // Left out by the page: the stored settings and the sounds stay as they are.
    val store = MemoryStore(ReminderSettings(snoozeMinutes = 45, notifyMissed = false))
    assertFalse(store.update(settings.snoozeMinutes?.toLong(), settings.notifyMissed))
    assertEquals(ReminderSettings(snoozeMinutes = 45, notifyMissed = false), store.read())
    assertEquals(
      SoundModeChange(ringtone, null),
      SoundChoice.withMode(ringtone, null, settings.reminderSound)
    )
  }
}
