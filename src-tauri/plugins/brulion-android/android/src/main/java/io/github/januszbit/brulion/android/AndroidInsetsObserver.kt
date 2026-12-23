// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

import android.app.Activity
import android.content.ComponentCallbacks
import android.content.res.Configuration
import android.os.Build
import android.os.Looper
import android.util.Log
import android.view.View
import android.view.ViewGroup
import android.view.ViewTreeObserver
import android.view.WindowInsets
import android.view.WindowInsetsAnimation
import android.webkit.WebView
import androidx.annotation.RequiresApi
import androidx.core.graphics.Insets
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import java.util.Locale
import kotlin.math.ceil
import kotlin.math.roundToInt

/** Snapshot of Android edge-to-edge system bar, cutout, IME insets (in CSS/dp px) and system font scale. */
internal data class InsetsSnapshot(
  val safeTopDp: Int,
  val safeBottomDp: Int,
  val safeLeftDp: Int = 0,
  val safeRightDp: Int = 0,
  val imeBottomDp: Int,
  val imeVisible: Boolean,
  val imeAnimating: Boolean,
  val fontScale: Float = 1.0f,
  val windowWidthDp: Int = 0,
  val windowHeightDp: Int = 0,
)

/**
 * Observes Android system bar and on-screen keyboard (IME) insets for [webView], resizes the
 * WebView's host container cleanly above the IME on edge-to-edge Android without disturbing
 * translucent status/navigation bars, and forwards settled & animated insets to CSS.
 *
 * Uses two coordinated hooks:
 * - Host container (`webView.parent`) insets listener + API 30+ animation filter: pads the
 *   container bottom by the exact IME overlap and strips `Type.ime()` before insets reach
 *   [webView], preventing Chromium M139+ from independently shrinking/panning `visualViewport`
 *   on top of the CSS shell;
 * - Invisible 0x0 child of the window's decor view: observes unmodified root system bar, cutout,
 *   IME visibility/animation, and full-window bounds without consuming insets or clobbering
 *   Tauri/WebView listeners.
 */
