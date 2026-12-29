// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

import android.annotation.SuppressLint
import android.app.AlarmManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.SharedPreferences
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject

/**
 * One extension timer alarm stored independently of [Reminder]s so reminder refreshes and
 * periodic background checks never cancel or overwrite running extension timers.
 */
internal data class TimerAlarm(
  val id: Int,
  val key: String,
  val title: String,
  val body: String,
  val at: Long,
  val vault: String = "",
  val path: String = ""
) {
  fun toJson(): JSONObject =
    JSONObject()
      .put("id", id)
      .put("key", key)
      .put("title", title)
      .put("body", body)
      .put("at", at)
      .apply {
        if (vault.isNotEmpty()) put("vault", vault)
        if (path.isNotEmpty()) put("path", path)
      }

  fun putInto(intent: Intent): Intent = intent.putExtra(Extras.TIMER_ALARM, toJson().toString())

  companion object {
    fun fromJson(json: JSONObject): TimerAlarm? {
      return try {
        val key = json.optString("key", "")
        if (key.isEmpty()) return null
        TimerAlarm(
          id = json.getInt("id"),
          key = key,
          title = json.optString("title", ""),
          body = json.optString("body", ""),
          at = json.getLong("at"),
          vault = json.optString("vault", ""),
          path = json.optString("path", "")
        )
      } catch (_: JSONException) {
        null
      }
    }

    fun fromIntent(intent: Intent?): TimerAlarm? {
      val raw = intent?.getStringExtra(Extras.TIMER_ALARM) ?: return null
      return try {
        fromJson(JSONObject(raw))
      } catch (_: JSONException) {
        null
      }
    }

    fun listToJson(items: List<TimerAlarm>): String {
      val array = JSONArray()
      for (item in items) array.put(item.toJson())
      return array.toString()
    }

    fun listFromJson(raw: String?): List<TimerAlarm> {
      if (raw.isNullOrEmpty()) return emptyList()
      val array =
        try {
          JSONArray(raw)
        } catch (_: JSONException) {
          return emptyList()
        }
      val out = ArrayList<TimerAlarm>(array.length())
      for (i in 0 until array.length()) {
        val obj = array.optJSONObject(i) ?: continue
        fromJson(obj)?.let { out.add(it) }
      }
      return out
    }
  }
}

/** Pure, JVM-unit-testable state transitions for [TimerAlarms]. */
internal object TimerAlarmPlan {
  const val MAX_TIMERS = 64
  const val MISSED_WINDOW_MS = 24L * 60 * 60 * 1000
  const val FIRE_TOLERANCE_MS = 60_000L

  data class RearmPlan(
    val armed: List<TimerAlarm>,
    val missed: List<TimerAlarm>,
    val delivered: Set<DeliveredReminder>
  )

  data class FiredTransition(
    val firstDelivery: Boolean,
    val armed: List<TimerAlarm>,
    val delivered: Set<DeliveredReminder>
  )

  private fun isWithinWindow(at: Long, now: Long): Boolean {
    if (at > now) return false
    val cutoff = if (now >= Long.MIN_VALUE + MISSED_WINDOW_MS) now - MISSED_WINDOW_MS else Long.MIN_VALUE
    return at >= cutoff
  }

  private fun pruneDelivered(delivered: Set<DeliveredReminder>, now: Long): Set<DeliveredReminder> {
    if (delivered.isEmpty()) return emptySet()
    val cutoff = if (now >= Long.MIN_VALUE + MISSED_WINDOW_MS) now - MISSED_WINDOW_MS else Long.MIN_VALUE
    val upper = if (now <= Long.MAX_VALUE - FIRE_TOLERANCE_MS) now + FIRE_TOLERANCE_MS else Long.MAX_VALUE
    return delivered.filterTo(LinkedHashSet()) { it.at in cutoff..upper }
  }

  /** Inserts or replaces [incoming] (matching either `id` or `key`), dropping past entries. */
  fun upsert(previous: List<TimerAlarm>, incoming: TimerAlarm, now: Long): List<TimerAlarm> {
    val kept = previous.filterNot { it.id == incoming.id || it.key == incoming.key }.toMutableList()
    if (incoming.at > now) {
      kept.add(incoming)
    }
    return kept.sortedWith(compareBy<TimerAlarm> { it.at }.thenBy { it.id }).take(MAX_TIMERS)
  }

