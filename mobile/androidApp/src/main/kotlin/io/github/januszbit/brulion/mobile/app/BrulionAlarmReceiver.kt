package io.github.januszbit.brulion.mobile.app

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat

/** Rendered notification payload derived strictly through [BrulionAlarmScheduler] lock redaction. */
data class AlarmNotificationContent(
    val id: Int,
    val title: String,
    val body: String,
    val path: String,
    val line: Int,
    val alarm: Boolean,
    val redacted: Boolean,
)

/**
 * Real Android `BroadcastReceiver` firing Brulion reminders and alarms.
 *
 * Strictly enforces locked-state redaction via [BrulionAlarmScheduler] / [ScheduledAlarmEntry.redactIfLocked]:
 * when either the persisted App Lock flag or the broadcast intent reports locked state (or if the
 * incoming entry is already marked redacted), the notification title is `"Locked"` and `body`/`path`
 * are strictly `""`, with `VISIBILITY_PRIVATE`.
 */
class BrulionAlarmReceiver : BroadcastReceiver() {

    override fun onReceive(context: Context, intent: Intent?) {
        if (intent == null || intent.action != ACTION_ALARM_FIRE) return

        val rawEntry = readEntryFromIntent(intent)
        val intentLocked = intent.getBooleanExtra(EXTRA_APP_LOCKED, false)
        val persistedLocked = readPersistedLockState(context)
        val effectiveLocked = intentLocked || persistedLocked || rawEntry.redacted

        val content = buildNotificationContent(rawEntry, appLocked = effectiveLocked)
        postNotification(context, content)
    }

    private fun postNotification(context: Context, content: AlarmNotificationContent) {
        ensureNotificationChannel(context)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            val granted = ContextCompat.checkSelfPermission(
                context,
                android.Manifest.permission.POST_NOTIFICATIONS,
            ) == PackageManager.PERMISSION_GRANTED
            if (!granted) return
        }

        val launchIntent = Intent(context, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP
            if (!content.redacted && content.path.isNotEmpty()) {
                putExtra(EXTRA_PATH, content.path)
                putExtra(EXTRA_LINE, content.line)
            }
        }
        val contentIntent = PendingIntent.getActivity(
            context,
            content.id,
            launchIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )

        val builder = NotificationCompat.Builder(context, CHANNEL_ID)
            .setSmallIcon(android.R.drawable.ic_lock_idle_alarm)
            .setContentTitle(content.title)
            .setPriority(if (content.alarm) NotificationCompat.PRIORITY_HIGH else NotificationCompat.PRIORITY_DEFAULT)
            .setCategory(if (content.alarm) NotificationCompat.CATEGORY_ALARM else NotificationCompat.CATEGORY_REMINDER)
            .setVisibility(
                if (content.redacted) NotificationCompat.VISIBILITY_PRIVATE else NotificationCompat.VISIBILITY_PUBLIC,
            )
            .setAutoCancel(true)
            .setContentIntent(contentIntent)

        if (!content.redacted && content.body.isNotEmpty()) {
            builder.setContentText(content.body)
        }

