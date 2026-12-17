// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject

/** A reminder of a task's block: "YYYY-MM-DD HH:mm", an alarm (⏰!) or not. */
internal data class TaskReminder(val at: String, val alarm: Boolean)

/** An open task of the snapshot (`brulion-app-widgets`). Dates "YYYY-MM-DD[ HH:mm]" or "". */
internal data class WidgetTask(
  val key: String,
  val text: String,
  val status: String,
  val priority: Int,
  val path: String,
  val line: Int,
  val page: String,
  val due: String,
  val scheduled: String,
  val start: String,
  val reminder: String,
  val alarm: Boolean,
  val recurring: Boolean,
  /** The section on the snapshot's day. */
  val section: String,
  /** Every reminder of the block ([reminder] is the one that counted on the snapshot's day). */
  val reminders: List<TaskReminder> = emptyList()
) {
  /** The block's reminder that counts on [day], null without one. */
  fun reminderOn(day: YmdDate): TaskReminder? {
    val all = reminders.ifEmpty { if (reminder.isEmpty()) emptyList() else listOf(TaskReminder(reminder, alarm)) }
    return TaskSections.nextReminder(all, day)
  }

  /** The section on [day] (mirrored by [TaskSections]). */
  fun sectionOn(day: YmdDate, weekStart: Int): String =
    TaskSections.sectionOf(
      status,
      dateOf(due),
      dateOf(scheduled),
      dateOf(start),
      reminderOn(day)?.let { dateOf(it.at) },
      day,
      weekStart
    )

  /**
   * The time shown in the row on [day]: the reminder's when it is that day, else the due time
   * that day; "" without one.
   */
  fun timeOn(day: YmdDate): String {
    val next = reminderOn(day)?.at ?: ""
    return when {
      dateOf(next) == day && next.length >= 16 -> next.substring(11, 16)
      dateOf(due) == day && due.length >= 16 -> due.substring(11, 16)
      else -> ""
    }
  }

  fun toJson(): JSONObject =
    JSONObject()
      .put("key", key)
      .put("text", text)
      .put("status", status)
      .put("priority", priority)
      .put("path", path)
      .put("line", line)
      .put("page", page)
      .put("due", due)
      .put("scheduled", scheduled)
      .put("start", start)
      .put("reminder", reminder)
      .put("alarm", alarm)
      .put("recurring", recurring)
      .put("section", section)
      .put("reminders", JSONArray().also { array -> reminders.forEach { array.put(JSONObject().put("at", it.at).put("alarm", it.alarm)) } })

  companion object {
    fun fromJson(json: JSONObject): WidgetTask? {
      val path = json.optString("path", "")
      if (path.isEmpty()) return null
      return WidgetTask(
        key = json.optString("key", ""),
        text = json.optString("text", ""),
        status = json.optString("status", "todo"),
        priority = json.optInt("priority", 0),
        path = path,
        line = json.optInt("line", 0),
        page = json.optString("page", ""),
        due = json.optString("due", ""),
        scheduled = json.optString("scheduled", ""),
        start = json.optString("start", ""),
        reminder = json.optString("reminder", ""),
        alarm = json.optBoolean("alarm", false),
        recurring = json.optBoolean("recurring", false),
        section = json.optString("section", ""),
        reminders = reminderList(json.optJSONArray("reminders"))
      )
    }

    private fun reminderList(array: JSONArray?): List<TaskReminder> {
      if (array == null) return emptyList()
      val out = ArrayList<TaskReminder>(array.length())
      for (i in 0 until array.length()) {
        val item = array.optJSONObject(i) ?: continue
        val at = item.optString("at", "")
        if (dateOf(at) != null) out.add(TaskReminder(at, item.optBoolean("alarm", false)))
      }
      return out
    }

    /** The date of a "YYYY-MM-DD[ HH:mm]" spec, null when there is none or it is broken. */
    fun dateOf(spec: String): YmdDate? = if (spec.length < 10) null else JournalAppend.parseDate(spec.substring(0, 10))
  }
}

/** Task sections matching `brulion-app-widgets`. */
internal object TaskSections {
  const val OVERDUE = "overdue"
  const val TODAY = "today"
  const val TOMORROW = "tomorrow"
  const val THIS_WEEK = "thisWeek"
  const val LATER = "later"
  const val NO_DATE = "noDate"
  const val DONE = "done"
  val ORDER = listOf(OVERDUE, TODAY, TOMORROW, THIS_WEEK, LATER, NO_DATE, DONE)

  fun sectionOf(
    status: String,
    due: YmdDate?,
    scheduled: YmdDate?,
    start: YmdDate?,
    reminder: YmdDate?,
    today: YmdDate,
    weekStart: Int
  ): String {
    if (status == "done" || status == "cancelled") return DONE
    if (due != null && due < today) return OVERDUE
    var date: YmdDate? = listOfNotNull(due, scheduled).minOrNull()
    if (date == null) date = reminder
    if (date == null && start != null && start > today) date = start
    return when {
      date == null -> NO_DATE
      date <= today -> TODAY
      date == today.plusDays(1) -> TOMORROW
      date <= endOfWeek(today, weekStart) -> THIS_WEEK
      else -> LATER
    }
  }

