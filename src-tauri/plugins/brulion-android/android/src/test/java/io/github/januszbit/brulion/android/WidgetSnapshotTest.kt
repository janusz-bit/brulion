// Brulion — offline-first Markdown notes. SPDX-License-Identifier: AGPL-3.0-or-later

package io.github.januszbit.brulion.android

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class WidgetSnapshotTest {
  @Test
  fun parsesValidSnapshotAndRefilesAcrossDays() {
    val raw = JSONObject()
      .put("version", 1)
      .put("built", "2026-10-14T08:00:00Z")
      .put("today", "2026-10-14")
      .put("weekStart", 1)
      .put("locale", "pl")
      .put("vault", JSONObject().put("id", "v1").put("name", "Notatki").put("root", "/vault"))
      .put(
        "tasks",
        JSONArray().put(
          JSONObject()
            .put("key", "daily/2026-10-14.md:2")
            .put("text", "Buy milk")
            .put("status", "todo")
            .put("path", "daily/2026-10-14.md")
            .put("line", 2)
            .put("due", "2026-10-14")
            .put("section", "today")
        )
      )
      .toString()

    val snap = WidgetSnapshot.parse(raw)
    assertTrue(snap.hasVault)
    assertFalse(snap.locked)
    assertEquals("pl", snap.locale)
    assertEquals(1, snap.tasksOn(YmdDate(2026, 10, 14), listOf(TaskSections.TODAY)).size)
    // Next day, the same task refiles automatically into OVERDUE.
    assertEquals(1, snap.tasksOn(YmdDate(2026, 10, 15), listOf(TaskSections.OVERDUE)).size)
  }

  @Test
  fun monthGridAlwaysHas42DaysAlignedToWeekStart() {
    val grid = WidgetSnapshot.monthGrid(2026, 10, 1)
    assertEquals(42, grid.size)
    assertEquals(1, grid.first().dayOfWeek)
    assertEquals(7, grid.last().dayOfWeek)
  }

  @Test
  fun ymdDateValidatesCalendarBounds() {
    assertNotNull(YmdDate.parse("2024-02-29"))
    assertNull(YmdDate.parse("2026-02-29"))
    assertNull(YmdDate.parse("2026-13-01"))
    assertEquals("2026-10-15", YmdDate(2026, 10, 14).plusDays(1).toString())
  }
}
