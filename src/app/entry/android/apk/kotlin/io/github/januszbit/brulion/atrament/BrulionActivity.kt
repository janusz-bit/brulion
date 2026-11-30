// Brulion without Qt Quick (docs/ATRAMENT.md "The app's entry", M4's gate): one AtramentView whose
// program is the app's entry (src/app/entry/android/brulionprogram.cpp).
package io.github.januszbit.brulion.atrament

import android.app.Activity
import android.content.ComponentCallbacks2
import android.os.Build
import android.os.Bundle
import io.github.januszbit.atrament.AtramentLayout
import io.github.januszbit.atrament.AtramentView

class BrulionActivity : Activity() {
    private companion object {
        const val STATE = "brulion.state"
    }

    private lateinit var view: AtramentView

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // QtCore first, by name: its JNI_OnLoad (Qt's JNI) runs only for a library loaded so.
        System.loadLibrary("Qt6Core_" + Build.SUPPORTED_ABIS[0])
        System.loadLibrary("brulionatrament")
        view = AtramentView(this, savedInstanceState?.getString(STATE))
        setContentView(AtramentLayout(this, view))
        view.requestFocus()
    }

    // Android may end the process in the background: the app comes back as it was.
    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        view.saveState()?.let { outState.putString(STATE, it) }
    }

    @Deprecated("the platform's pickers answer here")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: android.content.Intent?) {
        if (!view.onActivityResult(requestCode, resultCode, data)) super.onActivityResult(requestCode, resultCode, data)
    }

    override fun onDestroy() {
        view.release()
        super.onDestroy()
    }

    // Only a real signal gives memory back ("smoothness over memory"), never a pause.
    override fun onTrimMemory(level: Int) {
        super.onTrimMemory(level)
        if (level >= ComponentCallbacks2.TRIM_MEMORY_BACKGROUND) view.trimMemory()
    }
}
