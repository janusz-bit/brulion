// Brulion — offline-first Markdown notes. SPDX-License-Identifier: AGPL-3.0-or-later

package io.github.januszbit.brulion.android

import android.app.Activity
import android.os.Looper
import android.util.Log
import android.view.View
import android.webkit.WebView
import androidx.activity.ComponentActivity
import androidx.activity.OnBackPressedCallback

/**
 * Bridges Android's system Back button / predictive back gesture (`OnBackPressedDispatcher`)
 * to the Brulion WebView UI.
 *
 * The callback stays disabled on the root screen so Android 14–16 predictive back animations work
 * natively when exiting the app. Whenever the web UI has an open overlay, drawer, modal, active
 * editor focus, or navigation history, it calls `setBackHandlerEnabled(true)` so Back is routed
 * through `window.__BRULION_HANDLE_ANDROID_BACK__()`. If JS declines or throws, the handler
 * immediately yields back to the OS dispatcher so the user is never trapped.
 */
internal class AndroidBackHandler(
  private val activity: Activity,
  private val webView: WebView,
) {
  private var attached = false
  private var callback: OnBackPressedCallback? = null

  private val attachListener = object : View.OnAttachStateChangeListener {
    override fun onViewAttachedToWindow(v: View) = Unit

    override fun onViewDetachedFromWindow(v: View) {
      detach()
    }
  }

  fun attach() {
    if (attached) return
    val componentActivity = activity as? ComponentActivity ?: return
    attached = true
    val cb = object : OnBackPressedCallback(false) {
      override fun handleOnBackPressed() {
        dispatchToWebView(componentActivity, this)
      }
    }
    callback = cb
    componentActivity.onBackPressedDispatcher.addCallback(componentActivity, cb)
    webView.addOnAttachStateChangeListener(attachListener)
  }

  fun setEnabled(enabled: Boolean) {
    val apply = Runnable {
      if (!attached) return@Runnable
      callback?.isEnabled = enabled
    }
    if (Looper.myLooper() == Looper.getMainLooper()) {
      apply.run()
    } else {
      activity.runOnUiThread(apply)
    }
  }

  fun detach() {
    if (!attached) return
    attached = false
    webView.removeOnAttachStateChangeListener(attachListener)
    callback?.remove()
    callback = null
  }

  private fun dispatchToWebView(
    componentActivity: ComponentActivity,
    cb: OnBackPressedCallback,
  ) {
    try {
      webView.evaluateJavascript(BACK_DISPATCH_SCRIPT) { rawResult ->
        if (!parseHandledResult(rawResult)) {
          passThroughToSystem(componentActivity, cb)
        }
      }
    } catch (e: RuntimeException) {
      Log.w(TAG, "failed to dispatch Android Back to WebView; yielding to system", e)
      passThroughToSystem(componentActivity, cb)
    }
  }

  private fun passThroughToSystem(
    componentActivity: ComponentActivity,
    cb: OnBackPressedCallback,
  ) {
    cb.isEnabled = false
    componentActivity.onBackPressedDispatcher.onBackPressed()
  }

  companion object {
    private const val TAG = "BrulionBack"

    /** JS expression evaluated inside the WebView; returns `"true"` if the web UI consumed Back. */
    internal const val BACK_DISPATCH_SCRIPT: String =
      "(function(){try{return Boolean(window.__BRULION_HANDLE_ANDROID_BACK__&&window.__BRULION_HANDLE_ANDROID_BACK__());}catch(e){return false;}})()"

    @JvmStatic
    internal fun parseHandledResult(raw: String?): Boolean {
      return raw?.trim()?.equals("true", ignoreCase = true) == true
    }
  }
}
