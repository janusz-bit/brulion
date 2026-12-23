// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

import app.tauri.plugin.JSObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PageEventsTest {
  private val events = PageEvents()
  private val got = mutableListOf<String>()

  private fun listen(event: String, channel: Long) =
    events.add(event, channel) { got.add("$channel:${it.getString("uri")}") }

  private fun send(event: String, uri: String) = events.send(event, JSObject().apply { put("uri", uri) })

  @Test
  fun anEventWaitsForTheNewPageOnceTheWindowIsMadeAnew() {
    listen("automation-uri", 1)
    assertTrue(send("automation-uri", "brulion://dziś"))
    events.pageGone()
    assertFalse(send("automation-uri", "brulion://jutro"))
    listen("automation-uri", 2)
    assertTrue(send("automation-uri", "brulion://jutro"))
    assertEquals(listOf("1:brulion://dziś", "2:brulion://jutro"), got)
  }

  @Test
  fun aLockedPageThatStoppedListeningGetsNothingAlsoInItsSecondWindow() {
    listen("automation-uri", 1)
    events.pageGone()
    listen("automation-uri", 2)
    // The app is locked: the page removes its listener, by the id of its channel.
    events.remove("automation-uri", 2)
    assertFalse(send("automation-uri", "brulion://zażółć"))
    assertTrue(got.isEmpty())
  }

  @Test
  fun removingOneListenerLeavesTheOthers() {
    listen("share-received", 1)
    listen("share-received", 2)
    listen("agent-stop", 1)
    events.remove("share-received", 1)
    events.remove("share-received", 7)
    events.remove("widget-inbox-updated", 1)
    assertTrue(send("share-received", "a"))
    assertTrue(send("agent-stop", "b"))
    assertEquals(listOf("2:a", "1:b"), got)
  }
}
