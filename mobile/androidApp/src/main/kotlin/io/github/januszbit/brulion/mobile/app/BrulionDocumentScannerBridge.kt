package io.github.januszbit.brulion.mobile.app

import android.net.Uri
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import java.util.Locale

/** Metadata supplied by Android's system document / `PickVisualMedia` picker without `CAMERA` permission. */
data class DocumentPickerCandidate(
    val uriString: String,
    val displayName: String,
    val mimeType: String,
    val sizeBytes: Long,
    val targetFolder: String = "attachments/scans",
)

/** Explicit import validation result — never fakes success on unsafe URIs, traversal, or oversized files. */
sealed interface DocumentImportResult {
    data class Accepted(
        val uriString: String,
        val normalizedMimeType: String,
        val sizeBytes: Long,
        val vaultRelativePath: String,
    ) : DocumentImportResult

    data class Rejected(
        val code: String,
        val message: String,
    ) : DocumentImportResult
}

/**
 * Permission-free document import contract backed by Android's system Photo/Document Picker
 * (`PickVisualMedia` / `OpenDocument`).
 *
 * Requires ZERO `android.permission.CAMERA` permission in `AndroidManifest.xml`.
 * Validates URI scheme, MIME type, byte size, and strict vault-jail relative path (accepting
 * valid Polish UTF-8 filenames such as `Skan Łódź.jpg`).
 */
object BrulionDocumentScannerBridge {
    const val MAX_IMPORT_BYTES: Long = 25L * 1024L * 1024L
    const val UNKNOWN_SIZE_BYTES: Long = -1L

    val ALLOWED_MIME_TYPES: Set<String> = setOf(
        "image/jpeg",
        "image/png",
        "image/webp",
        "image/heic",
        "image/heif",
        "application/pdf",
    )

    private val ALLOWED_SCHEMES: Set<String> = setOf("content", "file")

    private val MIME_TO_EXT: Map<String, String> = mapOf(
        "image/jpeg" to "jpg",
        "image/png" to "png",
        "image/webp" to "webp",
        "image/heic" to "heic",
        "image/heif" to "heif",
        "application/pdf" to "pdf",
    )

