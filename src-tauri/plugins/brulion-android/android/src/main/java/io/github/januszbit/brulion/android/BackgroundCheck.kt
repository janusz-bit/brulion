// Brulion — offline-first Markdown notes. SPDX-License-Identifier: AGPL-3.0-or-later

package io.github.januszbit.brulion.android

import android.app.job.JobInfo
import android.app.job.JobScheduler
import android.content.ComponentName
import android.content.Context
import android.util.Log
import org.json.JSONException
import org.json.JSONObject
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.TimeZone

/**
 * Periodic Android JobScheduler background check (minimum 15 minutes): re-arms stored reminders,
 * refreshes home-screen widgets, and records last-run status for Settings -> Android.
 */
internal object BackgroundCheck {
  const val TAG = "BrulionBackground"
  const val JOB_ID = 0x4210
  const val MIN_INTERVAL_MINUTES = 15

  private const val PREFS = "io.github.januszbit.brulion.android.background"
  private const val KEY_ENABLED = "enabled"
  private const val KEY_INTERVAL = "intervalMinutes"
  private const val KEY_LAST_RUN_AT = "lastRunAt"
  private const val KEY_LAST_RESULT = "lastResult"
  private const val KEY_TARGET = "target"
  private const val KEY_STATUS = "status"

  data class Target(val vault: String, val intervalMinutes: Int, val json: String) {
    companion object {
      fun parse(json: String?): Target? {
        if (json.isNullOrBlank()) return null
        val o =
          try {
            JSONObject(json)
          } catch (_: JSONException) {
            return null
          }
        val vault = o.optString("vault")
        val interval = o.optInt("intervalMinutes", 0)
        if (o.optString("root").isEmpty() || o.optString("stateDir").isEmpty() || vault.isEmpty() || interval <= 0) {
          return null
        }
        return Target(vault, maxOf(interval, MIN_INTERVAL_MINUTES), json)
      }
    }
  }

  enum class Verdict { APPLY, FAILED, STALE, APP_TOOK_OVER }

  fun verdict(result: JSONObject?, current: Target?, appTookOver: Boolean): Verdict =
    when {
      result == null || !result.optBoolean("ok", false) || result.optJSONArray("reminders") == null -> Verdict.FAILED
      current == null || result.optString("vault") != current.vault -> Verdict.STALE
      appTookOver -> Verdict.APP_TOOK_OVER
      else -> Verdict.APPLY
    }

  fun statusOf(result: JSONObject?, verdict: Verdict, now: Long): JSONObject {
    val status =
      JSONObject()
        .put("at", now)
        .put("ok", result?.optBoolean("ok", false) ?: false)
        .put("applied", verdict == Verdict.APPLY)
        .put("verdict", verdict.name.lowercase(Locale.US))
        .put("reminders", result?.optJSONArray("reminders")?.length() ?: 0)
        .put("sync", result?.optString("sync", "off") ?: "off")
    result?.optString("error")?.takeIf { it.isNotEmpty() }?.let { status.put("error", it) }
    result?.optString("syncError")?.takeIf { it.isNotEmpty() }?.let { status.put("syncError", it) }
    if (result?.has("notes") == true) status.put("notes", result.optInt("notes"))
    if (result?.has("elapsedMs") == true) status.put("elapsedMs", result.optLong("elapsedMs"))
    return status
  }

  data class Status(val scheduled: Boolean, val lastRunAt: String?, val lastResult: String?)

  data class RunOutcome(val ok: Boolean, val ranAt: String, val summary: String)

  fun schedule(context: Context, enabled: Boolean, intervalMinutes: Int?): Status {
    val app = context.applicationContext
    val prefs = app.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
    val clamped = maxOf(intervalMinutes ?: prefs.getInt(KEY_INTERVAL, 60), MIN_INTERVAL_MINUTES)
    prefs.edit()
      .putBoolean(KEY_ENABLED, enabled)
      .putInt(KEY_INTERVAL, clamped)
      .apply()
    val scheduled = if (enabled) scheduleJob(app, clamped) else {
      cancelJob(app)
      false
    }
    return Status(
      scheduled = scheduled,
      lastRunAt = prefs.getString(KEY_LAST_RUN_AT, null),
      lastResult = prefs.getString(KEY_LAST_RESULT, null)
    )
  }

  fun currentStatus(context: Context): Status {
    val app = context.applicationContext
    val prefs = app.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
    val jobs = app.getSystemService(Context.JOB_SCHEDULER_SERVICE) as? JobScheduler
    val scheduled = prefs.getBoolean(KEY_ENABLED, false) && jobs?.getPendingJob(JOB_ID) != null
    return Status(
      scheduled = scheduled,
      lastRunAt = prefs.getString(KEY_LAST_RUN_AT, null),
      lastResult = prefs.getString(KEY_LAST_RESULT, null)
    )
  }

  fun runNow(context: Context): RunOutcome {
    val app = context.applicationContext
    val ranAt = isoNow()
    return try {
      val reminders = synchronized(AlarmScheduler.lock) {
        AlarmScheduler.rearmFromStore(app)
        ReminderStore(app).load().size
      }
      val counts = WidgetUpdater.refreshAll(app)
      val summary = "ok (reminders=$reminders, widgets=${counts.total})"
      recordRun(app, ranAt, "ok")
      RunOutcome(ok = true, ranAt = ranAt, summary = summary)
    } catch (e: Exception) {
      Log.w(TAG, "background check failed", e)
      val msg = e.message ?: e.toString()
      recordRun(app, ranAt, "failed: $msg")
      RunOutcome(ok = false, ranAt = ranAt, summary = msg)
    }
  }

  private fun recordRun(context: Context, ranAt: String, result: String) {
    context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
      .putString(KEY_LAST_RUN_AT, ranAt)
      .putString(KEY_LAST_RESULT, result)
      .putString(KEY_STATUS, JSONObject().put("at", ranAt).put("result", result).toString())
      .apply()
  }

  private fun isoNow(): String {
    val fmt = SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ss'Z'", Locale.US)
    fmt.timeZone = TimeZone.getTimeZone("UTC")
    return fmt.format(Date())
  }

  private fun scheduleJob(context: Context, minutes: Int): Boolean {
    val jobs = context.getSystemService(Context.JOB_SCHEDULER_SERVICE) as? JobScheduler ?: return false
    val period = minutes * 60_000L
    val pending = jobs.getPendingJob(JOB_ID)
    if (pending != null && pending.isPeriodic && pending.intervalMillis == period) return true
    val job =
      JobInfo.Builder(JOB_ID, ComponentName(context, BackgroundCheckJob::class.java))
        .setPeriodic(period)
        .setPersisted(true)
        .build()
    val result = jobs.schedule(job)
    val ok = result == JobScheduler.RESULT_SUCCESS
    Log.i(TAG, "background check every $minutes min: ${if (ok) "scheduled" else "refused"}")
    return ok
  }

  private fun cancelJob(context: Context) {
    val jobs = context.getSystemService(Context.JOB_SCHEDULER_SERVICE) as? JobScheduler ?: return
    if (jobs.getPendingJob(JOB_ID) != null) {
      jobs.cancel(JOB_ID)
      Log.i(TAG, "background check off")
    }
  }
}
