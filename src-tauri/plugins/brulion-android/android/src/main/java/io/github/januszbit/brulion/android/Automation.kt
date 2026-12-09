// Brulion — offline-first Markdown notes. SPDX-License-Identifier: AGPL-3.0-or-later

package io.github.januszbit.brulion.android

import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.util.Log
import org.json.JSONObject
import java.net.URLDecoder
import java.net.URLEncoder
import java.util.TimeZone
import java.util.UUID

/**
 * Pure URI normalization and Tasker/Automate broadcast helpers for `brulion://` deep links and
 * `io.github.januszbit.brulion.action.RUN` automation intents.
 */
internal object Automation {
  const val TAG = "BrulionAutomation"

  const val ACTION_RUN = "io.github.januszbit.brulion.action.RUN"
  const val ACTION_RESULT = "io.github.januszbit.brulion.action.RESULT"

  const val EXTRA_URI = "uri"
  const val EXTRA_ACTION = "action"
  const val EXTRA_RESULT_PACKAGE = "result_package"
  const val EXTRA_QUIET = "quiet"

  private val PARAMETERS = setOf(
    "page", "file", "path", "heading", "block", "line", "date", "daily", "title", "name", "folder",
    "template", "text", "content", "mode", "open", "create", "due", "scheduled", "start", "remind",
    "alarm", "every", "priority", "parse", "query", "q", "view", "section", "tab", "tag",
    "extension", "command", "args", "url", "address", "code", "vault", "notebook", "key", "id",
    "x-source", "x-success", "x-error", "x-cancel"
  )

  const val MAX_URI_CHARS = 100_000

  fun isBrulionUri(text: String?): Boolean {
    val t = text?.trim()?.lowercase() ?: return false
    return t.startsWith("brulion:") || t.startsWith("web+brulion:")
  }

  fun requestUri(intent: Intent?): String? {
    if (intent == null) return null
    val extras = safely { intent.extras }
    val data = safely { intent.dataString }
    val base = when {
      isBrulionUri(data) -> data!!.trim()
      isBrulionUri(extras?.let { safely { it.getString(EXTRA_URI) } }) -> extras!!.getString(EXTRA_URI)!!.trim()
      else -> {
        val action = (extras?.let { safely { it.getString(EXTRA_ACTION) } }
          ?: extras?.let { safely { it.getString("command") } })?.trim()
        if (action.isNullOrEmpty() || !action.all { it.isLetter() || it == '-' }) return null
        "brulion://$action"
      }
    }
    if (base.length > MAX_URI_CHARS) return null
    val given = LinkedHashMap<String, String>()
    if (extras != null) {
      for (key in safely { extras.keySet() } ?: emptySet()) {
        val name = key.lowercase()
        if (name !in PARAMETERS) continue
        val value = extraString(extras, key) ?: continue
        given[name] = value
      }
      if ("text" !in given && "content" !in given) {
        safely { extras.getCharSequence(Intent.EXTRA_TEXT)?.toString() }?.let { given["text"] = it }
      }
    }
    return withParams(base, given)?.takeIf { it.length <= MAX_URI_CHARS }
  }

  fun withParams(base: String, params: Map<String, String>): String? {
    if (params.isEmpty()) return base
    val question = base.indexOf('?')
    val head = if (question < 0) base else base.substring(0, question)
    val kept = ArrayList<String>()
    if (question >= 0) {
      for (pair in base.substring(question + 1).split('&')) {
        if (pair.isEmpty()) continue
        val name = decode(pair.substringBefore('=')).trim().lowercase()
        if (name in params || (name == "notebook" && "vault" in params) || (name == "vault" && "notebook" in params)) continue
        kept.add(pair)
      }
    }
    for ((name, value) in params) kept.add(encode(name) + "=" + encode(value))
    return if (kept.isEmpty()) head else head + "?" + kept.joinToString("&")
  }

  private fun extraString(extras: Bundle, key: String): String? =
    safely {
      @Suppress("DEPRECATION")
      when (val value = extras.get(key)) {
        is String -> value
        is CharSequence -> value.toString()
        is Boolean, is Int, is Long -> value.toString()
        else -> null
      }
    }

  fun actionOf(uri: String): String {
    val rest = uri.substringAfter(':').trimStart('/')
    val path = rest.substringBefore('?')
    val parts = path.split('/').filter { it.isNotEmpty() }
    val first = parts.firstOrNull()?.lowercase() ?: return ""
    return if (first == "x-callback-url") parts.getOrNull(1)?.lowercase() ?: "" else first
  }

