// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

import io.github.januszbit.brulion.android.TreeFolderPaths.FileState
import io.github.januszbit.brulion.android.TreeFolderPaths.SyncedFile
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.nio.file.Files

/** The three-way plan of the SAF folder sync (`TreeFolder.syncFolder`) and its saved snapshot. */
class TreeFolderPlanTest {
  private val t0 = 1_700_000_000_000L
  private val later = t0 + 60_000L

  private fun state(mtime: Long = t0, size: Long = 10) = FileState(mtime, size)

  /** Synced last time: both sides as [state] gives them. */
  private fun synced(mtime: Long = t0, size: Long = 10) = SyncedFile(mtime, size, mtime, size)

  private fun many(prefix: String, n: Int): Map<String, FileState> = (1..n).associate { "$prefix/n$it.md" to state() }

  @Test
  fun deletedLocallyAndUnchangedRemotelyIsDeletedRemotely() {
    val p =
      TreeFolderPaths.plan(
        previous = mapOf("Notatki/stara.md" to synced(), "Notatki/inna.md" to synced()),
        local = mapOf("Notatki/inna.md" to state()),
        remote = mapOf("Notatki/stara.md" to state(), "Notatki/inna.md" to state()),
        direction = "both"
      )
    assertEquals(listOf("Notatki/stara.md"), p.deleteRemote)
    assertEquals(emptyList<String>(), p.deleteLocal)
    assertEquals(emptyList<String>(), p.pull)
    assertEquals(emptyList<String>(), p.push)
    assertEquals(emptyList<String>(), p.held)
    assertEquals(setOf("Notatki/inna.md"), p.keep.keys)
  }

  @Test
  fun deletedRemotelyAndUnchangedLocallyIsDeletedLocally() {
    val p =
      TreeFolderPaths.plan(
        previous = mapOf("Notatki/stara.md" to synced(), "Notatki/inna.md" to synced()),
        local = mapOf("Notatki/stara.md" to state(), "Notatki/inna.md" to state()),
        remote = mapOf("Notatki/inna.md" to state()),
        direction = "both"
      )
    assertEquals(listOf("Notatki/stara.md"), p.deleteLocal)
    assertEquals(emptyList<String>(), p.deleteRemote)
    assertEquals(emptyList<String>(), p.pull)
    assertEquals(emptyList<String>(), p.push)
  }

  @Test
  fun unchangedWithinTheTwoSecondToleranceStillCountsAsUnchanged() {
    // FAT/exFAT SD cards keep modification times in 2 s steps.
    val p =
      TreeFolderPaths.plan(
        previous = mapOf("a.md" to SyncedFile(t0, 10, t0 + 1, 10)),
        local = emptyMap(),
        remote = mapOf("a.md" to state(t0 + 1_999, 10)),
        direction = "both"
      )
    assertEquals(listOf("a.md"), p.deleteRemote)
  }

  @Test
  fun deletedLocallyButEditedRemotelyIsPulledBack() {
    val previous = mapOf("Notatki/stara.md" to synced(), "Notatki/inna.md" to synced())
    val local = mapOf("Notatki/inna.md" to state())
    for (edited in listOf(state(later, 10), state(t0, 11))) {
      val p =
        TreeFolderPaths.plan(previous, local, mapOf("Notatki/stara.md" to edited, "Notatki/inna.md" to state()), "both")
      assertEquals(listOf("Notatki/stara.md"), p.pull)
      assertEquals(emptyList<String>(), p.deleteRemote)
      assertEquals(emptyList<String>(), p.deleteLocal)
    }
  }

  @Test
  fun deletedRemotelyButEditedLocallyIsPushedBack() {
    val p =
      TreeFolderPaths.plan(
        previous = mapOf("Notatki/stara.md" to synced(), "Notatki/inna.md" to synced()),
        local = mapOf("Notatki/stara.md" to state(later, 12), "Notatki/inna.md" to state()),
        remote = mapOf("Notatki/inna.md" to state()),
        direction = "both"
      )
    assertEquals(listOf("Notatki/stara.md"), p.push)
    assertEquals(emptyList<String>(), p.deleteLocal)
    assertEquals(emptyList<String>(), p.deleteRemote)
  }

