// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

import java.util.concurrent.ConcurrentHashMap

/**
 * Which plugin events the page on the screen listens to. Tauri keeps the listeners of a page that
 * went with its window, so its `hasListener` alone would send a shared text or a tapped
 * notification to nobody; an event that does not [reach] the page waits until the next one asks.
 */
internal class PageEvents {
  private val events = ConcurrentHashMap.newKeySet<String>()

  fun listens(event: String) {
    events.add(event)
  }

  /** [registered]: Tauri knows a listener, of this page or of an earlier one. */
  fun reach(event: String, registered: Boolean): Boolean = registered && event in events

  fun pageGone() = events.clear()

  companion object {
    /** Has every block editor save its text now, as `flushActiveEdits` in `web/src/shell/draftFlush.ts`. */
    const val SAVE_TYPED_TEXT_SCRIPT =
      "window.dispatchEvent(new CustomEvent('brulion:flush-active-edit',{detail:{promises:[]}}))"
  }
}
