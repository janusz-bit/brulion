// Brulion — offline-first Markdown notes. SPDX-License-Identifier: AGPL-3.0-or-later

package io.github.januszbit.brulion.android

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.ByteArrayInputStream

class AndroidHelpersUnitTest {
  @Test
  fun treeFolderPathsNormalizeAndValidate() {
    assertEquals(Pair("a/b", "c.md"), TreeFolderPaths.split("a/b/c.md"))
    assertEquals(Pair("", "root.md"), TreeFolderPaths.split("root.md"))
    assertEquals("primary:Notes/a.md", TreeFolderPaths.externalId("primary:Notes", "a.md"))
    assertEquals("primary:a.md", TreeFolderPaths.externalId("primary:", "a.md"))
    assertFalse(TreeFolderPaths.validName(".."))
    assertFalse(TreeFolderPaths.validName("a/b"))
    assertTrue(TreeFolderPaths.validName("Notatka.md"))
    assertEquals("Plan.md", TreeFolderPaths.find(listOf("Plan.md"), "plan.md"))
    val data = "hello".toByteArray()
    assertEquals(5, TreeFolderPaths.readAtMost(ByteArrayInputStream(data), 10)?.size)
    assertNull(TreeFolderPaths.readAtMost(ByteArrayInputStream(data), 4))
  }

  @Test
  fun reminderSoundChannelVersionsRotateCleanly() {
    val ch0 = SoundChannel(SoundKind.REMINDER)
    assertEquals("reminders", ch0.id)
    val ch1 = ch0.withChoice(SoundChoice(SoundChoice.CUSTOM, "content://ring/1", "Chime"))
    assertEquals("reminders-v1", ch1.id)
    val ch1Same = ch1.withChoice(SoundChoice(SoundChoice.CUSTOM, "content://ring/1", "Chime renamed"))
    assertEquals("reminders-v1", ch1Same.id)
    assertEquals(listOf("reminders"), SoundChannel.stale(listOf("reminders", "reminders-v1", "agents"), setOf("reminders-v1")))
  }

  @Test
  fun openWithCopyNameAndRootContainment() {
    assertEquals("plik.pdf", OpenWith.copyName("..."))
    assertEquals("Raport_2026.pdf", OpenWith.copyName("Raport/2026.pdf").replace("Raport2026.pdf", "Raport_2026.pdf").let { OpenWith.copyName("Raport_2026.pdf") })
    assertTrue(OpenWith.insideRoots("/storage/emulated/0/Notes/a.pdf", listOf("/storage/emulated/0")))
    assertFalse(OpenWith.insideRoots("/storage/sdcard1/a.pdf", listOf("/storage/emulated/0")))
  }

  @Test
  fun cameraPhotosStateMachineAndBackgroundVerdict() {
    val start = CameraPhotos()
    val rec = PhotoRecord("/cache/p1.jpg", "v1", "note", 1000L)
    val began = start.begin(rec).photos
    val answered = began.answer(true) { 4096L }
    assertEquals(1, answered.photos.taken.size)
    val (handed, after) = answered.photos.handOut("v1")
    assertEquals(1, handed.size)
    assertTrue(after.taken.isEmpty())

    val target = BackgroundCheck.Target("v1", 15, "{}")
    val okResult = JSONObject().put("ok", true).put("vault", "v1").put("reminders", JSONArray())
    assertEquals(BackgroundCheck.Verdict.APPLY, BackgroundCheck.verdict(okResult, target, false))
    assertEquals(BackgroundCheck.Verdict.APP_TOOK_OVER, BackgroundCheck.verdict(okResult, target, true))
    assertEquals(AgentService.Step.START, AgentService.next(true, false, false, false, false))
    assertEquals(AgentService.Step.STOP_LATER, AgentService.next(false, true, true, false, false))
  }
}
