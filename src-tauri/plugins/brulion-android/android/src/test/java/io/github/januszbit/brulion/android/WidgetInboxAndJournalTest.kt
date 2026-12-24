// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

class WidgetInboxAndJournalTest {
  @Test
  fun widgetInboxDeduplicatesAndSplitsByVault() {
    val a1 = WidgetAction("id-1", WidgetAction.KIND_TASK, "Task A", vault = "v1")
    val a2 = WidgetAction("id-2", WidgetAction.KIND_NOTE, "Note B", vault = "v2")
    val a1Updated = a1.copy(text = "Task A updated")
    val raw = WidgetInbox.appendedAll(null, listOf(a1, a2, a1Updated))
    val (forV1, rest) = WidgetInbox.split(raw, "v1")
    assertEquals(1, forV1.size)
    assertEquals("Task A updated", forV1[0].text)
    assertEquals(1, rest.size)
    assertEquals("v2", rest[0].vault)
  }

  @Test
  fun doneQueueReplacesDuplicateOccurrence() {
    val d1 = DoneRequest("k1", "2026-10-14T09:00", "a.md", 3, "Call", "2026-10-14", "v1")
    val d2 = d1.copy(title = "Call updated")
    val raw = DoneQueue.appended(DoneQueue.appended(null, d1), d2)
    val parsed = DoneQueue.parse(raw)
    assertEquals(1, parsed.size)
    assertEquals("Call updated", parsed[0].title)
  }

  @Test
  fun journalAppendFormatsTasksAndAppendsAtomically() {
    val task = WidgetAction("1", WidgetAction.KIND_TASK, "- [ ] Buy apples", date = "2026-10-14", time = "09:30", alarm = true)
    assertEquals("- [ ] Buy apples ⏰! 2026-10-14 09:30", JournalAppend.actionBlock(task))

    val note = WidgetAction("2", WidgetAction.KIND_NOTE, "First line\nSecond line")
    assertEquals("- First line\n  Second line", JournalAppend.actionBlock(note))

    val tmp = File(System.getProperty("java.io.tmpdir"), "brulion-journal-test-${System.nanoTime()}")
    tmp.mkdirs()
    try {
      assertNull(JournalAppend.resolveInside(tmp, "../escape.md"))
      val res = JournalAppend.appendToFile(tmp, "daily/2026-10-14.md", "# 2026-10-14\n\n-\n", "- [ ] Buy apples")
      assertTrue(res.ok)
      assertNotNull(res.file)
      assertEquals("# 2026-10-14\n\n- [ ] Buy apples\n", res.file!!.readText())
      assertFalse(JournalAppend.appendToFile(tmp, "bad.txt", "", "- note").ok)
    } finally {
      tmp.deleteRecursively()
    }
  }

  /** The entry is then queued ([QuickAdd.add]) for the app, which has the key once it is unlocked. */
  @Test
  fun anEncryptedDayIsLeftToTheApp() {
    val tmp = File(System.getProperty("java.io.tmpdir"), "brulion-encrypted-day-${System.nanoTime()}")
    val days = File(tmp, "journals")
    days.mkdirs()
    try {
      for (extension in listOf(".mdenc", ".encrypted")) {
        val encrypted = File(days, "2026-12-24$extension")
        encrypted.writeText("{}")
        // As the snapshot names the day, and as one made before the day was encrypted does.
        for (path in listOf("journals/2026-12-24$extension", "journals/2026-12-24.md")) {
          assertFalse(path, JournalAppend.appendToFile(tmp, path, "# Dzień\n", "- tajne").ok)
          assertEquals(listOf(encrypted.name), days.list()!!.toList())
          assertEquals("{}", encrypted.readText())
        }
        encrypted.delete()
      }
      // A day with both files is its plain one, as in the app.
      File(days, "2026-12-24.mdenc").writeText("{}")
      File(days, "2026-12-24.md").writeText("- jawne\n")
      assertTrue(JournalAppend.appendToFile(tmp, "journals/2026-12-24.md", "", "- dopisane").ok)
      assertEquals("- jawne\n- dopisane\n", File(days, "2026-12-24.md").readText())
    } finally {
      tmp.deleteRecursively()
    }
  }
}
