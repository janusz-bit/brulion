// Brulion — offline-first Markdown notes. SPDX-License-Identifier: AGPL-3.0-or-later

package io.github.januszbit.brulion.android

import android.annotation.SuppressLint
import android.app.AlarmManager
import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.util.Log
import java.util.Calendar

/**
 * Persisted widget snapshot and per-calendar-widget month/day selection.
 */
internal object WidgetStore {
  private const val PREFS_NAME = "io.github.januszbit.brulion.android.widgets"
  private const val KEY_SNAPSHOT = "snapshot"
  private const val KEY_PUBLISHED_AT = "publishedAt"

  private fun prefs(context: Context) = context.applicationContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)

  fun snapshot(context: Context): WidgetSnapshot = WidgetSnapshot.parse(prefs(context).getString(KEY_SNAPSHOT, null))

  fun lastPublishedAt(context: Context): String? = prefs(context).getString(KEY_PUBLISHED_AT, null)

  @SuppressLint("ApplySharedPref")
  fun saveSnapshot(context: Context, snapshot: String, publishedAt: String? = null) {
    synchronized(AlarmScheduler.lock) {
      val edit = prefs(context).edit().putString(KEY_SNAPSHOT, snapshot)
      val stamp = publishedAt ?: WidgetSnapshot.parse(snapshot).built.takeIf { it.isNotEmpty() }
      if (stamp != null) edit.putString(KEY_PUBLISHED_AT, stamp)
      edit.commit()
    }
  }

  fun month(context: Context, widgetId: Int): YmMonth? =
    YmMonth.parse(prefs(context).getString("month.$widgetId", null))

  fun selectedDay(context: Context, widgetId: Int): YmdDate? =
    JournalAppend.parseDate(prefs(context).getString("day.$widgetId", null))

  fun setCalendar(context: Context, widgetId: Int, month: YmMonth?, day: YmdDate?) {
    val edit = prefs(context).edit()
    if (month == null) edit.remove("month.$widgetId") else edit.putString("month.$widgetId", month.toString())
    if (day == null) edit.remove("day.$widgetId") else edit.putString("day.$widgetId", day.toString())
    edit.apply()
  }

  fun forget(context: Context, widgetIds: IntArray) {
    val edit = prefs(context).edit()
    for (id in widgetIds) edit.remove("month.$id").remove("day.$id")
    edit.apply()
  }
}

/**
 * Redraws every placed widget from the stored snapshot and arms an inexact midnight redraw alarm.
 */
internal object WidgetUpdater {
  private const val TAG = "BrulionWidgets"
  private const val REQUEST_MIDNIGHT = 0x5701

  data class Counts(val tasks: Int, val calendar: Int, val notes: Int) {
    val total: Int get() = tasks + calendar + notes
  }

  fun counts(context: Context): Counts {
    val app = context.applicationContext
    val manager = AppWidgetManager.getInstance(app) ?: return Counts(0, 0, 0)
    return Counts(
      tasks = manager.getAppWidgetIds(ComponentName(app, TasksWidget::class.java)).size,
      calendar = manager.getAppWidgetIds(ComponentName(app, CalendarWidget::class.java)).size,
      notes = manager.getAppWidgetIds(ComponentName(app, NotesWidget::class.java)).size
    )
  }

  @Suppress("DEPRECATION")
  fun refreshAll(context: Context): Counts {
    val app = context.applicationContext
    val manager = AppWidgetManager.getInstance(app) ?: return Counts(0, 0, 0)
    val snapshot = WidgetStore.snapshot(app)
    var tasksCount = 0
    var calendarCount = 0
    var notesCount = 0
    for (kind in WidgetKind.values()) {
      val ids = manager.getAppWidgetIds(ComponentName(app, kind.provider))
      when (kind) {
        WidgetKind.TASKS -> tasksCount = ids.size
        WidgetKind.CALENDAR -> calendarCount = ids.size
        WidgetKind.NOTES -> notesCount = ids.size
      }
      if (ids.isEmpty()) continue
      for (id in ids) {
        try {
          manager.updateAppWidget(id, WidgetViews.render(app, kind, id, snapshot, manager.getAppWidgetOptions(id)))
        } catch (e: RuntimeException) {
          Log.e(TAG, "cannot draw the ${kind.name} widget $id", e)
        }
      }
      manager.notifyAppWidgetViewDataChanged(ids, R.id.widget_list)
    }
    armMidnight(app)
    return Counts(tasksCount, calendarCount, notesCount)
  }

