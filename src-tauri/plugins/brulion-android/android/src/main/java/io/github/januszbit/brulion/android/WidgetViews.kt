// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.content.Context
import android.content.Intent
import android.graphics.Typeface
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.style.ForegroundColorSpan
import android.text.style.RelativeSizeSpan
import android.text.style.StyleSpan
import android.widget.RemoteViews
import androidx.annotation.ColorRes
import androidx.core.content.ContextCompat

internal enum class WidgetKind(val provider: Class<*>, val key: String) {
  TASKS(TasksWidget::class.java, "tasks"),
  CALENDAR(CalendarWidget::class.java, "calendar"),
  NOTES(NotesWidget::class.java, "notes");

  companion object {
    fun fromKey(key: String?): WidgetKind? = values().firstOrNull { it.key == key }
  }
}

/**
 * RemoteViews builder for the Tasks, Calendar, and Notes home-screen widgets.
 */
internal object WidgetViews {
  const val TALL_TASKS_DP = 300
  const val TALL_CALENDAR_DP = 270

  private const val REQUEST_OPEN_APP = 0x5710
  private const val REQUEST_QUICK_TASK = 0x5711
  private const val REQUEST_QUICK_NOTE = 0x5712

  fun render(context: Context, kind: WidgetKind, widgetId: Int, snapshot: WidgetSnapshot, options: Bundle?): RemoteViews =
    when (kind) {
      WidgetKind.TASKS -> tasks(context, widgetId, snapshot)
      WidgetKind.CALENDAR ->
        if (heightDp(options) >= TALL_CALENDAR_DP) calendar(context, widgetId, snapshot) else agenda(context, widgetId, snapshot)
      WidgetKind.NOTES -> notes(context, widgetId, snapshot)
    }

  fun heightDp(options: Bundle?): Int {
    if (options == null) return 0
    return maxOf(options.getInt(AppWidgetManager.OPTION_APPWIDGET_MIN_HEIGHT), options.getInt(AppWidgetManager.OPTION_APPWIDGET_MAX_HEIGHT))
  }

  private fun tasks(context: Context, widgetId: Int, snapshot: WidgetSnapshot): RemoteViews {
    val text = WidgetDates.localized(context, snapshot.locale)
    val today = YmdDate.today()
    val views = RemoteViews(context.packageName, R.layout.widget_tasks)
    views.setTextViewText(R.id.widget_title, text.getString(R.string.brulion_widget_my_day))
    val overdue = if (snapshot.locked) 0 else snapshot.tasksOn(today, listOf(TaskSections.OVERDUE)).size
    val subtitle = StringBuilder(WidgetDates.long(today, snapshot.locale))
    if (overdue > 0) subtitle.append(" · ").append(text.getString(R.string.brulion_widget_overdue_count, overdue))
    views.setTextViewText(R.id.widget_subtitle, subtitle)
    views.setTextViewText(
      R.id.widget_empty,
      text.getString(
        when {
          snapshot.locked -> R.string.brulion_widget_locked
          snapshot.hasVault -> R.string.brulion_widget_empty_today
          else -> R.string.brulion_widget_open_app
        }
      )
    )
    views.setOnClickPendingIntent(R.id.widget_header, openApp(context))
    views.setOnClickPendingIntent(R.id.widget_add, quickAdd(context, WidgetAction.KIND_TASK))
    views.setContentDescription(R.id.widget_add, text.getString(R.string.brulion_widget_add_task))
    list(context, views, WidgetKind.TASKS, widgetId)
    return views
  }

  private fun agenda(context: Context, widgetId: Int, snapshot: WidgetSnapshot): RemoteViews {
    val text = WidgetDates.localized(context, snapshot.locale)
    val today = YmdDate.today()
    val views = RemoteViews(context.packageName, R.layout.widget_calendar_small)
    views.setTextViewText(R.id.widget_title, text.getString(R.string.brulion_widget_calendar_label))
    views.setTextViewText(R.id.widget_subtitle, WidgetDates.long(today, snapshot.locale))
    views.setTextViewText(R.id.widget_empty, emptyCalendarText(text, snapshot, today))
    views.setOnClickPendingIntent(R.id.widget_header, openApp(context))
    views.setOnClickPendingIntent(R.id.widget_add, quickAdd(context, WidgetAction.KIND_TASK))
    views.setContentDescription(R.id.widget_add, text.getString(R.string.brulion_widget_add_task))
    list(context, views, WidgetKind.CALENDAR, widgetId)
    return views
  }

