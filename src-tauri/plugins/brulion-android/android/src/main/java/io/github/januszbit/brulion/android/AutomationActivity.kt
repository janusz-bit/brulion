// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

import android.app.Activity
import android.content.Intent
import android.os.Bundle
import android.util.Log
import android.widget.Toast

/**
 * Exported receiver activity for `brulion://`, `web+brulion:`, and Tasker `RUN` intents.
 * Delivers the URI to [BrulionAndroidPlugin.deliverAutomationUri] and brings Brulion's main
 * activity to the front.
 */
class AutomationActivity : Activity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    if (savedInstanceState != null) {
      finish()
      return
    }
    handle(intent)
  }

  private fun handle(intent: Intent?) {
    val uri = Automation.requestUri(intent)
    if (uri == null) {
      Log.w(TAG, "an intent without a brulion:// request")
      Toast.makeText(
        applicationContext,
        AppLanguage.localized(applicationContext).getString(R.string.brulion_automation_unusable),
        Toast.LENGTH_SHORT
      ).show()
      finish()
      return
    }
    BrulionAndroidPlugin.deliverAutomationUri(uri)
    packageManager.getLaunchIntentForPackage(packageName)?.let { launch ->
      launch.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
      try {
        startActivity(launch)
      } catch (e: RuntimeException) {
        Log.w(TAG, "cannot bring Brulion to the front", e)
      }
    }
    finish()
  }

  private companion object {
    const val TAG = Automation.TAG
  }
}
