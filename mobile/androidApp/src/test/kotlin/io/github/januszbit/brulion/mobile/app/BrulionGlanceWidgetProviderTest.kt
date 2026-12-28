package io.github.januszbit.brulion.mobile.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class BrulionGlanceWidgetProviderTest {

    @Test
    fun unlockedSnapshotDisplaysCountsAndTopOverdueTask() {
        val snapshot = BrulionWidgetSnapshot.build(
            notes = listOf(
                WidgetNoteItem(path = "Notes/Łódź.md", title = "Notatka z Łodzi", snippet = "zażółć gęślą jaźń"),
                WidgetNoteItem(path = "Notes/Secret.mdenc", title = "Sejf", snippet = "NEVER_SHOW_MDENC"),
            ),
            tasks = listOf(
                WidgetTaskItem(
                    id = "t1",
                    path = "journals/2026-12-27.md",
                    pageTitle = "Dziennik",
                    text = "Sprawdzić alarm",
                    due = "2026-12-25",
                    overdue = true,
                ),
            ),
            generatedAtIso = "2026-12-27T18:00:00Z",
            appLocked = false,
        )

        val display = BrulionGlanceWidgetProvider.resolveDisplayFromJson(
            rawJson = snapshot.toJson().toString(),
            persistedAppLocked = false,
        )
        assertFalse(display.redacted)
        assertEquals("Brulion", display.title)
        assertEquals("2 notes · 1 open", display.subtitle)
        assertEquals("Sprawdzić alarm", display.primaryLine)
        assertEquals("Overdue · 2026-12-25", display.secondaryLine)
    }

    @Test
    fun persistedAppLockForcesRedactedDisplayEvenForUnlockedJson() {
        val unlockedJson = BrulionWidgetSnapshot.build(
            notes = listOf(WidgetNoteItem(path = "Notes/Tajne.md", title = "Tajne Łódź", snippet = "Sekret")),
            tasks = listOf(WidgetTaskItem(id = "t1", path = "a.md", pageTitle = "A", text = "Hasło 9999", overdue = true)),
            generatedAtIso = "2026-12-27T18:00:00Z",
            appLocked = false,
        ).toJson().toString()

        val display = BrulionGlanceWidgetProvider.resolveDisplayFromJson(
            rawJson = unlockedJson,
            persistedAppLocked = true,
        )
        assertTrue(display.redacted)
        assertEquals("Locked", display.subtitle)
        assertEquals("Locked", display.primaryLine)
        assertEquals("", display.secondaryLine)
    }

    @Test
    fun corruptJsonFailsClosedToLockedRedactedDisplay() {
        val display = BrulionGlanceWidgetProvider.resolveDisplayFromJson(
            rawJson = "{not-valid-json",
            persistedAppLocked = false,
        )
        assertTrue(display.redacted)
        assertEquals("Locked", display.subtitle)
        assertEquals("Locked", display.primaryLine)
        assertEquals("", display.secondaryLine)
    }

    @Test
    fun lockedJsonFlagRedactsEvenWhenPersistedFlagIsFalse() {
        val lockedJson = BrulionWidgetSnapshot.build(
            notes = listOf(WidgetNoteItem(path = "Notes/Tajne.md", title = "Tajne Łódź", snippet = "Sekret")),
            tasks = listOf(WidgetTaskItem(id = "t1", path = "a.md", pageTitle = "A", text = "Hasło 9999")),
            generatedAtIso = "2026-12-27T18:00:00Z",
            appLocked = true,
        ).toJson().toString()

        val display = BrulionGlanceWidgetProvider.resolveDisplayFromJson(
            rawJson = lockedJson,
            persistedAppLocked = false,
        )
        assertTrue(display.redacted)
        assertEquals("Locked", display.primaryLine)
        assertEquals("", display.secondaryLine)
    }
}
