// Brulion — offline-first Markdown notes. SPDX-License-Identifier: AGPL-3.0-or-later

package io.github.januszbit.brulion.android

import android.content.Context
import android.util.Log
import java.io.File
import java.util.TimeZone

/**
 * Quick add of widgets, Quick Settings tiles, and launcher shortcuts: appends to today's journal
 * directly when the vault is unlocked and writable, otherwise queues in [WidgetInbox] for the
 * Tauri shell to apply upon next open/unlock.
 */
internal object QuickAdd {
  private const val TAG = "BrulionWidgets"

  enum class Outcome { WRITTEN, QUEUED, EMPTY }

  enum class DayChoice { TODAY, TOMORROW, NONE, DATE }

  fun resolveDay(choice: DayChoice, customDate: YmdDate?, today: YmdDate): YmdDate? =
    when (choice) {
      DayChoice.TODAY -> today
      DayChoice.TOMORROW -> today.plusDays(1)
      DayChoice.NONE -> null
      DayChoice.DATE -> customDate ?: today
    }

  fun add(context: Context, action: WidgetAction, now: YmdDateTime = YmdDateTime.now()): Outcome {
    val block = JournalAppend.actionBlock(action)
    if (block.isEmpty()) return Outcome.EMPTY
    val app = context.applicationContext
    val snapshot = WidgetStore.snapshot(app)
    val vault = snapshot.vault
    val today = now.date
    val day = snapshot.captureOn(today)
    if (!snapshot.locked && vault != null && day != null) {
      val result = JournalAppend.appendToFile(File(vault.root), day.path, day.newText, block)
      if (result.ok && result.file != null) {
        Log.i(TAG, "quick add wrote ${day.path}:${result.line}")
        if (action.kind == WidgetAction.KIND_TASK) {
          val task = optimisticTask(action, day.path, result.line, snapshot.today ?: today, snapshot.weekStart)
          WidgetStore.saveSnapshot(app, snapshot.withAddedTask(task, JournalAppend.parseDate(action.date), entryOf(task, action)).toString())
          if (snapshot.remindersOn) provisionalReminder(action, task, vault, now)?.let { arm(app, it) }
        }
        BrulionAndroidPlugin.notifyWidgetInboxUpdated()
        WidgetUpdater.refreshAll(app)
        return Outcome.WRITTEN
      }
      Log.w(TAG, "quick add could not write ${day.path}: ${result.error}; queued for the app")
    }
    WidgetInbox.add(app, action.copy(vault = action.vault.ifEmpty { vault?.id ?: "" }))
    BrulionAndroidPlugin.notifyWidgetInboxUpdated()
    return Outcome.QUEUED
  }

  fun optimisticTask(action: WidgetAction, path: String, line: Int, snapshotDay: YmdDate, weekStart: Int): WidgetTask {
    val date = JournalAppend.parseDate(action.date)
    val time = if (date != null) JournalAppend.parseTime(action.time) else null
    val due = if (date != null && time == null) date.toString() else ""
    val reminder = if (date != null && time != null) "$date ${JournalAppend.hhmm(time)}" else ""
    val page = path.substringAfterLast('/').removeSuffix(".md")
    val section = TaskSections.sectionOf("todo", JournalAppend.parseDate(due), null, null, date.takeIf { time != null }, snapshotDay, weekStart)
    return WidgetTask(
      key = "$path:$line",
      text = JournalAppend.cleanItemText(action.text),
      status = "todo",
      priority = 0,
      path = path,
      line = line,
      page = page,
      due = due,
      scheduled = "",
      start = "",
      reminder = reminder,
      alarm = action.alarm && time != null,
      recurring = false,
      section = section
    )
  }

  fun entryOf(task: WidgetTask, action: WidgetAction): CalendarEntry? {
    if (JournalAppend.parseDate(action.date) == null) return null
    val time = if (task.reminder.length >= 16) task.reminder.substring(11, 16) else ""
    val minutes = JournalAppend.parseTime(time)?.toMinutes() ?: -1
    val reminder = time.isNotEmpty()
    return CalendarEntry(
      time = time,
      minutes = minutes,
      title = task.text,
      kind = if (reminder) "reminder" else "due",
      variant = if (!reminder) "due" else if (task.alarm) "alarm" else "reminder",
      path = task.path,
      line = task.line,
      isTask = true,
      closed = false,
      alarm = task.alarm,
      recurring = false
    )
  }

  fun provisionalReminder(
    action: WidgetAction,
    task: WidgetTask,
    vault: VaultInfo,
    now: YmdDateTime,
    zone: TimeZone = TimeZone.getDefault()
  ): Reminder? {
    if (task.reminder.isEmpty() || task.reminder.length < 16) return null
    val date = JournalAppend.parseDate(task.reminder.substring(0, 10)) ?: return null
    val time = JournalAppend.parseTime(task.reminder.substring(11, 16)) ?: return null
    val local = YmdDateTime(date, time)
    if (local <= now) return null
    return Reminder(
      id = -1 - ((action.id.hashCode().toLong() and 0x3fffffffL).toInt()),
      title = task.text,
      body = vault.name,
      at = local.toEpochMilli(zone),
      alarm = task.alarm,
      path = task.path,
      line = task.line,
      vault = vault.id,
      provisional = true,
      key = PROVISIONAL_KEY + action.id,
      local = "${date}T${JournalAppend.hhmm(time)}",
      task = true
    )
  }

  const val PROVISIONAL_KEY = "widget:"

  private fun arm(context: Context, reminder: Reminder) {
    synchronized(AlarmScheduler.lock) {
      ReminderStore(context).upsert(reminder)
      AlarmScheduler.arm(context, reminder, AlarmScheduler.canScheduleExact(context))
    }
  }
}
