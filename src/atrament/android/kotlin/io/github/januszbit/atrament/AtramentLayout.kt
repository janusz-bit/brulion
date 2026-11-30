// The window's safe area for an AtramentView (docs/ATRAMENT.md "M4, step 2"): Android 15 draws
// every app edge to edge, under the status and navigation bars, and a keyboard that comes up no
// longer resizes the window (adjustResize). This layout pads its view by the system bars', the
// display cutout's and the keyboard's insets, so Atrament's window is what the user can see and
// reach — a focused field above the keyboard, as the window keeps its focused element in view.
package io.github.januszbit.atrament

import android.content.Context
import android.graphics.Color
import android.os.Build
import android.view.WindowInsets
import android.widget.FrameLayout

class AtramentLayout(context: Context, val view: AtramentView) : FrameLayout(context) {
    init {
        setBackgroundColor(Color.BLACK)
        addView(view, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT))
        setOnApplyWindowInsetsListener { _, insets ->
            if (Build.VERSION.SDK_INT >= 30) {
                val safe = insets.getInsets(
                    WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout() or WindowInsets.Type.ime())
                setPadding(safe.left, safe.top, safe.right, safe.bottom)
                WindowInsets.CONSUMED
            } else {
                // (Android 9 and 10 resize the window for the keyboard themselves.)
                @Suppress("DEPRECATION")
                setPadding(insets.systemWindowInsetLeft, insets.systemWindowInsetTop,
                    insets.systemWindowInsetRight, insets.systemWindowInsetBottom)
                @Suppress("DEPRECATION")
                insets.consumeSystemWindowInsets()
            }
        }
    }

    // The bars' colour behind them: the colour the app's top and bottom are drawn in.
    fun setBarsColor(color: Int) = setBackgroundColor(color)
}