  @Test
  fun firstRunDeletesNothingAndCopiesBothWays() {
    for (previous in listOf(null, emptyMap<String, SyncedFile>())) {
      val p =
        TreeFolderPaths.plan(
          previous = previous,
          local = mapOf("tylko-lokalnie.md" to state(), "oba.md" to state(later)),
          remote = mapOf("tylko-zdalnie.md" to state(), "oba.md" to state(t0)),
          direction = "both"
        )
      assertEquals(emptyList<String>(), p.deleteLocal)
      assertEquals(emptyList<String>(), p.deleteRemote)
      assertEquals(listOf("tylko-zdalnie.md"), p.pull)
      assertEquals(listOf("oba.md", "tylko-lokalnie.md"), p.push)
    }
  }

  @Test
  fun bothSidesUnchangedSinceTheLastRunCopyNothing() {
    // After a push the folder's copy is newer than the local one; it must not bounce back.
    val p =
      TreeFolderPaths.plan(
        previous = mapOf("a.md" to SyncedFile(t0, 10, later, 10)),
        local = mapOf("a.md" to state(t0)),
        remote = mapOf("a.md" to state(later)),
        direction = "both"
      )
    assertEquals(emptyList<String>(), p.pull)
    assertEquals(emptyList<String>(), p.push)
    assertEquals(SyncedFile(t0, 10, later, 10), p.keep["a.md"])
  }

  @Test
  fun anEditOnOneSideIsCopiedToTheOther() {
    val previous = mapOf("a.md" to synced(), "b.md" to synced())
    val p =
      TreeFolderPaths.plan(
        previous,
        local = mapOf("a.md" to state(later, 20), "b.md" to state()),
        remote = mapOf("a.md" to state(), "b.md" to state(later, 30)),
        direction = "both"
      )
    assertEquals(listOf("a.md"), p.push)
    assertEquals(listOf("b.md"), p.pull)
  }

  @Test
  fun pullNeverDeletesInTheFolderAndPushNeverDeletesLocally() {
    val previous = mapOf("gone-local.md" to synced(), "gone-remote.md" to synced(), "kept.md" to synced())
    val local = mapOf("gone-remote.md" to state(), "kept.md" to state(), "new-local.md" to state())
    val remote = mapOf("gone-local.md" to state(), "kept.md" to state(), "new-remote.md" to state())

    val pull = TreeFolderPaths.plan(previous, local, remote, "pull")
    assertEquals(emptyList<String>(), pull.deleteRemote)
    assertEquals(listOf("gone-remote.md"), pull.deleteLocal)
    assertEquals(listOf("gone-local.md", "new-remote.md"), pull.pull)
    assertEquals(emptyList<String>(), pull.push)

    val push = TreeFolderPaths.plan(previous, local, remote, "push")
    assertEquals(emptyList<String>(), push.deleteLocal)
    assertEquals(listOf("gone-local.md"), push.deleteRemote)
    assertEquals(listOf("gone-remote.md", "new-local.md"), push.push)
    assertEquals(emptyList<String>(), push.pull)

    val both = TreeFolderPaths.plan(previous, local, remote, "both")
    assertEquals(listOf("gone-remote.md"), both.deleteLocal)
    assertEquals(listOf("gone-local.md"), both.deleteRemote)
    assertEquals(listOf("new-remote.md"), both.pull)
    assertEquals(listOf("new-local.md"), both.push)
  }

  @Test
  fun anEditTheDirectionCannotCarryIsRememberedForALaterRun() {
    val previous = mapOf("a.md" to synced())
    val p = TreeFolderPaths.plan(previous, mapOf("a.md" to state(later, 20)), mapOf("a.md" to state()), "pull")
    assertEquals(emptyList<String>(), p.push)
    assertEquals(synced(), p.keep["a.md"])
    val next = TreeFolderPaths.plan(p.keep, mapOf("a.md" to state(later, 20)), mapOf("a.md" to state()), "both")
    assertEquals(listOf("a.md"), next.push)
  }

