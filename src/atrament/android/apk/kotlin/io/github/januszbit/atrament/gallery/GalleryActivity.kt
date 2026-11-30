// The gallery's APK (docs/ATRAMENT.md "M4, step 2"): one AtramentView, Atrament's own Android
// platform with no Qt.
package io.github.januszbit.atrament.gallery

import android.app.Activity
import android.content.ComponentCallbacks2
import android.content.IntentFilter
import android.content.pm.ApplicationInfo
import android.os.Bundle
import io.github.januszbit.atrament.AtramentLayout
import io.github.januszbit.atrament.AtramentView

class GalleryActivity : Activity() {
    private lateinit var view: AtramentView
    private var probe: ImeProbe? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        System.loadLibrary("atramentgallery")
        view = AtramentView(this)
        // (The gallery's dark background behind the system bars.)
        setContentView(AtramentLayout(this, view).apply { setBarsColor(0xFF151618.toInt()) })
        view.requestFocus()
        if (applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE != 0) {
            probe = ImeProbe(view)
            registerReceiver(probe, IntentFilter(ImeProbe.ACTION), RECEIVER_EXPORTED)
        }
    }

    override fun onDestroy() {
        probe?.let { unregisterReceiver(it) }
        view.release()
        super.onDestroy()
    }

    // Only a real signal gives memory back ("smoothness over memory"): the app in the background
    // and the system short of memory, never a pause.
    override fun onTrimMemory(level: Int) {
        super.onTrimMemory(level)
        if (level >= ComponentCallbacks2.TRIM_MEMORY_BACKGROUND) view.trimMemory()
    }
}