  fun remove(previous: List<TimerAlarm>, id: Int): List<TimerAlarm> =
    previous.filterNot { it.id == id }

  /**
   * Re-arms elapsed timer deadlines without timezone shifting (an extension countdown of 5 minutes
   * still ends 5 minutes later after crossing a timezone boundary).
   */
  fun rearm(
    stored: List<TimerAlarm>,
    now: Long,
    delivered: Set<DeliveredReminder> = emptySet()
  ): RearmPlan {
    val latest = LinkedHashMap<Int, TimerAlarm>()
    for (alarm in stored) {
      latest[alarm.id] = alarm
    }
    val armed =
      latest.values
        .filter { it.at > now }
        .sortedWith(compareBy<TimerAlarm> { it.at }.thenBy { it.id })
        .take(MAX_TIMERS)
    val activeDelivered = LinkedHashSet(pruneDelivered(delivered, now))
    val missed =
      latest.values
        .filter { alarm ->
          isWithinWindow(alarm.at, now) &&
            DeliveredReminder(alarm.id, alarm.at) !in activeDelivered
        }
        .sortedWith(compareBy<TimerAlarm> { it.at }.thenBy { it.id })
    for (alarm in missed) {
      activeDelivered.add(DeliveredReminder(alarm.id, alarm.at))
    }
    return RearmPlan(armed = armed, missed = missed, delivered = activeDelivered)
  }

  fun recordFired(
    previous: List<TimerAlarm>,
    delivered: Set<DeliveredReminder>,
    fired: TimerAlarm,
    now: Long
  ): FiredTransition {
    val active = LinkedHashSet(pruneDelivered(delivered, now))
    val first = active.add(DeliveredReminder(fired.id, fired.at))
    val upper = if (now <= Long.MAX_VALUE - FIRE_TOLERANCE_MS) now + FIRE_TOLERANCE_MS else Long.MAX_VALUE
    val remaining = previous.filterNot { it.id == fired.id && it.at <= upper }
    return FiredTransition(firstDelivery = first, armed = remaining, delivered = active)
  }
}

/** Dedicated SharedPreferences store for extension timer alarms (isolated from [ReminderStore]). */
internal class TimerAlarmStore(context: Context) {
  private val prefs: SharedPreferences =
    context.applicationContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)

  fun load(): List<TimerAlarm> = TimerAlarm.listFromJson(prefs.getString(KEY_ITEMS, null))

  fun delivered(): Set<DeliveredReminder> =
    DeliveredReminder.setFromJson(prefs.getString(KEY_DELIVERED, null))

  fun save(items: List<TimerAlarm>, delivered: Set<DeliveredReminder>? = null) {
    val editor = prefs.edit().putString(KEY_ITEMS, TimerAlarm.listToJson(items))
    if (delivered != null) {
      editor.putString(KEY_DELIVERED, DeliveredReminder.listToJson(delivered))
    }
    editor.apply()
  }

  private companion object {
    const val PREFS_NAME = "io.github.januszbit.brulion.android.timers"
    const val KEY_ITEMS = "items"
    const val KEY_DELIVERED = "delivered"
  }
}

/**
 * Schedules extension timer alarms and posts extension notifications using only "OK" actions
 * (never "Snooze" or "Done"). Re-armed on reboot/update/clock change in [BootReceiver].
 */
internal object TimerAlarms {
  private const val TAG = "BrulionAndroid"
  const val NOTIFICATION_TAG = "brulion-timer"
  const val EXTENSION_NOTIFY_TAG = "brulion-ext-notify"
  private const val ACCENT = 0xFF5B8DEF.toInt()
  val lock = Any()

