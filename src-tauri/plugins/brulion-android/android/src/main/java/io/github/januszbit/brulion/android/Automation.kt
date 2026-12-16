// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.util.Log
import org.json.JSONException
import org.json.JSONObject
import java.io.File
import java.io.IOException
import java.net.URLDecoder
import java.net.URLEncoder
import java.util.Locale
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

  private const val MIN_KEY_LENGTH = 16
  private const val MAX_STATE_FILE_BYTES = 1024L * 1024L
  private const val SHELL_STATE_FILE = "shell-state.json"
  private const val AUTOMATION_KEYS_PATH = "secrets/automation-keys.json"

  private val PARAMETERS = setOf(
    "page", "file", "path", "heading", "block", "line", "date", "daily", "title", "name", "folder",
    "template", "text", "content", "mode", "open", "create", "due", "scheduled", "start", "remind",
    "time", "alarm", "every", "priority", "parse", "query", "q", "view", "section", "tab", "tag",
    "extension", "command", "args", "url", "address", "code", "vault", "notebook", "key", "id",
    "x-source", "x-success", "x-error", "x-cancel"
  )

  private val QUICK_ADD_UNSUPPORTED_PARAMS = setOf(
    "page", "heading", "file", "path",
    "priority", "every", "scheduled", "start",
    "vault", "notebook",
    "mode", "date", "daily", "title", "name", "folder", "template", "block", "line", "parse"
  )

  const val MAX_URI_CHARS = 100_000

  enum class KeyVerdict(val error: String) {
    VALID(""),
    LINKS_OFF("links_off"),
    KEY_REQUIRED("key_required"),
    WRONG_KEY("wrong_key")
  }

  fun isBrulionUri(text: String?): Boolean {
    val t = text?.trim()?.lowercase(Locale.ROOT) ?: return false
    return t.startsWith("brulion:") || t.startsWith("web+brulion:")
  }

  /**
   * What [requestUri] reads from an intent's extras, each read lazily and only when needed (a
   * malformed extra must not spoil the others). [Bundle]-backed for intents, a map in tests.
   */
  interface RequestExtras {
    /** The extras' names, or null when they cannot be read. */
    fun keys(): Set<String>?

    /** The extra [key] when it is a string (`Bundle.getString`). */
    fun string(key: String): String?

    /** The extra [key] as a parameter value: a string, a char sequence, a boolean or a number. */
    fun parameter(key: String): String?

    /** `Intent.EXTRA_TEXT` as text (a share's text). */
    fun sharedText(): String?
  }

  private class BundleExtras(private val extras: Bundle) : RequestExtras {
    override fun keys(): Set<String>? = safely { extras.keySet() }

    override fun string(key: String): String? = safely { extras.getString(key) }

    override fun parameter(key: String): String? = extraString(extras, key)

    override fun sharedText(): String? = safely { extras.getCharSequence(Intent.EXTRA_TEXT)?.toString() }
  }

  fun requestUri(intent: Intent?): String? {
    if (intent == null) return null
    val extras = safely { intent.extras }
    return requestUri(safely { intent.dataString }, extras?.let { BundleExtras(it) })
  }

  /**
   * The `brulion://` address an automation intent asks for: its data, else its `uri` extra, else
   * `brulion://<action>` from its `action` (or `command`) extra; known parameters among the
   * extras replace those of the address. Null when nothing usable was given or it is too long.
   */
  fun requestUri(data: String?, extras: RequestExtras?): String? {
    val base = if (isBrulionUri(data)) {
      data!!.trim()
    } else {
      val uriExtra = extras?.string(EXTRA_URI)
      if (isBrulionUri(uriExtra)) {
        uriExtra!!.trim()
      } else {
        val action = (extras?.string(EXTRA_ACTION) ?: extras?.string("command"))?.trim()
        if (action.isNullOrEmpty() || !action.all { it.isLetter() || it == '-' }) return null
        "brulion://$action"
      }
    }
    if (base.length > MAX_URI_CHARS) return null
    val given = LinkedHashMap<String, String>()
    if (extras != null) {
      for (key in extras.keys() ?: emptySet()) {
        val name = key.lowercase(Locale.ROOT)
        if (name !in PARAMETERS) continue
        val value = extras.parameter(key) ?: continue
        given[name] = value
      }
      if ("text" !in given && "content" !in given) {
        extras.sharedText()?.let { given["text"] = it }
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
        val name = decode(pair.substringBefore('=')).trim().lowercase(Locale.ROOT)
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
    val first = parts.firstOrNull()?.lowercase(Locale.ROOT) ?: return ""
    return if (first == "x-callback-url") parts.getOrNull(1)?.lowercase(Locale.ROOT) ?: "" else first
  }

  fun paramOf(uri: String, name: String): String? {
    val question = uri.indexOf('?')
    if (question < 0) return null
    for (pair in uri.substring(question + 1).split('&')) {
      val key = decode(pair.substringBefore('=')).trim().lowercase(Locale.ROOT)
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

  /**
   * Constant-time, case-insensitive comparison of a supplied automation key against the stored
   * notebook key (mirrors `brulion_automation::policy::key_matches`).
   */
  fun keyMatches(rawGiven: String?, rawStored: String?): Boolean {
    val given = rawGiven?.trim()?.lowercase(Locale.ROOT).orEmpty()
    val stored = rawStored?.trim()?.lowercase(Locale.ROOT).orEmpty()
    if (given.isEmpty() || stored.length < MIN_KEY_LENGTH) return false
    var diff = if (given.length != stored.length) 1 else 0
    for (i in stored.indices) {
      val g = if (i < given.length) given[i].code else 0xffff
      diff = diff or (stored[i].code xor g)
    }
    return diff == 0
  }

  private fun readJsonObject(file: File): JSONObject? {
    if (!file.isFile || file.length() > MAX_STATE_FILE_BYTES) return null
    return try {
      JSONObject(file.readText(Charsets.UTF_8))
    } catch (_: IOException) {
      null
    } catch (_: JSONException) {
      null
    } catch (_: SecurityException) {
      null
    }
  }

  /**
   * The folder holding `shell-state.json` and `secrets/automation-keys.json`, given the app's
   * `filesDir`. The Rust shell keeps both in Tauri's `app_config_dir()` (`state_path` in
   * `src-tauri/src/lib.rs`; the key store is `KeyStore::file_in(<state_path's folder>)` in
   * `src-tauri/src/automation.rs`). On Android that is `Context.getDataDir()` — Tauri's
   * `PathPlugin.getConfigDir` — which is the parent of `filesDir` (`<dataDir>/files`), never
   * `filesDir` itself.
   */
  fun appConfigDirFromFilesDir(filesDir: File?): File? = filesDir?.absoluteFile?.parentFile

  /** The same folder as Rust's `app_config_dir()` on Android: [Context.getDataDir]. */
  fun appConfigDir(context: Context): File? =
    safely { context.dataDir } ?: appConfigDirFromFilesDir(safely { context.filesDir })

  /** Reads the `uriPolicy` from `shell-state.json` in [appDataDir] (see [appConfigDir]). */
  fun readUriPolicy(appDataDir: File?): String {
    if (appDataDir == null) return "ask"
    val obj = readJsonObject(File(appDataDir, SHELL_STATE_FILE)) ?: return "ask"
    return when (obj.optString("uriPolicy", "ask").trim().lowercase(Locale.ROOT)) {
      "key" -> "key"
      "off" -> "off"
      else -> "ask"
    }
  }

  fun readStoredKey(appDataDir: File?, vaultId: String): String {
    if (appDataDir == null || vaultId.isBlank()) return ""
    val obj = readJsonObject(File(appDataDir, AUTOMATION_KEYS_PATH)) ?: return ""
    val key = obj.optString(vaultId, "").trim()
    return if (key.length >= MIN_KEY_LENGTH) key else ""
  }

  fun verifyKey(appDataDir: File?, vaultId: String, uri: String): KeyVerdict {
    if (readUriPolicy(appDataDir) == "off") return KeyVerdict.LINKS_OFF
    val given = paramOf(uri, "key")?.trim().orEmpty()
    if (given.isEmpty()) return KeyVerdict.KEY_REQUIRED
    val stored = readStoredKey(appDataDir, vaultId)
    return if (keyMatches(given, stored)) KeyVerdict.VALID else KeyVerdict.WRONG_KEY
  }

  /**
   * Maps a background `capture`/`append`/`task`/`note` URI into a [WidgetAction] only when
   * [QuickAdd] can apply every supplied parameter losslessly. Returns `null` whenever extra
   * targeting/scheduling parameters (e.g. `page`, `heading`, `file`, `path`, `priority`, `every`,
   * `scheduled`, `start`, `vault`, `notebook`, relative `remind`, or `alarm=true` without a time)
   * would otherwise be discarded.
   */
  fun toQuickAddAction(uri: String, requestId: String, now: YmdDateTime): WidgetAction? {
    val action = actionOf(uri)
    if (action !in setOf("capture", "append", "task", "note")) return null
    val text = (paramOf(uri, "text") ?: paramOf(uri, "content")).orEmpty()
    if (text.isBlank()) return null
    if (QUICK_ADD_UNSUPPORTED_PARAMS.any { !paramOf(uri, it).isNullOrBlank() }) return null

    val dueRaw = paramOf(uri, "due")?.trim().orEmpty()
    val timeRaw = paramOf(uri, "time")?.trim().orEmpty()
    val remindRaw = paramOf(uri, "remind")?.trim().orEmpty()
    val alarmRaw = paramOf(uri, "alarm")?.trim().orEmpty()

    if (action != "task") {
      if (dueRaw.isNotEmpty() || timeRaw.isNotEmpty() || remindRaw.isNotEmpty() || alarmRaw.isNotEmpty()) {
        return null
      }
      return WidgetAction(
        id = requestId,
        kind = WidgetAction.KIND_NOTE,
        text = text,
        date = "",
        time = "",
        alarm = false,
        added = now.toString()
      )
    }

    val alarm = when (alarmRaw.lowercase(Locale.ROOT)) {
      "" -> false
      "true", "1", "yes" -> true
      "false", "0", "no" -> false
      else -> return null
    }
    val dueDate = if (dueRaw.isEmpty()) null else JournalAppend.parseDate(dueRaw) ?: return null
    if (remindRaw.isNotEmpty() && timeRaw.isNotEmpty()) return null

    val resolvedDate: YmdDate
    val resolvedTime: HmTime?
    when {
      remindRaw.isNotEmpty() -> {
        val full = parseReminderDateTime(remindRaw)
        if (full != null) {
          if (dueDate != null && dueDate != full.first) return null
          resolvedDate = full.first
          resolvedTime = full.second
        } else {
          val onlyTime = JournalAppend.parseTime(remindRaw) ?: return null
          resolvedDate = dueDate ?: now.date
          resolvedTime = onlyTime
        }
      }
      timeRaw.isNotEmpty() -> {
        val onlyTime = JournalAppend.parseTime(timeRaw) ?: return null
        resolvedDate = dueDate ?: now.date
        resolvedTime = onlyTime
      }
      else -> {
        resolvedDate = dueDate ?: now.date
        resolvedTime = null
      }
    }

    if (alarm && resolvedTime == null) return null

    return WidgetAction(
      id = requestId,
      kind = WidgetAction.KIND_TASK,
      text = text,
      date = resolvedDate.toString(),
      time = resolvedTime?.let { JournalAppend.hhmm(it) } ?: "",
      alarm = alarm,
      added = now.toString()
    )
  }

  private fun parseReminderDateTime(raw: String): Pair<YmdDate, HmTime>? {
    if (raw.length != 16 || (raw[10] != ' ' && raw[10] != 'T')) return null
    val date = JournalAppend.parseDate(raw.substring(0, 10)) ?: return null
    val time = JournalAppend.parseTime(raw.substring(11, 16)) ?: return null
    return date to time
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
