// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import org.json.JSONObject
import java.util.Locale

/**
 * Broadcast receiver for `io.github.januszbit.brulion.action.RUN` (Tasker, Automate, MacroDroid).
 * When the app is active, delivers the normalized URI directly; when closed, verifies the
 * notebook's automation key before capturing lossless text/task requests via [QuickAdd] /
 * [WidgetInbox] and broadcasts `io.github.januszbit.brulion.action.RESULT`.
 */
class AutomationReceiver : BroadcastReceiver() {
  override fun onReceive(context: Context, intent: Intent?) {
    if (intent?.action != Automation.ACTION_RUN) return
    val app = context.applicationContext
    val resultPackage = Automation.safely { intent.getStringExtra(Automation.EXTRA_RESULT_PACKAGE) }
    val uri = Automation.requestUri(intent)
    val requestId = Automation.requestId(intent, uri ?: "")
    if (uri == null) {
      Automation.broadcastResult(app, JSONObject().put("ok", false).put("error", "bad_uri"), requestId, resultPackage)
      return
    }
    val action = Automation.actionOf(uri)
    val vaultId = WidgetStore.snapshot(app).vault?.id.orEmpty()
    val verdict = Automation.verifyKey(Automation.appConfigDir(app), vaultId, uri)
    val keyed = verdict == Automation.KeyVerdict.VALID

    // When the app is attached, always forward to the full automation handler so policy,
    // key checks, confirmation dialogs, and all targeting/task parameters run intact.
    if (BrulionAndroidPlugin.isAttached()) {
      BrulionAndroidPlugin.deliverAutomationUri(uri)
      Automation.broadcastResult(
        app,
        JSONObject()
          .put("ok", true)
          .put("action", action)
          .put("id", requestId)
          .put("keyed", keyed),
        requestId,
        resultPackage
      )
      return
    }

    val text = (Automation.paramOf(uri, "text") ?: Automation.paramOf(uri, "content")).orEmpty()
    if (action in setOf("capture", "append", "task", "note") && text.isNotBlank()) {
      if (!keyed) {
        Automation.broadcastResult(
          app,
          JSONObject()
            .put("ok", false)
            .put("error", verdict.error)
            .put("action", action)
            .put("id", requestId)
            .put("keyed", false),
          requestId,
          resultPackage
        )
        return
      }
      val now = YmdDateTime.now()
      val widgetAction = Automation.toQuickAddAction(uri, requestId, now)
      if (widgetAction == null) {
        Automation.broadcastResult(
          app,
          JSONObject()
            .put("ok", false)
            .put("error", "app_closed")
            .put("action", action)
            .put("id", requestId)
            .put("keyed", true),
          requestId,
          resultPackage
        )
        return
      }
      val outcome = QuickAdd.add(app, widgetAction, now)
      val answer = JSONObject()
        .put("ok", outcome != QuickAdd.Outcome.EMPTY)
        .put("action", action)
        .put("id", requestId)
        .put("keyed", true)
        .put("kind", widgetAction.kind)
        .put("message", outcome.name.lowercase(Locale.ROOT))
      Automation.broadcastResult(app, answer, requestId, resultPackage)
      return
    }

    val error = when {
      verdict == Automation.KeyVerdict.LINKS_OFF -> verdict.error
      verdict == Automation.KeyVerdict.WRONG_KEY -> verdict.error
      Automation.needsWindow(uri) -> "needs_window"
      else -> "app_closed"
    }
    Automation.broadcastResult(
      app,
      JSONObject()
        .put("ok", false)
        .put("error", error)
        .put("action", action)
        .put("id", requestId)
        .put("keyed", keyed),
      requestId,
      resultPackage
    )
  }
}
