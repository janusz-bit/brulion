// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

import android.annotation.SuppressLint
import android.content.Context
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject

/**
 * A task completion queued from a notification or home-screen widget while Brulion is closed.
 */
internal data class DoneRequest(
  val key: String,
  val local: String,
  val path: String,
  val line: Int,
  val title: String,
  val day: String,
  val vault: String = ""
) {
  fun toJson(): JSONObject =
    JSONObject()
      .put("key", key)
      .put("local", local)
      .put("path", path)
      .put("line", line)
      .put("title", title)
      .put("day", day)
      .put("vault", vault)

  companion object {
    fun of(reminder: Reminder, day: YmdDate): DoneRequest =
      DoneRequest(
        reminder.key.ifEmpty { "${reminder.path}:${reminder.line}" },
        reminder.local.ifEmpty { day.toString() },
        reminder.path,
        reminder.line,
        reminder.title,
        day.toString(),
        reminder.vault
      )

    /**
     * A task checked off in the Tasks widget. [path] and [line] are the snapshot's (the line
     * 0-based): the plugin hands them to `widgets.applyInbox` as "path:line".
     */
    fun ofWidgetTask(path: String, line: Int, title: String, day: YmdDate, vault: String): DoneRequest =
      DoneRequest("$path:$line", day.toString(), path, line, title, day.toString(), vault)

    fun fromJson(json: JSONObject): DoneRequest? {
      val request =
        DoneRequest(
          key = json.optString("key", ""),
          local = json.optString("local", ""),
          path = json.optString("path", ""),
          line = json.optInt("line", 0),
          title = json.optString("title", ""),
          day = json.optString("day", ""),
          vault = json.optString("vault", "")
        )
      return request.takeIf { it.key.isNotEmpty() && it.local.isNotEmpty() && it.path.isNotEmpty() }
    }
  }
}

/**
 * Queued task completions waiting to be applied by the Rust shell (`takeWidgetInbox` -> `widgets.applyInbox`).
 */
internal object DoneQueue {
  const val MAX_ENTRIES = 100

  private const val PREFS_NAME = "io.github.januszbit.brulion.android.done"
  private const val KEY_QUEUE = "queue"

  @SuppressLint("ApplySharedPref")
  fun add(context: Context, request: DoneRequest) {
    synchronized(AlarmScheduler.lock) {
      val prefs = context.applicationContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
      prefs.edit().putString(KEY_QUEUE, appended(prefs.getString(KEY_QUEUE, null), request)).commit()
    }
  }

  @SuppressLint("ApplySharedPref")
  fun take(context: Context, vault: String = ""): String =
    synchronized(AlarmScheduler.lock) {
      val prefs = context.applicationContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
      val raw = prefs.getString(KEY_QUEUE, null) ?: return "[]"
      val (taken, kept) = split(raw, vault)
      val edit = prefs.edit()
      if (kept.isEmpty()) edit.remove(KEY_QUEUE) else edit.putString(KEY_QUEUE, toJson(kept))
      edit.commit()
      toJson(taken)
    }

  fun size(context: Context): Int =
    parse(
      context.applicationContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE).getString(KEY_QUEUE, null)
    ).size

  fun split(raw: String?, vault: String): Pair<List<DoneRequest>, List<DoneRequest>> =
    parse(raw).partition { vault.isEmpty() || it.vault.isEmpty() || it.vault == vault }

  fun appended(raw: String?, request: DoneRequest, max: Int = MAX_ENTRIES): String {
    val items =
      parse(raw).filterNot {
        it.key == request.key && it.local == request.local && it.vault == request.vault
      } + request
    return toJson(items.takeLast(max.coerceAtLeast(1)))
  }

  fun parse(raw: String?): List<DoneRequest> {
    if (raw.isNullOrEmpty()) return emptyList()
    val array =
      try {
        JSONArray(raw)
      } catch (_: JSONException) {
        return emptyList()
      }
    val items = ArrayList<DoneRequest>(array.length())
    for (i in 0 until array.length()) {
      val json = array.optJSONObject(i) ?: continue
      DoneRequest.fromJson(json)?.let { items.add(it) }
    }
    return items
  }

  private fun toJson(items: List<DoneRequest>): String {
    val array = JSONArray()
    for (item in items) array.put(item.toJson())
    return array.toString()
  }
}
