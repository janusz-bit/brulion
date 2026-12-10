// Brulion — offline-first Markdown notes. SPDX-License-Identifier: AGPL-3.0-or-later

package io.github.januszbit.brulion.android

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ShareAndAutomationTest {
  @Test
  fun shareIntentChecksAuthorityMimeAndSafeNames() {
    assertTrue(ShareIntent.isOwnAuthority("0@io.github.januszbit.brulion.brulionprovider", "io.github.januszbit.brulion"))
    assertFalse(ShareIntent.isOwnAuthority("com.example.provider", "io.github.januszbit.brulion"))
    assertTrue(ShareIntent.isSupported("note.md", null))
    assertTrue(ShareIntent.isSupported("photo.jpg", "image/jpeg"))
    assertTrue(ShareIntent.isSupported("doc.pdf", "application/pdf"))
    assertFalse(ShareIntent.isSupported("archive.bin", "application/octet-stream"))
    assertEquals("shared-0.txt", ShareIntent.copyName("...", 0))
    assertEquals("hello_world.md", ShareIntent.copyName("hello/world.md", 1))
  }

  @Test
  fun automationParsesUrisAndParameters() {
    assertTrue(Automation.isBrulionUri("brulion://today"))
    assertTrue(Automation.isBrulionUri("WEB+BRULION://open?path=Test.md"))
    assertEquals("open", Automation.actionOf("brulion://x-callback-url/open?path=Plan.md"))
    assertEquals("Plan.md", Automation.paramOf("brulion://open?path=Plan.md", "path"))
    assertEquals("Call mom", Automation.taskTitle("- [ ] Call mom 📅 2026-10-14 ⏰ 18:00"))
    assertTrue(Automation.needsWindow("brulion://today"))
    assertFalse(Automation.needsWindow("brulion://capture?text=Hi&key=secret"))
  }

  @Test
  fun slideGestureThresholdsMatchSpec() {
    assertEquals(SlideGesture.Choice.NONE, SlideGesture.choice(0f, 100f))
    assertEquals(SlideGesture.Choice.NONE, SlideGesture.choice(69f, 100f))
    assertEquals(SlideGesture.Choice.OK, SlideGesture.choice(70f, 100f))
    assertEquals(SlideGesture.Choice.SNOOZE, SlideGesture.choice(-70f, 100f))
    assertEquals(1f, SlideGesture.progress(200f, 100f), 0.0001f)
  }
}
