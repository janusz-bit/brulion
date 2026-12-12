// Brulion — offline-first Markdown notes. SPDX-License-Identifier: AGPL-3.0-or-later

package io.github.januszbit.brulion.android

import android.content.Context
import android.os.Build
import android.os.Handler
import android.os.HandlerThread
import android.util.Log
import android.view.textservice.SentenceSuggestionsInfo
import android.view.textservice.SpellCheckerSession
import android.view.textservice.SuggestionsInfo
import android.view.textservice.TextInfo
import android.view.textservice.TextServicesManager
import org.json.JSONArray
import org.json.JSONObject
import java.util.Locale
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executor
import java.util.concurrent.TimeUnit

/**
 * Android system spell checker bridge (`TextServicesManager` / `SpellCheckerSession`).
 */
internal object SpellCheck {
  private const val TAG = "BrulionSpellCheck"
  private const val TIMEOUT_MS = 3000L
  internal const val BATCH_SIZE = 64

  private val WORD_REGEX = Regex("""[\p{L}\p{M}']+""")

  private val thread: HandlerThread by lazy { HandlerThread("BrulionSpellCheck").apply { start() } }
  private val handler: Handler by lazy { Handler(thread.looper) }

  private class Session : SpellCheckerSession.SpellCheckerSessionListener {
    var session: SpellCheckerSession? = null
    @Volatile var latch: CountDownLatch? = null
    @Volatile var answer: Array<SentenceSuggestionsInfo?>? = null

    override fun onGetSuggestions(results: Array<SuggestionsInfo?>?) {}

    override fun onGetSentenceSuggestions(results: Array<SentenceSuggestionsInfo?>?) {
      answer = results
      latch?.countDown()
    }
  }

  private val sessions = HashMap<String, Session>()

  private fun manager(context: Context): TextServicesManager? =
    context.applicationContext.getSystemService(Context.TEXT_SERVICES_MANAGER_SERVICE) as? TextServicesManager

  private fun <T> onThread(block: () -> T?): T? {
    val done = CountDownLatch(1)
    var result: T? = null
    handler.post {
      try {
        result = block()
      } catch (e: Exception) {
        Log.w(TAG, "spell checker: $e")
      } finally {
        done.countDown()
      }
    }
    return if (done.await(TIMEOUT_MS, TimeUnit.MILLISECONDS)) result else null
  }

  private fun open(context: Context, language: String): Session? =
    onThread {
      val app = context.applicationContext
      val tsm = manager(app) ?: return@onThread null
      val locale = Locale.forLanguageTag(language.ifBlank { "en" })
      val holder = Session()
      holder.session =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
          val params =
            SpellCheckerSession.SpellCheckerSessionParams.Builder()
              .setLocale(locale)
              .setShouldReferToSpellCheckerLanguageSettings(false)
              .setSupportedAttributes(
                SuggestionsInfo.RESULT_ATTR_LOOKS_LIKE_TYPO or SuggestionsInfo.RESULT_ATTR_HAS_RECOMMENDED_SUGGESTIONS,
              )
              .build()
          tsm.newSpellCheckerSession(params, Executor { handler.post(it) }, holder)
        } else {
          tsm.newSpellCheckerSession(null, locale, holder, false)
        }
      if (holder.session == null) null else holder
    }

  private fun session(context: Context, language: String): Session? =
    synchronized(sessions) {
      val app = context.applicationContext
      sessions[language] ?: open(app, language)?.also { sessions[language] = it }
    }

  private fun drop(language: String, holder: Session) {
    synchronized(sessions) {
      if (sessions[language] === holder) sessions.remove(language)
    }
    handler.post { holder.session?.close() }
  }

  /** Closes all cached spell checker sessions to release binder resources on Activity teardown. */
  fun closeAll() {
    val toClose = synchronized(sessions) {
      val list = sessions.values.toList()
      sessions.clear()
      list
    }
    if (toClose.isEmpty()) return
    handler.post {
      for (holder in toClose) {
        try {
          holder.session?.close()
        } catch (e: RuntimeException) {
          Log.w(TAG, "close spell checker session: $e")
        }
      }
    }
  }

  private fun ask(context: Context, language: String, words: List<String>, suggestions: Int): Array<SentenceSuggestionsInfo?>? {
    val holder = session(context.applicationContext, language) ?: return null
    synchronized(holder) {
      val latch = CountDownLatch(1)
      holder.answer = null
      holder.latch = latch
      val infos = Array(words.size) { TextInfo(words[it], it, it) }
      handler.post {
        try {
          holder.session?.getSentenceSuggestions(infos, suggestions)
        } catch (e: Exception) {
          Log.w(TAG, "getSentenceSuggestions: $e")
          latch.countDown()
        }
      }
      if (!latch.await(TIMEOUT_MS, TimeUnit.MILLISECONDS)) {
        Log.w(TAG, "the spell checker did not answer for $language in $TIMEOUT_MS ms")
        drop(language, holder)
        return null
      }
      holder.latch = null
      return holder.answer
    }
  }

  private fun looksLikeTypo(info: SuggestionsInfo): Boolean =
    info.suggestionsAttributes and SuggestionsInfo.RESULT_ATTR_LOOKS_LIKE_TYPO != 0

  internal fun extractWordChunks(text: String, batchSize: Int = BATCH_SIZE): List<List<MatchResult>> {
    if (text.isBlank()) return emptyList()
    val matches = WORD_REGEX.findAll(text).toList()
    if (matches.isEmpty()) return emptyList()
    return matches.chunked(batchSize.coerceAtLeast(1))
  }

  /**
   * Checks [text] in [language] and returns a JSON array of `{word, start, end, suggestions: [...]}`
   * for any detected typos.
   */
  fun checkText(context: Context, language: String, text: String): String {
    val chunks = extractWordChunks(text)
    if (chunks.isEmpty()) return "[]"
    val app = context.applicationContext
    val out = JSONArray()
    for (chunk in chunks) {
      val words = chunk.map { it.value }
      val answer = ask(app, language, words, 5) ?: break
      for (i in words.indices) {
        val sentence = answer.getOrNull(i) ?: continue
        var typo = false
        val suggestions = LinkedHashSet<String>()
        for (k in 0 until sentence.suggestionsCount) {
          val info = sentence.getSuggestionsInfoAt(k) ?: continue
          if (looksLikeTypo(info)) {
            typo = true
            for (j in 0 until info.suggestionsCount) {
              val s = info.getSuggestionAt(j) ?: continue
              if (s.isNotEmpty() && s != words[i]) suggestions.add(s)
            }
          }
        }
        if (typo) {
          val m = chunk[i]
          out.put(
            JSONObject()
              .put("word", m.value)
              .put("start", m.range.first)
              .put("end", m.range.last + 1)
              .put("suggestions", JSONArray(suggestions.take(5)))
          )
        }
      }
    }
    return out.toString()
  }
}
