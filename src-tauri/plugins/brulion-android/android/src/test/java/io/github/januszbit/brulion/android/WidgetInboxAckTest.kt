// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

import org.json.JSONArray
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Test

/**
 * The queues keep an entry until the app acknowledges it by the id it read it under
 * (`takeWidgetInbox` -> `widgets.applyInbox` -> `ackWidgetInbox`).
 */
class WidgetInboxAckTest {
  private val home = "/storage/emulated/0/Dom ąę"
  private val work = "/storage/emulated/0/Praca"
  private val day = YmdDate(2026, 12, 10)

  private val cheese = WidgetAction("1", WidgetAction.KIND_TASK, "Kupić żółty ser ąę", vault = home)
  private val call = WidgetAction("2", WidgetAction.KIND_NOTE, "Zadzwonić do Łucji", vault = home)
  private val report = WidgetAction("3", WidgetAction.KIND_TASK, "Raport", vault = work)

  private fun queued(vararg actions: WidgetAction) = WidgetInbox.appendedAll(null, actions.toList())

  private fun done(line: Int, title: String, vault: String = home) =
    DoneRequest.ofWidgetTask("Notatki/Żółw.md", line, title, day, vault)

  private fun queuedDone(vararg requests: DoneRequest) =
    requests.fold("[]") { raw, request -> DoneQueue.appended(raw, request) }

  @Test
  fun onlyAcknowledgedActionsLeaveTheQueue() {
    val raw = queued(cheese, call, report)
    val sent = JSONArray(WidgetInbox.payload(WidgetInbox.split(raw, home).first))
    assertEquals(2, sent.length())
    assertEquals("Kupić żółty ser ąę", sent.getJSONObject(0).getString("text"))

    val applied = setOf(sent.getJSONObject(0).getString("id"))
    val left = WidgetInbox.without(raw, applied)

    assertEquals(listOf(call, report), left)
    // What is left is read again under the same id, and acknowledging twice removes nothing more.
    assertEquals(
      sent.getJSONObject(1).getString("id"),
      JSONArray(WidgetInbox.payload(listOf(left[0]))).getJSONObject(0).getString("id")
    )
    assertEquals(left, WidgetInbox.without(queued(call, report), applied))
  }

  @Test
  fun anEntryReplacedSinceItWasReadIsNotAcknowledged() {
    // Tasker sends its own "id", the same one each time.
    val read = setOf(cheese.entryId)
    val newer = cheese.copy(text = "Kupić biały ser")
    val raw = WidgetInbox.appended(queued(cheese), newer)

    assertEquals(listOf(newer), WidgetInbox.without(raw, read))

    val tapped = setOf(done(1, "Oddać książki").entryId)
    val moved = done(1, "Śledzie")
    assertEquals(
      listOf(moved),
      DoneQueue.without(DoneQueue.appended(queuedDone(done(1, "Oddać książki")), moved), tapped)
    )
  }

  @Test
  fun checkedOffTaskTravelsWithItsTitleAndStaysUntilAcknowledged() {
    val first = done(3, "Kupić żółty ser ąę")
    val second = done(5, "Zażółć gęślą jaźń")
    val raw = queuedDone(first, second)

    val item = DoneQueue.parse(raw).first().toDoneItem()
    assertEquals("Notatki/Żółw.md", item.getString("path"))
    assertEquals(3, item.getInt("line"))
    assertEquals("Kupić żółty ser ąę", item.getString("title"))

    assertEquals(listOf(second), DoneQueue.without(raw, setOf(item.getString("id"))))
    assertEquals(listOf(first, second), DoneQueue.without(raw, emptySet()))
  }

  @Test
  fun anotherNotebooksEntriesAreNeitherReadNorRemoved() {
    val mine = done(1, "Śledzie")
    // The same task line and text in the other notebook is another entry.
    val theirs = done(1, "Śledzie", work)
    assertNotEquals(mine.entryId, theirs.entryId)
    val raw = queuedDone(mine, theirs)

    val read = DoneQueue.split(raw, home).first
    assertEquals(listOf(mine), read)
    assertEquals(listOf(theirs), DoneQueue.without(raw, read.map { it.entryId }.toSet()))

    val actions = queued(cheese, report)
    val (forHome, rest) = WidgetInbox.split(actions, home)
    assertEquals(listOf(cheese), forHome)
    assertEquals(listOf(report), rest)
    assertEquals(listOf(report), WidgetInbox.without(actions, forHome.map { it.entryId }.toSet()))
  }
}
