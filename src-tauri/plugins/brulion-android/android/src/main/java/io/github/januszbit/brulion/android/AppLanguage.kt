// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

import android.content.Context
import android.content.res.Configuration
import java.util.Locale

/**
 * The language chosen in the app (Settings → Language: `en`, `pl` or `de`) for what Android shows
 * outside the WebView: reminder and alarm notifications and their channels, the full-screen alarm,
 * the agents' foreground notification, toasts, the ringtone picker's title and the fallback
 * launcher shortcut labels.
 *
 * The page sends it with every `refresh_shortcuts` (on start and whenever the language changes,
 * `AndroidPlatformBridge.tsx`); it is kept in SharedPreferences so that an alarm firing while the
 * app is closed still speaks it. Until the page has sent one, the phone's own language stays: its
 * Polish or German resources (`values-pl`, `values-de`), else the English default (`values`).
 */
internal object AppLanguage {
  private const val PREFS_NAME = "io.github.januszbit.brulion.android.language"
  private const val KEY_LANGUAGE = "language"
  private val SUPPORTED = setOf("en", "pl", "de")

  /** Where the language is kept: SharedPreferences on the device, a fake in JVM tests. */
  internal interface Store {
    fun read(): String?
    fun write(language: String)
  }

  private class PrefsStore(context: Context) : Store {
    private val prefs = context.applicationContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
    override fun read(): String? = prefs.getString(KEY_LANGUAGE, null)
    override fun write(language: String) {
      prefs.edit().putString(KEY_LANGUAGE, language).apply()
    }
  }

  /** `en`, `pl` or `de` for [raw] ("pl", " PL ", "pl-PL", "de_AT"), null for anything else. */
  fun normalize(raw: String?): String? {
    val tag = raw?.trim()?.lowercase(Locale.ROOT) ?: return null
    val primary = tag.split('-', '_').first()
    if (primary.isEmpty() || tag.endsWith('-') || tag.endsWith('_')) return null
    return primary.takeIf { it in SUPPORTED }
  }

  /** The locale whose resources speak [language]; null (the system's own) when it is none of ours. */
  fun localeFor(language: String?): Locale? =
    when (normalize(language)) {
      "pl" -> Locale.forLanguageTag("pl")
      "de" -> Locale.GERMAN
      "en" -> Locale.ENGLISH
      else -> null
    }

  fun load(store: Store): String? = normalize(store.read())

  /** Keeps [raw] when it is an app language; true when that changed the stored one. */
  fun remember(store: Store, raw: String?): Boolean {
    val language = normalize(raw) ?: return false
    if (load(store) == language) return false
    store.write(language)
    return true
  }

  fun stored(context: Context): String? = load(PrefsStore(context))

  fun remember(context: Context, raw: String?): Boolean = remember(PrefsStore(context), raw)

  /** [context] whose resources speak the app's language; [context] itself until one was stored. */
  fun localized(context: Context): Context = withLocale(context, localeFor(stored(context)))

  /** [context] with [locale] for its resources; [context] itself for null. */
  fun withLocale(context: Context, locale: Locale?): Context {
    if (locale == null) return context
    val config = Configuration(context.resources.configuration)
    config.setLocale(locale)
    return context.createConfigurationContext(config)
  }
}
