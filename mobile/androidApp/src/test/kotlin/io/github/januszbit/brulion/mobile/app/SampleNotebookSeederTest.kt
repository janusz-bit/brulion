package io.github.januszbit.brulion.mobile.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File
import java.nio.file.Files

class SampleNotebookSeederTest {

    @Rule
    @JvmField
    val tempFolder = TemporaryFolder()

    private class FakeSampleSeedFlagStore(
        initialSeeded: Boolean = false,
    ) : SampleSeedFlagStore {
        var seeded: Boolean = initialSeeded
        override fun isSampleNotebookSeeded(): Boolean = seeded
        override fun markSampleNotebookSeeded() {
            seeded = true
        }
    }

    @Test
    fun seedsOnceOnFreshEmptyInstallAndPersistsFlag() {
        val store = FakeSampleSeedFlagStore(initialSeeded = false)
        var seedCount = 0
        val outcome = SampleNotebookSeeder.seedOnceIfFreshInstall(
            store = store,
            hasExistingNotes = { false },
            seedSampleNotebook = { seedCount++ },
        )
        assertEquals(SampleSeedOutcome.SEEDED, outcome)
        assertEquals(1, seedCount)
        assertTrue(store.isSampleNotebookSeeded())
    }

    @Test
    fun deletingAllNotesAndRestartingDoesNotReSeed() {
        val store = FakeSampleSeedFlagStore(initialSeeded = false)
        var seedCount = 0
        var noteCount = 0

        val first = SampleNotebookSeeder.seedOnceIfFreshInstall(
            store = store,
            hasExistingNotes = { noteCount > 0 },
            seedSampleNotebook = {
                seedCount++
                noteCount = 5
            },
        )
        assertEquals(SampleSeedOutcome.SEEDED, first)
        assertEquals(1, seedCount)
        assertTrue(store.isSampleNotebookSeeded())

        // User intentionally deletes all notes and restarts twice.
        noteCount = 0
        val second = SampleNotebookSeeder.seedOnceIfFreshInstall(
            store = store,
            hasExistingNotes = { noteCount > 0 },
            seedSampleNotebook = {
                seedCount++
                noteCount = 5
            },
        )
        val third = SampleNotebookSeeder.seedOnceIfFreshInstall(
            store = store,
            hasExistingNotes = { noteCount > 0 },
            seedSampleNotebook = {
                seedCount++
                noteCount = 5
            },
        )
        assertEquals(SampleSeedOutcome.SKIPPED_ALREADY_SEEDED, second)
        assertEquals(SampleSeedOutcome.SKIPPED_ALREADY_SEEDED, third)
        assertEquals(1, seedCount)
        assertEquals(0, noteCount)
    }

    @Test
    fun existingNonEmptyVaultSkipsSeedAndMarksFlagForFutureEmptyRestarts() {
        val store = FakeSampleSeedFlagStore(initialSeeded = false)
        var seedCount = 0
        var hasNotes = true

        val first = SampleNotebookSeeder.seedOnceIfFreshInstall(
            store = store,
            hasExistingNotes = { hasNotes },
            seedSampleNotebook = { seedCount++ },
        )
        assertEquals(SampleSeedOutcome.SKIPPED_EXISTING_NOTES, first)
        assertEquals(0, seedCount)
        assertTrue(store.isSampleNotebookSeeded())

        // User later deletes all notes (including Notatka Łódź.md) and restarts.
        hasNotes = false
        val second = SampleNotebookSeeder.seedOnceIfFreshInstall(
            store = store,
            hasExistingNotes = { hasNotes },
            seedSampleNotebook = { seedCount++ },
        )
        assertEquals(SampleSeedOutcome.SKIPPED_ALREADY_SEEDED, second)
        assertEquals(0, seedCount)
    }

    @Test
    fun failedSeedDoesNotMarkFlagSoNextLaunchCanRetry() {
        val store = FakeSampleSeedFlagStore(initialSeeded = false)
        var threw = false
        try {
            SampleNotebookSeeder.seedOnceIfFreshInstall(
                store = store,
                hasExistingNotes = { false },
                seedSampleNotebook = { throw RuntimeException("Disk full") },
            )
        } catch (ex: RuntimeException) {
            threw = ex.message == "Disk full"
        }
        assertTrue("Expected RuntimeException(\"Disk full\") to propagate", threw)
        assertFalse("Flag must remain false when seeding fails", store.isSampleNotebookSeeded())
    }

    @Test
    fun vaultDirectoryHasNotesDetectsMdAndMdencWithPolishNamesAndIgnoresMetadataDirsAndSymlinks() {
        val vaultDir = tempFolder.newFolder("vault")
        val outsideDir = tempFolder.newFolder("outside")
        val outsideNote = File(outsideDir, "Outside.md").apply { writeText("# Outside\n") }

        File(vaultDir, ".brulion").mkdirs()
        File(vaultDir, ".brulion/config.json").writeText("{}")
        File(vaultDir, ".git").mkdirs()
        File(vaultDir, ".git/HEAD").writeText("ref: refs/heads/main\n")
        assertFalse(SampleNotebookSeeder.vaultDirectoryHasNotes(vaultDir))

        val polishMd = File(vaultDir, "Notatki/Zażółć.md").apply {
            parentFile?.mkdirs()
            writeText("# Zażółć\n")
        }
        assertTrue(SampleNotebookSeeder.vaultDirectoryHasNotes(vaultDir))
        assertTrue(polishMd.delete())

        val polishMdenc = File(vaultDir, "Tajne/Sekret Łódź.mdenc").apply {
            parentFile?.mkdirs()
            writeText("ciphertext")
        }
        assertTrue(SampleNotebookSeeder.vaultDirectoryHasNotes(vaultDir))
        assertTrue(polishMdenc.delete())

        Files.createSymbolicLink(vaultDir.toPath().resolve("Link.md"), outsideNote.toPath())
        assertFalse(SampleNotebookSeeder.vaultDirectoryHasNotes(vaultDir))
    }
}
