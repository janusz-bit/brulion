// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import androidx.core.app.NotificationManagerCompat

/** A reminder or extension timer came due (AlarmManager): forget it and show once. */
class ReminderReceiver : BroadcastReceiver() {
  override fun onReceive(context: Context, intent: Intent) {
    when (intent.action) {
      Actions.FIRE -> {
        val reminder = Reminder.fromIntent(intent) ?: return
        val shouldShow =
          synchronized(AlarmScheduler.lock) {
            ReminderStore(context).recordFired(reminder, System.currentTimeMillis())
          }
        if (shouldShow) {
          ReminderNotifier.show(context, reminder)
        }
      }
      Actions.FIRE_TIMER -> TimerAlarms.onFired(context, intent)
    }
  }
}

/** Notification buttons: "Snooze 10 min" (the length from the app's settings) and "OK". */
class ActionReceiver : BroadcastReceiver() {
  override fun onReceive(context: Context, intent: Intent) {
    if (intent.action == Actions.DISMISS && intent.hasExtra(Extras.NOTIFICATION_TAG)) {
      val tag = intent.getStringExtra(Extras.NOTIFICATION_TAG)
      val id = intent.getIntExtra(Extras.NOTIFICATION_ID, 0)
      if (!tag.isNullOrEmpty()) {
        NotificationManagerCompat.from(context).cancel(tag, id)
      }
      return
    }
    val reminder = Reminder.fromIntent(intent) ?: return
    when (intent.action) {
      Actions.SNOOZE -> {
        // The length the button was labelled with; the stored setting for a notification
        // posted by a version that did not send one.
        val labelled = intent.getIntExtra(Extras.SNOOZE_MINUTES, 0)
        val minutes = if (labelled > 0) labelled else ReminderSettingsStore.load(context).snoozeMinutes
        ReminderActions.snooze(context, reminder, minutes)
      }
      Actions.DISMISS -> ReminderActions.dismiss(context, reminder.id)
    }
  }
}

/**
 * Alarms do not survive a reboot (and are re-evaluated on clock changes): re-arm the stored
 * reminders. Also runs after an app update and when the exact-alarm permission is granted,
 * which turns inexact alarms into exact ones.
 *
 * Not exported: system broadcasts still reach it (like WorkManager's RescheduleReceiver),
 * other apps cannot trigger it.
 */
class BootReceiver : BroadcastReceiver() {
  override fun onReceive(context: Context, intent: Intent) {
    when (intent.action) {
      Intent.ACTION_BOOT_COMPLETED,
      ACTION_QUICKBOOT_POWERON,
      Intent.ACTION_MY_PACKAGE_REPLACED,
      Intent.ACTION_TIME_CHANGED,
      Intent.ACTION_TIMEZONE_CHANGED,
      ACTION_EXACT_ALARM_PERMISSION_CHANGED -> {
        AlarmScheduler.rearmFromStore(context)
        TimerAlarms.rearmFromStore(context)
        WidgetUpdater.refreshAll(context)
      }
    }
  }

  private companion object {
    /** Fast boot of some vendors (HTC, older Xiaomi) instead of BOOT_COMPLETED. */
    const val ACTION_QUICKBOOT_POWERON = "android.intent.action.QUICKBOOT_POWERON"

    /** `AlarmManager.ACTION_SCHEDULE_EXACT_ALARM_PERMISSION_STATE_CHANGED` (Android 12+). */
    const val ACTION_EXACT_ALARM_PERMISSION_CHANGED =
      "android.app.action.SCHEDULE_EXACT_ALARM_PERMISSION_STATE_CHANGED"
  }
}

/** What the notification buttons and the alarm screen do. */
internal object ReminderActions {
  /**
   * [reminder] as it is armed again by "Snooze" pressed at [now] (epoch ms): [minutes] later
   * (clamped to 1..[ReminderSettings.MAX_SNOOZE_MINUTES]), marked as a native snooze.
   */
  fun snoozed(reminder: Reminder, now: Long, minutes: Int): Reminder =
    reminder.copy(at = ReminderSettings.snoozeAt(now, minutes), snoozed = true)

  /**
   * Silences the notification and shows it again in [minutes] — the snooze length of the app's
   * settings ([ReminderSettingsStore]) — re-armed natively.
   */
  fun snooze(
    context: Context,
    reminder: Reminder,
    minutes: Int = ReminderSettingsStore.load(context).snoozeMinutes,
    now: Long = System.currentTimeMillis()
  ) {
    ReminderNotifier.cancel(context, reminder.id)
    val next = snoozed(reminder, now, minutes)
    synchronized(AlarmScheduler.lock) {
      ReminderStore(context).upsert(next)
      AlarmScheduler.arm(context, next, AlarmScheduler.canScheduleExact(context))
    }
  }

  fun dismiss(context: Context, id: Int) {
    ReminderNotifier.cancel(context, id)
  }
}
