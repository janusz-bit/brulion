package io.github.januszbit.brulion.mobile

import org.json.JSONObject
import java.io.File
import java.nio.file.Files
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

class BrulionMobileEncryptedNotePersistenceTest {

    private fun findPlaintextLeaks(root: File, markers: List<String>): List<String> {
        val leaks = mutableListOf<String>()
        root.walkTopDown()
            .filter { it.isFile }
            .forEach { file ->
                val text = file.readBytes().toString(Charsets.UTF_8)
                val hit = markers.firstOrNull { text.contains(it) }
                if (hit != null) {
                    leaks.add("${file.relativeTo(root).invariantSeparatorsPath} (contains '$hit')")
                }
            }
        return leaks.sorted()
    }

    private fun findDuplicateMarkdownFiles(root: File): List<String> =
        root.walkTopDown()
            .filter { it.isFile && it.name.endsWith(" 2.md") }
            .map { it.relativeTo(root).invariantSeparatorsPath }
            .sorted()
            .toList()

    @Test
    fun openDiskUnlockedMdencEditSaveReopenAndLockedFailClosed() {
        val tempRoot = Files.createTempDirectory("brulion-mdenc-persist-").toFile()
        val configDir = File(tempRoot, "config").apply { mkdirs() }
        val dataDir = File(tempRoot, "data").apply { mkdirs() }
        val vaultDir = File(tempRoot, "vault").apply { mkdirs() }

        val plainPath = "Notes/Tajne_Żółć.md"
        val encPath = "Notes/Tajne_Żółć.mdenc"
        val password = "haslo-tajne-zolc-2026"
        val initialContent = "# Tajne_Żółć\n\n- Początkowa tajna treść: zażółć gęślą jaźń\n"
        val editedLine = "- Zaktualizowana treść: ąćęłńóśźż"
        val forbiddenWhileLockedLine = "- NIGDY_NIE_ZAPISUJ_ZABLOKOWANEJ: ąćęłńóśźż"

        val plaintextMarkers = listOf(
            "Początkowa",
            "gęślą",
            "Zaktualizowana",
            "ąćęłńóśźż",
            "NIGDY_NIE_ZAPISUJ_ZABLOKOWANEJ",
        )

        try {
            JniBrulionEngine.openDisk(
                configDir = configDir.absolutePath,
                dataDir = dataDir.absolutePath,
                vaultDir = vaultDir.absolutePath,
            ).use { engine ->
                engine.seedSampleNotebook()
                assertNotNull(engine.createPage(plainPath, initialContent), "createPage($plainPath) failed")

                val ctrl = BrulionMobileController(engine, initialLocale = MobileLocale.Pl)
                ctrl.openPage(plainPath)
                assertEquals(plainPath, ctrl.state.activePage?.path)
                assertFalse(ctrl.state.activeNoteEncrypted)

                // Encrypt active Polish note into .mdenc
                val encRep = ctrl.encryptActiveNote(password = password, hint = "Owoce")
                assertTrue(encRep.ok, "encryptActiveNote failed: $encRep")
                val encObj = JSONObject(encRep.json)
                assertTrue(encObj.optBoolean("ok", false), "encryptActiveNote returned ok=false: $encRep")
                assertEquals(encPath, encObj.optString("pageId"))
                assertEquals(encPath, ctrl.state.activePage?.path)
                assertTrue(ctrl.state.activeNoteEncrypted)
                assertTrue(ctrl.state.activeNoteUnlocked)

                // Page list must immediately reflect .mdenc rename without plaintext duplicate
                assertTrue(
                    ctrl.state.pages.any { it.path == encPath },
                    "Expected $encPath in controller pages after encryptActiveNote, got: ${ctrl.state.pages.map { it.path }}",
                )
                assertFalse(
                    ctrl.state.pages.any { it.path == plainPath },
                    "Plaintext $plainPath must not remain in controller pages after encryption",
                )

                // Opening the renamed .mdenc note immediately must succeed and stay unlocked
                ctrl.openPage(encPath)
                assertEquals(encPath, ctrl.state.activePage?.path)
                assertTrue(ctrl.state.activeNoteEncrypted)
                assertTrue(ctrl.state.activeNoteUnlocked, "Just-encrypted .mdenc must stay unlocked on openPage")
                assertTrue(
                    ctrl.state.editorLines.any { it.contains("Początkowa") },
                    "Expected decrypted initial Polish content on openPage, got: ${ctrl.state.editorLines}",
                )

                // Edit unlocked .mdenc and verify unsaved-changes guard resolves cleanly on save
                ctrl.editActiveBlock(editedLine)
                assertTrue(encPath in ctrl.state.dirtyPaths, "Editing unlocked .mdenc should mark it dirty")
                ctrl.navigate(MobileDestination.Journal)
                assertNotNull(ctrl.state.pendingLeave, "Leaving dirty unlocked .mdenc should prompt unsaved modal")
                ctrl.confirmSaveAndLeave()
                assertNull(
                    ctrl.state.pendingLeave,
                    "Saving unlocked .mdenc must not trap user in unsaved-changes modal",
                )
                assertFalse(
                    encPath in ctrl.state.dirtyPaths,
                    "dirtyPaths must be empty for $encPath after confirmSaveAndLeave()",
                )
                assertEquals(MobileDestination.Journal, ctrl.state.destination)

                // Reopen the still-unlocked .mdenc, edit again, and call saveCurrentPage() directly
                ctrl.openPage(encPath)
                assertTrue(ctrl.state.activeNoteUnlocked)
                ctrl.editActiveBlock(editedLine)
                assertTrue(ctrl.saveCurrentPage(), "saveCurrentPage() failed for unlocked .mdenc: ${ctrl.state.statusMessage}")
                assertTrue(
                    ctrl.state.dirtyPaths.isEmpty(),
                    "dirtyPaths must be empty after saving unlocked .mdenc, got: ${ctrl.state.dirtyPaths}",
                )
                assertNull(ctrl.state.pendingLeave)

                // Zero plaintext leaks anywhere under vaultDir
                assertEquals(
                    emptyList(),
                    findDuplicateMarkdownFiles(vaultDir),
                    "No '* 2.md' duplicates allowed",
                )
                assertEquals(
                    emptyList(),
                    findPlaintextLeaks(vaultDir, plaintextMarkers),
                    "Plaintext leaked under vaultDir after saving unlocked .mdenc",
                )

                // Lock note and verify saving a locked .mdenc fails closed with zero plaintext written
                val lockRep = ctrl.lockActiveNote(encPath)
                assertTrue(lockRep.ok, "lockActiveNote failed: $lockRep")
                assertFalse(ctrl.state.activeNoteUnlocked)
                assertTrue(ctrl.state.editorLines.isEmpty(), "Locked note must not retain plaintext editor lines")
                assertEquals("", ctrl.state.activePage?.content.orEmpty(), "Locked note must not retain plaintext content")

                assertFalse(
                    ctrl.saveCurrentPage(),
                    "saveCurrentPage() on a locked .mdenc note must fail closed and return false",
                )
                assertNull(
                    engine.writePage(encPath, "# Tajne_Żółć\n\n$forbiddenWhileLockedLine\n"),
                    "Direct engine.writePage() on a locked .mdenc note must fail closed and return null",
                )
                assertEquals(
                    emptyList(),
                    findPlaintextLeaks(vaultDir, plaintextMarkers),
                    "Failed save on locked .mdenc must write zero plaintext anywhere under vaultDir",
                )
            }

            // Cold restart: reopen exact same vaultDir
            JniBrulionEngine.openDisk(
                configDir = configDir.absolutePath,
                dataDir = dataDir.absolutePath,
                vaultDir = vaultDir.absolutePath,
            ).use { reopened ->
                val pagesAfterRestart = reopened.listPages()
                val encMatches = pagesAfterRestart.filter { it.path == encPath }
                assertEquals(
                    1,
                    encMatches.size,
                    "Expected exactly one $encPath entry in listPages() after restart, got: ${pagesAfterRestart.map { it.path }}",
                )
                assertTrue(encMatches.first().encrypted, "Expected encrypted=true on $encPath metadata")
                val lockedDetail = reopened.readPage(encPath)
                assertNotNull(lockedDetail, "readPage($encPath) must return locked metadata stub, not null")
                assertTrue(lockedDetail.encrypted)
                assertFalse(lockedDetail.unlocked)
                assertEquals("", lockedDetail.content, "Locked readPage() must never leak ciphertext or plaintext")
                assertFalse(
                    pagesAfterRestart.any { it.path == plainPath },
                    "Plaintext $plainPath must not reappear after restart",
                )

                // Opening after restart shows locked state with zero plaintext
                val ctrl2 = BrulionMobileController(reopened, initialLocale = MobileLocale.Pl)
                assertTrue(ctrl2.state.pages.any { it.path == encPath })
                ctrl2.openPage(encPath)
                assertEquals(encPath, ctrl2.state.activePage?.path)
                assertTrue(ctrl2.state.activeNoteEncrypted)
                assertFalse(ctrl2.state.activeNoteUnlocked, "Reopened .mdenc must start locked")
                assertTrue(ctrl2.state.editorLines.isEmpty(), "Locked .mdenc after restart must not show plaintext or placeholder bullets")
                assertEquals("", ctrl2.state.activePage?.content.orEmpty())

                // Saving while locked after restart fails closed
                assertFalse(ctrl2.saveCurrentPage(), "saveCurrentPage() must fail closed while locked after restart")

                // Wrong password fails closed
                val badUnlock = ctrl2.unlockActiveNote(password = "zle-haslo", pageId = encPath)
                assertFalse(
                    badUnlock.ok && JSONObject(badUnlock.json).optBoolean("ok", false),
                    "Wrong password must fail to unlock $encPath",
                )
                assertFalse(ctrl2.state.activeNoteUnlocked)
                assertTrue(ctrl2.state.editorLines.isEmpty())

                // Correct password unlocks and reveals the persisted Polish edit
                val goodUnlock = ctrl2.unlockActiveNote(password = password, pageId = encPath)
                assertTrue(
                    goodUnlock.ok && JSONObject(goodUnlock.json).optBoolean("ok", false),
                    "Correct password failed to unlock $encPath: $goodUnlock",
                )
                assertTrue(ctrl2.state.activeNoteUnlocked)
                assertTrue(
                    ctrl2.state.editorLines.any { it.contains("Zaktualizowana treść: ąćęłńóśźż") },
                    "Edited Polish text did not persist across restart: ${ctrl2.state.editorLines}",
                )
                assertTrue(
                    ctrl2.state.activePage?.content.orEmpty().contains("Zaktualizowana treść: ąćęłńóśźż"),
                    "activePage.content missing persisted Polish edit after unlock",
                )

                // Zero plaintext leaks anywhere on disk
                assertEquals(emptyList(), findPlaintextLeaks(vaultDir, plaintextMarkers))
                assertEquals(emptyList(), findDuplicateMarkdownFiles(vaultDir))

                // App Lock fail-closed check on listPages(): must not leak encrypted note titles or wipe plaintext pages
                val cfgPin = ctrl2.configureAppLock(newPassphrase = "4829", hint = "Rok")
                assertTrue(cfgPin.ok, "lock.configure failed: $cfgPin")
                val lockApp = ctrl2.lockAppNow()
                assertTrue(lockApp.ok && ctrl2.state.appLocked, "lock.lock failed: $lockApp")

                val pagesWhileLocked = reopened.listPages()
                assertTrue(
                    pagesWhileLocked.isNotEmpty(),
                    "listPages() while App Lock is active must not silently wipe plaintext pages",
                )
                assertFalse(
                    pagesWhileLocked.any { it.path.endsWith(".mdenc", ignoreCase = true) || it.title.contains("Tajne_Żółć") },
                    "listPages() while App Lock is active must not leak encrypted note titles: ${pagesWhileLocked.map { it.path }}",
                )

                val unlockedApp = ctrl2.unlockAppWithPin("4829")
                assertTrue(unlockedApp.ok && !ctrl2.state.appLocked, "lock.unlock failed: $unlockedApp")
                assertTrue(
                    reopened.listPages().any { it.path == encPath },
                    "listPages() after unlocking App Lock must restore $encPath",
                )
            }
        } finally {
            tempRoot.deleteRecursively()
        }
    }
}
