package io.github.januszbit.brulion.mobile.app

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.ByteArrayInputStream
import java.io.File
import java.io.IOException
import java.io.InputStream
import java.nio.charset.StandardCharsets
import java.nio.file.Files

class VaultDocumentImporterTest {

    @Rule
    @JvmField
    val tempFolder = TemporaryFolder()

    private fun listTempFiles(dir: File): List<File> =
        if (!dir.exists()) {
            emptyList()
        } else {
            dir.walkTopDown()
                .filter { it.isFile && it.name.startsWith(VaultDocumentImporter.TEMP_PREFIX) }
                .toList()
        }

    private class TrackingInputStream(
        private val delegate: InputStream,
    ) : InputStream() {
        var closed: Boolean = false
        override fun read(): Int = delegate.read()
        override fun read(b: ByteArray, off: Int, len: Int): Int = delegate.read(b, off, len)
        override fun close() {
            closed = true
            delegate.close()
        }
    }

    @Test
    fun importsBinaryBytesAtomicallyWithPolishUtf8Filename() {
        val vaultDir = tempFolder.newFolder("vault")
        val pdfBytes = byteArrayOf(0x25, 0x50, 0x44, 0x46, 0x2D, 0x31, 0x2E, 0x37, 0x0A, 0x00, 0xFF.toByte())
        val pdfRes = VaultDocumentImporter.importStream(
            vaultDir = vaultDir,
            relativePath = "attachments/scans/Załącznik żółć.pdf",
            inputStream = ByteArrayInputStream(pdfBytes),
        )
        assertTrue("Expected Imported, got $pdfRes", pdfRes is VaultImportOutcome.Imported)
        val pdfImported = pdfRes as VaultImportOutcome.Imported
        assertEquals("attachments/scans/Załącznik żółć.pdf", pdfImported.vaultRelativePath)
        assertEquals(pdfBytes.size.toLong(), pdfImported.bytesWritten)
        assertFalse(pdfImported.renamedFromCollision)
        assertArrayEquals(pdfBytes, pdfImported.targetFile.readBytes())

        val noteBytes = "# Notatka ąęćłńóśźż\nZażółć gęślą jaźń.\n".toByteArray(StandardCharsets.UTF_8)
        val noteRes = VaultDocumentImporter.importStream(
            vaultDir = vaultDir,
            relativePath = "Notatka ąę.md",
            inputStream = ByteArrayInputStream(noteBytes),
        )
        assertTrue("Expected Imported, got $noteRes", noteRes is VaultImportOutcome.Imported)
        val noteImported = noteRes as VaultImportOutcome.Imported
        assertEquals("Notatka ąę.md", noteImported.vaultRelativePath)
        assertEquals(noteBytes.size.toLong(), noteImported.bytesWritten)
        assertFalse(noteImported.renamedFromCollision)
        assertArrayEquals(noteBytes, noteImported.targetFile.readBytes())
        assertTrue("Temp files leaked: ${listTempFiles(vaultDir)}", listTempFiles(vaultDir).isEmpty())
    }

    @Test
    fun preservesExistingFileOnCollisionWithRenamePolicy() {
        val vaultDir = tempFolder.newFolder("vault")
        val targetDir = File(vaultDir, "attachments/scans").apply { mkdirs() }
        val originalFile = File(targetDir, "Załącznik żółć.pdf")
        val originalBytes = "ORIGINAL-BYTES".toByteArray(StandardCharsets.UTF_8)
        originalFile.writeBytes(originalBytes)

        val bytes2 = "NEW-BYTES-2".toByteArray(StandardCharsets.UTF_8)
        val res2 = VaultDocumentImporter.importStream(
            vaultDir = vaultDir,
            relativePath = "attachments/scans/Załącznik żółć.pdf",
            inputStream = ByteArrayInputStream(bytes2),
            collisionPolicy = ImportCollisionPolicy.RENAME_WITH_SUFFIX,
        )
        assertTrue("Expected Imported, got $res2", res2 is VaultImportOutcome.Imported)
        val imp2 = res2 as VaultImportOutcome.Imported
        assertEquals("attachments/scans/Załącznik żółć (2).pdf", imp2.vaultRelativePath)
        assertTrue(imp2.renamedFromCollision)
        assertArrayEquals(bytes2, imp2.targetFile.readBytes())

        val bytes3 = "NEW-BYTES-3".toByteArray(StandardCharsets.UTF_8)
        val res3 = VaultDocumentImporter.importStream(
            vaultDir = vaultDir,
            relativePath = "attachments/scans/Załącznik żółć.pdf",
            inputStream = ByteArrayInputStream(bytes3),
            collisionPolicy = ImportCollisionPolicy.RENAME_WITH_SUFFIX,
        )
        assertTrue("Expected Imported, got $res3", res3 is VaultImportOutcome.Imported)
        val imp3 = res3 as VaultImportOutcome.Imported
        assertEquals("attachments/scans/Załącznik żółć (3).pdf", imp3.vaultRelativePath)
        assertTrue(imp3.renamedFromCollision)
        assertArrayEquals(bytes3, imp3.targetFile.readBytes())

        assertArrayEquals(originalBytes, originalFile.readBytes())
        assertTrue("Temp files leaked: ${listTempFiles(vaultDir)}", listTempFiles(vaultDir).isEmpty())
    }

