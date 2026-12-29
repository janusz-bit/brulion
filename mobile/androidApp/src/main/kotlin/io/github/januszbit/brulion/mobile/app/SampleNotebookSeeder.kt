package io.github.januszbit.brulion.mobile.app

import java.io.File
import java.io.IOException
import java.nio.file.FileVisitResult
import java.nio.file.Files
import java.nio.file.LinkOption
import java.nio.file.Path
import java.nio.file.SimpleFileVisitor
import java.nio.file.attribute.BasicFileAttributes

interface SampleSeedFlagStore {
    fun isSampleNotebookSeeded(): Boolean
    fun markSampleNotebookSeeded()
}

enum class SampleSeedOutcome {
    SEEDED,
    SKIPPED_ALREADY_SEEDED,
    SKIPPED_EXISTING_NOTES,
}

/**
 * Pure-JVM helper ensuring the sample notebook is seeded at most once on a fresh install.
 *
 * Deleting every note and restarting never re-seeds sample notes once the persistent flag is set,
 * and failed seeding attempts leave the flag unset so the next launch can retry honestly.
 */
object SampleNotebookSeeder {
    const val PREFS_NAME = "io.github.januszbit.brulion.mobile.bootstrap"
    const val KEY_SAMPLE_NOTEBOOK_SEEDED = "sample_notebook_seeded"

    fun seedOnceIfFreshInstall(
        store: SampleSeedFlagStore,
        hasExistingNotes: () -> Boolean,
        seedSampleNotebook: () -> Unit,
    ): SampleSeedOutcome {
        if (store.isSampleNotebookSeeded()) {
            return SampleSeedOutcome.SKIPPED_ALREADY_SEEDED
        }
        if (hasExistingNotes()) {
            store.markSampleNotebookSeeded()
            return SampleSeedOutcome.SKIPPED_EXISTING_NOTES
        }
        seedSampleNotebook()
        store.markSampleNotebookSeeded()
        return SampleSeedOutcome.SEEDED
    }

    /**
     * Checks whether [vaultDir] contains any real regular `.md` or `.mdenc` file outside
     * `.brulion/` and `.git/`, without following symbolic links.
     */
    fun vaultDirectoryHasNotes(vaultDir: File): Boolean {
        if (!vaultDir.exists() || !vaultDir.isDirectory) return false
        val root = vaultDir.toPath()
        var found = false
        try {
            Files.walkFileTree(
                root,
                emptySet(),
                Int.MAX_VALUE,
                object : SimpleFileVisitor<Path>() {
                    override fun preVisitDirectory(dir: Path, attrs: BasicFileAttributes): FileVisitResult {
                        if (dir == root) return FileVisitResult.CONTINUE
                        val name = dir.fileName?.toString().orEmpty()
                        if (name.equals(".brulion", ignoreCase = true) || name.equals(".git", ignoreCase = true)) {
                            return FileVisitResult.SKIP_SUBTREE
                        }
                        if (Files.isSymbolicLink(dir)) {
                            return FileVisitResult.SKIP_SUBTREE
                        }
                        return FileVisitResult.CONTINUE
                    }

                    override fun visitFile(file: Path, attrs: BasicFileAttributes): FileVisitResult {
                        if (Files.isSymbolicLink(file)) {
                            return FileVisitResult.CONTINUE
                        }
                        if (Files.isRegularFile(file, LinkOption.NOFOLLOW_LINKS)) {
                            val name = file.fileName?.toString().orEmpty().lowercase()
                            if (name.endsWith(".md") || name.endsWith(".mdenc")) {
                                found = true
                                return FileVisitResult.TERMINATE
                            }
                        }
                        return FileVisitResult.CONTINUE
                    }

                    override fun visitFileFailed(file: Path, exc: IOException): FileVisitResult =
                        FileVisitResult.CONTINUE
                },
            )
        } catch (_: IOException) {
            return false
        }
        return found
    }
}
