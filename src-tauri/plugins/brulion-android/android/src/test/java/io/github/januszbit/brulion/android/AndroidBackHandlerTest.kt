// Brulion — offline-first Markdown notes. SPDX-License-Identifier: AGPL-3.0-or-later

package io.github.januszbit.brulion.android

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** Pure JVM unit tests for Android Back dispatch script and result parsing. */
class AndroidBackHandlerTest {
  @Test
  fun parseHandledResultAcceptsOnlyJsonTrue() {
    assertTrue(AndroidBackHandler.parseHandledResult("true"))
    assertTrue(AndroidBackHandler.parseHandledResult(" true \n"))
    assertFalse(AndroidBackHandler.parseHandledResult("false"))
    assertFalse(AndroidBackHandler.parseHandledResult("null"))
    assertFalse(AndroidBackHandler.parseHandledResult(""))
    assertFalse(AndroidBackHandler.parseHandledResult(null))
    assertFalse(AndroidBackHandler.parseHandledResult("\"true\""))
  }

  @Test
  fun dispatchScriptInvokesGlobalBackHookSafely() {
    val script = AndroidBackHandler.BACK_DISPATCH_SCRIPT
    assertTrue(script.contains("window.__BRULION_HANDLE_ANDROID_BACK__"))
    assertTrue(script.contains("try{"))
    assertTrue(script.contains("catch(e){return false;}"))
  }

  @Test
  fun passThroughRestoresDesiredEnabledOnResume() {
    val state = AndroidBackHandler.State()
    assertFalse(state.attach())
    assertTrue(state.setEnabled(true))
    assertTrue(state.desiredEnabled)
    assertTrue(state.effectiveEnabled)

    // System fallthrough disables callback temporarily without clobbering desiredEnabled.
    assertFalse(state.beginPassThrough())
    assertTrue(state.desiredEnabled)
    assertFalse(state.effectiveEnabled)

    // Returning from Android 12+ backgrounding (or posted post-dispatch sync) restores it.
    assertTrue(state.restore())
    assertTrue(state.effectiveEnabled)
  }

  @Test
  fun restoreRespectsDisabledRequestAndDetach() {
    val state = AndroidBackHandler.State()
    state.attach()
    state.setEnabled(true)
    state.beginPassThrough()

    // JS explicitly disabled the handler before resume: restore must keep it disabled.
    assertFalse(state.setEnabled(false))
    assertFalse(state.restore())

    // Detached handler never re-enables on restore.
    state.setEnabled(true)
    state.detach()
    assertFalse(state.restore())
    assertFalse(state.effectiveEnabled)
  }
}