  fun nextReminder(reminders: List<TaskReminder>, today: YmdDate): TaskReminder? {
    var next: TaskReminder? = null
    var nextDate: YmdDate? = null
    for (r in reminders) {
      val date = WidgetTask.dateOf(r.at) ?: continue
      if (next == null || nextDate == null ||
        (nextDate < today && date >= today) ||
        (date >= today && r.at < next.at)
      ) {
        next = r
        nextDate = date
      }
    }
    return next
  }

  /** The first day of [date]'s week, weeks starting on [weekStart] (1 = Monday … 7 = Sunday). */
  fun startOfWeek(date: YmdDate, weekStart: Int): YmdDate {
    val start = if (weekStart in 1..7) weekStart else 1
    return date.minusDays((date.dayOfWeek - start + 7) % 7)
  }

  fun endOfWeek(date: YmdDate, weekStart: Int): YmdDate = startOfWeek(date, weekStart).plusDays(6)
}

internal data class CalendarEntry(
  val time: String,
  val minutes: Int,
  val title: String,
  val kind: String,
  val variant: String,
  val path: String,
  val line: Int,
  val isTask: Boolean,
  val closed: Boolean,
  val alarm: Boolean,
  val recurring: Boolean
) {
  fun toJson(): JSONObject =
    JSONObject()
      .put("time", time)
      .put("minutes", minutes)
      .put("title", title)
      .put("kind", kind)
      .put("variant", variant)
      .put("path", path)
      .put("line", line)
      .put("isTask", isTask)
      .put("closed", closed)
      .put("alarm", alarm)
      .put("recurring", recurring)

  companion object {
    fun fromJson(json: JSONObject): CalendarEntry =
      CalendarEntry(
        time = json.optString("time", ""),
        minutes = json.optInt("minutes", -1),
        title = json.optString("title", ""),
        kind = json.optString("kind", ""),
        variant = json.optString("variant", ""),
        path = json.optString("path", ""),
        line = json.optInt("line", 0),
        isTask = json.optBoolean("isTask", false),
        closed = json.optBoolean("closed", false),
        alarm = json.optBoolean("alarm", false),
        recurring = json.optBoolean("recurring", false)
      )
  }
}

internal data class CalendarDay(val journal: String, val kinds: List<String>, val items: List<CalendarEntry>)

internal data class PageRef(val path: String, val title: String)

internal data class CaptureDay(val date: YmdDate, val path: String, val exists: Boolean, val newText: String)

internal data class VaultInfo(val id: String, val name: String, val root: String)

/**
 * The snapshot the Rust shell (`brulion-app-widgets`) publishes for the Android home-screen
 * widgets (JSON version 1). Parsing never throws — a broken or unknown snapshot yields [EMPTY].
 */
internal class WidgetSnapshot private constructor(val json: JSONObject) {
  val built: String = json.optString("built", "")
  val today: YmdDate? = JournalAppend.parseDate(json.optString("today", ""))
  val weekStart: Int = json.optInt("weekStart", 1).let { if (it in 1..7) it else 1 }
  val locale: String get() = localeOf(json.optString("locale", ""))
  val vault: VaultInfo? =
    json.optJSONObject("vault")?.let {
      val root = it.optString("root", "")
      if (root.isEmpty()) null else VaultInfo(it.optString("id", ""), it.optString("name", ""), root)
    }
  val tasks: List<WidgetTask> = objects(json.optJSONArray("tasks")).mapNotNull { WidgetTask.fromJson(it) }
  val calendarFrom: YmdDate? = json.optJSONObject("calendar")?.let { JournalAppend.parseDate(it.optString("from", "")) }
  val calendarTo: YmdDate? = json.optJSONObject("calendar")?.let { JournalAppend.parseDate(it.optString("to", "")) }
  val days: Map<YmdDate, CalendarDay> = parseDays(json.optJSONObject("calendar")?.optJSONObject("days"))
  val favorites: List<PageRef> = pages(json.optJSONObject("notes")?.optJSONArray("favorites"))
  val recent: List<PageRef> = pages(json.optJSONObject("notes")?.optJSONArray("recent"))
  val capture: List<CaptureDay> =
    objects(json.optJSONObject("capture")?.optJSONArray("days")).mapNotNull {
      val date = JournalAppend.parseDate(it.optString("date", "")) ?: return@mapNotNull null
      val path = it.optString("path", "")
      if (path.isEmpty()) null else CaptureDay(date, path, it.optBoolean("exists", false), it.optString("newText", ""))
    }
  val remindersOn: Boolean = json.optBoolean("reminders", true)
  val hasVault: Boolean get() = vault != null
  val locked: Boolean = json.optBoolean("locked", false)

  fun tasksOn(day: YmdDate, sections: Collection<String>): List<Pair<String, WidgetTask>> =
    tasks
      .map { (if (day == today) it.section else it.sectionOn(day, weekStart)) to it }
      .filter { it.first in sections }
      .sortedBy { TaskSections.ORDER.indexOf(it.first) }

