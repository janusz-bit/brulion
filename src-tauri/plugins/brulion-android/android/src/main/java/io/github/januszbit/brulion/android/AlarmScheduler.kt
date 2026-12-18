// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

import android.annotation.SuppressLint
import android.app.AlarmManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.os.Build
import android.util.Log
import java.util.TimeZone

/**
 * The pure set arithmetic of [AlarmScheduler.replaceAll], [AlarmScheduler.rearmFromStore], and
 * [ReminderReceiver], kept apart so it is testable on the JVM.
 */
internal object AlarmSetPlan {
  /** Tolerance for an alarm delivered slightly ahead of its target epoch ms. */
  const val FIRE_TOLERANCE_MS = 60_000L

  data class Plan(
    /** Future reminders (`at > now`) to arm with AlarmManager and keep in [ReminderStore]. */
    val armed: List<Reminder>,
    /** Undelivered stored reminders within `[now - missedWindowMs, now]` to show immediately as missed. */
    val missed: List<Reminder>,
    /** Pruned delivered set including any newly surfaced [missed] entries. */
    val delivered: Set<DeliveredReminder>
  )

  data class FiredTransition(
    val firstDelivery: Boolean,
    val armed: List<Reminder>,
    val delivered: Set<DeliveredReminder>
  )

  /** True when [at] is due (`at <= now`) and at most [missedWindowMs] old, without signed Long overflow. */
  fun isWithinMissedWindow(
    at: Long,
    now: Long,
    missedWindowMs: Long = AlarmScheduler.MISSED_WINDOW_MS
  ): Boolean {
    if (at > now) return false
    val window = missedWindowMs.coerceAtLeast(0L)
    val cutoff = if (now >= Long.MIN_VALUE + window) now - window else Long.MIN_VALUE
    return at >= cutoff
  }

  /** Keeps only [delivered] records still within `[now - missedWindowMs, now + FIRE_TOLERANCE_MS]`. */
  fun pruneDelivered(
    delivered: Set<DeliveredReminder>,
    now: Long,
    missedWindowMs: Long = AlarmScheduler.MISSED_WINDOW_MS
  ): Set<DeliveredReminder> {
    if (delivered.isEmpty()) return emptySet()
    val window = missedWindowMs.coerceAtLeast(0L)
    val cutoff = if (now >= Long.MIN_VALUE + window) now - window else Long.MIN_VALUE
    val upper =
      if (now <= Long.MAX_VALUE - FIRE_TOLERANCE_MS) now + FIRE_TOLERANCE_MS else Long.MAX_VALUE
    val kept = LinkedHashSet<DeliveredReminder>(delivered.size)
    for (entry in delivered) {
      if (entry.at in cutoff..upper) {
        kept.add(entry)
      }
    }
    return kept
  }

  /** Shifts non-snoozed wall-clock reminders when the device time zone changed since they were stored. */
  fun shiftZone(items: List<Reminder>, storedZoneId: String?, currentZone: TimeZone): List<Reminder> {
    if (items.isEmpty() || storedZoneId.isNullOrEmpty() || storedZoneId == currentZone.id) {
      return items
    }
    val from = TimeZone.getTimeZone(storedZoneId)
    // Snoozes are "in N minutes", not a wall-clock time: they stay where they are.
    return items.map { if (it.snoozed) it else it.copy(at = WallClock.shift(it.at, from, currentZone)) }
  }

