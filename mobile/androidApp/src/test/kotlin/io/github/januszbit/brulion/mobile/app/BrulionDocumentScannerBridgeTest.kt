package io.github.januszbit.brulion.mobile.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class BrulionDocumentScannerBridgeTest {

    @Test
    fun acceptsValidPolishUtf8ImageAndPdfFromContentUri() {
        val jpg = BrulionDocumentScannerBridge.validateCandidate(
            DocumentPickerCandidate(
                uriString = "content://media/picker/0/com.android.providers.media.photopicker/media/42",
                displayName = "Skan Łódź.jpg",
                mimeType = "image/jpeg; charset=binary",
                sizeBytes = 250_000L,
            ),
        )
        assertTrue(jpg is DocumentImportResult.Accepted)
        val accepted = jpg as DocumentImportResult.Accepted
        assertEquals("image/jpeg", accepted.normalizedMimeType)
        assertEquals("attachments/scans/Skan Łódź.jpg", accepted.vaultRelativePath)

        val pdfNoExt = BrulionDocumentScannerBridge.validateCandidate(
            DocumentPickerCandidate(
                uriString = "content://com.android.providers.downloads.documents/document/7",
                displayName = "Faktura zażółć",
                mimeType = "application/pdf",
                sizeBytes = 1024L,
                targetFolder = "Załączniki/Skany",
            ),
        )
        assertTrue(pdfNoExt is DocumentImportResult.Accepted)
        assertEquals(
            "Załączniki/Skany/Faktura zażółć.pdf",
            (pdfNoExt as DocumentImportResult.Accepted).vaultRelativePath,
        )
    }

    @Test
    fun rejectsUnsafeSchemesUnsupportedMimeOversizeAndTraversalAttacks() {
        val cases = listOf(
            "empty_uri" to DocumentPickerCandidate("", "a.jpg", "image/jpeg", 10L),
            "disallowed_scheme" to DocumentPickerCandidate("https://evil.example/a.jpg", "a.jpg", "image/jpeg", 10L),
            "disallowed_scheme" to DocumentPickerCandidate("javascript:alert(1)", "a.jpg", "image/jpeg", 10L),
            "uri_traversal" to DocumentPickerCandidate("content://provider/docs/%2e%2e/secret", "a.jpg", "image/jpeg", 10L),
            "uri_traversal" to DocumentPickerCandidate("file:///sdcard/../etc/passwd", "a.jpg", "image/jpeg", 10L),
            "unsupported_mime" to DocumentPickerCandidate("content://media/1", "x.apk", "application/vnd.android.package-archive", 10L),
            "unsupported_mime" to DocumentPickerCandidate("content://media/1", "x.svg", "image/svg+xml", 10L),
            "invalid_size" to DocumentPickerCandidate("content://media/1", "a.png", "image/png", 0L),
            "file_too_large" to DocumentPickerCandidate("content://media/1", "a.png", "image/png", BrulionDocumentScannerBridge.MAX_IMPORT_BYTES + 1L),
            "invalid_folder" to DocumentPickerCandidate("content://media/1", "a.png", "image/png", 10L, targetFolder = "../escape"),
            "invalid_folder" to DocumentPickerCandidate("content://media/1", "a.png", "image/png", 10L, targetFolder = ".brulion/keys"),
            "invalid_folder" to DocumentPickerCandidate("content://media/1", "a.png", "image/png", 10L, targetFolder = ".git/hooks"),
            "invalid_folder" to DocumentPickerCandidate("content://media/1", "a.png", "image/png", 10L, targetFolder = "/abs/path"),
            "invalid_filename" to DocumentPickerCandidate("content://media/1", "../evil.png", "image/png", 10L),
            "invalid_filename" to DocumentPickerCandidate("content://media/1", ".hidden.png", "image/png", 10L),
            "invalid_filename" to DocumentPickerCandidate("content://media/1", "bad%2fname.png", "image/png", 10L),
        )
        for ((expectedCode, candidate) in cases) {
            val res = BrulionDocumentScannerBridge.validateCandidate(candidate)
            assertTrue("Expected Rejected($expectedCode) for $candidate, got $res", res is DocumentImportResult.Rejected)
            assertEquals("Wrong code for $candidate", expectedCode, (res as DocumentImportResult.Rejected).code)
        }
    }

    @Test
    fun unknownSizeAllowedOnlyWhenExplicitlyOptedIn() {
        val candidate = DocumentPickerCandidate(
            uriString = "content://com.android.providers.downloads.documents/document/99",
            displayName = "Załącznik żółć.pdf",
            mimeType = "application/pdf",
            sizeBytes = BrulionDocumentScannerBridge.UNKNOWN_SIZE_BYTES,
        )

        val defaultRes = BrulionDocumentScannerBridge.validateCandidate(candidate)
        assertTrue("Expected default rejection for unknown size, got $defaultRes", defaultRes is DocumentImportResult.Rejected)
        assertEquals("invalid_size", (defaultRes as DocumentImportResult.Rejected).code)

        val optedInRes = BrulionDocumentScannerBridge.validateCandidate(candidate, allowUnknownSize = true)
        assertTrue("Expected acceptance when allowUnknownSize=true, got $optedInRes", optedInRes is DocumentImportResult.Accepted)
        val accepted = optedInRes as DocumentImportResult.Accepted
        assertEquals(BrulionDocumentScannerBridge.UNKNOWN_SIZE_BYTES, accepted.sizeBytes)
        assertEquals("attachments/scans/Załącznik żółć.pdf", accepted.vaultRelativePath)

        val zeroRes = BrulionDocumentScannerBridge.validateCandidate(
            candidate.copy(sizeBytes = 0L),
            allowUnknownSize = true,
        )
        assertTrue("Zero size must still be rejected even with allowUnknownSize=true", zeroRes is DocumentImportResult.Rejected)
        assertEquals("invalid_size", (zeroRes as DocumentImportResult.Rejected).code)

        val oversizedRes = BrulionDocumentScannerBridge.validateCandidate(
            candidate.copy(sizeBytes = BrulionDocumentScannerBridge.MAX_IMPORT_BYTES + 1L),
            allowUnknownSize = true,
        )
        assertTrue("Oversized metadata must still be rejected with allowUnknownSize=true", oversizedRes is DocumentImportResult.Rejected)
        assertEquals("file_too_large", (oversizedRes as DocumentImportResult.Rejected).code)
    }
}
