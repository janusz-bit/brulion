package io.github.januszbit.brulion.mobile.app

import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.io.InputStream
import java.io.SyncFailedException
import java.nio.charset.StandardCharsets
import java.nio.file.AccessDeniedException
import java.nio.file.AtomicMoveNotSupportedException
import java.nio.file.FileAlreadyExistsException
import java.nio.file.FileSystemException
import java.nio.file.Files
import java.nio.file.LinkOption
import java.nio.file.Path
import java.nio.file.StandardCopyOption
import java.util.Locale

enum class ImportCollisionPolicy {
    RENAME_WITH_SUFFIX,
    FAIL_IF_EXISTS,
}

sealed interface VaultImportOutcome {
    data class Imported(
        val vaultRelativePath: String,
        val targetFile: File,
        val bytesWritten: Long,
        val renamedFromCollision: Boolean = false,
    ) : VaultImportOutcome

    data class Rejected(
        val code: String,
        val message: String,
    ) : VaultImportOutcome
}

/**
 * Pure-JVM atomic, vault-jailed document importer for SAF/OpenDocument streams.
 *
 * Enforces:
 * - Strict relative path validation (no traversal, absolute/drive paths, backslashes, `.brulion`,
 *   `.git`, hidden segments, control chars, percent-encoded separators, or oversized UTF-8 names).
 * - Symlink escape rejection on every parent folder and target candidate (`NOFOLLOW_LINKS`).
 * - Streaming byte cap (`maxBytes`) with early abort before draining oversized inputs.
 * - Temp file write in destination directory with best-effort `fd.sync()` and guaranteed cleanup.
 * - Kernel-atomic non-clobbering commit via `Files.createLink` (POSIX `link(2)`), with a
 *   synchronized `NOFOLLOW_LINKS` existence check + `Files.move(ATOMIC_MOVE)` fallback for
 *   environments where hard links are restricted (e.g. Android SELinux).
 * - Caller [InputStream] is always closed on every return path.
 */
object VaultDocumentImporter {
    const val TEMP_PREFIX = ".brulion-import-"
    const val TEMP_SUFFIX = ".tmp"
    const val COPY_BUFFER_BYTES = 16 * 1024
    const val MAX_SEGMENT_UTF8_BYTES = 240
    const val MAX_COLLISION_ATTEMPTS = 999

    private val FALLBACK_MOVE_LOCK = Any()
    private val WINDOWS_DRIVE_PREFIX = Regex("^[A-Za-z]:")

    fun importStream(
        vaultDir: File,
        targetFolder: String,
        fileName: String,
        inputStream: InputStream?,
        maxBytes: Long = BrulionDocumentScannerBridge.MAX_IMPORT_BYTES,
        collisionPolicy: ImportCollisionPolicy = ImportCollisionPolicy.RENAME_WITH_SUFFIX,
    ): VaultImportOutcome {
        if (inputStream == null) {
            return VaultImportOutcome.Rejected("unreadable_stream", "Could not open document stream.")
        }
        return inputStream.use { stream ->
            if (fileName.contains('/') || fileName.contains('\\')) {
                return@use VaultImportOutcome.Rejected(
                    code = "invalid_path",
                    message = "File name must not contain path separators.",
                )
            }
            importOpenedStream(
                vaultDir = vaultDir,
                relativePath = "$targetFolder/$fileName",
                stream = stream,
                maxBytes = maxBytes,
                collisionPolicy = collisionPolicy,
            )
        }
    }

    fun importStream(
        vaultDir: File,
        relativePath: String,
        inputStream: InputStream?,
        maxBytes: Long = BrulionDocumentScannerBridge.MAX_IMPORT_BYTES,
        collisionPolicy: ImportCollisionPolicy = ImportCollisionPolicy.RENAME_WITH_SUFFIX,
    ): VaultImportOutcome {
        if (inputStream == null) {
            return VaultImportOutcome.Rejected("unreadable_stream", "Could not open document stream.")
        }
        return inputStream.use { stream ->
            importOpenedStream(
                vaultDir = vaultDir,
                relativePath = relativePath,
                stream = stream,
                maxBytes = maxBytes,
                collisionPolicy = collisionPolicy,
            )
        }
    }

