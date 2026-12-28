package io.github.januszbit.brulion.mobile.app

import android.app.AlarmManager
import android.content.Context
import android.os.Build
import org.json.JSONArray
import org.json.JSONObject

/** Exact-alarm delivery mode reported honestly based on Android `SCHEDULE_EXACT_ALARM` capability. */
enum class AlarmScheduleMode {
    Exact,
    InexactFallback,
}

/**
 * Pure alarm schedule record used by [BrulionAlarmScheduler].
 * When [redacted] is true, [title] is strictly `"Locked"` and [body]/[path] are strictly `""`.
 */
data class ScheduledAlarmEntry(
    val id: Int,
    val title: String,
    val body: String,
    val atEpochMs: Long,
    val alarm: Boolean,
    val path: String,
    val line: Int,
    val snoozed: Boolean = false,
    val redacted: Boolean = false,
) {
    fun redactIfLocked(appLocked: Boolean): ScheduledAlarmEntry =
        if (!appLocked) {
            this
        } else {
            copy(title = BrulionAlarmScheduler.LOCKED_TITLE, body = "", path = "", redacted = true)
        }

    fun toJson(): JSONObject = JSONObject()
        .put("id", id)
        .put("title", if (redacted) BrulionAlarmScheduler.LOCKED_TITLE else title)
        .put("body", if (redacted) "" else body)
        .put("at", atEpochMs)
        .put("alarm", alarm)
        .put("path", if (redacted) "" else path)
        .put("line", line)
        .put("snoozed", snoozed)
        .put("redacted", redacted)
}

/** Result of reconciling previous alarms against incoming vault reminders. */
data class AlarmReconcilePlan(
    val mode: AlarmScheduleMode,
    val armed: List<ScheduledAlarmEntry>,
    val missed: List<ScheduledAlarmEntry>,
    val cancelledIds: Set<Int>,
    val deliveredIds: Set<Int>,
    val appLocked: Boolean,
) {
    fun toJson(): JSONObject = JSONObject()
        .put("mode", mode.name)
        .put("appLocked", appLocked)
        .put("armed", JSONArray().also { arr -> armed.forEach { arr.put(it.toJson()) } })
        .put("missed", JSONArray().also { arr -> missed.forEach { arr.put(it.toJson()) } })
        .put("cancelledIds", JSONArray().also { arr -> cancelledIds.sorted().forEach { arr.put(it) } })
}

/**
 * Exact-alarm schedule reconciliation and `SCHEDULE_EXACT_ALARM` capability bridge.
 *
 * Strictly redacts alarm titles to `"Locked"` and clears `body`/`path` whenever `appLocked == true`,
 * and never claims exact delivery when Android 12+ revokes `SCHEDULE_EXACT_ALARM`.
 */
class BrulionAlarmScheduler(private val appContext: Context) {

    fun canScheduleExactAlarms(): Boolean = canScheduleExactAlarms(
        sdkInt = Build.VERSION.SDK_INT,
        alarmManager = appContext.getSystemService(Context.ALARM_SERVICE) as? AlarmManager,
    )

    fun scheduleMode(): AlarmScheduleMode =
        if (canScheduleExactAlarms()) AlarmScheduleMode.Exact else AlarmScheduleMode.InexactFallback

    fun reconcile(
        previous: List<ScheduledAlarmEntry>,
        incoming: List<ScheduledAlarmEntry>,
        nowEpochMs: Long,
        deliveredIds: Set<Int> = emptySet(),
        appLocked: Boolean,
        missedWindowMs: Long = DEFAULT_MISSED_WINDOW_MS,
    ): AlarmReconcilePlan = reconcilePlan(
        previous = previous,
        incoming = incoming,
        nowEpochMs = nowEpochMs,
        deliveredIds = deliveredIds,
        canScheduleExact = canScheduleExactAlarms(),
        appLocked = appLocked,
        missedWindowMs = missedWindowMs,
    )

    companion object {
        const val LOCKED_TITLE = "Locked"
        const val MAX_ALARMS = 64
        const val DEFAULT_MISSED_WINDOW_MS = 24L * 60L * 60L * 1000L

        internal fun canScheduleExactAlarms(sdkInt: Int, alarmManager: AlarmManager?): Boolean {
            if (sdkInt < Build.VERSION_CODES.S) return true
            return alarmManager?.canScheduleExactAlarms() ?: false
        }

        /**
         * Pure deterministic alarm reconciliation:
         * - Future incoming items (`at > now`) replace duplicates (last wins, `snoozed = false`).
         * - Still-future native snoozes from [previous] not overridden by [incoming] are kept.
         * - Previously armed entries within `[now - missedWindowMs, now]` not in [deliveredIds]
         *   surface as [AlarmReconcilePlan.missed].
         * - When [appLocked] is true, EVERY entry in [armed] and [missed] is strictly redacted
         *   to `title = "Locked"`, `body = ""`, `path = ""`, `redacted = true`.
         */
        fun reconcilePlan(
            previous: List<ScheduledAlarmEntry>,
            incoming: List<ScheduledAlarmEntry>,
            nowEpochMs: Long,
            deliveredIds: Set<Int> = emptySet(),
            canScheduleExact: Boolean,
            appLocked: Boolean,
            missedWindowMs: Long = DEFAULT_MISSED_WINDOW_MS,
        ): AlarmReconcilePlan {
            val latestIncoming = LinkedHashMap<Int, ScheduledAlarmEntry>()
            for (entry in incoming) {
                latestIncoming[entry.id] = entry.copy(snoozed = false)
            }
            val latestPrevious = LinkedHashMap<Int, ScheduledAlarmEntry>()
            for (entry in previous) {
                latestPrevious[entry.id] = entry
            }

            val freshFuture = latestIncoming.values.filter { it.atEpochMs > nowEpochMs }
            val freshFutureIds = freshFuture.mapTo(HashSet()) { it.id }

            val keptSnoozes = latestPrevious.values.filter {
                it.snoozed && it.atEpochMs > nowEpochMs && it.id !in freshFutureIds
            }

            val armedRaw = (freshFuture + keptSnoozes)
                .sortedWith(compareBy<ScheduledAlarmEntry> { it.atEpochMs }.thenBy { it.id })
                .take(MAX_ALARMS)
            val armedIds = armedRaw.mapTo(HashSet()) { it.id }

            val safeWindow = missedWindowMs.coerceAtLeast(0L)
            val cutoff = if (nowEpochMs >= Long.MIN_VALUE + safeWindow) nowEpochMs - safeWindow else Long.MIN_VALUE
            val missedRaw = latestPrevious.values
                .filter { entry ->
                    entry.id !in freshFutureIds &&
                        entry.atEpochMs <= nowEpochMs &&
                        entry.atEpochMs >= cutoff &&
                        entry.id !in deliveredIds
                }
                .sortedWith(compareBy<ScheduledAlarmEntry> { it.atEpochMs }.thenBy { it.id })

            val cancelledIds = latestPrevious.keys - armedIds
            val nextDelivered = LinkedHashSet(deliveredIds)
            missedRaw.forEach { nextDelivered.add(it.id) }

            return AlarmReconcilePlan(
                mode = if (canScheduleExact) AlarmScheduleMode.Exact else AlarmScheduleMode.InexactFallback,
                armed = armedRaw.map { it.redactIfLocked(appLocked) },
                missed = missedRaw.map { it.redactIfLocked(appLocked) },
                cancelledIds = cancelledIds,
                deliveredIds = nextDelivered,
                appLocked = appLocked,
            )
        }
    }
}
