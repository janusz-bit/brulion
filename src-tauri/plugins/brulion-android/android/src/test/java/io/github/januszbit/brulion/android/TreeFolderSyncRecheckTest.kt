// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

import io.github.januszbit.brulion.android.TreeFolderPaths.Applied
import io.github.januszbit.brulion.android.TreeFolderPaths.FileState
import io.github.januszbit.brulion.android.TreeFolderPaths.MTIME_TOLERANCE_MS
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import java.io.File
import java.nio.file.Files

/**
 * The SAF folder sync (`TreeFolder.syncFolder`) rechecks a file right before it deletes or replaces
 * it: the app keeps autosaving while a sync runs, and an edit saved after the listing must survive.
 */
class TreeFolderSyncRecheckTest {
  private val t0 = 1_700_000_000_000L
  private val oldText = "Stara treść notatki"
  private val newText = "Nowa treść ąćęłńóśźż"
  private val folderText = "Treść z folderu: zażółć gęślą jaźń".toByteArray(Charsets.UTF_8)

  private lateinit var root: File
  private lateinit var note: File

  @Before
  fun setUp() {
    root = Files.createTempDirectory("brulion-saf-recheck").toFile()
    note = File(root, "Dziennik/żółć ąćęłńóśźż.md")
    note.parentFile!!.mkdirs()
  }

  @After
  fun tearDown() {
    root.deleteRecursively()
  }

  private fun write(file: File, text: String, mtime: Long) {
    file.writeText(text, Charsets.UTF_8)
    assertTrue(file.setLastModified(mtime))
  }

  /** The note as the sync's listing saw it. */
  private fun listed(): FileState {
    write(note, oldText, t0)
    return FileState(note.lastModified(), note.length())
  }

  private fun leftovers() = note.parentFile!!.listFiles()!!.filter { it.name.startsWith(".brulion-tmp-") }

  private fun assertEditKept(expected: String = newText) {
    assertTrue(note.isFile)
    assertEquals(expected, note.readText(Charsets.UTF_8))
    assertEquals(emptyList<File>(), leftovers())
  }

  /** Edits saved after the listing: newer and longer, same time but longer, same length but later. */
  private val edits: List<Pair<String, (File) -> Unit>> =
    listOf(
      "newer mtime, other length" to { f -> write(f, newText, t0 + 60_000) },
      "same mtime, other length" to { f -> write(f, newText, t0) },
      "same length, mtime past the tolerance" to { f ->
        write(f, oldText.replace('S', 'Ś').substring(0, oldText.length - 1), t0 + MTIME_TOLERANCE_MS + 1)
      }
    )

  @Test
  fun anEditSavedAfterTheListingIsNeverDeleted() {
    for ((name, edit) in edits) {
      val planned = listed()
      edit(note)
      val text = note.readText(Charsets.UTF_8)
      if (name.startsWith("same length")) assertEquals(planned.size, note.length())
      assertEquals(name, Applied.CHANGED, TreeFolderPaths.applyLocalDelete(note, planned))
      assertEditKept(text)
    }
  }

  @Test
  fun anEditSavedAfterTheListingIsNeverOverwrittenByAPull() {
    for ((name, edit) in edits) {
      val planned = listed()
      edit(note)
      val text = note.readText(Charsets.UTF_8)
      assertEquals(name, Applied.CHANGED, TreeFolderPaths.applyLocalPull(note, planned, folderText))
      assertEditKept(text)
    }
  }

  @Test
  fun aNoteCreatedAfterTheListingIsNotOverwrittenByAPull() {
    // The listing had no such note (planned null); the user created it before the pull got to it.
    write(note, newText, t0)
    assertEquals(Applied.CHANGED, TreeFolderPaths.applyLocalPull(note, null, folderText))
    assertEditKept()
    assertEquals(Applied.CHANGED, TreeFolderPaths.applyLocalDelete(note, null))
    assertEditKept()
  }

