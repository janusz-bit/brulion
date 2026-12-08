// Brulion — offline-first Markdown notes. SPDX-License-Identifier: AGPL-3.0-or-later

package io.github.januszbit.brulion.android

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** Pure JVM tests for Android edge-to-edge system bar & IME overlap arithmetic. */
class AndroidInsetsObserverTest {
  @Test
  fun edgeToEdgeAndroid16ReportsFullImeOverlapAndStableNavInset() {
    // Pixel 6 / Android 16 profile: 1080x2400 @ 420dpi (density 2.625), edge-to-edge WebView
    val snapshot = AndroidInsetsObserver.computeSnapshot(
      windowTop = 0,
      windowBottom = 2400,
      viewTop = 0,
      viewBottom = 2400,
      statusTopPx = 105,
      navBottomPx = 63,
      imeBottomPx = 883,
      imeVisible = true,
      imeAnimating = false,
      density = 2.625f,
    )

    assertEquals(40, snapshot.safeTopDp)
    assertEquals(24, snapshot.safeBottomDp)
    assertEquals(336, snapshot.imeBottomDp)
    assertEquals(true, snapshot.imeVisible)
    assertEquals(false, snapshot.imeAnimating)
  }

  @Test
  fun resizedWindowOnLegacyAndroidAvoidsDoubleCountingIme() {
    // Android 9/10 where the system already shrank the WebView above the 883px keyboard
    val snapshot = AndroidInsetsObserver.computeSnapshot(
      windowTop = 0,
      windowBottom = 2400,
      viewTop = 105,
      viewBottom = 1517,
      statusTopPx = 105,
      navBottomPx = 63,
      imeBottomPx = 883,
      imeVisible = true,
      imeAnimating = false,
      density = 2.625f,
    )

    assertEquals(0, snapshot.safeTopDp)
    assertEquals(0, snapshot.safeBottomDp)
    assertEquals(0, snapshot.imeBottomDp)
    assertEquals(true, snapshot.imeVisible)
  }

  @Test
  fun topSplitScreenPaneHasZeroBottomAndImeOverlap() {
    val snapshot = AndroidInsetsObserver.computeSnapshot(
      windowTop = 0,
      windowBottom = 2400,
      viewTop = 0,
      viewBottom = 1150,
      statusTopPx = 105,
      navBottomPx = 63,
      imeBottomPx = 883,
      imeVisible = true,
      imeAnimating = false,
      density = 2.625f,
    )

    assertEquals(40, snapshot.safeTopDp)
    assertEquals(0, snapshot.safeBottomDp)
    assertEquals(0, snapshot.imeBottomDp)
  }

  @Test
  fun preLayoutFallbackPreservesStatusAndNavBarsWithoutSpuriousIme() {
    val snapshot = AndroidInsetsObserver.computeSnapshot(
      windowTop = 0,
      windowBottom = 2400,
      viewTop = 0,
      viewBottom = 0,
      statusTopPx = 105,
      navBottomPx = 63,
      imeBottomPx = 883,
      imeVisible = false,
      imeAnimating = false,
      density = 2.625f,
    )

    assertEquals(40, snapshot.safeTopDp)
    assertEquals(24, snapshot.safeBottomDp)
    assertEquals(0, snapshot.imeBottomDp)
  }

  @Test
  fun injectionScriptSetsCssVariablesDatasetAndEventPayload() {
    val openScript = AndroidInsetsObserver.buildInjectionScript(
      InsetsSnapshot(
        safeTopDp = 40,
        safeBottomDp = 24,
        imeBottomDp = 336,
        imeVisible = true,
        imeAnimating = false,
      ),
    )
    assertTrue(openScript.contains("--brulion-safe-top','40px'"))
    assertTrue(openScript.contains("--brulion-safe-bottom','24px'"))
    assertTrue(openScript.contains("--brulion-ime-bottom','336px'"))
    assertTrue(openScript.contains("dataset.androidIme='open'"))
    assertTrue(openScript.contains("imeBottom:336,imeVisible:true,imeAnimating:false"))
    assertTrue(openScript.contains("new CustomEvent('brulion:insets'"))

    val closedScript = AndroidInsetsObserver.buildInjectionScript(
      InsetsSnapshot(
        safeTopDp = 40,
        safeBottomDp = 24,
        imeBottomDp = 0,
        imeVisible = false,
        imeAnimating = false,
      ),
    )
    assertTrue(closedScript.contains("--brulion-ime-bottom','0px'"))
    assertTrue(closedScript.contains("dataset.androidIme='closed'"))
    assertTrue(closedScript.contains("dataset.androidNative='true'"))
  }

  @Test
  fun landscapeCutoutAndFontScaleAreComputedAndInjected() {
    val snapshot = AndroidInsetsObserver.computeSnapshot(
      windowTop = 0,
      windowBottom = 1080,
      viewTop = 0,
      viewBottom = 1080,
      statusTopPx = 63,
      navBottomPx = 63,
      imeBottomPx = 0,
      imeVisible = false,
      imeAnimating = false,
      density = 2.625f,
      windowLeft = 0,
      windowRight = 2400,
      viewLeft = 0,
      viewRight = 2400,
      sideLeftPx = 105,
      sideRightPx = 0,
      fontScale = 1.35f,
    )

    assertEquals(24, snapshot.safeTopDp)
    assertEquals(24, snapshot.safeBottomDp)
    assertEquals(40, snapshot.safeLeftDp)
    assertEquals(0, snapshot.safeRightDp)
    assertEquals(1.35f, snapshot.fontScale, 0.001f)

    val script = AndroidInsetsObserver.buildInjectionScript(snapshot)
    assertTrue(script.contains("--brulion-safe-left','40px'"))
    assertTrue(script.contains("--brulion-safe-right','0px'"))
    assertTrue(script.contains("--brulion-font-scale','1.35'"))
    assertTrue(script.contains("safeLeft:40,safeRight:0"))
    assertTrue(script.contains("fontScale:1.35"))
  }

  @Test
  fun normalizeFontScaleClampsExtremeAndInvalidValues() {
    assertEquals(1.0f, AndroidInsetsObserver.normalizeFontScale(Float.NaN), 0.001f)
    assertEquals(1.0f, AndroidInsetsObserver.normalizeFontScale(0f), 0.001f)
    assertEquals(0.85f, AndroidInsetsObserver.normalizeFontScale(0.5f), 0.001f)
    assertEquals(1.85f, AndroidInsetsObserver.normalizeFontScale(3.0f), 0.001f)
    assertEquals(1.30f, AndroidInsetsObserver.normalizeFontScale(1.304f), 0.001f)
  }
}
