// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

import android.Manifest
import android.annotation.SuppressLint
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.media.AudioManager
import android.os.Build
import android.text.format.DateFormat
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import java.util.Date

/** Resolved notification title/text after applying App Lock redaction. */
internal data class NotificationCopy(
  val title: String,
  val text: String,
  val redacted: Boolean
)

/** Pure, JVM-unit-testable redaction logic keeping reminder details hidden while App Lock is active. */
internal object ReminderRedaction {
  fun isLocked(context: Context): Boolean = WidgetStore.snapshot(context).locked

  fun resolve(
    reminder: Reminder,
    locked: Boolean,
    missed: Boolean,
    silencedAlarm: Boolean,
    timeText: String,
    defaultTitle: String,
    missedLabel: String,
    missedAlarmLabel: String,
    lockedReminderText: String,
    lockedAlarmText: String
  ): NotificationCopy {
    if (locked) {
      return NotificationCopy(
        title = "Brulion",
        text = if (reminder.alarm) lockedAlarmText else lockedReminderText,
        redacted = true
      )
    }
    val title = reminder.title.ifBlank { defaultTitle }
    val text =
      when {
        silencedAlarm -> missedAlarmLabel + (if (reminder.body.isBlank()) "" else " · " + reminder.body)
        missed -> missedLabel + (if (reminder.body.isBlank()) "" else " · " + reminder.body)
        else -> reminder.body.ifBlank { timeText }
      }
    return NotificationCopy(title = title, text = text, redacted = false)
  }

  fun alarmScreenCopy(
    reminder: Reminder,
    locked: Boolean,
    defaultTitle: String,
    lockedAlarmText: String
  ): Pair<String, String> {
    if (locked) {
      return "Brulion" to lockedAlarmText
    }
    val title = reminder.title.ifBlank { defaultTitle }
    val body = if (reminder.body.isNotBlank() && reminder.body != reminder.title) reminder.body else ""
    return title to body
  }

  fun shouldAttachNoteExtras(locked: Boolean): Boolean = !locked
}

/** Builds and posts reminder notifications. */
internal object ReminderNotifier {
  /** Regular reminders: heads-up, default sound. */
  const val CHANNEL_REMINDERS = "reminders"

  /** Alarms: alarm sound on the alarm stream, rings until a reaction or the ring time, full screen. */
  const val CHANNEL_ALARMS = "alarms"

  /** Alarms that rang out with no reaction ("Przegapiony alarm"): silent. */
  const val CHANNEL_MISSED_ALARMS = "missed-alarms"

  /**
   * Last resort: the system itself removes a ringing alarm this long after its ring time,
   * should the [RingTimeout] alarm never come (an inexact alarm deferred by the system).
   */
  private const val RING_CAP_SLACK_MS = 15L * 60 * 1000

  private const val ACCENT = 0xFF5B8DEF.toInt()
  internal val ALARM_VIBRATION = longArrayOf(0, 800, 400, 800, 400, 800)
  internal val REMINDER_VIBRATION = longArrayOf(0, 250, 150, 250)

