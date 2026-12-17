// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

import android.annotation.SuppressLint
import android.content.Context
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject
import java.util.UUID

/**
 * An entry of a widget's quick add ([QuickAddActivity]) or background automation: a task or a note
 * queued for the Rust shell (`brulion-app-widgets::widget_actions`).
 */
internal data class WidgetAction(
  val id: String,
  val kind: String,
  val text: String,
  val date: String = "",
  val time: String = "",
  val alarm: Boolean = false,
  val vault: String = "",
  val added: String = ""
) {
  /** The id the app sees and acknowledges the entry by ([queueEntryId]), not the sender's [id]. */
  val entryId: String get() = queueEntryId(this)

  fun toJson(): JSONObject =
    JSONObject()
      .put("id", id)
      .put("kind", kind)
      .put("text", text)
      .put("date", date)
      .put("time", time)
      .put("alarm", alarm)
      .put("vault", vault)
      .put("added", added)

  companion object {
    const val KIND_TASK = "task"
    const val KIND_NOTE = "note"

    fun fromJson(json: JSONObject): WidgetAction? {
      val action =
        WidgetAction(
          id = json.optString("id", ""),
          kind = json.optString("kind", KIND_TASK),
          text = json.optString("text", ""),
          date = json.optString("date", ""),
          time = json.optString("time", ""),
          alarm = json.optBoolean("alarm", false),
          vault = json.optString("vault", ""),
          added = json.optString("added", "")
        )
      return action.takeIf { it.id.isNotEmpty() && (it.kind == KIND_TASK || it.kind == KIND_NOTE) }
    }
  }
}

/**
 * Names a queued entry by its content (a data class). The sender's own id would not do: Tasker may
 * send the same one every time, and an entry that replaced the one the app has read must not be
 * taken off the queue with it.
 */
internal fun queueEntryId(entry: Any): String =
  UUID.nameUUIDFromBytes(entry.toString().toByteArray(Charsets.UTF_8)).toString()

/**
 * Quick-add entries queued until the Tauri shell opens and applies them (`takeWidgetInbox` ->
 * `widgets.applyInbox` -> `ackWidgetInbox`): reading leaves an entry queued, only [acknowledge]
 * removes it. Persisted synchronously via `commit()`.
 */
internal object WidgetInbox {
  const val MAX_ENTRIES = 200

  private const val PREFS_NAME = "io.github.januszbit.brulion.android.widget-inbox"
  private const val KEY_QUEUE = "queue"

  @SuppressLint("ApplySharedPref")
  fun add(context: Context, action: WidgetAction) {
    synchronized(AlarmScheduler.lock) {
      val prefs = context.applicationContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
      prefs.edit().putString(KEY_QUEUE, appended(prefs.getString(KEY_QUEUE, null), action)).commit()
    }
  }

  @SuppressLint("ApplySharedPref")
  fun addAll(context: Context, actions: List<WidgetAction>) {
    if (actions.isEmpty()) return
    synchronized(AlarmScheduler.lock) {
      val prefs = context.applicationContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
      prefs.edit().putString(KEY_QUEUE, appendedAll(prefs.getString(KEY_QUEUE, null), actions)).commit()
    }
  }

  /** The entries queued for the notebook [vault] (all of them when empty); they stay queued. */
  fun peek(context: Context, vault: String): List<WidgetAction> =
    split(
      context.applicationContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE).getString(KEY_QUEUE, null),
      vault
    ).first

  /** Takes the entries named by [ids] ([WidgetAction.entryId]) off the queue; how many it were. */
  @SuppressLint("ApplySharedPref")
  fun acknowledge(context: Context, ids: Set<String>): Int =
    synchronized(AlarmScheduler.lock) {
      val prefs = context.applicationContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
      val raw = prefs.getString(KEY_QUEUE, null)
      val kept = without(raw, ids)
      val removed = parse(raw).size - kept.size
      if (removed > 0) {
        val edit = prefs.edit()
        if (kept.isEmpty()) edit.remove(KEY_QUEUE) else edit.putString(KEY_QUEUE, toJson(kept))
        check(edit.commit()) { "could not write the widget inbox" }
      }
      removed
    }

  fun without(raw: String?, ids: Set<String>): List<WidgetAction> = parse(raw).filterNot { it.entryId in ids }

  /** [items] as `widgets.applyInbox` takes them, each under its [WidgetAction.entryId]. */
  fun payload(items: List<WidgetAction>): String {
    val array = JSONArray()
    for (item in items) array.put(item.toJson().put("id", item.entryId))
    return array.toString()
  }

  fun split(raw: String?, vault: String): Pair<List<WidgetAction>, List<WidgetAction>> =
    parse(raw).partition { vault.isEmpty() || it.vault.isEmpty() || it.vault == vault }

  fun appended(raw: String?, action: WidgetAction, max: Int = MAX_ENTRIES): String {
    val items = parse(raw).filterNot { it.id == action.id } + action
    return toJson(items.takeLast(max.coerceAtLeast(1)))
  }

  fun appendedAll(raw: String?, actions: List<WidgetAction>, max: Int = MAX_ENTRIES): String =
    actions.fold(raw ?: "[]") { queue, action -> appended(queue, action, max) }

  fun parse(raw: String?): List<WidgetAction> {
    if (raw.isNullOrEmpty()) return emptyList()
    val array =
      try {
        JSONArray(raw)
      } catch (_: JSONException) {
        return emptyList()
      }
    val items = ArrayList<WidgetAction>(array.length())
    for (i in 0 until array.length()) {
      val json = array.optJSONObject(i) ?: continue
      WidgetAction.fromJson(json)?.let { items.add(it) }
    }
    return items
  }

  private fun toJson(items: List<WidgetAction>): String {
    val array = JSONArray()
    for (item in items) array.put(item.toJson())
    return array.toString()
  }
}