    @Test
    fun refusesOverwriteOnCollisionWithFailPolicy() {
        val vaultDir = tempFolder.newFolder("vault")
        val targetDir = File(vaultDir, "attachments/scans").apply { mkdirs() }
        val originalFile = File(targetDir, "Skan Łódź.jpg")
        val originalBytes = "ORIGINAL".toByteArray(StandardCharsets.UTF_8)
        originalFile.writeBytes(originalBytes)

        val res = VaultDocumentImporter.importStream(
            vaultDir = vaultDir,
            relativePath = "attachments/scans/Skan Łódź.jpg",
            inputStream = ByteArrayInputStream("OVERWRITE".toByteArray(StandardCharsets.UTF_8)),
            collisionPolicy = ImportCollisionPolicy.FAIL_IF_EXISTS,
        )
        assertTrue("Expected Rejected, got $res", res is VaultImportOutcome.Rejected)
        assertEquals("file_exists", (res as VaultImportOutcome.Rejected).code)
        assertArrayEquals(originalBytes, originalFile.readBytes())
        assertTrue("Temp files leaked: ${listTempFiles(vaultDir)}", listTempFiles(vaultDir).isEmpty())
    }

    @Test
    fun rejectsPathTraversalAbsoluteReservedHiddenAndLongUtf8Paths() {
        val vaultDir = tempFolder.newFolder("vault")
        val badPaths = listOf(
            "../escape.pdf",
            "attachments/../../escape.pdf",
            "/etc/passwd",
            "C:\\evil.pdf",
            "attachments\\back.pdf",
            ".brulion/config.json",
            ".BRULION/keys.bin",
            "sub/.brulion/x.pdf",
            ".git/hooks/pre-commit",
            ".GIT/config",
            "attachments/.hidden.pdf",
            "attachments/%2e%2e/escape.pdf",
            "attachments/bad%2fname.pdf",
            "attachments/nul\u0000.pdf",
            "attachments/ctrl\nname.pdf",
            "",
            "   ",
            "attachments/",
            "ż".repeat(130) + ".pdf",
        )
        for (badPath in badPaths) {
            val stream = TrackingInputStream(ByteArrayInputStream(byteArrayOf(1, 2, 3)))
            val res = VaultDocumentImporter.importStream(
                vaultDir = vaultDir,
                relativePath = badPath,
                inputStream = stream,
            )
            assertTrue("Expected Rejected for '$badPath', got $res", res is VaultImportOutcome.Rejected)
            assertTrue("Expected input stream to be closed for '$badPath'", stream.closed)
        }
        assertEquals("No files should be created in vaultDir", emptyList<String>(), vaultDir.list()?.toList() ?: emptyList<String>())
    }

    @Test
    fun rejectsSymlinkEscapeInFolderAndTargetFile() {
        val vaultDir = tempFolder.newFolder("vault")
        val outsideDir = tempFolder.newFolder("outside")

        // (a) symlinked directory escaping vault
        val folderLink = vaultDir.toPath().resolve("attachments")
        Files.createSymbolicLink(folderLink, outsideDir.toPath())
        val folderRes = VaultDocumentImporter.importStream(
            vaultDir = vaultDir,
            relativePath = "attachments/Skan Łódź.jpg",
            inputStream = ByteArrayInputStream("SECRET".toByteArray(StandardCharsets.UTF_8)),
        )
        assertTrue("Expected Rejected for folder symlink escape, got $folderRes", folderRes is VaultImportOutcome.Rejected)
        assertEquals("symlink_escape", (folderRes as VaultImportOutcome.Rejected).code)
        assertTrue("outsideDir must stay empty", outsideDir.list().isNullOrEmpty())

        // (b) dangling symlink at target file path escaping vault
        val scansDir = File(vaultDir, "scans").apply { mkdirs() }
        val outsideTarget = outsideDir.toPath().resolve("pwned.pdf")
        Files.createSymbolicLink(scansDir.toPath().resolve("leak.pdf"), outsideTarget)
        val fileRes = VaultDocumentImporter.importStream(
            vaultDir = vaultDir,
            relativePath = "scans/leak.pdf",
            inputStream = ByteArrayInputStream("PWNED".toByteArray(StandardCharsets.UTF_8)),
        )
        assertTrue("Expected Rejected for file symlink escape, got $fileRes", fileRes is VaultImportOutcome.Rejected)
        assertEquals("symlink_escape", (fileRes as VaultImportOutcome.Rejected).code)
        assertFalse("outsideTarget must not exist", Files.exists(outsideTarget))
        assertTrue("Temp files leaked: ${listTempFiles(vaultDir)}", listTempFiles(vaultDir).isEmpty())
    }

