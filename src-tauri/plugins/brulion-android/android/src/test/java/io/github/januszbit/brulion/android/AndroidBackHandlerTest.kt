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
}