  /** Creates the channels (no-op before Android 8; updates names and descriptions). */
  fun ensureChannels(context: Context) {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
    val manager = context.getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager ?: return

    val text = AppLanguage.localized(context)
    val store = SoundStore(context)
    val reminderCh = store.channel(SoundKind.REMINDER)
    val alarmCh = store.channel(SoundKind.ALARM)

    val reminders =
      NotificationChannel(
        reminderCh.id,
        text.getString(R.string.brulion_channel_reminders),
        NotificationManager.IMPORTANCE_HIGH
      )
    reminders.description = text.getString(R.string.brulion_channel_reminders_description)
    val reminderSound = ReminderSounds.soundUri(SoundKind.REMINDER, reminderCh.choice)
    reminders.setSound(
      reminderSound,
      if (reminderSound != null) ReminderSounds.audioAttributes(SoundKind.REMINDER) else null
    )
    reminders.enableVibration(reminderCh.choice.vibrates)
    if (reminderCh.choice.vibrates) reminders.vibrationPattern = REMINDER_VIBRATION

    // IMPORTANCE_MAX is documented as unused for channels; HIGH is the loudest level, the
    // alarm behaviour comes from the sound, CATEGORY_ALARM and FLAG_INSISTENT.
    val alarms =
      NotificationChannel(
        alarmCh.id,
        text.getString(R.string.brulion_channel_alarms),
        NotificationManager.IMPORTANCE_HIGH
      )
    alarms.description = text.getString(R.string.brulion_channel_alarms_description)
    val alarmSound = ReminderSounds.soundUri(SoundKind.ALARM, alarmCh.choice)
    alarms.setSound(
      alarmSound,
      if (alarmSound != null) ReminderSounds.audioAttributes(SoundKind.ALARM) else null
    )
    alarms.enableVibration(alarmCh.choice.vibrates)
    if (alarmCh.choice.vibrates) alarms.vibrationPattern = ALARM_VIBRATION
    alarms.lockscreenVisibility = Notification.VISIBILITY_PUBLIC

    // Default importance keeps it among the alerting notifications, without sound or vibration.
    val missedAlarms =
      NotificationChannel(
        CHANNEL_MISSED_ALARMS,
        text.getString(R.string.brulion_channel_missed_alarms),
        NotificationManager.IMPORTANCE_DEFAULT
      )
    missedAlarms.description = text.getString(R.string.brulion_channel_missed_alarms_description)
    missedAlarms.setSound(null, null)
    missedAlarms.enableVibration(false)

    manager.createNotificationChannels(listOf(reminders, alarms, missedAlarms))
    val current = setOf(reminderCh.id, alarmCh.id)
    val existing = manager.notificationChannels.mapNotNull { it.id }
    for (stale in SoundChannel.stale(existing, current)) {
      manager.deleteNotificationChannel(stale)
    }
  }

