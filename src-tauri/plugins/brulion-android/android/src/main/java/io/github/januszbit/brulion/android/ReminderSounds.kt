// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

import android.annotation.SuppressLint
import android.content.Context
import android.content.Intent
import android.content.SharedPreferences
import android.media.AudioAttributes
import android.media.Ringtone
import android.media.RingtoneManager
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager
import android.util.Log
import org.json.JSONException
import org.json.JSONObject
import java.util.Locale

internal enum class SoundKind(val code: Int, val key: String, val baseChannel: String) {
  REMINDER(0, "reminder", ReminderNotifier.CHANNEL_REMINDERS),
  ALARM(1, "alarm", ReminderNotifier.CHANNEL_ALARMS);

  companion object {
    fun fromCode(code: Int): SoundKind? = values().firstOrNull { it.code == code }
    fun fromKey(key: String?): SoundKind? = values().firstOrNull { it.key == key }
  }
}

internal data class SoundChoice(val mode: String = DEFAULT, val uri: String = "", val title: String = "") {
  val channelKey: String
    get() = if (mode == CUSTOM) "$CUSTOM:$uri" else mode

  val hasSound: Boolean
    get() = mode == DEFAULT || mode == CUSTOM

  val vibrates: Boolean
    get() = mode != SILENT

  fun toJson(): JSONObject = JSONObject().put("mode", mode).put("uri", uri).put("title", title)

  companion object {
    const val DEFAULT = "default"
    const val CUSTOM = "custom"
    const val VIBRATE = "vibrate"
    const val SILENT = "silent"

    fun fromJson(json: JSONObject?): SoundChoice {
      if (json == null) return SoundChoice()
      val uri = json.optString("uri", "").trim()
      return when (val mode = json.optString("mode", DEFAULT)) {
        CUSTOM -> if (uri.isEmpty()) SoundChoice() else SoundChoice(CUSTOM, uri, json.optString("title", "").trim())
        VIBRATE, SILENT -> SoundChoice(mode)
        else -> SoundChoice()
      }
    }

    fun parse(raw: String?): SoundChoice {
      if (raw.isNullOrEmpty()) return SoundChoice()
      return try {
        fromJson(JSONObject(raw))
      } catch (_: JSONException) {
        SoundChoice()
      }
    }

    fun fromPicker(picked: String?, defaultUri: String?, title: String): SoundChoice =
      when {
        picked == null -> SoundChoice(SILENT)
        picked.isEmpty() || (!defaultUri.isNullOrEmpty() && picked == defaultUri) -> SoundChoice()
        else -> SoundChoice(CUSTOM, picked, title.trim())
      }

    fun fromCurrentUri(raw: String?, stored: SoundChoice): SoundChoice {
      val trimmed = raw?.trim().orEmpty()
      if (trimmed.isEmpty()) return stored
      return when (trimmed.lowercase(Locale.ROOT)) {
        SILENT -> SoundChoice(SILENT)
        VIBRATE -> SoundChoice(VIBRATE)
        DEFAULT -> SoundChoice()
        else -> SoundChoice(CUSTOM, trimmed, "")
      }
    }

    /**
     * The sound of a channel after the app's sound mode [mode] (Settings → Reminders: `default`,
     * `custom`, `vibrate` or `silent`) reached the phone, given the [current] choice and the
     * user's own choice [base] a mode put aside earlier (null: none).
     *
     * `silent` and `vibrate` replace the sound and put the choice in use aside; `default` and
     * `custom` (on Android: "as set in the system's channel settings") bring it back. With
     * nothing put aside they change nothing, so a silence picked in the ringtone picker itself
     * stays. Any other [mode] (absent, unknown) changes nothing either.
     */
    fun withMode(current: SoundChoice, base: SoundChoice?, mode: String?): SoundModeChange {
      val wanted = mode?.trim()?.lowercase(Locale.ROOT).orEmpty()
      return when (wanted) {
        SILENT, VIBRATE ->
          if (current.mode == wanted) {
            SoundModeChange(current, base)
          } else {
            SoundModeChange(SoundChoice(wanted), base ?: current)
          }
        DEFAULT, CUSTOM -> if (base != null) SoundModeChange(base, null) else SoundModeChange(current, null)
        else -> SoundModeChange(current, base)
      }
    }
  }
}

/** What [SoundChoice.withMode] decided: the channel's [choice] and the user's choice put aside ([base]). */
internal data class SoundModeChange(val choice: SoundChoice, val base: SoundChoice?)

internal data class SoundChannel(val kind: SoundKind, val choice: SoundChoice = SoundChoice(), val version: Int = 0) {
  val id: String
    get() = channelId(kind.baseChannel, version)