        NotificationManagerCompat.from(context).notify(content.id, builder.build())
    }

    companion object {
        const val ACTION_ALARM_FIRE = "io.github.januszbit.brulion.mobile.ACTION_ALARM_FIRE"
        const val CHANNEL_ID = "brulion_reminders"
        private const val CHANNEL_NAME = "Brulion Reminders"

        const val LOCK_PREFS = "io.github.januszbit.brulion.mobile.lock"
        const val KEY_APP_LOCKED = "app_locked"

        const val EXTRA_ID = "id"
        const val EXTRA_TITLE = "title"
        const val EXTRA_BODY = "body"
        const val EXTRA_AT = "at"
        const val EXTRA_ALARM = "alarm"
        const val EXTRA_PATH = "path"
        const val EXTRA_LINE = "line"
        const val EXTRA_REDACTED = "redacted"
        const val EXTRA_APP_LOCKED = "app_locked"

        fun persistLockState(context: Context, locked: Boolean) {
            context.getSharedPreferences(LOCK_PREFS, Context.MODE_PRIVATE)
                .edit()
                .putBoolean(KEY_APP_LOCKED, locked)
                .apply()
        }

        fun readPersistedLockState(context: Context): Boolean =
            context.getSharedPreferences(LOCK_PREFS, Context.MODE_PRIVATE)
                .getBoolean(KEY_APP_LOCKED, false)

        fun ensureNotificationChannel(context: Context) {
            val manager = context.getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager ?: return
            if (manager.getNotificationChannel(CHANNEL_ID) != null) return
            val channel = NotificationChannel(
                CHANNEL_ID,
                CHANNEL_NAME,
                NotificationManager.IMPORTANCE_HIGH,
            ).apply {
                description = "Scheduled note reminders and alarms"
                lockscreenVisibility = android.app.Notification.VISIBILITY_PRIVATE
            }
            manager.createNotificationChannel(channel)
        }

        /**
         * Builds an explicit internal broadcast intent, redacting extras BEFORE they enter the
         * `PendingIntent` / `AlarmManager` subsystem whenever [appLocked] is true.
         */
        fun buildAlarmBroadcastIntent(
            context: Context,
            entry: ScheduledAlarmEntry,
            appLocked: Boolean,
        ): Intent {
            val safe = redactEntry(entry, appLocked = appLocked || entry.redacted)
            return Intent(context, BrulionAlarmReceiver::class.java).apply {
                action = ACTION_ALARM_FIRE
                putExtra(EXTRA_ID, safe.id)
                putExtra(EXTRA_TITLE, safe.title)
                putExtra(EXTRA_BODY, safe.body)
                putExtra(EXTRA_AT, safe.atEpochMs)
                putExtra(EXTRA_ALARM, safe.alarm)
                putExtra(EXTRA_PATH, safe.path)
                putExtra(EXTRA_LINE, safe.line)
                putExtra(EXTRA_REDACTED, safe.redacted)
                putExtra(EXTRA_APP_LOCKED, appLocked || safe.redacted)
            }
        }

        fun readEntryFromIntent(intent: Intent): ScheduledAlarmEntry = ScheduledAlarmEntry(
            id = intent.getIntExtra(EXTRA_ID, 0),
            title = intent.getStringExtra(EXTRA_TITLE).orEmpty(),
            body = intent.getStringExtra(EXTRA_BODY).orEmpty(),
            atEpochMs = intent.getLongExtra(EXTRA_AT, 0L),
            alarm = intent.getBooleanExtra(EXTRA_ALARM, false),
            path = intent.getStringExtra(EXTRA_PATH).orEmpty(),
            line = intent.getIntExtra(EXTRA_LINE, 0),
            redacted = intent.getBooleanExtra(EXTRA_REDACTED, false),
        )

        /** Redacts a scheduled entry through [BrulionAlarmScheduler]'s canonical `ScheduledAlarmEntry.redactIfLocked`. */
        fun redactEntry(entry: ScheduledAlarmEntry, appLocked: Boolean): ScheduledAlarmEntry =
            if (appLocked || entry.redacted) {
                entry.redactIfLocked(appLocked = true)
            } else {
                entry
            }

        /** Pure JVM-testable notification content builder obeying App Lock redaction strictly. */
        fun buildNotificationContent(
            entry: ScheduledAlarmEntry,
            appLocked: Boolean,
        ): AlarmNotificationContent {
            val safe = redactEntry(entry, appLocked = appLocked)
            val fallbackTitle = if (safe.redacted) {
                BrulionAlarmScheduler.LOCKED_TITLE
            } else {
                safe.title.ifBlank { "Brulion Reminder" }
            }
            return AlarmNotificationContent(
                id = safe.id,
                title = fallbackTitle,
                body = if (safe.redacted) "" else safe.body,
                path = if (safe.redacted) "" else safe.path,
                line = if (safe.redacted) 0 else safe.line,
                alarm = safe.alarm,
                redacted = safe.redacted,
            )
        }
    }
}
