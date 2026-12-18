// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

import android.content.Context

/**
 * The reminder settings of the app (Settings → Reminders) the native side needs while the page is
 * closed: how long "Snooze" sleeps and whether reminders that came due while the phone was off are
 * still shown.
 *
 * The page sends them with every `schedule_reminders` ([ReminderSettingsArg]); they are kept in
 * SharedPreferences so a notification button, the alarm screen and a reboot use them too. Until
 * the page has sent any, the defaults of the app's settings apply (10 minutes, missed shown).
 */
internal data class ReminderSettings(
  val snoozeMinutes: Int = DEFAULT_SNOOZE_MINUTES,
  val notifyMissed: Boolean = true
) {
  /**
   * These settings with what the page sent: a field it left out keeps its value, the snooze
   * length is clamped to 1..[MAX_SNOOZE_MINUTES] ([clampSnoozeMinutes]).
   */
  fun updated(newSnoozeMinutes: Long?, newNotifyMissed: Boolean?): ReminderSettings =
    ReminderSettings(
      snoozeMinutes = if (newSnoozeMinutes == null) snoozeMinutes else clampSnoozeMinutes(newSnoozeMinutes),
      notifyMissed = newNotifyMissed ?: notifyMissed
    )

  companion object {
    /** Snooze length until the page sent one (Rust: `AppSettingsSnapshot::default().snooze_minutes`). */
    const val DEFAULT_SNOOZE_MINUTES = 10

    /** Longest snooze the settings offer (Rust: `MAX_SNOOZE_MINUTES`). */
    const val MAX_SNOOZE_MINUTES = 120

    private const val MINUTE_MS = 60_000L

    /** Snooze length: [raw] minutes clamped to 1..[MAX_SNOOZE_MINUTES], the default when absent. */
    fun clampSnoozeMinutes(raw: Long?): Int =
      raw?.coerceIn(1L, MAX_SNOOZE_MINUTES.toLong())?.toInt() ?: DEFAULT_SNOOZE_MINUTES

    /** When a reminder snoozed at [now] (epoch ms) for [minutes] shows again. */
    fun snoozeAt(now: Long, minutes: Int): Long = now + clampSnoozeMinutes(minutes.toLong()) * MINUTE_MS

    /**
     * The reminders of [missed] (they came due while the phone was off or the app closed) to
     * show now: all of them, or none when "Show missed reminders" is off.
     */
    fun missedToShow(missed: List<Reminder>, notifyMissed: Boolean): List<Reminder> =
      if (notifyMissed) missed else emptyList()
  }
}

/** Where [ReminderSettings] are kept: SharedPreferences on the device, a fake in JVM tests. */
internal interface ReminderSettingsStore {
  fun read(): ReminderSettings

  fun write(settings: ReminderSettings)

  /** Applies what the page sent ([ReminderSettings.updated]); true when that changed the stored settings. */
  fun update(snoozeMinutes: Long?, notifyMissed: Boolean?): Boolean {
    val current = read()
    val next = current.updated(snoozeMinutes, notifyMissed)
    if (next == current) return false
    write(next)
    return true
  }

  companion object {
    private const val PREFS_NAME = "io.github.januszbit.brulion.android.reminder-settings"
    private const val KEY_SNOOZE_MINUTES = "snoozeMinutes"
    private const val KEY_NOTIFY_MISSED = "notifyMissed"

    fun of(context: Context): ReminderSettingsStore = PrefsStore(context)

    /** The stored settings of [context] (the defaults until the page sent any). */
    fun load(context: Context): ReminderSettings = of(context).read()

    private class PrefsStore(context: Context) : ReminderSettingsStore {
      private val prefs = context.applicationContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)

      override fun read(): ReminderSettings =
        ReminderSettings(
          // Clamped on the way out too: a value written by hand or by an older version.
          snoozeMinutes =
            ReminderSettings.clampSnoozeMinutes(
              prefs.getInt(KEY_SNOOZE_MINUTES, ReminderSettings.DEFAULT_SNOOZE_MINUTES).toLong()
            ),
          notifyMissed = prefs.getBoolean(KEY_NOTIFY_MISSED, true)
        )

      override fun write(settings: ReminderSettings) {
        prefs
          .edit()
          .putInt(KEY_SNOOZE_MINUTES, settings.snoozeMinutes)
          .putBoolean(KEY_NOTIFY_MISSED, settings.notifyMissed)
          .apply()
      }
    }
  }
}