internal class AndroidInsetsObserver(
  private val activity: Activity,
  private val webView: WebView,
) {
  private val observer = View(activity)
  // Stores active API 30+ WindowInsetsAnimation instances without exposing that type on API 24-29.
  private val activeImeAnimations = HashSet<Any>()
  private val hostImeAnimations = HashSet<Any>()
  private var hostContainer: ViewGroup? = null
  private var baseHostPaddingBottom: Int = 0
  private var appliedImePaddingPx: Int = 0
  private var attached = false
  private var densityDpi = activity.resources.configuration.densityDpi
  private var last: InsetsSnapshot? = null

  private fun isImeAnimating(): Boolean =
    activeImeAnimations.isNotEmpty() || hostImeAnimations.isNotEmpty()

  private val layoutListener = ViewTreeObserver.OnGlobalLayoutListener {
    if (!isImeAnimating()) {
      reportNow(force = false)
    }
  }

  private val attachListener = object : View.OnAttachStateChangeListener {
    override fun onViewAttachedToWindow(v: View) {
      reportNow(force = true)
    }

    override fun onViewDetachedFromWindow(v: View) {
      detach()
    }
  }

  /**
   * After a change of the display size the WebView draws in the new density, but lays the page out
   * at the old width until its size in pixels changes, and that stays the same: one pixel less for
   * one layout pass.
   */
  private fun remeasurePage() {
    val params = webView.layoutParams ?: return
    params.height = webView.height - 1
    webView.requestLayout()
    webView.viewTreeObserver.addOnGlobalLayoutListener(object : ViewTreeObserver.OnGlobalLayoutListener {
      override fun onGlobalLayout() {
        webView.viewTreeObserver.removeOnGlobalLayoutListener(this)
        params.height = ViewGroup.LayoutParams.MATCH_PARENT
        webView.requestLayout()
      }
    })
  }

  private val configCallbacks = object : ComponentCallbacks {
    override fun onConfigurationChanged(newConfig: Configuration) {
      reportNow(force = false)
      if (newConfig.densityDpi != densityDpi) {
        densityDpi = newConfig.densityDpi
        remeasurePage()
      }
    }

    @Deprecated("Deprecated in Java")
    override fun onLowMemory() = Unit
  }

  fun attach() {
    if (attached) return
    val decor = activity.window?.decorView as? ViewGroup ?: return
    attached = true

    val container = (webView.parent as? ViewGroup)?.takeIf { it !== decor }
    hostContainer = container
    if (container != null) {
      baseHostPaddingBottom = container.paddingBottom
      appliedImePaddingPx = 0
      ViewCompat.setOnApplyWindowInsetsListener(container) { _, insets ->
        handleHostInsets(insets)
      }
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
        installHostAnimationFilter(container)
      }
    }

    observer.visibility = View.INVISIBLE
    decor.addView(observer, ViewGroup.LayoutParams(0, 0))
    ViewCompat.setOnApplyWindowInsetsListener(observer) { _, insets ->
      if (!isImeAnimating()) {
        report(insets, moving = false, force = false)
      }
      insets
    }
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
      followAnimation()
    }
    decor.viewTreeObserver.addOnGlobalLayoutListener(layoutListener)
    webView.addOnAttachStateChangeListener(attachListener)
    activity.application?.registerComponentCallbacks(configCallbacks)
    container?.let { ViewCompat.requestApplyInsets(it) }
    ViewCompat.requestApplyInsets(observer)
    reportNow(force = true)
  }

  fun detach() {
    if (!attached) return
    attached = false
    activeImeAnimations.clear()
    hostImeAnimations.clear()
    activity.application?.unregisterComponentCallbacks(configCallbacks)
    webView.removeOnAttachStateChangeListener(attachListener)
    val decor = activity.window?.decorView as? ViewGroup
    decor?.viewTreeObserver?.removeOnGlobalLayoutListener(layoutListener)
    hostContainer?.let { container ->
      ViewCompat.setOnApplyWindowInsetsListener(container, null)
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
        clearHostAnimationFilter(container)
      }
      if (appliedImePaddingPx != 0) {
        container.setPadding(
          container.paddingLeft,
          container.paddingTop,
          container.paddingRight,
          baseHostPaddingBottom,
        )
      }
    }
    hostContainer = null
    appliedImePaddingPx = 0
    ViewCompat.setOnApplyWindowInsetsListener(observer, null)
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
      clearAnimation()
    }
    (observer.parent as? ViewGroup)?.removeView(observer)
  }

  /** Re-reads root insets and pushes them to the WebView (e.g. after the web document loads). */
  fun reportNow(force: Boolean) {
    if (!attached) return
    val insets = ViewCompat.getRootWindowInsets(observer)
      ?: ViewCompat.getRootWindowInsets(webView)
      ?: return
    if (!isImeAnimating()) {
      syncHostImePadding(insets)
    }
    report(insets, moving = isImeAnimating(), force = force)
  }

  private fun syncHostImePadding(insets: WindowInsetsCompat): Int {
    val container = hostContainer ?: return 0
    val decor = activity.window?.decorView ?: return 0
    val imeBottomPx = insets.getInsets(WindowInsetsCompat.Type.ime()).bottom
    val decorLoc = IntArray(2)
    val containerLoc = IntArray(2)
    decor.getLocationOnScreen(decorLoc)
    container.getLocationOnScreen(containerLoc)
    val unpaddedBottom = (containerLoc[1] + container.height - baseHostPaddingBottom)
      .coerceAtLeast(containerLoc[1])
    val rawDesired = computeHostImePadding(
      windowBottom = decorLoc[1] + decor.height,
      containerTop = containerLoc[1],
      containerBottom = unpaddedBottom,
      imeBottomPx = imeBottomPx,
    )
    val desired = resolveHostImePadding(
      currentAppliedPx = appliedImePaddingPx,
      desiredPx = rawDesired,
      imeAnimating = isImeAnimating(),
    )
    val targetBottom = baseHostPaddingBottom + desired
    if (appliedImePaddingPx != desired || container.paddingBottom != targetBottom) {
      appliedImePaddingPx = desired
      container.setPadding(
        container.paddingLeft,
        container.paddingTop,
        container.paddingRight,
        targetBottom,
      )
    }
    return desired
  }

  private fun handleHostInsets(insets: WindowInsetsCompat): WindowInsetsCompat {
    if (!attached) return insets
    val applied = syncHostImePadding(insets)
    val imeBottomPx = insets.getInsets(WindowInsetsCompat.Type.ime()).bottom
    if (applied <= 0 && imeBottomPx <= 0) {
      return insets
    }
    // Strip IME insets after resizing the host container so Chromium M139+ does not
    // independently shrink/pan visualViewport on top of the CSS shell.
    val insetted = if (applied > 0) insets.inset(0, 0, 0, applied) else insets
    return WindowInsetsCompat.Builder(insetted)
      .setInsets(WindowInsetsCompat.Type.ime(), Insets.NONE)
      .build()
  }

  @RequiresApi(Build.VERSION_CODES.R)
  private fun installHostAnimationFilter(container: ViewGroup) {
    container.setWindowInsetsAnimationCallback(
      object : WindowInsetsAnimation.Callback(DISPATCH_MODE_CONTINUE_ON_SUBTREE) {
        private fun isIme(animation: WindowInsetsAnimation): Boolean =
          (animation.typeMask and WindowInsets.Type.ime()) != 0

        override fun onPrepare(animation: WindowInsetsAnimation) {
          if (isIme(animation)) {
            hostImeAnimations.add(animation)
          }
        }

        override fun onStart(
          animation: WindowInsetsAnimation,
          bounds: WindowInsetsAnimation.Bounds,
        ): WindowInsetsAnimation.Bounds {
          if (isIme(animation)) {
            hostImeAnimations.add(animation)
          }
          return super.onStart(animation, bounds)
        }

        override fun onProgress(
          insets: WindowInsets,
          runningAnimations: MutableList<WindowInsetsAnimation>,
        ): WindowInsets {
          if (runningAnimations.none { isIme(it) }) {
            return insets
          }
          val adjusted = if (appliedImePaddingPx > 0) {
            insets.inset(0, 0, 0, appliedImePaddingPx)
          } else {
            insets
          }
          return WindowInsets.Builder(adjusted)
            .setInsets(WindowInsets.Type.ime(), android.graphics.Insets.NONE)
            .build()
        }

        override fun onEnd(animation: WindowInsetsAnimation) {
          if (!isIme(animation)) return
          hostImeAnimations.remove(animation)
          if (!isImeAnimating()) {
            reportNow(force = true)
          }
        }
      },
    )
  }

  @RequiresApi(Build.VERSION_CODES.R)
  private fun clearHostAnimationFilter(container: ViewGroup) {
    container.setWindowInsetsAnimationCallback(null)
  }

  @RequiresApi(Build.VERSION_CODES.R)
  private fun followAnimation() {
    observer.setWindowInsetsAnimationCallback(
      object : WindowInsetsAnimation.Callback(DISPATCH_MODE_CONTINUE_ON_SUBTREE) {
        private fun isIme(animation: WindowInsetsAnimation): Boolean =
          (animation.typeMask and WindowInsets.Type.ime()) != 0

        override fun onPrepare(animation: WindowInsetsAnimation) {
          if (isIme(animation)) {
            activeImeAnimations.add(animation)
          }
        }

        override fun onStart(
          animation: WindowInsetsAnimation,
          bounds: WindowInsetsAnimation.Bounds,
        ): WindowInsetsAnimation.Bounds {
          if (isIme(animation)) {
            activeImeAnimations.add(animation)
          }
          return super.onStart(animation, bounds)
        }

        override fun onProgress(
          insets: WindowInsets,
          runningAnimations: MutableList<WindowInsetsAnimation>,
        ): WindowInsets {
          if (isImeAnimating() && runningAnimations.any { isIme(it) }) {
            report(WindowInsetsCompat.toWindowInsetsCompat(insets, observer), moving = true, force = false)
          }
          return insets
        }

        override fun onEnd(animation: WindowInsetsAnimation) {
          if (!isIme(animation)) return
          activeImeAnimations.remove(animation)
          if (!isImeAnimating()) {
            reportNow(force = true)
          }
        }
      },
    )
  }

  @RequiresApi(Build.VERSION_CODES.R)
  private fun clearAnimation() {
    observer.setWindowInsetsAnimationCallback(null)
  }

  private fun report(insets: WindowInsetsCompat, moving: Boolean, force: Boolean) {
    if (!attached) return
    val decor = activity.window?.decorView ?: return
    val density = webView.resources.displayMetrics.density.coerceAtLeast(1f)

    val statusTopPx = insets.getInsets(
      WindowInsetsCompat.Type.statusBars() or WindowInsetsCompat.Type.displayCutout(),
    ).top
    val navBottomPx = insets.getInsets(WindowInsetsCompat.Type.navigationBars()).bottom
    val sideInsets = insets.getInsets(
      WindowInsetsCompat.Type.statusBars() or
        WindowInsetsCompat.Type.displayCutout() or
        WindowInsetsCompat.Type.navigationBars(),
    )
    val imeBottomPx = insets.getInsets(WindowInsetsCompat.Type.ime()).bottom
    val imeVisible = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
      insets.isVisible(WindowInsetsCompat.Type.ime())
    } else {
      insets.isVisible(WindowInsetsCompat.Type.ime()) || imeBottomPx > navBottomPx
    }
    val rawFontScale = activity.resources.configuration.fontScale

    val decorLoc = IntArray(2)
    val webLoc = IntArray(2)
    decor.getLocationOnScreen(decorLoc)
    webView.getLocationOnScreen(webLoc)
    val windowBottom = decorLoc[1] + decor.height
    val effectiveViewBottom = computeEffectiveViewBottom(
      windowBottom = windowBottom,
      viewTop = webLoc[1],
      rawViewBottom = webLoc[1] + webView.height,
      appliedHostImePaddingPx = appliedImePaddingPx,
    )

    val snapshot = computeSnapshot(
      windowTop = decorLoc[1],
      windowBottom = windowBottom,
      viewTop = webLoc[1],
      viewBottom = effectiveViewBottom,
      statusTopPx = statusTopPx,
      navBottomPx = navBottomPx,
      imeBottomPx = imeBottomPx,
      imeVisible = imeVisible,
      imeAnimating = moving,
      density = density,
      windowLeft = decorLoc[0],
      windowRight = decorLoc[0] + decor.width,
      viewLeft = webLoc[0],
      viewRight = webLoc[0] + webView.width,
      sideLeftPx = sideInsets.left,
      sideRightPx = sideInsets.right,
      fontScale = rawFontScale,
    )

    if (!force && snapshot == last) return
    last = snapshot
    if (Log.isLoggable(TAG, Log.DEBUG)) {
      Log.d(
        TAG,
        "safeTop=${snapshot.safeTopDp}dp safeBottom=${snapshot.safeBottomDp}dp " +
          "safeLeft=${snapshot.safeLeftDp}dp safeRight=${snapshot.safeRightDp}dp " +
          "imeBottom=${snapshot.imeBottomDp}dp visible=${snapshot.imeVisible} " +
          "animating=${snapshot.imeAnimating} fontScale=${snapshot.fontScale} " +
          "hostImePad=${appliedImePaddingPx}px",
      )
    }
    inject(snapshot)
  }

  private fun inject(snapshot: InsetsSnapshot) {
    val script = buildInjectionScript(snapshot)
    val apply = Runnable {
      if (!attached) return@Runnable
      try {
        webView.evaluateJavascript(script, null)
      } catch (e: RuntimeException) {
        Log.w(TAG, "failed to inject insets into WebView", e)
      }
    }
    if (Looper.myLooper() == Looper.getMainLooper()) {
      apply.run()
    } else {
      webView.post(apply)
    }
  }

  companion object {
    private const val TAG = "BrulionIme"

    /**
     * Physical pixels of a top system inset [topInsetPx] (starting at [windowTop]) that overlap a
     * view spanning [viewTop]..[viewBottom]. Falls back to [topInsetPx] before the view has been
     * laid out.
     */
    @JvmStatic
    internal fun computeTopOverlap(
      windowTop: Int,
      viewTop: Int,
      viewBottom: Int,
      topInsetPx: Int,
    ): Int {
      if (topInsetPx <= 0) return 0
      if (viewBottom <= viewTop) return topInsetPx
      val barBottom = windowTop + topInsetPx
      return (minOf(barBottom, viewBottom) - viewTop).coerceIn(0, viewBottom - viewTop)
    }

    /**
     * Physical pixels of a bottom inset [bottomInsetPx] (ending at [windowBottom]) that overlap a
     * view spanning [viewTop]..[viewBottom]. Returns 0 when the system already shrank the view
     * above the inset (e.g. Android 7-10 adjustResize or top split-screen pane).
     */
    @JvmStatic
    internal fun computeBottomOverlap(
      windowBottom: Int,
      viewTop: Int,
      viewBottom: Int,
      bottomInsetPx: Int,
    ): Int {
      if (bottomInsetPx <= 0 || viewBottom <= viewTop) return 0
      val insetTop = windowBottom - bottomInsetPx
      return (viewBottom - maxOf(insetTop, viewTop)).coerceIn(0, viewBottom - viewTop)
    }

    /**
     * Extra bottom padding (physical px) needed on the WebView's host container so the WebView
     * shrinks cleanly above the IME on edge-to-edge Android while avoiding double-padding on
     * legacy adjustResize or split-screen layouts where the container already ends above the IME.
     */
    @JvmStatic
    internal fun computeHostImePadding(
      windowBottom: Int,
      containerTop: Int,
      containerBottom: Int,
      imeBottomPx: Int,
    ): Int = computeBottomOverlap(windowBottom, containerTop, containerBottom, imeBottomPx)

    /**
     * Resolves the host container's bottom IME padding. During an API 30+ IME close animation
     * Android dispatches the end-state insets (`ime = 0`) ahead of the closing frames; holding
     * [currentAppliedPx] until `onEnd` prevents the WebView from snapping taller prematurely and
     * making `--brulion-ime-bottom` jump from `0px` up to ~300dp mid-close.
     */
    @JvmStatic
    internal fun resolveHostImePadding(
      currentAppliedPx: Int,
      desiredPx: Int,
      imeAnimating: Boolean,
    ): Int {
      val current = currentAppliedPx.coerceAtLeast(0)
      val target = desiredPx.coerceAtLeast(0)
      return if (imeAnimating && target < current) current else target
    }

    /**
     * Effective bottom edge (physical px) of the WebView taking into account pending host
     * container IME padding before Android's layout pass finishes shrinking [webView].
     */
    @JvmStatic
    internal fun computeEffectiveViewBottom(
      windowBottom: Int,
      viewTop: Int,
      rawViewBottom: Int,
      appliedHostImePaddingPx: Int,
    ): Int {
      if (rawViewBottom <= viewTop || appliedHostImePaddingPx <= 0) return rawViewBottom
      val paddedBottom = (windowBottom - appliedHostImePaddingPx).coerceAtLeast(viewTop)
      return minOf(rawViewBottom, paddedBottom)
    }

    @JvmStatic
    internal fun pxToDpCeil(px: Int, density: Float): Int {
      if (px <= 0) return 0
      return ceil(px / density.coerceAtLeast(1f)).toInt().coerceAtLeast(0)
    }

    @JvmStatic
    internal fun pxToDpRound(px: Int, density: Float): Int {
      if (px <= 0) return 0
      return (px / density.coerceAtLeast(1f)).roundToInt().coerceAtLeast(0)
    }

    @JvmStatic
    internal fun normalizeFontScale(raw: Float): Float {
      if (!raw.isFinite() || raw <= 0f) return 1.0f
      val clamped = raw.coerceIn(0.85f, 1.85f)
      return (clamped * 100f).roundToInt() / 100f
    }

    @JvmStatic
    internal fun computeSnapshot(
      windowTop: Int,
      windowBottom: Int,
      viewTop: Int,
      viewBottom: Int,
      statusTopPx: Int,
      navBottomPx: Int,
      imeBottomPx: Int,
      imeVisible: Boolean,
      imeAnimating: Boolean,
      density: Float,
      windowLeft: Int = 0,
      windowRight: Int = 0,
      viewLeft: Int = 0,
      viewRight: Int = 0,
      sideLeftPx: Int = 0,
      sideRightPx: Int = 0,
      fontScale: Float = 1.0f,
    ): InsetsSnapshot {
      val safeTopPx = computeTopOverlap(windowTop, viewTop, viewBottom, statusTopPx)
      val safeBottomPx = if (viewBottom <= viewTop) {
        navBottomPx.coerceAtLeast(0)
      } else {
        computeBottomOverlap(windowBottom, viewTop, viewBottom, navBottomPx)
      }
      val safeLeftPx = computeTopOverlap(windowLeft, viewLeft, viewRight, sideLeftPx)
      val safeRightPx = if (viewRight <= viewLeft) {
        sideRightPx.coerceAtLeast(0)
      } else {
        computeBottomOverlap(windowRight, viewLeft, viewRight, sideRightPx)
      }
      val imeOverlapPx = computeBottomOverlap(windowBottom, viewTop, viewBottom, imeBottomPx)
      val windowWidthPx = (windowRight - windowLeft).coerceAtLeast(0)
      val windowHeightPx = (windowBottom - windowTop).coerceAtLeast(0)
      return InsetsSnapshot(
        safeTopDp = pxToDpCeil(safeTopPx, density),
        safeBottomDp = pxToDpCeil(safeBottomPx, density),
        safeLeftDp = pxToDpCeil(safeLeftPx, density),
        safeRightDp = pxToDpCeil(safeRightPx, density),
        imeBottomDp = pxToDpRound(imeOverlapPx, density),
        imeVisible = imeVisible,
        imeAnimating = imeAnimating,
        fontScale = normalizeFontScale(fontScale),
        windowWidthDp = pxToDpRound(windowWidthPx, density),
        windowHeightDp = pxToDpRound(windowHeightPx, density),
      )
    }

    /** Builds the self-contained JS snippet that syncs CSS vars and notifies Web UI listeners. */
    @JvmStatic
    internal fun buildInjectionScript(snapshot: InsetsSnapshot): String {
      val state = if (snapshot.imeVisible || snapshot.imeBottomDp > 0) "open" else "closed"
      val scaleStr = String.format(Locale.US, "%.2f", normalizeFontScale(snapshot.fontScale))
      val windowDims = if (snapshot.windowWidthDp > 0 && snapshot.windowHeightDp > 0) {
        ",windowWidth:${snapshot.windowWidthDp},windowHeight:${snapshot.windowHeightDp}"
      } else {
        ""
      }
      return "(function(){" +
        "var r=document.documentElement;" +
        "if(!r)return;" +
        "var s=r.style;" +
        "s.setProperty('--brulion-safe-top','${snapshot.safeTopDp}px');" +
        "s.setProperty('--brulion-safe-bottom','${snapshot.safeBottomDp}px');" +
        "s.setProperty('--brulion-safe-left','${snapshot.safeLeftDp}px');" +
        "s.setProperty('--brulion-safe-right','${snapshot.safeRightDp}px');" +
        "s.setProperty('--brulion-ime-bottom','${snapshot.imeBottomDp}px');" +
        "s.setProperty('--brulion-font-scale','$scaleStr');" +
        "r.dataset.androidNative='true';" +
        "r.dataset.androidIme='$state';" +
        "var d={safeTop:${snapshot.safeTopDp},safeBottom:${snapshot.safeBottomDp}," +
        "safeLeft:${snapshot.safeLeftDp},safeRight:${snapshot.safeRightDp}," +
        "imeBottom:${snapshot.imeBottomDp},imeVisible:${snapshot.imeVisible}," +
        "imeAnimating:${snapshot.imeAnimating},fontScale:$scaleStr$windowDims};" +
        "window.__BRULION_ANDROID_INSETS__=d;" +
        "if(typeof CustomEvent==='function'){window.dispatchEvent(new CustomEvent('brulion:insets',{detail:d}));}" +
        "})();"
    }
  }
}
