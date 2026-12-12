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

  @Test
  fun hostContainerImePaddingShrinksWebViewAboveKeyboardWithoutDoublePadding() {
    // Pixel / Android 15-16 edge-to-edge: 1080x2400 @ density 2.625, IME 883px tall
    val hostImePad = AndroidInsetsObserver.computeHostImePadding(
      windowBottom = 2400,
      containerTop = 0,
      containerBottom = 2400,
      imeBottomPx = 883,
    )
    assertEquals(883, hostImePad)

    // Even before Android finishes laying out the WebView, effectiveViewBottom accounts for
    // the scheduled host container padding so CSS never flashes double-padded IME space.
    val effectiveBottom = AndroidInsetsObserver.computeEffectiveViewBottom(
      windowBottom = 2400,
      viewTop = 0,
      rawViewBottom = 2400,
      appliedHostImePaddingPx = hostImePad,
    )
    assertEquals(1517, effectiveBottom)

    val snapshot = AndroidInsetsObserver.computeSnapshot(
      windowTop = 0,
      windowBottom = 2400,
      viewTop = 0,
      viewBottom = effectiveBottom,
      statusTopPx = 105,
      navBottomPx = 63,
      imeBottomPx = 883,
      imeVisible = true,
      imeAnimating = false,
      density = 2.625f,
      windowLeft = 0,
      windowRight = 1080,
      viewLeft = 0,
      viewRight = 1080,
    )

    assertEquals(40, snapshot.safeTopDp)
    assertEquals(0, snapshot.safeBottomDp)
    assertEquals(0, snapshot.imeBottomDp)
    assertEquals(true, snapshot.imeVisible)
    assertEquals(411, snapshot.windowWidthDp)
    assertEquals(914, snapshot.windowHeightDp)

    val script = AndroidInsetsObserver.buildInjectionScript(snapshot)
    assertTrue(script.contains("--brulion-ime-bottom','0px'"))
    assertTrue(script.contains("dataset.androidIme='open'"))
    assertTrue(script.contains("windowWidth:411,windowHeight:914"))
  }

  @Test
  fun legacyAdjustResizeContainerRequestsZeroExtraHostPadding() {
    // Legacy Android 9/10 where OS already shrank content container to 1517px above 883px IME
    val hostImePad = AndroidInsetsObserver.computeHostImePadding(
      windowBottom = 2400,
      containerTop = 105,
      containerBottom = 1517,
      imeBottomPx = 883,
    )
    assertEquals(0, hostImePad)
  }

  @Test
  fun imeCloseAnimationHoldsHostPaddingUntilEndSoCssImeBottomNeverJumps() {
    // Keyboard is open and settled with 883px host padding; Android dispatches end-state
    // insets (imeBottomPx = 0) while the close animation is in progress.
    val padDuringCloseDispatch = AndroidInsetsObserver.resolveHostImePadding(
      currentAppliedPx = 883,
      desiredPx = 0,
      imeAnimating = true,
    )
    assertEquals(883, padDuringCloseDispatch)

    // Mid-close animation frames (e.g. 820px -> 420px -> 80px) must keep imeBottomDp == 0px
    // instead of jumping from 0px up to ~312dp.
    for (frameImePx in listOf(820, 420, 80)) {
      val effectiveBottom = AndroidInsetsObserver.computeEffectiveViewBottom(
        windowBottom = 2400,
        viewTop = 0,
        rawViewBottom = 1517,
        appliedHostImePaddingPx = padDuringCloseDispatch,
      )
      val frameSnapshot = AndroidInsetsObserver.computeSnapshot(
        windowTop = 0,
        windowBottom = 2400,
        viewTop = 0,
        viewBottom = effectiveBottom,
        statusTopPx = 105,
        navBottomPx = 63,
        imeBottomPx = frameImePx,
        imeVisible = true,
        imeAnimating = true,
        density = 2.625f,
      )
      assertEquals(0, frameSnapshot.imeBottomDp)
    }

    // Once onEnd clears the animation flag, host padding drops cleanly to 0.
    val padAfterEnd = AndroidInsetsObserver.resolveHostImePadding(
      currentAppliedPx = 883,
      desiredPx = 0,
      imeAnimating = false,
    )
    assertEquals(0, padAfterEnd)

    // Opening animations still apply increasing padding immediately.
    val padDuringOpen = AndroidInsetsObserver.resolveHostImePadding(
      currentAppliedPx = 0,
      desiredPx = 883,
      imeAnimating = true,
    )
    assertEquals(883, padDuringOpen)
  }
}