    private fun importOpenedStream(
        vaultDir: File,
        relativePath: String,
        stream: InputStream,
        maxBytes: Long,
        collisionPolicy: ImportCollisionPolicy,
    ): VaultImportOutcome {
        if (maxBytes <= 0L) {
            return VaultImportOutcome.Rejected("invalid_limit", "Maximum import size must be greater than 0 bytes.")
        }
        if (!vaultDir.exists() || !vaultDir.isDirectory) {
            return VaultImportOutcome.Rejected("invalid_vault", "Vault directory does not exist or is not a directory.")
        }

        val vaultReal: Path = try {
            vaultDir.toPath().toRealPath()
        } catch (ex: IOException) {
            return VaultImportOutcome.Rejected("invalid_vault", "Failed to resolve vault directory: ${ex.message ?: "I/O error"}")
        }

        val segments = validateRelativePath(relativePath)
            ?: return VaultImportOutcome.Rejected("invalid_path", "Document path failed vault-jail validation.")

        val folderSegments = segments.dropLast(1)
        val fileName = segments.last()

        var currentDir = vaultReal
        for (segment in folderSegments) {
            val next = currentDir.resolve(segment)
            if (Files.isSymbolicLink(next)) {
                return VaultImportOutcome.Rejected("symlink_escape", "Refusing to traverse symbolic link inside vault.")
            }
            if (Files.exists(next, LinkOption.NOFOLLOW_LINKS)) {
                if (!Files.isDirectory(next, LinkOption.NOFOLLOW_LINKS)) {
                    return VaultImportOutcome.Rejected("path_conflict", "Destination folder conflicts with an existing file.")
                }
            } else {
                try {
                    Files.createDirectory(next)
                } catch (ex: IOException) {
                    if (!Files.isDirectory(next, LinkOption.NOFOLLOW_LINKS)) {
                        return VaultImportOutcome.Rejected("io_error", "Failed to create destination folder: ${ex.message ?: "I/O error"}")
                    }
                }
            }
            val nextReal = try {
                next.toRealPath()
            } catch (ex: IOException) {
                return VaultImportOutcome.Rejected("symlink_escape", "Failed to resolve destination folder safely.")
            }
            if (!nextReal.startsWith(vaultReal)) {
                return VaultImportOutcome.Rejected("symlink_escape", "Destination folder escapes the vault directory.")
            }
            currentDir = nextReal
        }

        val initialDest = currentDir.resolve(fileName)
        if (!initialDest.normalize().startsWith(vaultReal)) {
            return VaultImportOutcome.Rejected("symlink_escape", "Destination path escapes the vault directory.")
        }
        if (Files.isSymbolicLink(initialDest)) {
            return VaultImportOutcome.Rejected("symlink_escape", "Refusing to write to symbolic link target.")
        }
        if (collisionPolicy == ImportCollisionPolicy.FAIL_IF_EXISTS && Files.exists(initialDest, LinkOption.NOFOLLOW_LINKS)) {
            return VaultImportOutcome.Rejected("file_exists", "A file already exists at '$relativePath'.")
        }

        var tempPath: Path? = null
        var committed = false
        try {
            tempPath = Files.createTempFile(currentDir, TEMP_PREFIX, TEMP_SUFFIX)
            val bytesWritten = copyBounded(stream, tempPath, maxBytes)
                ?: return VaultImportOutcome.Rejected(
                    code = "file_too_large",
                    message = "Document exceeds maximum allowed size of $maxBytes bytes.",
                )
            if (bytesWritten == 0L) {
                return VaultImportOutcome.Rejected("empty_stream", "Document stream is empty (0 bytes).")
            }

            val folderPrefix = if (folderSegments.isEmpty()) "" else folderSegments.joinToString("/") + "/"
            val (stem, ext) = splitStemAndExtension(fileName)
            val maxAttempt = when (collisionPolicy) {
                ImportCollisionPolicy.FAIL_IF_EXISTS -> 1
                ImportCollisionPolicy.RENAME_WITH_SUFFIX -> MAX_COLLISION_ATTEMPTS
            }

            for (attempt in 1..maxAttempt) {
                val candidateName = if (attempt == 1) fileName else "$stem ($attempt)$ext"
                if (candidateName.toByteArray(StandardCharsets.UTF_8).size > MAX_SEGMENT_UTF8_BYTES) {
                    return VaultImportOutcome.Rejected(
                        code = "invalid_path",
                        message = "Resolved file name exceeds $MAX_SEGMENT_UTF8_BYTES UTF-8 bytes.",
                    )
                }
                val candidatePath = currentDir.resolve(candidateName)
                if (!candidatePath.normalize().startsWith(vaultReal)) {
                    return VaultImportOutcome.Rejected("symlink_escape", "Destination candidate escapes the vault directory.")
                }
                if (Files.isSymbolicLink(candidatePath)) {
                    return VaultImportOutcome.Rejected("symlink_escape", "Refusing to write to symbolic link target.")
                }

                when (tryCommitNoClobber(tempPath, candidatePath)) {
                    CommitResult.Committed -> {
                        committed = true
                        return VaultImportOutcome.Imported(
                            vaultRelativePath = "$folderPrefix$candidateName",
                            targetFile = candidatePath.toFile(),
                            bytesWritten = bytesWritten,
                            renamedFromCollision = attempt > 1,
                        )
                    }
                    CommitResult.AlreadyExists -> {
                        if (collisionPolicy == ImportCollisionPolicy.FAIL_IF_EXISTS) {
                            return VaultImportOutcome.Rejected("file_exists", "A file already exists at '$folderPrefix$candidateName'.")
                        }
                    }
                }
            }

            return VaultImportOutcome.Rejected(
                code = "collision_exhausted",
                message = "Could not find an unused filename after $MAX_COLLISION_ATTEMPTS attempts.",
            )
        } catch (ex: IOException) {
            return VaultImportOutcome.Rejected(
                code = "io_error",
                message = "Failed to import document: ${ex.message ?: "I/O error"}",
            )
        } finally {
            if (!committed && tempPath != null) {
                runCatching { Files.deleteIfExists(tempPath) }
            }
        }
    }

