// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import org.json.JSONObject
import java.io.File
import java.util.Locale
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Broadcast receiver for `io.github.januszbit.brulion.action.RUN` (Tasker, Automate, MacroDroid).
 *
 * When the app is active and its unlocked WebView automation bridge is ready, dispatches the
 * normalized URI through `goAsync()` with a bounded timeout well inside Android's receiver limit
 * and broadcasts the truthful execution outcome. When closed or locked, verifies the notebook's
 * automation key before capturing lossless text/task requests via [QuickAdd] / [WidgetInbox] and
 * broadcasts `io.github.januszbit.brulion.action.RESULT`.
 */
class AutomationReceiver : BroadcastReceiver() {
  internal enum class LiveDispatchState {
    DISPATCHED,
    UNAVAILABLE,
  }

  internal fun interface LiveUriDispatcher {
    fun dispatch(uri: String, onDone: (LiveDispatchState, JSONObject?) -> Unit)
  }

  internal fun interface QuickAddRunner {
    fun add(action: WidgetAction, now: YmdDateTime): QuickAdd.Outcome
  }

  override fun onReceive(context: Context, intent: Intent?) {
    if (intent?.action != Automation.ACTION_RUN) return
    val app = context.applicationContext
    val resultPackage = Automation.safely { intent.getStringExtra(Automation.EXTRA_RESULT_PACKAGE) }
    val uri = Automation.requestUri(intent)
    val requestId = Automation.requestId(intent, uri ?: "")
    val snapshot = WidgetStore.snapshot(app)
    val vaultId = snapshot.vault?.id.orEmpty()
    val attached = BrulionAndroidPlugin.isAttached()
    val pending = if (attached && uri != null) Automation.safely { goAsync() } else null
    val broadcastSent = AtomicBoolean(false)

    handleRequest(
      uri = uri,
      requestId = requestId,
      configDir = Automation.appConfigDir(app),
      vaultId = vaultId,
      locked = snapshot.locked,
      isAttached = attached,
      now = YmdDateTime.now(),
      liveDispatcher = { targetUri, onDone ->
        BrulionAndroidPlugin.dispatchAutomationUriForResult(targetUri, LIVE_RESULT_TIMEOUT_MS, onDone)
      },
      quickAdd = { widgetAction, now -> QuickAdd.add(app, widgetAction, now) },
    ) { answer ->
      if (broadcastSent.compareAndSet(false, true)) {
        try {
          Automation.broadcastResult(app, answer, requestId, resultPackage)
        } finally {
          Automation.safely { pending?.finish() }
        }
      }
    }
  }