  fun schedule(
    context: Context,
    alarm: TimerAlarm,
    now: Long = System.currentTimeMillis()
  ): AlarmScheduler.Result {
    return synchronized(lock) {
      val store = TimerAlarmStore(context)
      val previous = store.load()
      val next = TimerAlarmPlan.upsert(previous, alarm, now)
      val nextIds = next.mapTo(HashSet()) { it.id }
      for (old in previous) {
        if (old.id !in nextIds) cancelPendingIntent(context, old.id)
      }
      store.save(next)
      if (alarm.at <= now) {
        cancelPendingIntent(context, alarm.id)
        return AlarmScheduler.Result(0, AlarmScheduler.canScheduleExact(context))
      }
      val exact = AlarmScheduler.canScheduleExact(context)
      val armedExact = arm(context, alarm, exact)
      AlarmScheduler.Result(if (armedExact != null) 1 else 0, armedExact == true)
    }
  }

  fun cancel(context: Context, id: Int) {
    synchronized(lock) {
      val store = TimerAlarmStore(context)
      store.save(TimerAlarmPlan.remove(store.load(), id))
      cancelPendingIntent(context, id)
    }
    NotificationManagerCompat.from(context).cancel(NOTIFICATION_TAG, id)
  }

  fun rearmFromStore(context: Context, now: Long = System.currentTimeMillis()) {
    val missed =
      synchronized(lock) {
        val store = TimerAlarmStore(context)
        val stored = store.load()
        val delivered = store.delivered()
        if (stored.isEmpty() && delivered.isEmpty()) return
        val plan = TimerAlarmPlan.rearm(stored, now, delivered)
        val keepIds = plan.armed.mapTo(HashSet()) { it.id }
        for (item in stored) {
          if (item.id !in keepIds) cancelPendingIntent(context, item.id)
        }
        val exact = AlarmScheduler.canScheduleExact(context)
        for (item in plan.armed) {
          arm(context, item, exact)
        }
        store.save(plan.armed, plan.delivered)
        plan.missed
      }
    for (alarm in missed) {
      showTimerNotification(context, alarm)
    }
  }

  fun onFired(context: Context, intent: Intent, now: Long = System.currentTimeMillis()) {
    val alarm = TimerAlarm.fromIntent(intent) ?: return
    val first =
      synchronized(lock) {
        val store = TimerAlarmStore(context)
        val transition = TimerAlarmPlan.recordFired(store.load(), store.delivered(), alarm, now)
        store.save(transition.armed, transition.delivered)
        transition.firstDelivery
      }
    if (first) {
      showTimerNotification(context, alarm)
    }
  }