    private fun copyBounded(stream: InputStream, tempPath: Path, maxBytes: Long): Long? {
        val buffer = ByteArray(COPY_BUFFER_BYTES)
        var total = 0L
        FileOutputStream(tempPath.toFile()).use { fos ->
            while (true) {
                val read = stream.read(buffer)
                if (read < 0) break
                if (read == 0) continue
                if (read.toLong() > maxBytes - total) {
                    return null
                }
                fos.write(buffer, 0, read)
                total += read.toLong()
            }
            fos.flush()
            try {
                fos.fd.sync()
            } catch (_: SyncFailedException) {
                // Best-effort fsync on filesystems that do not support syncing descriptors.
            }
        }
        return total
    }

    private sealed interface CommitResult {
        data object Committed : CommitResult
        data object AlreadyExists : CommitResult
    }

    private fun tryCommitNoClobber(tempPath: Path, candidatePath: Path): CommitResult {
        return try {
            Files.createLink(candidatePath, tempPath)
            runCatching { Files.deleteIfExists(tempPath) }
            CommitResult.Committed
        } catch (_: FileAlreadyExistsException) {
            CommitResult.AlreadyExists
        } catch (ex: Exception) {
            if (ex !is UnsupportedOperationException && ex !is AccessDeniedException && ex !is FileSystemException) {
                throw ex
            }
            synchronized(FALLBACK_MOVE_LOCK) {
                if (Files.exists(candidatePath, LinkOption.NOFOLLOW_LINKS)) {
                    CommitResult.AlreadyExists
                } else {
                    try {
                        Files.move(tempPath, candidatePath, StandardCopyOption.ATOMIC_MOVE)
                    } catch (_: AtomicMoveNotSupportedException) {
                        Files.move(tempPath, candidatePath)
                    }
                    CommitResult.Committed
                }
            }
        }
    }

    private fun splitStemAndExtension(fileName: String): Pair<String, String> {
        val dotIdx = fileName.lastIndexOf('.')
        return if (dotIdx > 0 && dotIdx < fileName.length - 1) {
            fileName.substring(0, dotIdx) to fileName.substring(dotIdx)
        } else {
            fileName to ""
        }
    }

    private fun validateRelativePath(rawPath: String): List<String>? {
        if (rawPath.isEmpty() || rawPath.isBlank()) return null
        if (rawPath.startsWith('/') || rawPath.contains('\\')) return null
        if (WINDOWS_DRIVE_PREFIX.containsMatchIn(rawPath)) return null
        if (rawPath.any { it.code < 0x20 || it.code == 0x7F }) return null
        val lower = rawPath.lowercase(Locale.ROOT)
        if (lower.contains("%2e") || lower.contains("%2f") || lower.contains("%5c")) return null

        val parts = rawPath.split('/')
        if (parts.isEmpty()) return null
        for (segment in parts) {
            if (segment.isEmpty() || segment.isBlank() || segment != segment.trim()) return null
            if (segment == "." || segment == "..") return null
            if (segment.equals(".brulion", ignoreCase = true) || segment.equals(".git", ignoreCase = true)) return null
            if (segment.startsWith('.')) return null
            if (segment.toByteArray(StandardCharsets.UTF_8).size > MAX_SEGMENT_UTF8_BYTES) return null
        }
        return parts
    }
}
