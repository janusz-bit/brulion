// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/**
 * Checking a task off in the Tasks widget. Lines are 0-based from the snapshot to
 * `widgets_bridge.rs`, which finds the tasks of [DoneQueue] by line and text.
 */
class WidgetTaskCheckOffTest {
  private val path = "Notatki/Żółw.md"
  private val day = YmdDate(2026, 12, 10)

  private fun task(line: Int, text: String) =
    JSONObject()
      .put("key", "$path:$line")
      .put("text", text)
      .put("status", "todo")
      .put("path", path)
      .put("line", line)
      .put("due", "2026-12-10")
      .put("section", "today")

  private fun snapshot() =
    WidgetSnapshot.parse(
      JSONObject()
        .put("version", 1)
        .put("today", day.toString())
        .put("tasks", JSONArray().put(task(0, "Pierwsze zadanie ąę")).put(task(1, "Drugie zadanie żółw")))
        .toString()
    )

  @Test
  fun queuedKeyNamesTheTappedTaskByItsSnapshotLine() {
    val second = snapshot().tasks[1]
    val request = DoneRequest.ofWidgetTask(second.path, second.line, second.text, day, "/vault")
    val queued = DoneQueue.parse(DoneQueue.appended(null, request)).single()

    assertEquals("Notatki/Żółw.md:1", queued.key)
    // What the plugin's takeWidgetInbox sends to Rust.
    val sent = queued.toDoneItem()
    assertEquals(queued.key, "${sent.getString("path")}:${sent.getInt("line")}")
    assertEquals("Drugie zadanie żółw", sent.getString("title"))
    assertEquals("/vault", queued.vault)
    assertEquals("Drugie zadanie żółw", queued.title)
  }

  @Test
  fun checkedOffTaskLeavesTheSnapshotAndTheSectionCount() {
    val after = snapshot().withoutTask(path, 1)

    assertEquals(listOf("Pierwsze zadanie ąę"), after.tasks.map { it.text })
    val rows = taskRows(after, day, false) { it }
    assertEquals("today · 1", (rows.first() as WidgetRow.Header).text)
    assertEquals(2, rows.size)
  }

  @Test
  fun quickAddReportsTheSameZeroBasedLine() {
    val dir = File(System.getProperty("java.io.tmpdir"), "brulion-check-off-${System.nanoTime()}")
    dir.mkdirs()
    try {
      File(dir, "Żółw.md").writeText("- [ ] Pierwsze zadanie ąę\n")
      val result = JournalAppend.appendToFile(dir, "Żółw.md", "", "- [ ] Drugie zadanie żółw")
      assertTrue(result.ok)
      assertEquals(1, result.line)
    } finally {
      dir.deleteRecursively()
    }
  }
}