  /**
   * Computes the full transition for [AlarmScheduler.replaceAll]:
   * - [Plan.armed]: future reminders from [incoming] (last duplicate id wins, never a snooze) plus
   *   still-pending native snoozes from [previous] whose id is not rescheduled in the future by
   *   [incoming], sorted by time then id and capped at [AlarmScheduler.MAX_ALARMS].
   * - [Plan.missed]: previously stored reminders that came due (`now - missedWindowMs <= at <= now`),
   *   were not rescheduled into the future by [incoming], and are not already in [delivered],
   *   sorted by time then id.
   * - [Plan.delivered]: [delivered] pruned to the active window plus every entry in [Plan.missed].
   */
  fun plan(
    previous: List<Reminder>,
    incoming: List<Reminder>,
    now: Long,
    delivered: Set<DeliveredReminder> = emptySet(),
    missedWindowMs: Long = AlarmScheduler.MISSED_WINDOW_MS
  ): Plan {
    val latestIncoming = LinkedHashMap<Int, Reminder>()
    for (reminder in incoming) {
      latestIncoming[reminder.id] = reminder.copy(snoozed = false)
    }
    val latestPrevious = LinkedHashMap<Int, Reminder>()
    for (reminder in previous) {
      latestPrevious[reminder.id] = reminder
    }

    val fresh = latestIncoming.values.filter { it.at > now }
    val freshIds = fresh.mapTo(HashSet()) { it.id }
    val keptSnoozes = latestPrevious.values.filter { it.snoozed && it.at > now && it.id !in freshIds }
    val armed =
      (fresh + keptSnoozes)
        .sortedWith(compareBy<Reminder> { it.at }.thenBy { it.id })
        .take(AlarmScheduler.MAX_ALARMS)

    val activeDelivered = LinkedHashSet(pruneDelivered(delivered, now, missedWindowMs))
    val missed =
      latestPrevious.values
        .filter { reminder ->
          reminder.id !in freshIds &&
            isWithinMissedWindow(reminder.at, now, missedWindowMs) &&
            DeliveredReminder.of(reminder) !in activeDelivered
        }
        .sortedWith(compareBy<Reminder> { it.at }.thenBy { it.id })

    for (reminder in missed) {
      activeDelivered.add(DeliveredReminder.of(reminder))
    }

    return Plan(armed = armed, missed = missed, delivered = activeDelivered)
  }

  /**
   * Computes the transition for [AlarmScheduler.rearmFromStore] (already time-zone shifted):
   * future stored entries stay armed, undelivered due entries within [missedWindowMs] surface once
   * as missed, and older due entries are dropped.
   */
  fun rearm(
    stored: List<Reminder>,
    now: Long,
    delivered: Set<DeliveredReminder> = emptySet(),
    missedWindowMs: Long = AlarmScheduler.MISSED_WINDOW_MS
  ): Plan {
    val latestStored = LinkedHashMap<Int, Reminder>()
    for (reminder in stored) {
      latestStored[reminder.id] = reminder
    }
    val armed =
      latestStored.values
        .filter { it.at > now }
        .sortedWith(compareBy<Reminder> { it.at }.thenBy { it.id })
    val activeDelivered = LinkedHashSet(pruneDelivered(delivered, now, missedWindowMs))
    val missed =
      latestStored.values
        .filter { reminder ->
          isWithinMissedWindow(reminder.at, now, missedWindowMs) &&
            DeliveredReminder.of(reminder) !in activeDelivered
        }
        .sortedWith(compareBy<Reminder> { it.at }.thenBy { it.id })
    for (reminder in missed) {
      activeDelivered.add(DeliveredReminder.of(reminder))
    }
    return Plan(armed = armed, missed = missed, delivered = activeDelivered)
  }

  /**
   * Records an AlarmManager [fired] delivery: removes matching due entries from [previous] and
   * adds `(id, at)` to [delivered], reporting [FiredTransition.firstDelivery] = false when this
   * exact firing was already shown (e.g. surfaced as missed on app open moments earlier).
   */
  fun recordFired(
    previous: List<Reminder>,
    delivered: Set<DeliveredReminder>,
    fired: Reminder,
    now: Long,
    missedWindowMs: Long = AlarmScheduler.MISSED_WINDOW_MS
  ): FiredTransition {
    val active = LinkedHashSet(pruneDelivered(delivered, now, missedWindowMs))
    val firstDelivery = active.add(DeliveredReminder.of(fired))
    val toleranceUpper =
      if (now <= Long.MAX_VALUE - FIRE_TOLERANCE_MS) now + FIRE_TOLERANCE_MS else Long.MAX_VALUE
    val kept = previous.filterNot { it.id == fired.id && it.at <= toleranceUpper }
    return FiredTransition(firstDelivery = firstDelivery, armed = kept, delivered = active)
  }

