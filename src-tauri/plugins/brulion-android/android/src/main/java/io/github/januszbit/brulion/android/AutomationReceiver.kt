// Brulion — offline-first Markdown notes. SPDX-License-Identifier: AGPL-3.0-or-later

package io.github.januszbit.brulion.android

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import org.json.JSONObject

/**
 * Broadcast receiver for `io.github.januszbit.brulion.action.RUN` (Tasker, Automate, MacroDroid).
 * When the app is active, delivers the normalized URI directly; when closed, captures text/task
 * requests via [QuickAdd] / [WidgetInbox] and broadcasts `io.github.januszbit.brulion.action.RESULT`.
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
    val text = (Automation.paramOf(uri, "text") ?: Automation.paramOf(uri, "content")).orEmpty()
    if (action in setOf("capture", "append", "task", "note") && text.isNotBlank()) {
      val now = YmdDateTime.now()
      val isTask = action == "task"
      val due = Automation.paramOf(uri, "due").orEmpty()
      val widgetAction = WidgetAction(
        id = requestId,
        kind = if (isTask) WidgetAction.KIND_TASK else WidgetAction.KIND_NOTE,
        text = text,
        date = if (isTask) due.ifEmpty { now.date.toString() } else "",
        time = "",
        alarm = Automation.paramOf(uri, "alarm") == "true",
        added = now.toString()
      )
      val outcome = QuickAdd.add(app, widgetAction, now)
      val answer = JSONObject()
        .put("ok", outcome != QuickAdd.Outcome.EMPTY)
        .put("action", action)
        .put("id", requestId)
        .put("keyed", true)
        .put("kind", widgetAction.kind)
        .put("message", outcome.name.lowercase())
      Automation.broadcastResult(app, answer, requestId, resultPackage)
      return
    }
    if (BrulionAndroidPlugin.isAttached()) {
      BrulionAndroidPlugin.deliverAutomationUri(uri)
      Automation.broadcastResult(
        app,
        JSONObject().put("ok", true).put("action", action).put("id", requestId),
        requestId,
        resultPackage
      )
      return
    }
    val error = if (Automation.needsWindow(uri)) "needs_window" else "app_closed"
    Automation.broadcastResult(
      app,
      JSONObject().put("ok", false).put("error", error).put("action", action).put("id", requestId),
      requestId,
      resultPackage
    )
  }
}
