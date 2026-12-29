package io.github.januszbit.brulion.mobile

import org.json.JSONObject
import java.io.File
import java.nio.file.Files
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertTrue

class BrulionMobileOpenDiskEncryptionTest {

    private val secretMarkers = listOf(
        "Tajne hasło",
        "żółć",
        "Dopisek",
        "zażółć",
    )

    private fun findDuplicateMarkdownFiles(root: File): List<String> =
        root.walkTopDown()
            .filter { it.isFile && it.name.endsWith(" 2.md") }
            .map { it.relativeTo(root).invariantSeparatorsPath }
            .sorted()
            .toList()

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

    @Test
    fun openDiskCreateWriteAndEncryptProducesNoDuplicatesAndNoPlaintextLeaks() {
        val tempRoot = Files.createTempDirectory("brulion-opendisk-e2ee-").toFile()
        val configDir = File(tempRoot, "config").apply { mkdirs() }
        val dataDir = File(tempRoot, "data").apply { mkdirs() }
        val vaultDir = File(tempRoot, "vault").apply { mkdirs() }

        val password = "haslo-sekret-2026"
        val initialBody = "# Sekret\n\nTajne hasło: żółć ąćęłńóśźż\n"
        val updatedBody = "$initialBody\nDopisek: zażółć gęślą jaźń\n"

        try {
            JniBrulionEngine.openDisk(
                configDir = configDir.absolutePath,
                dataDir = dataDir.absolutePath,
                vaultDir = vaultDir.absolutePath,
            ).use { engine ->
                engine.seedSampleNotebook()
                assertEquals(
                    emptyList(),
                    findDuplicateMarkdownFiles(vaultDir),
                    "seedSampleNotebook() in openDisk must not create '* 2.md' duplicates",
                )

                val created = engine.createPage("Notes/Sekret.md", initialBody)
                assertNotNull(created, "createPage(Notes/Sekret.md) failed")
                assertEquals(
                    emptyList(),
                    findDuplicateMarkdownFiles(vaultDir),
                    "createPage() in openDisk must not create '* 2.md' duplicates",
                )

                val updated = engine.writePage("Notes/Sekret.md", updatedBody)
                assertNotNull(updated, "writePage(Notes/Sekret.md) failed")
                assertEquals(
                    emptyList(),
                    findDuplicateMarkdownFiles(vaultDir),
                    "writePage() in openDisk must not create '* 2.md' duplicates",
                )

                val plainFile = File(vaultDir, "Notes/Sekret.md")
                assertTrue(plainFile.isFile, "Expected plaintext Notes/Sekret.md before encryption")

                val encRep = engine.callRpc(
                    "encryption.encryptNote",
                    JSONObject()
                        .put("pageId", "Notes/Sekret.md")
                        .put("password", password)
                        .put("hint", "Miasto")
                        .toString(),
                )
                assertTrue(encRep.ok, "encryption.encryptNote RPC failed: $encRep")
                val encObj = JSONObject(encRep.json)
                assertTrue(encObj.optBoolean("ok", false), "encryption.encryptNote returned ok=false: $encRep")
                assertEquals("Notes/Sekret.mdenc", encObj.optString("pageId"))

                val encFile = File(vaultDir, "Notes/Sekret.mdenc")
                assertTrue(encFile.isFile, "Expected encrypted Notes/Sekret.mdenc on disk")
                assertFalse(plainFile.exists(), "Plaintext Notes/Sekret.md must be deleted after encryption")
                assertEquals(
                    emptyList(),
                    findDuplicateMarkdownFiles(vaultDir),
                    "No '* 2.md' duplicate files may exist after encryption",
                )
                assertEquals(
                    emptyList(),
                    findPlaintextLeaks(vaultDir, secretMarkers),
                    "No plaintext secret copy may remain anywhere under vaultDir after encryption",
                )

                // Blood must forget the encrypted plaintext note immediately after encryption.
                assertFalse(
                    engine.listPages().any { it.path == "Notes/Sekret.md" },
                    "listPages() must not retain plaintext Notes/Sekret.md after encryption",
                )

                // Subsequent encryption.status refresh must preserve unlocked note state in Rust.
                val statusWhileUnlocked = engine.callRpc(
                    "encryption.status",
                    JSONObject().put("pageId", "Notes/Sekret.mdenc").toString(),
                )
                assertTrue(statusWhileUnlocked.ok, "encryption.status failed: $statusWhileUnlocked")
                val stUnlockedObj = JSONObject(statusWhileUnlocked.json)
                assertTrue(stUnlockedObj.optBoolean("isEncryptedNote", false))
                assertTrue(
                    stUnlockedObj.optBoolean("isUnlocked", false),
                    "encryption.status refresh in openDisk must preserve unlocked note state: $statusWhileUnlocked",
                )
                assertTrue(stUnlockedObj.optInt("keyringCount", 0) >= 1)

                // Configure App Lock PIN, lock app, and verify encryption.status keeps lock intact.
                val cfgPin = engine.callRpc(
                    "lock.configure",
                    JSONObject()
                        .put("newPassphrase", "4829")
                        .put("hint", "Rok")
                        .toString(),
                )
                assertTrue(cfgPin.ok, "lock.configure failed: $cfgPin")
                val lockNow = engine.callRpc("lock.lock", "{}")
                assertTrue(lockNow.ok, "lock.lock failed: $lockNow")
                val statusAfterLock = engine.callRpc(
                    "encryption.status",
                    JSONObject().put("pageId", "Notes/Sekret.mdenc").toString(),
                )
                assertFalse(
                    statusAfterLock.ok,
                    "encryption.status must fail closed while App Lock is active: $statusAfterLock",
                )
                assertTrue(
                    statusAfterLock.json.contains("\"code\":\"locked\""),
                    "Expected 'locked' error while App Lock is active: $statusAfterLock",
                )
                val lockAfterStatus = engine.callRpc("lock.status", "{}")
                assertTrue(lockAfterStatus.ok, "lock.status after encryption.status failed: $lockAfterStatus")
                assertTrue(
                    JSONObject(lockAfterStatus.json).optBoolean("locked", false),
                    "App Lock state must remain locked across openDisk Rust vault refreshes: $lockAfterStatus",
                )

                val unlockedApp = engine.callRpc(
                    "lock.unlock",
                    JSONObject().put("passphrase", "4829").toString(),
                )
                assertTrue(
                    unlockedApp.ok && JSONObject(unlockedApp.json).optBoolean("unlocked", false),
                    "lock.unlock failed: $unlockedApp",
                )
                val statusAfterAppUnlock = engine.callRpc(
                    "encryption.status",
                    JSONObject().put("pageId", "Notes/Sekret.mdenc").toString(),
                )
                assertTrue(statusAfterAppUnlock.ok, "encryption.status after app unlock failed: $statusAfterAppUnlock")
                val stAfterUnlockObj = JSONObject(statusAfterAppUnlock.json)
                assertTrue(stAfterUnlockObj.optBoolean("isEncryptedNote", false))
                assertFalse(
                    stAfterUnlockObj.optBoolean("isUnlocked", true),
                    "lock.lock must have evicted the note key from Rust keyring: $statusAfterAppUnlock",
                )
            }

            // Reopen the exact same vaultDir in a fresh openDisk session.
            JniBrulionEngine.openDisk(
                configDir = configDir.absolutePath,
                dataDir = dataDir.absolutePath,
                vaultDir = vaultDir.absolutePath,
            ).use { reopened ->
                assertEquals(
                    emptyList(),
                    findDuplicateMarkdownFiles(vaultDir),
                    "No '* 2.md' duplicates may exist after openDisk reopen",
                )
                assertFalse(
                    reopened.listPages().any { it.path.contains("Sekret") && it.path.endsWith(".md") },
                    "Plaintext Sekret note must not reappear in listPages() after reopen: ${reopened.listPages()}",
                )
                assertEquals(
                    emptyList(),
                    findPlaintextLeaks(vaultDir, secretMarkers),
                    "No plaintext secret copy may exist on disk after reopen",
                )

                val reopenedLockStatus = reopened.callRpc("lock.status", "{}")
                assertTrue(reopenedLockStatus.ok, "reopened lock.status failed: $reopenedLockStatus")
                assertTrue(
                    JSONObject(reopenedLockStatus.json).optBoolean("locked", false),
                    "Reopened openDisk session with configured PIN must start locked: $reopenedLockStatus",
                )
                val reopenedUnlockApp = reopened.callRpc(
                    "lock.unlock",
                    JSONObject().put("passphrase", "4829").toString(),
                )
                assertTrue(
                    reopenedUnlockApp.ok && JSONObject(reopenedUnlockApp.json).optBoolean("unlocked", false),
                    "Reopened lock.unlock failed: $reopenedUnlockApp",
                )

                val wrongPw = reopened.callRpc(
                    "encryption.unlockNote",
                    JSONObject()
                        .put("pageId", "Notes/Sekret.mdenc")
                        .put("password", "zle-haslo")
                        .toString(),
                )
                assertFalse(
                    wrongPw.ok && JSONObject(wrongPw.json).optBoolean("ok", false),
                    "Wrong password must fail to unlock Notes/Sekret.mdenc",
                )

                val unlocked = reopened.callRpc(
                    "encryption.unlockNote",
                    JSONObject()
                        .put("pageId", "Notes/Sekret.mdenc")
                        .put("password", password)
                        .toString(),
                )
                assertTrue(unlocked.ok, "encryption.unlockNote RPC failed: $unlocked")
                val unlockedObj = JSONObject(unlocked.json)
                assertTrue(unlockedObj.optBoolean("ok", false), "encryption.unlockNote returned ok=false: $unlocked")
                val pageContent = unlockedObj.getJSONObject("page").getString("content")
                assertTrue(
                    pageContent.contains("Tajne hasło: żółć ąćęłńóśźż"),
                    "Initial Polish secret missing after decrypt: $pageContent",
                )
                assertTrue(
                    pageContent.contains("Dopisek: zażółć gęślą jaźń"),
                    "Updated Polish line written via writePage() missing after decrypt: $pageContent",
                )
            }
        } finally {
            tempRoot.deleteRecursively()
        }
    }