  /**
   * The reminders to keep armed after the frontend sent [incoming], given the stored [previous]
   * set: the last entry of a duplicated id wins (as a plain reminder, not a snooze), reminders
   * due at or before [now] are dropped, native snoozes of [previous] still pending are kept
   * unless [incoming] has the same id still to come; sorted by time, then id, at most
   * [AlarmScheduler.MAX_ALARMS].
   */
  fun merge(previous: List<Reminder>, incoming: List<Reminder>, now: Long): List<Reminder> =
    plan(previous, incoming, now).armed
}

/**
 * Arms reminders with AlarmManager.
 *
 * Alarms use `setAlarmClock` (exact, wakes the device, shows the alarm icon), reminders
 * `setExactAndAllowWhileIdle`; without the exact-alarm permission both fall back to the
 * inexact `setAndAllowWhileIdle`. Each reminder id has its own PendingIntent (request code =
 * id), so arming an id again replaces its alarm.
 */
internal object AlarmScheduler {
  private const val TAG = "BrulionAndroid"

  /** Guards shared preferences read-modify-writes across plugin commands, receivers and widgets. */
  val lock = Any()

  /** Android refuses more than 500 concurrent alarms per app; keep room for snoozes. */
  const val MAX_ALARMS = 400

  /** Reminders missed while the phone was off or deferred are still shown if at most this old. */
  const val MISSED_WINDOW_MS = 24L * 60 * 60 * 1000

  data class Result(val scheduled: Int, val exact: Boolean)