  fun withChoice(next: SoundChoice): SoundChannel =
    if (next.channelKey == choice.channelKey) copy(choice = next) else SoundChannel(kind, next, version + 1)

  companion object {
    fun channelId(base: String, version: Int): String = if (version <= 0) base else "$base-v$version"

    private val VERSIONED = Regex("""^(reminders|alarms)(-v\d+)?$""")

    fun stale(existing: Collection<String>, current: Collection<String>): List<String> =
      existing.filter { VERSIONED.matches(it) && it !in current }
  }
}

internal class SoundStore(context: Context) {
  private val prefs: SharedPreferences =
    context.applicationContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)

  fun channel(kind: SoundKind): SoundChannel =
    SoundChannel(kind, SoundChoice.parse(prefs.getString(kind.key, null)), prefs.getInt(kind.key + VERSION, 0))

  @SuppressLint("ApplySharedPref")
  fun save(channel: SoundChannel) {
    prefs
      .edit()
      .putString(channel.kind.key, channel.choice.toJson().toString())
      .putInt(channel.kind.key + VERSION, channel.version)
      .commit()
  }

  /** The user's choice the app's sound mode put aside ([SoundChoice.withMode]); null when none is. */
  fun base(kind: SoundKind): SoundChoice? =
    prefs.getString(kind.key + BASE, null)?.takeIf { it.isNotEmpty() }?.let { SoundChoice.parse(it) }

  @SuppressLint("ApplySharedPref")
  fun saveBase(kind: SoundKind, base: SoundChoice?) {
    val editor = prefs.edit()
    if (base == null) {
      editor.remove(kind.key + BASE)
    } else {
      editor.putString(kind.key + BASE, base.toJson().toString())
    }
    editor.commit()
  }

  private companion object {
    const val PREFS_NAME = "io.github.januszbit.brulion.android.sounds"
    const val VERSION = "Version"
    const val BASE = "Base"
  }
}

/** Ringtone selection, versioned channel rotation, and preview for reminders and alarms. */
internal object ReminderSounds {
  private const val TAG = "BrulionAndroid"
  private const val PREVIEW_MS = 3_000L

  val lock = Any()
  private val handler by lazy { Handler(Looper.getMainLooper()) }
  private var playing: Ringtone? = null
  private val stopPreview = Runnable { stop() }

  fun channelId(context: Context, kind: SoundKind): String = SoundStore(context).channel(kind).id

  /**
   * The user's own choice of a sound (the ringtone picker, its reset): it replaces whatever the
   * app's sound mode put aside ([applyMode]).
   */
  fun applyOne(context: Context, kind: SoundKind, choice: SoundChoice): String =
    synchronized(lock) {
      val store = SoundStore(context)
      val current = store.channel(kind)
      val next = current.withChoice(choice)
      if (next != current) store.save(next)
      if (store.base(kind) != null) store.saveBase(kind, null)
      ReminderNotifier.ensureChannels(context)
      store.channel(kind).id
    }

  /**
   * Applies the app's sound mode of [kind] (Settings → Reminders, sent with every
   * `schedule_reminders`): Silent and Vibrate take the sound off the channel, Default and Custom
   * bring the user's choice back ([SoundChoice.withMode]). True when the channel changed — it is then
   * rotated to a new version, since Android 8+ never lets an app change a channel's sound.
   */
  fun applyMode(context: Context, kind: SoundKind, mode: String?): Boolean =
    synchronized(lock) {
      val store = SoundStore(context)
      val current = store.channel(kind)
      val base = store.base(kind)
      val change = SoundChoice.withMode(current.choice, base, mode)
      if (change.base != base) store.saveBase(kind, change.base)
      val next = current.withChoice(change.choice)
      if (next == current) return@synchronized false
      store.save(next)
      ReminderNotifier.ensureChannels(context)
      true
    }

  fun reset(context: Context, kind: SoundKind): String = applyOne(context, kind, SoundChoice())

  fun audioAttributes(kind: SoundKind): AudioAttributes =
    AudioAttributes.Builder()
      .setUsage(if (kind == SoundKind.ALARM) AudioAttributes.USAGE_ALARM else AudioAttributes.USAGE_NOTIFICATION_EVENT)
      .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
      .build()

  internal fun <T> resolveDefault(kind: SoundKind, lookup: (Int) -> T?): T? =
    if (kind == SoundKind.ALARM) {
      lookup(RingtoneManager.TYPE_ALARM) ?: lookup(RingtoneManager.TYPE_RINGTONE)
    } else {
      lookup(RingtoneManager.TYPE_NOTIFICATION)
    }

  fun defaultUri(kind: SoundKind): Uri? = resolveDefault(kind) { RingtoneManager.getDefaultUri(it) }