  private val DAY_IDS = IntArray(42) { dayId(it) }
  private val WEEKDAY_IDS =
    intArrayOf(R.id.widget_wd_0, R.id.widget_wd_1, R.id.widget_wd_2, R.id.widget_wd_3, R.id.widget_wd_4, R.id.widget_wd_5, R.id.widget_wd_6)

  private fun calendar(context: Context, widgetId: Int, snapshot: WidgetSnapshot): RemoteViews {
    val text = WidgetDates.localized(context, snapshot.locale)
    val today = YmdDate.today()
    val month = WidgetStore.month(context, widgetId) ?: YmMonth.from(today)
    val selected = selectedDay(context, widgetId, today)
    val views = RemoteViews(context.packageName, R.layout.widget_calendar)
    val monthTitle = WidgetDates.monthTitle(month.year, month.month, snapshot.locale)
    views.setTextViewText(R.id.widget_title, monthTitle)
    views.setContentDescription(R.id.widget_title, "$monthTitle — ${text.getString(R.string.brulion_widget_today)}")
    views.setOnClickPendingIntent(R.id.widget_title, monthIntent(context, widgetId, 0))
    views.setOnClickPendingIntent(R.id.widget_prev, monthIntent(context, widgetId, -1))
    views.setOnClickPendingIntent(R.id.widget_next, monthIntent(context, widgetId, 1))
    views.setContentDescription(R.id.widget_prev, text.getString(R.string.brulion_widget_previous_month))
    views.setContentDescription(R.id.widget_next, text.getString(R.string.brulion_widget_next_month))
    views.setOnClickPendingIntent(R.id.widget_add, quickAdd(context, WidgetAction.KIND_TASK))
    views.setContentDescription(R.id.widget_add, text.getString(R.string.brulion_widget_add_task))
    for (i in 0 until 7) {
      val weekday = (snapshot.weekStart - 1 + i) % 7 + 1
      views.setTextViewText(WEEKDAY_IDS[i], WidgetDates.weekdayShort(weekday, snapshot.locale))
    }
    val grid = WidgetSnapshot.monthGrid(month.year, month.month, snapshot.weekStart)
    for ((i, date) in grid.withIndex()) {
      val id = DAY_IDS[i]
      val label = SpannableStringBuilder(date.day.toString())
      if (date == today) label.setSpan(StyleSpan(Typeface.BOLD), 0, label.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
      val daySnap = if (snapshot.locked) null else snapshot.day(date)
      val dots = if (daySnap == null) emptyList() else dotsOf(daySnap.kinds)
      label.append('\n')
      if (dots.isEmpty()) {
        label.append(' ')
      } else {
        for (color in dots) {
          val start = label.length
          label.append('●')
          label.setSpan(ForegroundColorSpan(ContextCompat.getColor(context, color)), start, label.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
        }
      }
      label.setSpan(RelativeSizeSpan(0.55f), label.length - maxOf(1, dots.size), label.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
      views.setTextViewText(id, label)
      val fgRes = when {
        date == today -> R.color.widget_button_text
        date.month == month.month -> R.color.widget_text
        else -> R.color.widget_faint
      }
      textColor(context, views, id, fgRes)
      views.setInt(
        id,
        "setBackgroundResource",
        when (date) {
          today -> R.drawable.widget_cell_today
          selected -> R.drawable.widget_cell_selected
          else -> R.drawable.widget_cell
        }
      )
      val dayDesc = StringBuilder(WidgetDates.long(date, snapshot.locale))
      if (date == today) dayDesc.append(", ").append(text.getString(R.string.brulion_widget_today))
      val itemCount = daySnap?.items?.size ?: 0
      if (itemCount > 0) dayDesc.append(" (").append(itemCount).append(')')
      views.setContentDescription(id, dayDesc.toString())
      views.setOnClickPendingIntent(id, dayIntent(context, widgetId, i, date))
    }
    views.setTextViewText(R.id.widget_empty, emptyCalendarText(text, snapshot, selected))
    list(context, views, WidgetKind.CALENDAR, widgetId)
    return views
  }

  private fun notes(context: Context, widgetId: Int, snapshot: WidgetSnapshot): RemoteViews {
    val text = WidgetDates.localized(context, snapshot.locale)
    val today = YmdDate.today()
    val views = RemoteViews(context.packageName, R.layout.widget_notes)
    views.setTextViewText(R.id.widget_title, if (snapshot.locked) "Brulion" else snapshot.vault?.name?.takeIf { it.isNotEmpty() } ?: "Brulion")
    views.setTextViewText(R.id.widget_subtitle, WidgetDates.long(today, snapshot.locale))
    views.setTextViewText(R.id.widget_journal, text.getString(R.string.brulion_widget_journal_today))
    views.setTextViewText(R.id.widget_note, text.getString(R.string.brulion_widget_quick_note))
    views.setTextViewText(
      R.id.widget_empty,
      text.getString(
        when {
          snapshot.locked -> R.string.brulion_widget_locked
          snapshot.hasVault -> R.string.brulion_widget_notes_empty
          else -> R.string.brulion_widget_open_app
        }
      )
    )
    views.setOnClickPendingIntent(R.id.widget_header, openApp(context))
    val journal = if (snapshot.locked) null else todaysJournal(snapshot, today)
    views.setOnClickPendingIntent(R.id.widget_journal, if (journal != null) openNote(context, journal, 0, REQUEST_OPEN_APP + 1) else openApp(context))
    views.setOnClickPendingIntent(R.id.widget_note, quickAdd(context, WidgetAction.KIND_NOTE))
    views.setOnClickPendingIntent(R.id.widget_add, quickAdd(context, WidgetAction.KIND_NOTE))
    views.setContentDescription(R.id.widget_add, text.getString(R.string.brulion_widget_quick_note))
    list(context, views, WidgetKind.NOTES, widgetId)
    return views
  }

  fun selectedDay(context: Context, widgetId: Int, today: YmdDate): YmdDate {
    WidgetStore.selectedDay(context, widgetId)?.let { return it }
    val month = WidgetStore.month(context, widgetId) ?: return today
    return if (month == YmMonth.from(today)) today else month.atDay(1)
  }

  fun todaysJournal(snapshot: WidgetSnapshot, today: YmdDate): String? {
    snapshot.captureOn(today)?.let { if (it.exists) return it.path }
    return snapshot.day(today)?.journal?.takeIf { it.isNotEmpty() }
  }

  private fun emptyCalendarText(text: Context, snapshot: WidgetSnapshot, day: YmdDate): String =
    text.getString(
      when {
        snapshot.locked -> R.string.brulion_widget_locked
        !snapshot.hasVault -> R.string.brulion_widget_open_app
        !snapshot.covers(day) -> R.string.brulion_widget_calendar_outside
        else -> R.string.brulion_widget_calendar_empty
      }
    )

  fun dotsOf(kinds: List<String>): List<Int> {
    val order =
      listOf(
        "overdue" to R.color.widget_overdue,
        "alarm" to R.color.widget_reminder,
        "reminder" to R.color.widget_reminder,
        "due" to R.color.widget_accent,
        "scheduled" to R.color.widget_scheduled,
        "done" to R.color.widget_done,
        "journal" to R.color.widget_faint
      )
    return order.filter { it.first in kinds }.map { it.second }.distinct().take(3)
  }

  fun textColor(context: Context, views: RemoteViews, id: Int, @ColorRes color: Int) {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
      views.setColorStateList(id, "setTextColor", color)
    } else {
      views.setTextColor(id, ContextCompat.getColor(context, color))
    }
  }

  @Suppress("DEPRECATION")
  private fun list(context: Context, views: RemoteViews, kind: WidgetKind, widgetId: Int) {
    val service =
      Intent(context, WidgetListService::class.java)
        .putExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, widgetId)
        .putExtra(WidgetListService.EXTRA_KIND, kind.key)
    service.data = Uri.parse(service.toUri(Intent.URI_INTENT_SCHEME))
    views.setRemoteAdapter(R.id.widget_list, service)
    views.setEmptyView(R.id.widget_list, R.id.widget_empty)
    views.setPendingIntentTemplate(R.id.widget_list, rowTemplate(context, kind, widgetId))
  }

  fun launchIntent(context: Context): Intent =
    (context.packageManager.getLaunchIntentForPackage(context.packageName)
      ?: Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER).setPackage(context.packageName))
      .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)

  fun openApp(context: Context): PendingIntent =
    PendingIntent.getActivity(context, REQUEST_OPEN_APP, launchIntent(context), PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)

  private fun openNote(context: Context, path: String, line: Int, requestCode: Int): PendingIntent =
    PendingIntent.getActivity(
      context,
      requestCode,
      launchIntent(context).putExtra(Extras.PATH, path).putExtra(Extras.LINE, line),
      PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
    )

  private fun rowTemplate(context: Context, kind: WidgetKind, widgetId: Int): PendingIntent {
    val flags = PendingIntent.FLAG_UPDATE_CURRENT or (if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) PendingIntent.FLAG_MUTABLE else 0)
    val target =
      if (kind == WidgetKind.TASKS) {
        Intent(context, WidgetTaskActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
      } else {
        launchIntent(context)
      }
    return PendingIntent.getActivity(context, 0x6000 + widgetId, target, flags)
  }

  fun quickAdd(context: Context, kind: String): PendingIntent {
    val intent =
      Intent(context, QuickAddActivity::class.java)
        .putExtra(QuickAddActivity.EXTRA_KIND, kind)
        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK)
    val request = if (kind == WidgetAction.KIND_NOTE) REQUEST_QUICK_NOTE else REQUEST_QUICK_TASK
    return PendingIntent.getActivity(context, request, intent, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
  }

  private fun monthIntent(context: Context, widgetId: Int, delta: Int): PendingIntent {
    val intent =
      Intent(context, WidgetReceiver::class.java)
        .setAction(WidgetReceiver.ACTION_MONTH)
        .setData(Uri.parse("brulion-widget://month/$widgetId/$delta"))
        .putExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, widgetId)
        .putExtra(WidgetReceiver.EXTRA_DELTA, delta)
    return PendingIntent.getBroadcast(context, 0, intent, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
  }

  private fun dayIntent(context: Context, widgetId: Int, cell: Int, date: YmdDate): PendingIntent {
    val intent =
      Intent(context, WidgetReceiver::class.java)
        .setAction(WidgetReceiver.ACTION_DAY)
        .setData(Uri.parse("brulion-widget://day/$widgetId/$cell"))
        .putExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, widgetId)
        .putExtra(WidgetReceiver.EXTRA_DAY, date.toString())
    return PendingIntent.getBroadcast(context, 0, intent, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
  }

  private fun dayId(cell: Int): Int =
    when (cell) {
      0 -> R.id.widget_day_0; 1 -> R.id.widget_day_1; 2 -> R.id.widget_day_2; 3 -> R.id.widget_day_3
      4 -> R.id.widget_day_4; 5 -> R.id.widget_day_5; 6 -> R.id.widget_day_6; 7 -> R.id.widget_day_7
      8 -> R.id.widget_day_8; 9 -> R.id.widget_day_9; 10 -> R.id.widget_day_10; 11 -> R.id.widget_day_11
      12 -> R.id.widget_day_12; 13 -> R.id.widget_day_13; 14 -> R.id.widget_day_14; 15 -> R.id.widget_day_15
      16 -> R.id.widget_day_16; 17 -> R.id.widget_day_17; 18 -> R.id.widget_day_18; 19 -> R.id.widget_day_19
      20 -> R.id.widget_day_20; 21 -> R.id.widget_day_21; 22 -> R.id.widget_day_22; 23 -> R.id.widget_day_23
      24 -> R.id.widget_day_24; 25 -> R.id.widget_day_25; 26 -> R.id.widget_day_26; 27 -> R.id.widget_day_27
      28 -> R.id.widget_day_28; 29 -> R.id.widget_day_29; 30 -> R.id.widget_day_30; 31 -> R.id.widget_day_31
      32 -> R.id.widget_day_32; 33 -> R.id.widget_day_33; 34 -> R.id.widget_day_34; 35 -> R.id.widget_day_35
      36 -> R.id.widget_day_36; 37 -> R.id.widget_day_37; 38 -> R.id.widget_day_38; 39 -> R.id.widget_day_39
      40 -> R.id.widget_day_40; else -> R.id.widget_day_41
    }
}
