// The gallery's APK (docs/ATRAMENT.md "M4, step 2"): one AtramentView, Atrament's own Android
// platform with no Qt.
package io.github.januszbit.atrament.gallery

import android.app.Activity
import android.content.ComponentCallbacks2
import android.os.Bundle
import io.github.januszbit.atrament.AtramentView

class GalleryActivity : Activity() {
    private lateinit var view: AtramentView

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        System.loadLibrary("atramentgallery")
        view = AtramentView(this)
        setContentView(view)
        view.requestFocus()
    }

    override fun onDestroy() {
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