  @Test
  fun anEmptiedFolderDoesNotWipeTheNotebook() {
    val notes = many("Notatki", 40)
    val previous = notes.mapValues { synced() }
    val p = TreeFolderPaths.plan(previous, local = notes, remote = emptyMap(), direction = "both")
    assertEquals(emptyList<String>(), p.deleteLocal)
    assertEquals(emptyList<String>(), p.push)
    assertEquals(40, p.held.size)
    assertNotNull(p.heldReason)
    // The held files stay in the snapshot, so the next run sees the same picture again.
    assertEquals(previous, p.keep)
  }

  @Test
  fun anEmptiedNotebookDoesNotWipeTheFolder() {
    val notes = many("Dziennik", 3)
    val previous = notes.mapValues { synced() }
    val p = TreeFolderPaths.plan(previous, local = emptyMap(), remote = notes, direction = "both")
    assertEquals(emptyList<String>(), p.deleteRemote)
    assertEquals(emptyList<String>(), p.pull)
    assertEquals(3, p.held.size)
  }

  @Test
  fun anEmptiedSideHoldsDeletionsEvenWithNewFilesBeside() {
    val notes = many("Notatki", 5)
    val previous = notes.mapValues { synced() }
    val p = TreeFolderPaths.plan(previous, local = notes + many("Nowe", 20), remote = emptyMap(), direction = "both")
    assertEquals(emptyList<String>(), p.deleteLocal)
    assertEquals(5, p.held.size)
    assertEquals(20, p.push.size)
  }

  @Test
  fun aLargeShareOfDeletionsIsHeldButAFewAreNot() {
    val notes = many("Notatki", 40)
    val previous = notes.mapValues { synced() }
    val fifteenGone = notes.keys.sorted().drop(15).associateWith { state() }
    val held = TreeFolderPaths.plan(previous, local = fifteenGone, remote = notes, direction = "both")
    assertEquals(emptyList<String>(), held.deleteRemote)
    assertEquals(15, held.held.size)

    val threeGone = notes.keys.sorted().drop(3).associateWith { state() }
    val applied = TreeFolderPaths.plan(previous, local = threeGone, remote = notes, direction = "both")
    assertEquals(3, applied.deleteRemote.size)
    assertEquals(emptyList<String>(), applied.held)
  }

  @Test
  fun anIncompleteListingDeletesNothing() {
    val p =
      TreeFolderPaths.plan(
        previous = mapOf("a.md" to synced(), "b.md" to synced(), "c.md" to synced()),
        local = mapOf("b.md" to state(), "c.md" to state()),
        remote = mapOf("a.md" to state(), "b.md" to state(), "c.md" to state()),
        direction = "both",
        listingsComplete = false
      )
    assertEquals(emptyList<String>(), p.deleteRemote)
    assertEquals(listOf("a.md"), p.held)
  }

  @Test
  fun massDeletionRuleMatchesBrulionSync() {
    assertFalse(TreeFolderPaths.tripsMassDeletionGuard(0, 0))
    assertFalse(TreeFolderPaths.tripsMassDeletionGuard(1, 1))
    assertTrue(TreeFolderPaths.tripsMassDeletionGuard(2, 2))
    assertFalse(TreeFolderPaths.tripsMassDeletionGuard(9, 10))
    assertFalse(TreeFolderPaths.tripsMassDeletionGuard(10, 40))
    assertTrue(TreeFolderPaths.tripsMassDeletionGuard(11, 40))
  }

  @Test
  fun polishNamesAndNestedFoldersArePlannedAndSaved() {
    val zolc = "Notatki/żółć.md"
    val dziennik = "Dziennik/2026/Zażółć gęślą jaźń — ąćęłńóśźż.md"
    val previous = mapOf(zolc to synced(), dziennik to synced(), "inna.md" to synced())
    val p =
      TreeFolderPaths.plan(
        previous,
        local = mapOf(dziennik to state(), "inna.md" to state()),
        remote = mapOf(zolc to state(), "inna.md" to state()),
        direction = "both"
      )
    assertEquals(listOf(zolc), p.deleteRemote)
    assertEquals(listOf(dziennik), p.deleteLocal)

    val json = TreeFolderPaths.encodeSnapshot(previous)
    assertEquals(previous, TreeFolderPaths.decodeSnapshot(json))
  }