    /** Builds a system `PickVisualMedia` image-only request (no `CAMERA` permission needed). */
    fun buildVisualMediaRequest(): PickVisualMediaRequest =
        PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)

    /** Validates an Android [Uri] alongside resolved metadata from `ContentResolver`. */
    fun validateUriCandidate(
        uri: Uri,
        displayName: String,
        mimeType: String,
        sizeBytes: Long,
        targetFolder: String = "attachments/scans",
        maxBytes: Long = MAX_IMPORT_BYTES,
        allowUnknownSize: Boolean = false,
    ): DocumentImportResult = validateCandidate(
        candidate = DocumentPickerCandidate(
            uriString = uri.toString(),
            displayName = displayName,
            mimeType = mimeType,
            sizeBytes = sizeBytes,
            targetFolder = targetFolder,
        ),
        maxBytes = maxBytes,
        allowUnknownSize = allowUnknownSize,
    )

    /** Pure JVM-testable validation contract for system picker imports. */
    fun validateCandidate(
        candidate: DocumentPickerCandidate,
        maxBytes: Long = MAX_IMPORT_BYTES,
        allowUnknownSize: Boolean = false,
    ): DocumentImportResult {
        val rawUri = candidate.uriString.trim()
        if (rawUri.isEmpty()) {
            return DocumentImportResult.Rejected("empty_uri", "Document URI must not be empty.")
        }
        if (rawUri.contains('\u0000')) {
            return DocumentImportResult.Rejected("nul_byte", "Document URI contains a NUL byte.")
        }
        val colonIdx = rawUri.indexOf(':')
        if (colonIdx <= 0) {
            return DocumentImportResult.Rejected("invalid_scheme", "Document URI is missing a valid scheme.")
        }
        val scheme = rawUri.substring(0, colonIdx).lowercase(Locale.ROOT)
        if (scheme !in ALLOWED_SCHEMES) {
            return DocumentImportResult.Rejected("disallowed_scheme", "Unsupported URI scheme '$scheme' (only content:// and file:// are allowed).")
        }
        val decodedUriCheck = rawUri.lowercase(Locale.ROOT)
        if (decodedUriCheck.contains("%2e%2e") || decodedUriCheck.contains("%2f") || decodedUriCheck.contains("%5c")) {
            return DocumentImportResult.Rejected("uri_traversal", "URI contains percent-encoded path traversal.")
        }
        if (rawUri.contains("\\") || rawUri.contains("/../") || rawUri.endsWith("/..")) {
            return DocumentImportResult.Rejected("uri_traversal", "URI contains path traversal.")
        }

        val mime = candidate.mimeType.trim().lowercase(Locale.ROOT).substringBefore(';').trim()
        if (mime !in ALLOWED_MIME_TYPES) {
            return DocumentImportResult.Rejected("unsupported_mime", "Unsupported MIME type '$mime'.")
        }

        val isAllowedUnknownSize = allowUnknownSize && candidate.sizeBytes == UNKNOWN_SIZE_BYTES
        if (!isAllowedUnknownSize && candidate.sizeBytes <= 0L) {
            return DocumentImportResult.Rejected("invalid_size", "Document size must be greater than 0 bytes.")
        }
        if (candidate.sizeBytes > maxBytes) {
            return DocumentImportResult.Rejected("file_too_large", "Document exceeds maximum allowed size of $maxBytes bytes.")
        }

        val safeFolder = validateRelativeSegmentPath(candidate.targetFolder)
            ?: return DocumentImportResult.Rejected("invalid_folder", "Target folder failed vault-jail validation.")

        val safeName = validateFileName(candidate.displayName, mime)
            ?: return DocumentImportResult.Rejected("invalid_filename", "File name failed vault-jail validation.")

        return DocumentImportResult.Accepted(
            uriString = rawUri,
            normalizedMimeType = mime,
            sizeBytes = candidate.sizeBytes,
            vaultRelativePath = "$safeFolder/$safeName",
        )
    }

    private fun validateRelativeSegmentPath(rawPath: String): String? {
        val trimmed = rawPath.trim()
        if (trimmed.isEmpty() || trimmed.startsWith('/') || trimmed.contains('\\') || trimmed.contains('\u0000')) {
            return null
        }
        val lower = trimmed.lowercase(Locale.ROOT)
        if (lower.contains("%2e") || lower.contains("%2f") || lower.contains("%5c")) {
            return null
        }
        val parts = trimmed.split('/')
        if (parts.any { it.isEmpty() || it == "." || it == ".." || it.equals(".git", ignoreCase = true) || it.equals(".brulion", ignoreCase = true) }) {
            return null
        }
        return parts.joinToString("/")
    }

    private fun validateFileName(rawName: String, normalizedMime: String): String? {
        val trimmed = rawName.trim()
        if (trimmed.isEmpty() || trimmed.contains('/') || trimmed.contains('\\') || trimmed.contains('\u0000')) {
            return null
        }
        if (trimmed.any { it.code < 0x20 || it.code == 0x7F }) {
            return null
        }
        if (trimmed == "." || trimmed == ".." || trimmed.startsWith('.')) {
            return null
        }
        val lower = trimmed.lowercase(Locale.ROOT)
        if (lower.contains("%2e") || lower.contains("%2f") || lower.contains("%5c")) {
            return null
        }
        val expectedExt = MIME_TO_EXT[normalizedMime] ?: return null
        val dotIdx = trimmed.lastIndexOf('.')
        return if (dotIdx > 0 && dotIdx < trimmed.length - 1) {
            trimmed
        } else {
            "$trimmed.$expectedExt"
        }
    }
}