  @SuppressLint("ScheduleExactAlarm", "MissingPermission")
  private fun arm(context: Context, alarm: TimerAlarm, exact: Boolean): Boolean? {
    val alarms = context.getSystemService(Context.ALARM_SERVICE) as? AlarmManager ?: return null
    val op = firePendingIntent(context, alarm) ?: return null
    return try {
      if (exact) {
        alarms.setExactAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, alarm.at, op)
        true
      } else {
        alarms.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, alarm.at, op)
        false
      }
    } catch (e: SecurityException) {
      Log.w(TAG, "exact timer alarm refused, falling back to inexact", e)
      alarms.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, alarm.at, op)
      false
    }
  }

  private fun cancelPendingIntent(context: Context, id: Int) {
    val alarms = context.getSystemService(Context.ALARM_SERVICE) as? AlarmManager ?: return
    val existing =
      PendingIntent.getBroadcast(
        context,
        id,
        Intent(context, ReminderReceiver::class.java).setAction(Actions.FIRE_TIMER),
        PendingIntent.FLAG_NO_CREATE or PendingIntent.FLAG_IMMUTABLE
      )
    if (existing != null) {
      alarms.cancel(existing)
      existing.cancel()
    }
  }

  private fun firePendingIntent(context: Context, alarm: TimerAlarm): PendingIntent? =
    PendingIntent.getBroadcast(
      context,
      alarm.id,
      alarm.putInto(Intent(context, ReminderReceiver::class.java).setAction(Actions.FIRE_TIMER)),
      PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
    )

  @SuppressLint("MissingPermission")
  private fun showTimerNotification(context: Context, alarm: TimerAlarm) {
    if (!ReminderNotifier.canPost(context)) return
    ReminderNotifier.ensureChannels(context)

    val locked = ReminderRedaction.isLocked(context)
    val strings = AppLanguage.localized(context)
    val title = if (locked) "Brulion" else alarm.title.ifBlank { strings.getString(R.string.brulion_reminder_default_title) }
    val body = if (locked) strings.getString(R.string.brulion_reminder_locked) else alarm.body

    val channel = SoundStore(context).channel(SoundKind.REMINDER)
    val builder =
      NotificationCompat.Builder(context, channel.id)
        .setSmallIcon(R.drawable.ic_stat_brulion)
        .setColor(ACCENT)
        .setContentTitle(title)
        .setContentText(body)
        .setStyle(NotificationCompat.BigTextStyle().bigText(body))
        .setWhen(alarm.at)
        .setShowWhen(true)
        .setCategory(NotificationCompat.CATEGORY_REMINDER)
        .setPriority(NotificationCompat.PRIORITY_HIGH)
        .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
        .setAutoCancel(true)

    launchContentIntent(context, alarm.id, NOTIFICATION_TAG, if (locked) "" else alarm.path)?.let {
      builder.setContentIntent(it)
    }
    dismissActionIntent(context, alarm.id, NOTIFICATION_TAG)?.let {
      builder.addAction(0, strings.getString(R.string.brulion_action_ok), it)
    }
    NotificationManagerCompat.from(context).notify(NOTIFICATION_TAG, alarm.id, builder.build())
  }

  /**
   * Posts an immediate extension notification from `brulion.notify`.
   * Returns `false` honestly when notifications are disallowed or App Lock is active.
   */
  @SuppressLint("MissingPermission")
  fun showExtensionNotification(
    context: Context,
    id: Int,
    title: String,
    body: String,
    path: String
  ): Boolean {
    if (!ReminderNotifier.canPost(context) || ReminderRedaction.isLocked(context)) {
      return false
    }
    ReminderNotifier.ensureChannels(context)
    val strings = AppLanguage.localized(context)
    val channel = SoundStore(context).channel(SoundKind.REMINDER)
    val cleanTitle = title.ifBlank { "Brulion" }
    val builder =
      NotificationCompat.Builder(context, channel.id)
        .setSmallIcon(R.drawable.ic_stat_brulion)
        .setColor(ACCENT)
        .setContentTitle(cleanTitle)
        .setContentText(body)
        .setStyle(NotificationCompat.BigTextStyle().bigText(body))
        .setShowWhen(true)
        .setCategory(NotificationCompat.CATEGORY_MESSAGE)
        .setPriority(NotificationCompat.PRIORITY_HIGH)
        .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
        .setAutoCancel(true)

    launchContentIntent(context, id, EXTENSION_NOTIFY_TAG, path)?.let {
      builder.setContentIntent(it)
    }
    dismissActionIntent(context, id, EXTENSION_NOTIFY_TAG)?.let {
      builder.addAction(0, strings.getString(R.string.brulion_action_ok), it)
    }
    NotificationManagerCompat.from(context).notify(EXTENSION_NOTIFY_TAG, id, builder.build())
    return true
  }

  private fun launchContentIntent(
    context: Context,
    id: Int,
    tag: String,
    path: String
  ): PendingIntent? {
    val intent = context.packageManager.getLaunchIntentForPackage(context.packageName) ?: return null
    intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
    if (path.isNotEmpty()) {
      intent.putExtra(Extras.PATH, path)
      intent.putExtra(Extras.LINE, 0)
    }
    intent.putExtra(Extras.NOTIFICATION_ID, id)
    intent.putExtra(Extras.NOTIFICATION_TAG, tag)
    return PendingIntent.getActivity(
      context,
      id xor tag.hashCode(),
      intent,
      PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
    )
  }

  private fun dismissActionIntent(context: Context, id: Int, tag: String): PendingIntent? {
    val intent =
      Intent(context, ActionReceiver::class.java)
        .setAction(Actions.DISMISS)
        .putExtra(Extras.NOTIFICATION_ID, id)
        .putExtra(Extras.NOTIFICATION_TAG, tag)
    return PendingIntent.getBroadcast(
      context,
      id xor tag.hashCode(),
      intent,
      PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
    )
  }
}
