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
  internal class State {
    var attached: Boolean = false
      private set
    var desiredEnabled: Boolean = false
      private set
    var effectiveEnabled: Boolean = false
      private set

    fun attach(): Boolean {
      attached = true
      effectiveEnabled = desiredEnabled
      return effectiveEnabled
    }

    fun setEnabled(enabled: Boolean): Boolean {
      desiredEnabled = enabled
      if (attached) {
        effectiveEnabled = enabled
      }
      return effectiveEnabled
    }

    fun beginPassThrough(): Boolean {
      effectiveEnabled = false
      return effectiveEnabled
    }

    fun restore(): Boolean {
      if (!attached) {
        effectiveEnabled = false
        return false
      }
      effectiveEnabled = desiredEnabled
      return effectiveEnabled
    }

    fun detach() {
      attached = false
      effectiveEnabled = false
    }
  }

  private val state = State()
  private var callback: OnBackPressedCallback? = null

  private val attachListener = object : View.OnAttachStateChangeListener {
    override fun onViewAttachedToWindow(v: View) = Unit

    override fun onViewDetachedFromWindow(v: View) {
      detach()
    }
  }

  fun attach() {
    if (state.attached) return
    val componentActivity = activity as? ComponentActivity ?: return
    val initialEnabled = state.attach()
    val cb = object : OnBackPressedCallback(initialEnabled) {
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
      val effective = state.setEnabled(enabled)
      if (!state.attached) return@Runnable
      callback?.isEnabled = effective
    }
    if (Looper.myLooper() == Looper.getMainLooper()) {
      apply.run()
    } else {
      activity.runOnUiThread(apply)
    }
  }

  /**
   * Restores the JS-requested callback state after returning from Android 12+ backgrounding
   * caused by a fallthrough `onBackPressed()`.
   */
  fun onActivityResumed() {
    restoreCallbackState()
  }

  fun detach() {
    if (!state.attached) return
    state.detach()
    webView.removeOnAttachStateChangeListener(attachListener)
    callback?.remove()
    callback = null
  }

  private fun restoreCallbackState() {
    val apply = Runnable {
      if (!state.attached) return@Runnable
      callback?.isEnabled = state.restore()
    }
    if (Looper.myLooper() == Looper.getMainLooper()) {
      apply.run()
    } else {
      activity.runOnUiThread(apply)
    }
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
    cb.isEnabled = state.beginPassThrough()
    componentActivity.onBackPressedDispatcher.onBackPressed()
    // Re-sync after the synchronous system back dispatch finishes (covers Android 12+ moveTaskToBack
    // where the Activity stays alive instead of being destroyed).
    webView.post {
      if (state.attached && callback === cb) {
        cb.isEnabled = state.restore()
      }
    }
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
