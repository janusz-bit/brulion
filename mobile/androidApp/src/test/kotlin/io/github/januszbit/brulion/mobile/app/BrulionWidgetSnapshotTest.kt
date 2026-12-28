package io.github.januszbit.brulion.mobile.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class BrulionWidgetSnapshotTest {

    private val sampleNotes = listOf(
        WidgetNoteItem(path = "Notes/Łódź.md", title = "Notatka z Łodzi", snippet = "zażółć gęślą jaźń", favorite = true),
        WidgetNoteItem(path = "Notes/Secret.mdenc", title = "Tajny sejf", snippet = "NEVER_SHOW_MDENC_BODY", favorite = false),
    )

    private val sampleTasks = listOf(
        WidgetTaskItem(id = "t1", path = "journals/2026-12-27.md", pageTitle = "Dziennik", text = "Zapłacić rachunek", due = "2026-12-25", overdue = true, done = false),
        WidgetTaskItem(id = "t2", path = "Notes/Plan.md", pageTitle = "Plan", text = "Przegląd E2EE", due = "2026-12-28", overdue = false, done = false),
        WidgetTaskItem(id = "t3", path = "Notes/Plan.md", pageTitle = "Plan", text = "Ukończone", due = "2026-12-20", overdue = false, done = true),
    )

    @Test
    fun unlockedSnapshotPrioritizesOverdueTasksAndRedactsMdencSnippets() {
        val snap = BrulionWidgetSnapshot.build(
            notes = sampleNotes,
            tasks = sampleTasks,
            generatedAtIso = "2026-12-27T18:00:00Z",
            appLocked = false,
        )

        assertFalse(snap.locked)
        assertFalse(snap.redacted)
        assertEquals(2, snap.noteCount)
        assertEquals(2, snap.openTaskCount)
        assertEquals(1, snap.overdueTaskCount)
        assertEquals("t1", snap.tasks.first().id)
        assertEquals("Notatka z Łodzi", snap.notes[0].title)
        assertEquals("zażółć gęślą jaźń", snap.notes[0].snippet)
        assertEquals("", snap.notes[1].snippet)
    }

    @Test
    fun lockedSnapshotStrictlyRedactsAllTitlesPathsTextsAndCounts() {
        val snap = BrulionWidgetSnapshot.build(
            notes = sampleNotes,
            tasks = sampleTasks,
            generatedAtIso = "2026-12-27T18:00:00Z",
            appLocked = true,
        )

        assertTrue(snap.locked)
        assertTrue(snap.redacted)
        assertEquals(0, snap.noteCount)
        assertEquals(0, snap.openTaskCount)
        assertEquals(0, snap.overdueTaskCount)

        val json = snap.toJson().toString()
        assertFalse("Locked widget leaked note title!", json.contains("Notatka z Łodzi"))
        assertFalse("Locked widget leaked snippet!", json.contains("zażółć"))
        assertFalse("Locked widget leaked mdenc title!", json.contains("Tajny sejf"))
        assertFalse("Locked widget leaked task text!", json.contains("Zapłacić rachunek"))
        assertFalse("Locked widget leaked file path!", json.contains("journals/2026-12-27.md"))

        assertTrue(snap.notes.all { it.title == "Locked" && it.path == "" && it.snippet == "" })
        assertTrue(snap.tasks.all { it.text == "Locked" && it.pageTitle == "Locked" && it.path == "" && !it.overdue })
        assertTrue(snap.toJson().getJSONArray("notes").getJSONObject(0).getBoolean("redacted"))
        assertTrue(snap.toJson().getJSONArray("tasks").getJSONObject(0).getBoolean("redacted"))
    }
}