  /**
   * Can alarms open the full-screen alarm screen? Android 14+ lets the user revoke it ("Full
   * screen notifications"); the alarm then shows as a heads-up notification (still rings).
   */
  fun canUseFullScreenIntent(context: Context): Boolean {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.UPSIDE_DOWN_CAKE) return true
    val manager = context.getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager ?: return false
    return manager.canUseFullScreenIntent()
  }

  /** May the app post notifications at all? */
  fun canPost(context: Context): Boolean {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
      ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) !=
      PackageManager.PERMISSION_GRANTED
    ) {
      return false
    }
    return NotificationManagerCompat.from(context).areNotificationsEnabled()
  }

  /**
   * Shows [reminder]. Alarms ring (insistent, alarm stream, full-screen alarm screen) for
   * [Reminder.ringMinutes] at most (see [RingTimeout]) unless [missed] — a reminder that came
   * due while the phone was off is shown without ringing.
   */
  @SuppressLint("MissingPermission")
  fun show(context: Context, reminder: Reminder, missed: Boolean = false) {
    if (!canPost(context)) return
    ensureChannels(context)

    val ringing = reminder.alarm && !missed
    val locked = ReminderRedaction.isLocked(context)
    val strings = AppLanguage.localized(context)
    val time = DateFormat.getTimeFormat(context).format(Date(reminder.at))
    val copy =
      ReminderRedaction.resolve(
        reminder = reminder,
        locked = locked,
        missed = missed,
        silencedAlarm = false,
        timeText = time,
        defaultTitle = strings.getString(R.string.brulion_reminder_default_title),
        missedLabel = strings.getString(R.string.brulion_missed, time),
        missedAlarmLabel = strings.getString(R.string.brulion_missed_alarm, time),
        lockedReminderText = strings.getString(R.string.brulion_reminder_locked),
        lockedAlarmText = strings.getString(R.string.brulion_alarm_locked)
      )

    val kind = if (ringing) SoundKind.ALARM else SoundKind.REMINDER
    val soundChannel = SoundStore(context).channel(kind)
    val builder =
      NotificationCompat.Builder(context, soundChannel.id)
        .setSmallIcon(R.drawable.ic_stat_brulion)
        .setColor(ACCENT)
        .setContentTitle(copy.title)
        .setContentText(copy.text)
        .setStyle(NotificationCompat.BigTextStyle().bigText(copy.text))
        .setWhen(reminder.at)
        .setShowWhen(true)
        .setCategory(if (ringing) NotificationCompat.CATEGORY_ALARM else NotificationCompat.CATEGORY_REMINDER)
        .setPriority(if (ringing) NotificationCompat.PRIORITY_MAX else NotificationCompat.PRIORITY_HIGH)
        .setAutoCancel(true)

    contentIntent(context, reminder)?.let { builder.setContentIntent(it) }
    // The button says how long it snoozes and its intent carries that length: a press does what
    // the label said, also after the setting changed.
    val snoozeMinutes = ReminderSettingsStore.load(context).snoozeMinutes
    actionIntent(context, reminder, Actions.SNOOZE, snoozeMinutes)?.let {
      builder.addAction(0, strings.getString(R.string.brulion_action_snooze, snoozeMinutes), it)
    }
    val dismiss = actionIntent(context, reminder, Actions.DISMISS)
    dismiss?.let { builder.addAction(0, strings.getString(R.string.brulion_action_ok), it) }

    if (ringing) {
      val stopAt = RingTimeout.arm(context, reminder)
      builder
        .setOngoing(true)
        .setVisibility(
          if (copy.redacted) NotificationCompat.VISIBILITY_PRIVATE else NotificationCompat.VISIBILITY_PUBLIC
        )
        .setTimeoutAfter(RingTimeout.durationMs(reminder.ringMinutes) + RING_CAP_SLACK_MS)
      // Swiped away (allowed on Android 14+ while unlocked): like "OK", drops the ring timeout.
      dismiss?.let { builder.setDeleteIntent(it) }
      fullScreenIntent(context, reminder, stopAt)?.let { builder.setFullScreenIntent(it, true) }
    } else {
      builder.setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
    }

    // Before Android 8 the sound and vibration come from the notification itself, honoring SoundStore.
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) {
      applyPreOreoSound(builder, kind, soundChannel.choice, ringing)
    }

    val notification = builder.build()
    if (ringing) {
      // Repeat the sound until the user reacts.
      notification.flags = notification.flags or Notification.FLAG_INSISTENT
    }
    NotificationManagerCompat.from(context).notify(reminder.id, notification)
  }

  private fun applyPreOreoSound(
    builder: NotificationCompat.Builder,
    kind: SoundKind,
    choice: SoundChoice,
    ringing: Boolean
  ) {
    val sound = ReminderSounds.soundUri(kind, choice)
    if (sound != null) {
      if (ringing) {
        builder.setSound(sound, AudioManager.STREAM_ALARM)
      } else {
        builder.setSound(sound)
      }
    } else {
      builder.setSound(null)
    }
    if (choice.vibrates) {
      builder.setVibrate(if (ringing) ALARM_VIBRATION else REMINDER_VIBRATION)
    }
    if (!ringing && choice.mode != SoundChoice.SILENT) {
      builder.setDefaults(NotificationCompat.DEFAULT_LIGHTS)
    }
  }

  /**
   * Replaces the ringing alarm of [reminder] with a silent "Missed alarm" notification
   * (its ring time is over and nobody reacted). Tapping it opens the note.
   */
  @SuppressLint("MissingPermission")
  fun showSilencedAlarm(context: Context, reminder: Reminder) {
    // Cancel first: an update would not stop the insistent sound reliably.
    cancel(context, reminder.id)
    if (!canPost(context)) return
    ensureChannels(context)

    val locked = ReminderRedaction.isLocked(context)
    val strings = AppLanguage.localized(context)
    val time = DateFormat.getTimeFormat(context).format(Date(reminder.at))
    val copy =
      ReminderRedaction.resolve(
        reminder = reminder,
        locked = locked,
        missed = false,
        silencedAlarm = true,
        timeText = time,
        defaultTitle = strings.getString(R.string.brulion_reminder_default_title),
        missedLabel = strings.getString(R.string.brulion_missed, time),
        missedAlarmLabel = strings.getString(R.string.brulion_missed_alarm, time),
        lockedReminderText = strings.getString(R.string.brulion_reminder_locked),
        lockedAlarmText = strings.getString(R.string.brulion_alarm_locked)
      )

    // Before Android 8 no sound or vibration is set, so it is silent there too.
    val builder =
      NotificationCompat.Builder(context, CHANNEL_MISSED_ALARMS)
        .setSmallIcon(R.drawable.ic_stat_brulion)
        .setColor(ACCENT)
        .setContentTitle(copy.title)
        .setContentText(copy.text)
        .setStyle(NotificationCompat.BigTextStyle().bigText(copy.text))
        .setWhen(reminder.at)
        .setShowWhen(true)
        .setCategory(NotificationCompat.CATEGORY_REMINDER)
        .setPriority(NotificationCompat.PRIORITY_DEFAULT)
        .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
        .setOnlyAlertOnce(true)
        .setAutoCancel(true)
    contentIntent(context, reminder)?.let { builder.setContentIntent(it) }
    NotificationManagerCompat.from(context).notify(reminder.id, builder.build())
  }

  /** Does the alarm notification of [id] still ring? (Unknown counts as ringing.) */
  fun isRinging(context: Context, id: Int): Boolean {
    val manager = context.getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager ?: return true
    return try {
      manager.activeNotifications.any {
        it.id == id && it.tag == null && (it.notification.flags and Notification.FLAG_INSISTENT) != 0
      }
    } catch (e: RuntimeException) {
      true
    }
  }

  /**
   * Removes the notification of reminder [id]: stops an alarm ringing, drops its pending
   * auto-stop and closes its alarm screen (e.g. "OK" pulled down from the notification shade
   * while the alarm screen is shown). Every reaction to a notification or the alarm screen ends
   * here.
   */
  fun cancel(context: Context, id: Int) {
    NotificationManagerCompat.from(context).cancel(id)
    RingTimeout.cancel(context, id)
    RingTimeout.stopped(id)
  }

  /**
   * Launch intent of the app carrying the note to open; read by the plugin in `load` (cold
   * start) or `onNewIntent` (app running).
   */
  fun launchIntent(context: Context, reminder: Reminder): Intent? {
    val intent = context.packageManager.getLaunchIntentForPackage(context.packageName) ?: return null
    intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
    if (ReminderRedaction.shouldAttachNoteExtras(ReminderRedaction.isLocked(context))) {
      intent.putExtra(Extras.PATH, reminder.path)
      intent.putExtra(Extras.LINE, reminder.line)
    }
    intent.putExtra(Extras.NOTIFICATION_ID, reminder.id)
    return intent
  }

  /** Opens the app's launch activity at the reminder's note. */
  fun contentIntent(context: Context, reminder: Reminder): PendingIntent? {
    val intent = launchIntent(context, reminder) ?: return null
    return PendingIntent.getActivity(
      context,
      reminder.id,
      intent,
      PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
    )
  }

  private fun actionIntent(
    context: Context,
    reminder: Reminder,
    action: String,
    snoozeMinutes: Int? = null
  ): PendingIntent? {
    val intent = reminder.putInto(Intent(context, ActionReceiver::class.java).setAction(action))
    if (snoozeMinutes != null) intent.putExtra(Extras.SNOOZE_MINUTES, snoozeMinutes)
    return PendingIntent.getBroadcast(
      context,
      reminder.id,
      intent,
      PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
    )
  }

  private fun fullScreenIntent(context: Context, reminder: Reminder, stopAt: Long): PendingIntent? {
    val intent = reminder.putInto(Intent(context, AlarmActivity::class.java))
    intent.putExtra(Extras.STOP_AT, stopAt)
    intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_NO_USER_ACTION)
    return PendingIntent.getActivity(
      context,
      reminder.id,
      intent,
      PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
    )
  }
}