  internal fun <T> resolveSound(
    kind: SoundKind,
    choice: SoundChoice,
    parseCustom: (String) -> T?,
    lookupDefault: (Int) -> T?
  ): T? =
    when (choice.mode) {
      SoundChoice.CUSTOM -> choice.uri.trim().takeIf { it.isNotEmpty() }?.let(parseCustom)
      SoundChoice.DEFAULT -> resolveDefault(kind, lookupDefault)
      else -> null
    }

  fun soundUri(kind: SoundKind, choice: SoundChoice): Uri? =
    resolveSound(kind, choice, { Uri.parse(it) }, { RingtoneManager.getDefaultUri(it) })

  fun preview(context: Context, kind: SoundKind, choice: SoundChoice): Boolean {
    if (choice.mode == SoundChoice.SILENT) return false
    val app = context.applicationContext
    handler.post {
      stop()
      if (choice.mode == SoundChoice.VIBRATE) {
        val pattern =
          if (kind == SoundKind.ALARM) ReminderNotifier.ALARM_VIBRATION else ReminderNotifier.REMINDER_VIBRATION
        vibrate(app, pattern)
        return@post
      }
      try {
        val uri = soundUri(kind, choice) ?: return@post
        val ringtone = RingtoneManager.getRingtone(app, uri) ?: return@post
        ringtone.audioAttributes = audioAttributes(kind)
        ringtone.play()
        playing = ringtone
        handler.postDelayed(stopPreview, PREVIEW_MS)
      } catch (e: RuntimeException) {
        Log.w(TAG, "cannot play sound ${choice.uri}", e)
      }
    }
    return true
  }

  private fun stop() {
    handler.removeCallbacks(stopPreview)
    playing?.stop()
    playing = null
  }

  @SuppressLint("MissingPermission")
  private fun vibrate(context: Context, pattern: LongArray) {
    val vibrator: Vibrator? =
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
        (context.getSystemService(Context.VIBRATOR_MANAGER_SERVICE) as? VibratorManager)?.defaultVibrator
      } else {
        legacyVibrator(context)
      }
    try {
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
        vibrator?.vibrate(VibrationEffect.createWaveform(pattern, -1))
      } else {
        @Suppress("DEPRECATION")
        vibrator?.vibrate(pattern, -1)
      }
    } catch (e: RuntimeException) {
      Log.w(TAG, "cannot vibrate", e)
    }
  }

  @Suppress("DEPRECATION")
  private fun legacyVibrator(context: Context): Vibrator? =
    context.getSystemService(Context.VIBRATOR_SERVICE) as? Vibrator

  fun pickerIntent(context: Context, kind: SoundKind, current: SoundChoice): Intent {
    val type = if (kind == SoundKind.ALARM) RingtoneManager.TYPE_ALARM else RingtoneManager.TYPE_NOTIFICATION
    val title =
      AppLanguage.localized(context).getString(
        if (kind == SoundKind.ALARM) R.string.brulion_pick_alarm_sound else R.string.brulion_pick_reminder_sound
      )
    val intent =
      Intent(RingtoneManager.ACTION_RINGTONE_PICKER)
        .putExtra(RingtoneManager.EXTRA_RINGTONE_TYPE, type)
        .putExtra(RingtoneManager.EXTRA_RINGTONE_TITLE, title)
        .putExtra(RingtoneManager.EXTRA_RINGTONE_SHOW_DEFAULT, true)
        .putExtra(RingtoneManager.EXTRA_RINGTONE_SHOW_SILENT, true)
        .putExtra(RingtoneManager.EXTRA_RINGTONE_EXISTING_URI, soundUri(kind, current))
    defaultUri(kind)?.let { intent.putExtra(RingtoneManager.EXTRA_RINGTONE_DEFAULT_URI, it) }
    return intent
  }

  fun picked(context: Context, kind: SoundKind, data: Intent?): SoundChoice {
    val uri: Uri? =
      when {
        data == null -> null
        Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE ->
          data.getParcelableExtra(RingtoneManager.EXTRA_RINGTONE_PICKED_URI, Uri::class.java)
        else -> legacyPickedUri(data)
      }
    val title = uri?.let { ringtoneTitle(context, it) } ?: ""
    return SoundChoice.fromPicker(uri?.toString(), defaultUri(kind)?.toString(), title)
  }

  @Suppress("DEPRECATION")
  private fun legacyPickedUri(data: Intent): Uri? = data.getParcelableExtra(RingtoneManager.EXTRA_RINGTONE_PICKED_URI)

  private fun ringtoneTitle(context: Context, uri: Uri): String =
    try {
      RingtoneManager.getRingtone(context, uri)?.getTitle(context) ?: ""
    } catch (_: RuntimeException) {
      ""
    }
}