  companion object {
    /** Stay well under Android's 10 s BroadcastReceiver ANR deadline. */
    internal const val LIVE_RESULT_TIMEOUT_MS = 3_500L

    internal fun handleRequest(
      uri: String?,
      requestId: String,
      configDir: File?,
      vaultId: String,
      locked: Boolean,
      isAttached: Boolean,
      now: YmdDateTime,
      liveDispatcher: LiveUriDispatcher,
      quickAdd: QuickAddRunner,
      onComplete: (JSONObject) -> Unit,
    ) {
      val completed = AtomicBoolean(false)
      fun finishOnce(result: JSONObject) {
        if (completed.compareAndSet(false, true)) {
          onComplete(result)
        }
      }

      if (uri == null) {
        finishOnce(JSONObject().put("ok", false).put("error", "bad_uri"))
        return
      }

      val action = Automation.actionOf(uri)
      val verdict = Automation.verifyKey(configDir, vaultId, uri)
      val keyed = verdict == Automation.KeyVerdict.VALID

      // Device-global policy "off" rejects every link immediately, open or closed.
      if (verdict == Automation.KeyVerdict.LINKS_OFF) {
        finishOnce(
          JSONObject()
            .put("ok", false)
            .put("error", Automation.KeyVerdict.LINKS_OFF.error)
            .put("action", action)
            .put("id", requestId)
            .put("keyed", false),
        )
        return
      }

      if (isAttached) {
        liveDispatcher.dispatch(uri) { state, liveResult ->
          if (state == LiveDispatchState.DISPATCHED && liveResult != null) {
            finishOnce(buildLiveBroadcastAnswer(uri, action, requestId, keyed, liveResult))
          } else {
            finishOnce(
              runOfflineOrLocked(
                uri = uri,
                action = action,
                requestId = requestId,
                verdict = verdict,
                keyed = keyed,
                locked = locked,
                isAttached = true,
                now = now,
                quickAdd = quickAdd,
              ),
            )
          }
        }
        return
      }

      finishOnce(
        runOfflineOrLocked(
          uri = uri,
          action = action,
          requestId = requestId,
          verdict = verdict,
          keyed = keyed,
          locked = locked,
          isAttached = false,
          now = now,
          quickAdd = quickAdd,
        ),
      )
    }

    private fun buildLiveBroadcastAnswer(
      uri: String,
      fallbackAction: String,
      requestId: String,
      diskKeyed: Boolean,
      liveResult: JSONObject,
    ): JSONObject {
      val liveOk = liveResult.optBoolean("ok", false)
      val liveError = liveResult.optString("error", "")
      val hasSuppliedKey = !Automation.paramOf(uri, "key").isNullOrBlank()
      val effectiveKeyed =
        (diskKeyed && liveError != "wrong_key" && liveError != "links_off") ||
          (liveOk && hasSuppliedKey && liveResult.optBoolean("keyed", false))

      val answer = JSONObject()
        .put("ok", liveOk)
        .put("action", liveResult.optString("action", "").ifEmpty { fallbackAction })
        .put("id", requestId)
        .put("keyed", effectiveKeyed)
      if (!liveOk) {
        answer.put("error", liveError.ifEmpty { "failed" })
      }
      if (effectiveKeyed) {
        val path = liveResult.optString("path", "")
        if (path.isNotEmpty()) answer.put("path", path)
        val line = liveResult.optInt("line", -1)
        if (line >= 1) answer.put("line", line)
        val kind = liveResult.optString("kind", "")
        if (kind.isNotEmpty()) answer.put("kind", kind)
        val reminder = liveResult.optString("reminder", "")
        if (reminder.isNotEmpty()) answer.put("reminder", reminder)
        val message = liveResult.optString("message", "")
        if (message.isNotEmpty()) answer.put("message", message)
      }
      return answer
    }

    private fun runOfflineOrLocked(
      uri: String,
      action: String,
      requestId: String,
      verdict: Automation.KeyVerdict,
      keyed: Boolean,
      locked: Boolean,
      isAttached: Boolean,
      now: YmdDateTime,
      quickAdd: QuickAddRunner,
    ): JSONObject {
      val normalizedAction = when (action) {
        "add-task" -> "task"
        "add-note" -> "note"
        else -> action
      }
      val text = (Automation.paramOf(uri, "text") ?: Automation.paramOf(uri, "content")).orEmpty()
      if (normalizedAction in setOf("capture", "append", "task", "note") && text.isNotBlank()) {
        if (!keyed) {
          return JSONObject()
            .put("ok", false)
            .put("error", verdict.error)
            .put("action", action)
            .put("id", requestId)
            .put("keyed", false)
        }
        val normalizedQuickUri = if (normalizedAction != action) {
          uri.replaceFirst(
            Regex("(?i)(brulion:(?://)?(?:x-callback-url/)?)${Regex.escape(action)}"),
            "$1$normalizedAction",
          )
        } else {
          uri
        }
        val widgetAction = Automation.toQuickAddAction(normalizedQuickUri, requestId, now)
        if (widgetAction == null) {
          val deferredError = if (isAttached && locked) "locked" else "app_closed"
          return JSONObject()
            .put("ok", false)
            .put("error", deferredError)
            .put("action", action)
            .put("id", requestId)
            .put("keyed", true)
        }
        val outcome = quickAdd.add(widgetAction, now)
        return JSONObject()
          .put("ok", outcome != QuickAdd.Outcome.EMPTY)
          .put("action", action)
          .put("id", requestId)
          .put("keyed", true)
          .put("kind", widgetAction.kind)
          .put("message", outcome.name.lowercase(Locale.ROOT))
      }

      val error = when {
        verdict == Automation.KeyVerdict.LINKS_OFF -> verdict.error
        verdict == Automation.KeyVerdict.WRONG_KEY -> verdict.error
        isAttached && locked -> "locked"
        Automation.needsWindow(uri) -> "needs_window"
        else -> "app_closed"
      }
      return JSONObject()
        .put("ok", false)
        .put("error", error)
        .put("action", action)
        .put("id", requestId)
        .put("keyed", keyed)
    }
  }
}