  @Test
  fun aNoteDeletedAfterTheListingIsNotBroughtBackByAPull() {
    val planned = listed()
    assertTrue(note.delete())
    assertEquals(Applied.CHANGED, TreeFolderPaths.applyLocalPull(note, planned, folderText))
    assertFalse(note.exists())
    // A local deletion of a note already gone is done.
    assertEquals(Applied.DONE, TreeFolderPaths.applyLocalDelete(note, planned))
  }

  @Test
  fun anEditLandingWhileThePulledBytesAreWrittenIsKept() {
    val planned = listed()
    // The second check runs once the folder's bytes are in the temp file, just before the rename.
    val replaced =
      TreeFolderPaths.writeAtomic(note, folderText) {
        write(note, newText, t0 + 60_000)
        TreeFolderPaths.fileMatchesPlanned(note, planned)
      }
    assertFalse(replaced)
    assertEditKept()
  }

  @Test
  fun anUnchangedNoteWithinTheToleranceIsDeletedAndPulled() {
    var planned = listed()
    assertTrue(note.setLastModified(t0 + MTIME_TOLERANCE_MS - 500))
    assertTrue(TreeFolderPaths.fileMatchesPlanned(note, planned))
    assertEquals(Applied.DONE, TreeFolderPaths.applyLocalPull(note, planned, folderText))
    assertEquals(String(folderText, Charsets.UTF_8), note.readText(Charsets.UTF_8))
    assertEquals(emptyList<File>(), leftovers())

    planned = listed()
    assertTrue(note.setLastModified(t0 - MTIME_TOLERANCE_MS))
    assertEquals(Applied.DONE, TreeFolderPaths.applyLocalDelete(note, planned))
    assertFalse(note.exists())

    // A note new in the folder, still absent locally, is pulled (its folder created).
    val fresh = File(root, "Nowe/ćma.md")
    assertEquals(Applied.DONE, TreeFolderPaths.applyLocalPull(fresh, null, folderText))
    assertEquals(String(folderText, Charsets.UTF_8), fresh.readText(Charsets.UTF_8))
  }

  @Test
  fun aFolderInPlaceOfTheNoteIsAChange() {
    val planned = listed()
    assertTrue(note.delete())
    assertTrue(note.mkdir())
    assertFalse(TreeFolderPaths.fileMatchesPlanned(note, planned))
    assertEquals(Applied.CHANGED, TreeFolderPaths.applyLocalPull(note, planned, folderText))
    assertEquals(Applied.CHANGED, TreeFolderPaths.applyLocalDelete(note, planned))
    assertTrue(note.isDirectory)
  }

  @Test
  fun theFolderCopyIsRecheckedBeforeItIsDeletedOrReplaced() {
    val planned = FileState(t0, 120)
    fun matches(now: FileState?, was: FileState? = planned) = TreeFolderPaths.remoteMatchesPlanned(now, was)
    // Changed since the listing.
    assertFalse("other size", matches(FileState(t0, 121)))
    assertFalse("later past the tolerance", matches(FileState(t0 + MTIME_TOLERANCE_MS + 1, 120)))
    assertFalse("earlier past the tolerance", matches(FileState(t0 - MTIME_TOLERANCE_MS - 1, 120)))
    assertFalse("gone from the folder", matches(null))
    assertFalse("appeared in the folder", matches(FileState(t0, 120), null))
    // Unchanged.
    assertTrue("same", matches(FileState(t0, 120)))
    assertTrue("within the tolerance", matches(FileState(t0 + MTIME_TOLERANCE_MS, 120)))
    assertTrue("still absent", matches(null, null))
    // A provider without modification times (0) is judged by size alone.
    assertTrue("no time now", matches(FileState(0, 120)))
    assertTrue("no time listed", matches(FileState(t0 + 60_000, 120), FileState(0, 120)))
    assertTrue("no time at all", matches(FileState(0, 120), FileState(0, 120)))
    assertFalse("no time, other size", matches(FileState(0, 121), FileState(0, 120)))
  }
}