  fun canScheduleExact(context: Context): Boolean {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) return true
    val alarms = context.getSystemService(Context.ALARM_SERVICE) as? AlarmManager ?: return false
    return alarms.canScheduleExactAlarms()
  }

  /**
   * Replaces the whole set with [incoming]: future entries are armed (last entry of a duplicated
   * id wins, pending native snoozes are kept unless the frontend sent the same id in the future),
   * undelivered stored entries that came due within [MISSED_WINDOW_MS] are shown once as missed
   * (unless "Show missed reminders" is off, [ReminderSettings.notifyMissed]), and alarms of
   * reminders no longer armed are cancelled.
   */
  fun replaceAll(
    context: Context,
    incoming: List<Reminder>,
    now: Long = System.currentTimeMillis()
  ): Result =
    synchronized(lock) {
      val store = ReminderStore(context)
      val zone = TimeZone.getDefault()
      val previous = AlarmSetPlan.shiftZone(store.load(), store.zone(), zone)
      val plan = AlarmSetPlan.plan(previous, incoming, now, store.delivered())

      val nextIds = plan.armed.mapTo(HashSet()) { it.id }
      for (reminder in previous) {
        if (reminder.id !in nextIds) cancel(context, reminder.id)
      }
      val exact = canScheduleExact(context)
      for (reminder in plan.armed) {
        arm(context, reminder, exact)
      }
      store.save(plan.armed, zone.id, plan.delivered)
      // Recorded as delivered either way: turning "Show missed reminders" on later does not
      // bring back what was missed while it was off.
      val notifyMissed = ReminderSettingsStore.load(context).notifyMissed
      for (reminder in ReminderSettings.missedToShow(plan.missed, notifyMissed)) {
        ReminderNotifier.show(context, reminder, missed = true)
      }
      Result(plan.armed.size, exact)
    }

  /**
   * Re-arms the stored reminders (after a reboot, an app update, a clock or time-zone change,
   * or when the exact-alarm permission changed). After a time-zone change reminders keep their
   * local wall-clock time. Reminders that came due meanwhile (phone off) are shown at once as
   * missed when they are at most [MISSED_WINDOW_MS] old (unless "Show missed reminders" is off,
   * [ReminderSettings.notifyMissed]), older ones are dropped.
   */
  fun rearmFromStore(context: Context, now: Long = System.currentTimeMillis()) {
    synchronized(lock) {
      val store = ReminderStore(context)
      val items = store.load()
      val zone = TimeZone.getDefault()
      val storedZone = store.zone()
      val delivered = store.delivered()
      if (items.isEmpty() && delivered.isEmpty()) {
        if (storedZone != zone.id) store.save(items, zone.id, emptySet())
        return
      }
      val shifted = AlarmSetPlan.shiftZone(items, storedZone, zone)
      val rearmed = AlarmSetPlan.rearm(shifted, now, delivered)
      val nextIds = rearmed.armed.mapTo(HashSet()) { it.id }
      for (reminder in shifted) {
        if (reminder.id !in nextIds) cancel(context, reminder.id)
      }
      val exact = canScheduleExact(context)
      for (reminder in rearmed.armed) {
        arm(context, reminder, exact)
      }
      store.save(rearmed.armed, zone.id, rearmed.delivered)
      val notifyMissed = ReminderSettingsStore.load(context).notifyMissed
      for (reminder in ReminderSettings.missedToShow(rearmed.missed, notifyMissed)) {
        ReminderNotifier.show(context, reminder, missed = true)
      }
    }
  }

  @SuppressLint("ScheduleExactAlarm", "MissingPermission")
  fun arm(context: Context, reminder: Reminder, exact: Boolean) {
    val alarms = context.getSystemService(Context.ALARM_SERVICE) as? AlarmManager ?: return
    val operation = firePendingIntent(context, reminder) ?: return
    try {
      if (exact && reminder.alarm) {
        val info = AlarmManager.AlarmClockInfo(reminder.at, ReminderNotifier.contentIntent(context, reminder))
        alarms.setAlarmClock(info, operation)
      } else if (exact) {
        alarms.setExactAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, reminder.at, operation)
      } else {
        alarms.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, reminder.at, operation)
      }
    } catch (e: SecurityException) {
      // The exact-alarm permission was revoked in the meantime.
      Log.w(TAG, "exact alarm refused, falling back to an inexact one", e)
      alarms.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, reminder.at, operation)
    }
  }

  fun cancel(context: Context, id: Int) {
    val alarms = context.getSystemService(Context.ALARM_SERVICE) as? AlarmManager ?: return
    val existing: PendingIntent? =
      PendingIntent.getBroadcast(
        context,
        id,
        fireIntent(context),
        PendingIntent.FLAG_NO_CREATE or PendingIntent.FLAG_IMMUTABLE
      )
    if (existing != null) {
      alarms.cancel(existing)
      existing.cancel()
    }
  }

  private fun fireIntent(context: Context): Intent =
    Intent(context, ReminderReceiver::class.java).setAction(Actions.FIRE)

  private fun firePendingIntent(context: Context, reminder: Reminder): PendingIntent? =
    PendingIntent.getBroadcast(
      context,
      reminder.id,
      reminder.putInto(fireIntent(context)),
      PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
    )
}

/** Local wall-clock arithmetic for reminders ("09:00" stays 09:00 in a new time zone). */
internal object WallClock {
  /** Moves [at] so that it shows the same local time in [to] as it did in [from]. */
  fun shift(at: Long, from: TimeZone, to: TimeZone): Long {
    // Local time of `at` in `from`, as if it were UTC.
    val local = at + from.getOffset(at)
    // Offset of `to` at the result; the second pass settles DST transitions.
    val guess = local - to.getOffset(local)
    return local - to.getOffset(guess)
  }
}
