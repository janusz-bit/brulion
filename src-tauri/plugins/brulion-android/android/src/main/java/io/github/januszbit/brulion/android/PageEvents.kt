// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

import app.tauri.plugin.JSObject

/**
 * The plugin events the page on the screen listens to, one channel per listener. Tauri's own list
 * keeps the channels of a page that went with its window, so by it a shared text or a link would
 * be sent to nobody; an event nobody listens to waits until a page asks.
 */
internal class PageEvents {
  private val channels = HashMap<String, LinkedHashMap<Long, (JSObject) -> Unit>>()

  @Synchronized
  fun add(event: String, channelId: Long, send: (JSObject) -> Unit) {
    channels.getOrPut(event) { LinkedHashMap() }[channelId] = send
  }

  @Synchronized
  fun remove(event: String, channelId: Long) {
    channels[event]?.remove(channelId)
  }

  @Synchronized
  fun pageGone() = channels.clear()

  /** False when no listener took [payload]. */
  fun send(event: String, payload: JSObject): Boolean {
    val listeners = synchronized(this) { channels[event]?.values?.toList().orEmpty() }
    listeners.forEach { it(payload) }
    return listeners.isNotEmpty()
  }

  companion object {
    /**
     * Has the page save what is typed in it, give up the window and call `pageSaved()`
     * (`web/src/shell/androidRetire.ts`). False when there is nothing to wait for: the page has not
     * come that far.
     */
    const val RETIRE_SCRIPT =
      "(function(){var retire=window.__BRULION_RETIRE_PAGE__;if(typeof retire!=='function')return false;" +
        "retire();return true;})()"
  }
}