  @Test
  fun snapshotSurvivesAFileRoundTripAndBadFilesMeanAFirstRun() {
    val dir = Files.createTempDirectory("brulion-saf-snapshot").toFile()
    try {
      val file = java.io.File(dir, "saf-sync/abc.json")
      assertNull(TreeFolderPaths.loadSnapshot(file))
      val files = mapOf("Notatki/żółć.md" to SyncedFile(t0, 3, later, 4))
      TreeFolderPaths.saveSnapshot(file, files)
      assertEquals(files, TreeFolderPaths.loadSnapshot(file))
      assertEquals(listOf("abc.json"), file.parentFile.list()!!.toList())

      val text = file.readText()
      file.writeText(text.substring(0, text.length / 2))
      assertNull(TreeFolderPaths.loadSnapshot(file))
      file.writeText("")
      assertNull(TreeFolderPaths.loadSnapshot(file))
      file.writeText("[1, 2]")
      assertNull(TreeFolderPaths.loadSnapshot(file))
      file.writeText("""{"version": 99, "files": {}}""")
      assertNull(TreeFolderPaths.loadSnapshot(file))
    } finally {
      dir.deleteRecursively()
    }
    assertNull(TreeFolderPaths.decodeSnapshot(null))
    assertNull(TreeFolderPaths.decodeSnapshot("{\"version\":1,\"files\":{\"a.md\":{\"lm\":\"x\"}}"))
  }

  @Test
  fun unsafePathsAreNeverPlannedNorLoaded() {
    for (bad in listOf("../escape.md", "a/../../escape.md", "/abs.md", "", "a//b.md", "a/./b.md", "a/", "nul\u0000.md")) {
      assertFalse(bad, TreeFolderPaths.safeRelative(bad))
    }
    assertTrue(TreeFolderPaths.safeRelative("Notatki/żółć.md"))
    val p =
      TreeFolderPaths.plan(
        previous = mapOf("../escape.md" to synced(), "ok.md" to synced()),
        local = mapOf("ok.md" to state(), "../local.md" to state()),
        remote = mapOf("../escape.md" to state(), "ok.md" to state(), "a/../../remote.md" to state()),
        direction = "both"
      )
    assertEquals(emptyList<String>(), p.deleteRemote)
    assertEquals(emptyList<String>(), p.pull)
    assertEquals(emptyList<String>(), p.push)
    assertEquals(setOf("ok.md"), p.keep.keys)
    val loaded =
      TreeFolderPaths.decodeSnapshot(
        """{"version":1,"files":{"../escape.md":{"lm":1,"ls":1,"rm":1,"rs":1},"ok.md":{"lm":1,"ls":2,"rm":3,"rs":4}}}"""
      )
    assertEquals(mapOf("ok.md" to SyncedFile(1, 2, 3, 4)), loaded)
  }

  @Test
  fun snapshotKeyDependsOnFolderAndNotebook() {
    val a = TreeFolderPaths.snapshotKey("content://com.android.externalstorage.documents/tree/primary%3ASync", "/data/notes")
    assertEquals(a, TreeFolderPaths.snapshotKey("content://com.android.externalstorage.documents/tree/primary%3ASync", "/data/notes"))
    assertNotEquals(a, TreeFolderPaths.snapshotKey("content://com.android.externalstorage.documents/tree/primary%3AOther", "/data/notes"))
    assertNotEquals(a, TreeFolderPaths.snapshotKey("content://com.android.externalstorage.documents/tree/primary%3ASync", "/data/other"))
    assertTrue(a.matches(Regex("[0-9a-f]{64}")))
  }

  private val turtle = "Notatki/żółw ąćęłńóśźż.md"

