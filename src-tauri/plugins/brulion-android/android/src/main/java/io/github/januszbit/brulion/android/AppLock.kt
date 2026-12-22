// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

import android.app.Activity
import android.app.KeyguardManager
import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.hardware.biometrics.BiometricManager
import android.hardware.biometrics.BiometricPrompt
import android.os.Build
import android.os.CancellationSignal
import android.os.PersistableBundle
import android.util.Log
import android.view.WindowManager
import androidx.annotation.RequiresApi

/**
 * Android App Lock helpers: FLAG_SECURE, Android 13+ recents screenshot hiding, framework
 * BiometricPrompt (API 29+, zero androidx.biometric dependency), and sensitive clipboard copies.
 */
internal object AppLock {
  private const val TAG = "BrulionAppLock"

  @Volatile var configuredSecure = false
  @Volatile var hideRecents = false
  @Volatile internal var pausedHidden = false

  private var cancel: CancellationSignal? = null

  internal fun effectiveSecure(): Boolean = configuredSecure || pausedHidden

  internal fun onResumeState(): Boolean {
    pausedHidden = false
    return effectiveSecure()
  }

  internal fun onPauseState(): Boolean {
    pausedHidden = hideRecents
    return effectiveSecure()
  }

  private fun applyWindowFlags(activity: Activity?, shouldSecure: Boolean) {
    val window = activity?.window
    if (window == null) {
      Log.w(TAG, "no activity for window security flags (secure: $shouldSecure)")
      return
    }
    val was = window.attributes.flags and WindowManager.LayoutParams.FLAG_SECURE != 0
    if (shouldSecure) {
      window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
    } else {
      window.clearFlags(WindowManager.LayoutParams.FLAG_SECURE)
    }
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
      activity.setRecentsScreenshotEnabled(!(hideRecents || shouldSecure))
    }
    if (was != shouldSecure) {
      Log.i(TAG, "FLAG_SECURE ${if (shouldSecure) "on" else "off"} (configured: $configuredSecure, hideRecents: $hideRecents)")
    }
  }

  fun apply(activity: Activity?) {
    applyWindowFlags(activity, onResumeState())
  }

  /** The app's window was made anew: it takes over the flags the last one had. */
  fun moveTo(activity: Activity) {
    applyWindowFlags(activity, effectiveSecure())
  }

  fun paused(activity: Activity?) {
    val shouldSecure = onPauseState()
    if (!shouldSecure) return
    applyWindowFlags(activity, true)
  }

  fun deviceSecure(context: Context): Boolean {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) return false
    val keyguard = context.getSystemService(Context.KEYGUARD_SERVICE) as? KeyguardManager ?: return false
    return keyguard.isDeviceSecure
  }

  /**
   * Shows the system BiometricPrompt over [activity] (Android 10+).
   * Calls [done] with `(ok, code, error)` where `code` is one of:
   * `"cancelled"`, `"failed"`, `"lockout"`, `"lockout_permanent"`, `"unavailable"`, or `null` on success.
   */
  fun authenticate(
    activity: Activity,
    title: String,
    subtitle: String,
    cancelText: String,
    done: (Boolean, String?, String?) -> Unit
  ) {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q || !deviceSecure(activity)) {
      done(false, "unavailable", "Device screen lock or biometrics unavailable")
      return
    }
    authenticateApi29(activity, title, subtitle, cancelText, done)
  }

  @RequiresApi(Build.VERSION_CODES.Q)
  private fun authenticateApi29(
    activity: Activity,
    title: String,
    subtitle: String,
    @Suppress("UNUSED_PARAMETER") cancelText: String,
    done: (Boolean, String?, String?) -> Unit
  ) {
    val builder = BiometricPrompt.Builder(activity).setTitle(title)
    if (subtitle.isNotEmpty()) builder.setSubtitle(subtitle)
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
      builder.setAllowedAuthenticators(
        BiometricManager.Authenticators.BIOMETRIC_WEAK or BiometricManager.Authenticators.DEVICE_CREDENTIAL
      )
    } else {
      @Suppress("DEPRECATION")
      builder.setDeviceCredentialAllowed(true)
    }
    val prompt =
      try {
        builder.build()
      } catch (e: IllegalArgumentException) {
        Log.w(TAG, "cannot build BiometricPrompt", e)
        done(false, "unavailable", e.message)
        return
      }
    cancel?.cancel()
    val activeSignal = CancellationSignal()
    cancel = activeSignal
    val callback =
      object : BiometricPrompt.AuthenticationCallback() {
        override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult?) {
          if (cancel === activeSignal) cancel = null
          done(true, null, null)
        }

        override fun onAuthenticationError(errorCode: Int, errString: CharSequence?) {
          if (cancel === activeSignal) cancel = null
          val code = when (errorCode) {
            BiometricPrompt.BIOMETRIC_ERROR_USER_CANCELED,
            BiometricPrompt.BIOMETRIC_ERROR_CANCELED,
            13 -> "cancelled"
            BiometricPrompt.BIOMETRIC_ERROR_LOCKOUT -> "lockout"
            BiometricPrompt.BIOMETRIC_ERROR_LOCKOUT_PERMANENT -> "lockout_permanent"
            BiometricPrompt.BIOMETRIC_ERROR_HW_NOT_PRESENT,
            BiometricPrompt.BIOMETRIC_ERROR_HW_UNAVAILABLE,
            BiometricPrompt.BIOMETRIC_ERROR_NO_BIOMETRICS,
            BiometricPrompt.BIOMETRIC_ERROR_NO_DEVICE_CREDENTIAL -> "unavailable"
            else -> "failed"
          }
          val msg = if (code == "cancelled") null else errString?.toString()
          done(false, code, msg)
        }
      }
    try {
      prompt.authenticate(activeSignal, activity.mainExecutor, callback)
    } catch (e: RuntimeException) {
      Log.w(TAG, "cannot show BiometricPrompt", e)
      if (cancel === activeSignal) cancel = null
      done(false, "unavailable", e.message)
    }
  }

  fun copySensitive(context: Context, text: String): Boolean {
    val clipboard = context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager ?: return false
    val clip = ClipData.newPlainText("", text)
    val extras = PersistableBundle()
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
      extras.putBoolean(ClipDescription.EXTRA_IS_SENSITIVE, true)
    } else {
      extras.putBoolean("android.content.extra.IS_SENSITIVE", true)
    }
    clip.description.extras = extras
    return try {
      clipboard.setPrimaryClip(clip)
      true
    } catch (e: RuntimeException) {
      Log.w(TAG, "cannot copy sensitive text", e)
      false
    }
  }
}
