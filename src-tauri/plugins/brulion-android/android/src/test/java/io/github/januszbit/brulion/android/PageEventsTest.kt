// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

class PageEventsTest {
  @Test
  fun anEventAfterTheWindowWasMadeAnewWaitsForTheNewPage() {
    val events = PageEvents()
    events.listens("share-received")
    assertTrue(events.reach("share-received", registered = true))

    events.pageGone()
    // Tauri still holds the old page's listener.
    assertFalse(events.reach("share-received", registered = true))

    events.listens("share-received")
    assertTrue(events.reach("share-received", registered = true))
  }

  @Test
  fun anEventReachesOnlyAListenerThatIsStillThere() {
    val events = PageEvents()
    assertFalse(events.reach("agent-stop", registered = true))
    events.listens("agent-stop")
    assertFalse("the page removed its listener", events.reach("agent-stop", registered = false))
    assertFalse(events.reach("share-received", registered = true))
  }

  @Test
  fun theOldPageIsToldToSaveByTheEventItsEditorsListenTo() {
    val repo = generateSequence(File("").absoluteFile) { it.parentFile }.first { File(it, "web/src").isDirectory }
    val source = File(repo, "web/src/shell/draftFlush.ts").readText()
    val name = Regex("FLUSH_ACTIVE_EDIT_EVENT = '([^']+)'").find(source)!!.groupValues[1]
    val sent = Regex("new CustomEvent\\('([^']+)'").find(PageEvents.SAVE_TYPED_TEXT_SCRIPT)!!.groupValues[1]
    assertEquals(name, sent)
  }
}