  /**
   * [rel] is never recorded as in sync while its two copies differ in size: it is a conflict (the
   * copy about to be replaced is kept beside it), whatever the direction.
   */
  private fun assertNotSilentlyKept(p: TreeFolderPaths.SyncPlan, rel: String, label: String) {
    val kept = p.keep[rel]
    assertTrue("$label: kept with different sizes: $kept", kept == null || kept.localSize == kept.remoteSize)
    assertEquals(label, listOf(rel), p.conflicts)
    assertNull(label, kept)
    assertEquals(label, emptyList<String>(), p.pull)
    assertEquals(label, emptyList<String>(), p.push)
  }

  @Test
  fun firstRunWithDifferentSizesWithinTheToleranceIsNotRecordedAsSynced() {
    for (direction in listOf("both", "pull", "push")) {
      val p = TreeFolderPaths.plan(null, mapOf(turtle to state(t0, 5)), mapOf(turtle to state(t0 + 1_500, 9)), direction)
      assertNotSilentlyKept(p, turtle, direction)
    }
  }

  @Test
  fun bothEditedWithDifferentSizesWithinTheToleranceIsNotRecordedAsSynced() {
    for (direction in listOf("both", "pull", "push")) {
      val p =
        TreeFolderPaths.plan(
          mapOf(turtle to synced()),
          mapOf(turtle to state(later + 1_000, 5)),
          mapOf(turtle to state(later, 9)),
          direction
        )
      assertNotSilentlyKept(p, turtle, direction)
    }
  }

  @Test
  fun sameSizeWithinTheToleranceStaysInSyncWithoutCopies() {
    for (previous in listOf(null, mapOf(turtle to synced()))) {
      for (direction in listOf("both", "pull", "push")) {
        val p = TreeFolderPaths.plan(previous, mapOf(turtle to state(later, 7)), mapOf(turtle to state(later + 1_999, 7)), direction)
        assertEquals(emptyList<String>(), p.pull)
        assertEquals(emptyList<String>(), p.push)
        assertEquals(SyncedFile(later, 7, later + 1_999, 7), p.keep[turtle])
      }
    }
  }

  @Test
  fun aClearlyNewerCopyStillWinsWithoutAConflict() {
    val p = TreeFolderPaths.plan(null, mapOf(turtle to state(t0, 5)), mapOf(turtle to state(t0 + 2_001, 9)), "both")
    assertEquals(listOf(turtle), p.pull)
    assertEquals(emptyList<String>(), p.conflicts)
  }

  @Test
  fun conflictCopiesAreNamedAsBrulionSyncNamesThem() {
    assertEquals(
      "Notatki/żółw ąćęłńóśźż.conflict-Pixel-9-Pro-20261216-142233.md",
      TreeFolderPaths.conflictCopyPath(turtle, "Pixel 9 Pro", "20261216-142233")
    )
    assertEquals(
      "Notatki/żółw ąćęłńóśźż.conflict-Pixel-9-Pro-20261216-142233 2.md",
      TreeFolderPaths.conflictCopyPath(
        turtle,
        "Pixel 9 Pro",
        "20261216-142233",
        setOf("Notatki/żółw ąćęłńóśźż.conflict-Pixel-9-Pro-20261216-142233.md")
      )
    )
    assertEquals("a.b/README.conflict-x-20261216-142233", TreeFolderPaths.conflictCopyPath("a.b/README", "x", "20261216-142233"))
    assertEquals(".hidden.conflict-x-20261216-142233", TreeFolderPaths.conflictCopyPath(".hidden", "x", "20261216-142233"))
    assertEquals("Mój-laptop", TreeFolderPaths.sanitizeDeviceName("  Mój  laptop!! "))
    assertEquals("urzadzenie", TreeFolderPaths.sanitizeDeviceName("/ ."))
    assertEquals(40, TreeFolderPaths.sanitizeDeviceName("x".repeat(60)).length)
    assertTrue(TreeFolderPaths.safeRelative(TreeFolderPaths.conflictCopyPath(turtle, "a/../b", "20261216-142233")))
  }
}