  fun captureOn(day: YmdDate): CaptureDay? = capture.firstOrNull { it.date == day }

  fun covers(day: YmdDate): Boolean {
    val from = calendarFrom ?: return false
    val to = calendarTo ?: return false
    return !day.isBefore(from) && !day.isAfter(to)
  }

  fun day(date: YmdDate): CalendarDay? = days[date]

  fun agenda(from: YmdDate, count: Int, days: Int = 62): List<Pair<YmdDate, CalendarDay>> {
    val out = ArrayList<Pair<YmdDate, CalendarDay>>()
    var date = from
    for (i in 0 until days) {
      if (out.size >= count) break
      this.days[date]?.let { if (it.items.isNotEmpty()) out.add(date to it) }
      date = date.plusDays(1)
    }
    return out
  }

  fun withAddedTask(task: WidgetTask, day: YmdDate?, entry: CalendarEntry?): WidgetSnapshot {
    val copy = JSONObject(json.toString())
    val tasks = copy.optJSONArray("tasks") ?: JSONArray().also { copy.put("tasks", it) }
    tasks.put(task.toJson())
    if (day != null && entry != null) {
      val calendar = copy.optJSONObject("calendar") ?: JSONObject().also { copy.put("calendar", it) }
      val days = calendar.optJSONObject("days") ?: JSONObject().also { calendar.put("days", it) }
      val dayJson = days.optJSONObject(day.toString()) ?: JSONObject().put("journal", "").put("kinds", JSONArray()).put("items", JSONArray())
      val items = objects(dayJson.optJSONArray("items")).map { CalendarEntry.fromJson(it) } + entry
      val sorted = items.sortedWith(compareBy<CalendarEntry> { it.minutes < 0 }.thenBy { if (it.minutes < 0) 0 else it.minutes })
      val array = JSONArray()
      for (item in sorted) array.put(item.toJson())
      dayJson.put("items", array)
      val kinds = dayJson.optJSONArray("kinds") ?: JSONArray()
      val mark = if (entry.variant == "neutral") "scheduled" else entry.variant
      if ((0 until kinds.length()).none { kinds.optString(it) == mark }) kinds.put(mark)
      dayJson.put("kinds", kinds)
      days.put(day.toString(), dayJson)
    }
    return WidgetSnapshot(copy)
  }

  /** Without the open task at [path]:[line]: just checked off in a widget, not applied yet. */
  fun withoutTask(path: String, line: Int): WidgetSnapshot {
    val copy = JSONObject(json.toString())
    val kept = JSONArray()
    for (task in objects(copy.optJSONArray("tasks"))) {
      if (task.optString("path", "") != path || task.optInt("line", 0) != line) kept.put(task)
    }
    copy.put("tasks", kept)
    return WidgetSnapshot(copy)
  }

  override fun toString(): String = json.toString()

  companion object {
    const val VERSION = 1

    val EMPTY = WidgetSnapshot(JSONObject().put("version", VERSION))

    fun localeOf(value: String): String =
      when (value) {
        "pl" -> "pl"
        "de" -> "de"
        else -> "en"
      }

    fun parse(raw: String?): WidgetSnapshot {
      if (raw.isNullOrEmpty()) return EMPTY
      return try {
        val json = JSONObject(raw)
        if (json.optInt("version", 0) != VERSION) EMPTY else WidgetSnapshot(json)
      } catch (_: JSONException) {
        EMPTY
      } catch (_: RuntimeException) {
        EMPTY
      }
    }

    /** The 42 days (six weeks) of [year]-[month]'s grid, weeks starting on [weekStart]. */
    fun monthGrid(year: Int, month: Int, weekStart: Int): List<YmdDate> {
      val first = TaskSections.startOfWeek(YmdDate(year, month, 1), weekStart)
      return (0 until 42).map { first.plusDays(it) }
    }

    private fun objects(array: JSONArray?): List<JSONObject> {
      if (array == null) return emptyList()
      val out = ArrayList<JSONObject>(array.length())
      for (i in 0 until array.length()) array.optJSONObject(i)?.let { out.add(it) }
      return out
    }

    private fun pages(array: JSONArray?): List<PageRef> =
      objects(array).mapNotNull {
        val path = it.optString("path", "")
        if (path.isEmpty()) null else PageRef(path, it.optString("title", path))
      }

    private fun parseDays(json: JSONObject?): Map<YmdDate, CalendarDay> {
      if (json == null) return emptyMap()
      val out = HashMap<YmdDate, CalendarDay>()
      for (key in json.keys()) {
        val date = JournalAppend.parseDate(key) ?: continue
        val day = json.optJSONObject(key) ?: continue
        val kinds = day.optJSONArray("kinds")
        out[date] =
          CalendarDay(
            day.optString("journal", ""),
            if (kinds == null) emptyList() else (0 until kinds.length()).map { kinds.optString(it) },
            objects(day.optJSONArray("items")).map { CalendarEntry.fromJson(it) }
          )
      }
      return out
    }
  }
}
