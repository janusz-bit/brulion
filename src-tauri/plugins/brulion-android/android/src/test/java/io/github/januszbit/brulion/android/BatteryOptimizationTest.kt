// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

import android.os.Build
import android.provider.Settings
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** Plain-JVM unit tests for [BatteryOptimization] status queries and settings-intent fallbacks. */
class BatteryOptimizationTest {
  @Test
  fun actionConstantsMatchAndroidSettings() {
    assertEquals(
      Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS,
      BatteryOptimization.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS,
    )
    assertEquals(
      Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
      BatteryOptimization.ACTION_APPLICATION_DETAILS_SETTINGS,
    )
  }

  @Test
  fun isIgnoringReportsPowerManagerStateAndFailsClosedOnErrors() {
    var queriedPkg: String? = null
    assertTrue(
      BatteryOptimization.isIgnoring(Build.VERSION_CODES.UPSIDE_DOWN_CAKE, "io.github.januszbit.brulion") { pkg ->
        queriedPkg = pkg
        true
      },
    )
    assertEquals("io.github.januszbit.brulion", queriedPkg)

    assertFalse(
      BatteryOptimization.isIgnoring(Build.VERSION_CODES.UPSIDE_DOWN_CAKE, "io.github.januszbit.brulion") { false },
    )
    assertFalse(
      BatteryOptimization.isIgnoring(Build.VERSION_CODES.UPSIDE_DOWN_CAKE, "io.github.januszbit.brulion") { null },
    )
    assertFalse(
      BatteryOptimization.isIgnoring(Build.VERSION_CODES.UPSIDE_DOWN_CAKE, "io.github.januszbit.brulion") {
        throw SecurityException("denied")
      },
    )
    assertFalse(BatteryOptimization.isIgnoring(Build.VERSION_CODES.M, "   ") { true })
    assertFalse(BatteryOptimization.isIgnoring(Build.VERSION_CODES.M, null) { true })
  }

  @Test
  fun isIgnoringReturnsTrueBelowAndroidM() {
    var called = false
    assertTrue(
      BatteryOptimization.isIgnoring(Build.VERSION_CODES.LOLLIPOP_MR1, "io.github.januszbit.brulion") {
        called = true
        false
      },
    )
    assertFalse("PowerManager query must not run below Android M", called)
  }

  @Test
  fun settingsIntentsPreferSystemListWithAppDetailsFallbackAndNeverRequestDirectPermission() {
    val intents = BatteryOptimization.settingsIntents(Build.VERSION_CODES.UPSIDE_DOWN_CAKE, "io.github.januszbit.brulion.play")
    assertEquals(
      listOf(
        BatteryOptimization.IntentSpec(BatteryOptimization.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS, null),
        BatteryOptimization.IntentSpec(
          BatteryOptimization.ACTION_APPLICATION_DETAILS_SETTINGS,
          "package:io.github.januszbit.brulion.play",
        ),
      ),
      intents,
    )
    assertTrue(
      "Must never emit ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS",
      intents.none { it.action.contains("REQUEST_IGNORE_BATTERY_OPTIMIZATIONS") },
    )

    val preM = BatteryOptimization.settingsIntents(Build.VERSION_CODES.LOLLIPOP_MR1, "io.github.januszbit.brulion")
    assertEquals(
      listOf(
        BatteryOptimization.IntentSpec(
          BatteryOptimization.ACTION_APPLICATION_DETAILS_SETTINGS,
          "package:io.github.januszbit.brulion",
        ),
      ),
      preM,
    )

    val blankPkg = BatteryOptimization.settingsIntents(Build.VERSION_CODES.M, " ")
    assertEquals(
      listOf(BatteryOptimization.IntentSpec(BatteryOptimization.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS, null)),
      blankPkg,
    )
  }

  @Test
  fun openWithFallbackHandlesUnresolvedPrimaryAndExhaustionSafely() {
    val specs = BatteryOptimization.settingsIntents(Build.VERSION_CODES.UPSIDE_DOWN_CAKE, "io.github.januszbit.brulion")

    // Primary succeeds immediately; fallback is not launched.
    val primaryTried = mutableListOf<String>()
    assertTrue(
      BatteryOptimization.openWithFallback(specs) { spec ->
        primaryTried.add(spec.action)
        true
      },
    )
    assertEquals(listOf(BatteryOptimization.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS), primaryTried)

    // Primary throws (e.g. ActivityNotFoundException on OEM ROM); fallback launches app details.
    val fallbackTried = mutableListOf<String>()
    assertTrue(
      BatteryOptimization.openWithFallback(specs) { spec ->
        fallbackTried.add(spec.action)
        if (spec.action == BatteryOptimization.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS) {
          throw IllegalStateException("no activity")
        }
        true
      },
    )
    assertEquals(
      listOf(
        BatteryOptimization.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS,
        BatteryOptimization.ACTION_APPLICATION_DETAILS_SETTINGS,
      ),
      fallbackTried,
    )

    // Neither resolves -> returns false without throwing.
    assertFalse(BatteryOptimization.openWithFallback(specs) { false })
  }
}