    @Test
    fun openDiskDecryptNotePermanentlyRefreshesBloodIndex() {
        val tempRoot = Files.createTempDirectory("brulion-opendisk-decrypt-").toFile()
        val configDir = File(tempRoot, "config").apply { mkdirs() }
        val dataDir = File(tempRoot, "data").apply { mkdirs() }
        val vaultDir = File(tempRoot, "vault").apply { mkdirs() }
        val password = "haslo-odszyfruj-2026"
        val body = "# Jawna po odszyfrowaniu\n\nTreść: Łódź ąćęłńóśźż\n"

        try {
            JniBrulionEngine.openDisk(
                configDir = configDir.absolutePath,
                dataDir = dataDir.absolutePath,
                vaultDir = vaultDir.absolutePath,
            ).use { engine ->
                assertNotNull(engine.createPage("Notes/Powrot.md", body))
                val enc = engine.callRpc(
                    "encryption.encryptNote",
                    JSONObject().put("pageId", "Notes/Powrot.md").put("password", password).toString(),
                )
                assertTrue(enc.ok && JSONObject(enc.json).optBoolean("ok", false), "encrypt failed: $enc")
                assertFalse(File(vaultDir, "Notes/Powrot.md").exists())
                assertTrue(File(vaultDir, "Notes/Powrot.mdenc").isFile)

                val dec = engine.callRpc(
                    "encryption.decryptNotePermanently",
                    JSONObject().put("pageId", "Notes/Powrot.mdenc").put("password", password).toString(),
                )
                assertTrue(dec.ok && JSONObject(dec.json).optBoolean("ok", false), "decrypt failed: $dec")
                assertTrue(File(vaultDir, "Notes/Powrot.md").isFile)
                assertFalse(File(vaultDir, "Notes/Powrot.mdenc").exists())
                assertEquals(emptyList(), findDuplicateMarkdownFiles(vaultDir))

                val reread = engine.readPage("Notes/Powrot.md")
                assertNotNull(reread, "Blood must see decrypted Notes/Powrot.md after decryptNotePermanently")
                assertTrue(reread.content.contains("Treść: Łódź ąćęłńóśźż"))
            }
        } finally {
            tempRoot.deleteRecursively()
        }
    }
}