    @Test
    fun rejectsOversizedStreamWithoutLeavingPartialOrTempFile() {
        val vaultDir = tempFolder.newFolder("vault")
        val res1 = VaultDocumentImporter.importStream(
            vaultDir = vaultDir,
            relativePath = "attachments/too-big.pdf",
            inputStream = ByteArrayInputStream(ByteArray(1025) { 0x41 }),
            maxBytes = 1024L,
        )
        assertTrue("Expected Rejected, got $res1", res1 is VaultImportOutcome.Rejected)
        assertEquals("file_too_large", (res1 as VaultImportOutcome.Rejected).code)
        assertFalse(File(vaultDir, "attachments/too-big.pdf").exists())
        assertTrue("Temp files leaked: ${listTempFiles(vaultDir)}", listTempFiles(vaultDir).isEmpty())

        // Verify early streaming abort on a virtual 10 MiB generator stream.
        var generatedBytes = 0L
        val largeStream = object : InputStream() {
            private val totalLimit = 10L * 1024L * 1024L
            override fun read(): Int {
                if (generatedBytes >= totalLimit) return -1
                generatedBytes++
                return 0x42
            }

            override fun read(b: ByteArray, off: Int, len: Int): Int {
                if (generatedBytes >= totalLimit) return -1
                val chunk = minOf(len.toLong(), totalLimit - generatedBytes).toInt()
                b.fill(0x42, off, off + chunk)
                generatedBytes += chunk
                return chunk
            }
        }
        val res2 = VaultDocumentImporter.importStream(
            vaultDir = vaultDir,
            relativePath = "attachments/stream-bomb.pdf",
            inputStream = largeStream,
            maxBytes = 1024L,
        )
        assertTrue("Expected Rejected, got $res2", res2 is VaultImportOutcome.Rejected)
        assertEquals("file_too_large", (res2 as VaultImportOutcome.Rejected).code)
        assertTrue("Stream should abort early instead of draining 10 MiB (read $generatedBytes B)", generatedBytes < 256L * 1024L)
        assertFalse(File(vaultDir, "attachments/stream-bomb.pdf").exists())
        assertTrue("Temp files leaked: ${listTempFiles(vaultDir)}", listTempFiles(vaultDir).isEmpty())
    }

    @Test
    fun rejectsNullAndEmptyStreamsHonestly() {
        val vaultDir = tempFolder.newFolder("vault")
        val nullRes = VaultDocumentImporter.importStream(
            vaultDir = vaultDir,
            relativePath = "attachments/missing.pdf",
            inputStream = null,
        )
        assertTrue("Expected Rejected for null stream, got $nullRes", nullRes is VaultImportOutcome.Rejected)
        assertEquals("unreadable_stream", (nullRes as VaultImportOutcome.Rejected).code)

        val emptyRes = VaultDocumentImporter.importStream(
            vaultDir = vaultDir,
            relativePath = "attachments/empty.pdf",
            inputStream = ByteArrayInputStream(ByteArray(0)),
        )
        assertTrue("Expected Rejected for empty stream, got $emptyRes", emptyRes is VaultImportOutcome.Rejected)
        assertEquals("empty_stream", (emptyRes as VaultImportOutcome.Rejected).code)
        assertFalse(File(vaultDir, "attachments/empty.pdf").exists())
        assertTrue("Temp files leaked: ${listTempFiles(vaultDir)}", listTempFiles(vaultDir).isEmpty())
    }

    @Test
    fun leavesNoPartialOrTempFileOnMidStreamIoError() {
        val vaultDir = tempFolder.newFolder("vault")
        var callCount = 0
        val failingStream = object : InputStream() {
            override fun read(): Int = throw IOException("Simulated SAF disconnect")
            override fun read(b: ByteArray, off: Int, len: Int): Int {
                callCount++
                if (callCount == 1) {
                    val count = minOf(len, 512)
                    b.fill(0x55, off, off + count)
                    return count
                }
                throw IOException("Simulated SAF disconnect")
            }
        }
        val res = VaultDocumentImporter.importStream(
            vaultDir = vaultDir,
            relativePath = "attachments/scans/Przerwany skan.pdf",
            inputStream = failingStream,
        )
        assertTrue("Expected Rejected, got $res", res is VaultImportOutcome.Rejected)
        assertEquals("io_error", (res as VaultImportOutcome.Rejected).code)
        assertFalse(File(vaultDir, "attachments/scans/Przerwany skan.pdf").exists())
        assertTrue("Temp files leaked: ${listTempFiles(vaultDir)}", listTempFiles(vaultDir).isEmpty())
    }

    @Test
    fun acceptsExactMaxBytesBoundary() {
        val vaultDir = tempFolder.newFolder("vault")
        val exact = ByteArray(1024) { (it % 251).toByte() }
        val res = VaultDocumentImporter.importStream(
            vaultDir = vaultDir,
            relativePath = "attachments/exact.pdf",
            inputStream = ByteArrayInputStream(exact),
            maxBytes = 1024L,
        )
        assertTrue("Expected Imported, got $res", res is VaultImportOutcome.Imported)
        val imported = res as VaultImportOutcome.Imported
        assertEquals(1024L, imported.bytesWritten)
        assertArrayEquals(exact, imported.targetFile.readBytes())
        assertTrue("Temp files leaked: ${listTempFiles(vaultDir)}", listTempFiles(vaultDir).isEmpty())
    }
}