  fun paramOf(uri: String, name: String): String? {
    val question = uri.indexOf('?')
    if (question < 0) return null
    for (pair in uri.substring(question + 1).split('&')) {
      val key = decode(pair.substringBefore('=')).trim().lowercase()
      if (key == name) return decode(pair.substringAfter('=', ""))
    }
    return null
  }

  fun encode(value: String): String = URLEncoder.encode(value, "UTF-8")

  fun decode(value: String): String =
    try {
      URLDecoder.decode(value, "UTF-8")
    } catch (_: IllegalArgumentException) {
      value
    }

  fun needsWindow(uri: String): Boolean {
    val action = actionOf(uri)
    val text = paramOf(uri, "text") ?: paramOf(uri, "content")
    val opens = action in setOf("open", "daily", "journal", "today", "search", "view", "pair") ||
      (action == "capture" && text.isNullOrBlank())
    val runs = action == "run" || action == "command"
    return opens || runs || paramOf(uri, "key").isNullOrBlank()
  }

  fun requestId(intent: Intent?, uri: String): String =
    safely { intent?.getStringExtra("id") }?.takeIf { it.isNotBlank() }
      ?: paramOf(uri, "id")?.takeIf { it.isNotBlank() }
      ?: UUID.randomUUID().toString()

  fun broadcastResult(context: Context, result: JSONObject, requestId: String, resultPackage: String?) {
    val intent = Intent(ACTION_RESULT)
    if (!resultPackage.isNullOrBlank()) intent.setPackage(resultPackage.trim())
    intent.putExtra("ok", result.optBoolean("ok", false))
    intent.putExtra("error", result.optString("error", ""))
    intent.putExtra("action", result.optString("action", ""))
    intent.putExtra("id", result.optString("id", "").ifEmpty { requestId })
    if (result.optBoolean("keyed", false)) {
      intent.putExtra("path", result.optString("path", ""))
      intent.putExtra("line", result.optInt("line", -1))
      intent.putExtra("kind", result.optString("kind", ""))
      intent.putExtra("reminder", result.optString("reminder", ""))
      intent.putExtra("message", result.optString("message", ""))
    }
    Log.i(TAG, "result: ok=${result.optBoolean("ok", false)} error=${result.optString("error", "")} action=${result.optString("action", "")}")
    try {
      context.sendBroadcast(intent)
    } catch (e: RuntimeException) {
      Log.w(TAG, "cannot send the automation result", e)
    }
  }

  fun provisionalReminder(result: JSONObject, now: YmdDateTime, zone: TimeZone = TimeZone.getDefault()): Reminder? {
    val at = result.optString("reminder", "")
    if (at.length < 16) return null
    val date = JournalAppend.parseDate(at.substring(0, 10)) ?: return null
    val time = JournalAppend.parseTime(at.substring(11, 16)) ?: return null
    val local = YmdDateTime(date, time)
    if (local <= now) return null
    val path = result.optString("path", "")
    val line = result.optInt("line", 0) - 1
    if (path.isEmpty() || line < 0) return null
    val id = result.optString("id", "").ifEmpty { "$path:$line" }
    return Reminder(
      id = -1 - ((("automation:$id").hashCode().toLong() and 0x3fffffffL).toInt()),
      title = taskTitle(result.optString("block", "")),
      body = result.optString("name", ""),
      at = local.toEpochMilli(zone),
      alarm = result.optBoolean("alarm", false),
      path = path,
      line = line,
      vault = result.optString("vault", ""),
      provisional = true,
      key = QuickAdd.PROVISIONAL_KEY + "automation-" + id,
      local = "${date}T${JournalAppend.hhmm(time)}",
      task = true
    )
  }

  fun taskTitle(block: String): String {
    var line = block.substringBefore('\n').trim()
    line = line.replaceFirst(Regex("^[-*+]\\s+(\\[[ xX/>-]\\]\\s+)?"), "")
    for (token in listOf(" ⏰", " 📅", " ⏳", " 🛫", " 🔁", " ⏫", " 🔼", " 🔽", " ⏬", " 🔺")) {
      val at = line.indexOf(token)
      if (at >= 0) line = line.substring(0, at)
    }
    return line.trim()
  }

  inline fun <T> safely(read: () -> T?): T? =
    try {
      read()
    } catch (e: RuntimeException) {
      Log.w(TAG, "malformed automation extra", e)
      null
    }
}
