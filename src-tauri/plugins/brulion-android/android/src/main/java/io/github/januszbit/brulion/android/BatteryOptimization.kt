// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.PowerManager
import android.util.Log

/**
 * Battery optimisation status query and settings navigation without declaring the Play-restricted
 * `REQUEST_IGNORE_BATTERY_OPTIMIZATIONS` permission (`docs/GOOGLE_PLAY.md`).
 *
 * Uses `PowerManager.isIgnoringBatteryOptimizations(packageName)` to report whether Android's
 * Doze / App Standby restrictions apply to Brulion, and opens Android's battery-optimisation list
 * (`ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS`) with fallback to app details so the user can
 * choose Unrestricted / Don't optimise manually.
 */
internal object BatteryOptimization {
  private const val TAG = "BrulionAndroid"

  internal data class IntentSpec(
    val action: String,
    val dataUri: String? = null,
  )

  internal const val ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS =
    "android.settings.IGNORE_BATTERY_OPTIMIZATION_SETTINGS"

  internal const val ACTION_APPLICATION_DETAILS_SETTINGS =
    "android.settings.APPLICATION_DETAILS_SETTINGS"

  /**
   * Pure decision helper tested on plain JVM: returns `true` when Android reports that battery
   * optimisations are ignored for [packageName] (or below Android M, where Doze did not exist).
   * Missing/null service, thrown [RuntimeException], or blank package name fails closed (`false`)
   * on Android M+.
   */
  internal fun isIgnoring(
    sdkInt: Int,
    packageName: String?,
    query: (String) -> Boolean?,
  ): Boolean {
    if (sdkInt < Build.VERSION_CODES.M) return true
    val pkg = packageName?.trim().orEmpty()
    if (pkg.isEmpty()) return false
    return try {
      query(pkg) == true
    } catch (_: RuntimeException) {
      false
    }
  }

  /**
   * Ordered list of system settings screens to try when opening battery optimisation settings.
   * Deliberately opens the system list rather than the restricted per-app direct request action.
   */
  internal fun settingsIntents(sdkInt: Int, packageName: String?): List<IntentSpec> {
    val pkg = packageName?.trim().orEmpty()
    val out = ArrayList<IntentSpec>(2)
    if (sdkInt >= Build.VERSION_CODES.M) {
      out.add(IntentSpec(action = ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS))
    }
    if (pkg.isNotEmpty()) {
      out.add(IntentSpec(action = ACTION_APPLICATION_DETAILS_SETTINGS, dataUri = "package:$pkg"))
    }
    return out
  }

  /**
   * Tries each candidate intent spec in order until [launch] succeeds (returns `true`).
   * Runtime exceptions thrown by [launch] (e.g. `ActivityNotFoundException`, `SecurityException`)
   * fall through to the next fallback candidate.
   */
  internal fun openWithFallback(
    specs: List<IntentSpec>,
    launch: (IntentSpec) -> Boolean,
  ): Boolean {
    for (spec in specs) {
      val started = try {
        launch(spec)
      } catch (_: RuntimeException) {
        false
      }
      if (started) return true
    }
    return false
  }

  fun isIgnoring(context: Context): Boolean {
    val pm = context.getSystemService(PowerManager::class.java)
    return isIgnoring(Build.VERSION.SDK_INT, context.packageName) { pkg ->
      pm?.isIgnoringBatteryOptimizations(pkg)
    }
  }

  fun open(activity: Activity): Boolean =
    openWithFallback(settingsIntents(Build.VERSION.SDK_INT, activity.packageName)) { spec ->
      val intent = if (spec.dataUri != null) {
        Intent(spec.action, Uri.parse(spec.dataUri))
      } else {
        Intent(spec.action)
      }
      try {
        activity.startActivity(intent)
        true
      } catch (_: ActivityNotFoundException) {
        Log.w(TAG, "no activity for ${spec.action}")
        false
      } catch (e: SecurityException) {
        Log.w(TAG, "not allowed to open ${spec.action}", e)
        false
      }
    }
}
