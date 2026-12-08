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
  }
}