  @Suppress("DEPRECATION")
  fun refresh(context: Context, kind: WidgetKind, widgetId: Int) {
    val app = context.applicationContext
    val manager = AppWidgetManager.getInstance(app) ?: return
    val snapshot = WidgetStore.snapshot(app)
    manager.updateAppWidget(widgetId, WidgetViews.render(app, kind, widgetId, snapshot, manager.getAppWidgetOptions(widgetId)))
    manager.notifyAppWidgetViewDataChanged(intArrayOf(widgetId), R.id.widget_list)
  }

  private fun armMidnight(context: Context) {
    val alarms = context.getSystemService(Context.ALARM_SERVICE) as? AlarmManager ?: return
    val next = Calendar.getInstance().apply {
      add(Calendar.DAY_OF_MONTH, 1)
      set(Calendar.HOUR_OF_DAY, 0)
      set(Calendar.MINUTE, 0)
      set(Calendar.SECOND, 5)
      set(Calendar.MILLISECOND, 0)
    }
    val intent = Intent(context, WidgetReceiver::class.java).setAction(WidgetReceiver.ACTION_MIDNIGHT)
    val operation =
      PendingIntent.getBroadcast(context, REQUEST_MIDNIGHT, intent, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
    alarms.set(AlarmManager.RTC, next.timeInMillis, operation)
  }
}

/**
 * Widget broadcasts (not exported): midnight redraw, calendar month navigation, day selection.
 */
class WidgetReceiver : BroadcastReceiver() {
  override fun onReceive(context: Context, intent: Intent) {
    val widgetId = intent.getIntExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, AppWidgetManager.INVALID_APPWIDGET_ID)
    when (intent.action) {
      ACTION_MIDNIGHT -> WidgetUpdater.refreshAll(context)
      ACTION_MONTH -> {
        if (widgetId == AppWidgetManager.INVALID_APPWIDGET_ID) return
        val today = YmdDate.today()
        val todayMonth = YmMonth.from(today)
        val shown = WidgetStore.month(context, widgetId) ?: todayMonth
        val delta = intent.getIntExtra(EXTRA_DELTA, 0)
        val month = if (delta == 0) null else shown.plusMonths(delta).takeIf { it != todayMonth }
        WidgetStore.setCalendar(context, widgetId, month, month?.atDay(1))
        WidgetUpdater.refresh(context, WidgetKind.CALENDAR, widgetId)
      }
      ACTION_DAY -> {
        if (widgetId == AppWidgetManager.INVALID_APPWIDGET_ID) return
        val day = JournalAppend.parseDate(intent.getStringExtra(EXTRA_DAY)) ?: return
        val today = YmdDate.today()
        val month = YmMonth.from(day).takeIf { it != YmMonth.from(today) }
        WidgetStore.setCalendar(context, widgetId, month, day.takeIf { it != today })
        WidgetUpdater.refresh(context, WidgetKind.CALENDAR, widgetId)
      }
    }
  }

  internal companion object {
    const val ACTION_MIDNIGHT = "io.github.januszbit.brulion.android.action.WIDGETS_MIDNIGHT"
    const val ACTION_MONTH = "io.github.januszbit.brulion.android.action.WIDGET_MONTH"
    const val ACTION_DAY = "io.github.januszbit.brulion.android.action.WIDGET_DAY"
    const val EXTRA_DELTA = "io.github.januszbit.brulion.android.extra.DELTA"
    const val EXTRA_DAY = "io.github.januszbit.brulion.android.extra.DAY"
  }
}
