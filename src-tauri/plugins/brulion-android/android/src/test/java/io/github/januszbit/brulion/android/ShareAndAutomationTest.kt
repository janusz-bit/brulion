// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.nio.file.Files
import java.util.Locale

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
  fun backgroundAutomationReadsKeyAndPolicyFromRustsConfigDirNotFilesDir() {
    // The real Android layout: Rust writes into Tauri's app_config_dir() (= Context.getDataDir()),
    // and filesDir is <dataDir>/files beside it.
    val dataDir = Files.createTempDirectory("brulion-data-dir").toFile()
    try {
      val filesDir = File(dataDir, "files").apply { mkdirs() }
      val root = "/storage/emulated/0/Brulion ąćęłńóśźż"
      val validKey = "abcdefghijklmnopqrstuvwxyz234567"
      File(dataDir, "shell-state.json").writeText("""{"uriPolicy":"key","schedules":[]}""", Charsets.UTF_8)
      File(dataDir, "secrets").mkdirs()
      File(dataDir, "secrets/automation-keys.json").writeText("""{"$root":"$validKey"}""", Charsets.UTF_8)

      // The key store is keyed by the notebook's root path, which the widget snapshot carries as
      // vault.id (brulion-app-shell widgets_bridge: vault_id = vault.root_path()).
      val snapshot = WidgetSnapshot.parse(
        """{"version":1,"vault":{"id":"$root","name":"Brulion ąćęłńóśźż","root":"$root"}}"""
      )
      val vaultId = snapshot.vault?.id.orEmpty()
      assertEquals(root, vaultId)

      val configDir = Automation.appConfigDirFromFilesDir(filesDir)
      assertEquals(
        Automation.KeyVerdict.VALID,
        Automation.verifyKey(configDir, vaultId, "brulion://capture?text=Zażółć&key=$validKey")
      )
      assertEquals(
        Automation.KeyVerdict.WRONG_KEY,
        Automation.verifyKey(configDir, vaultId, "brulion://capture?text=Zażółć&key=zlyklucz-zlyklucz-zlyklucz-1234")
      )
      assertEquals(
        Automation.KeyVerdict.KEY_REQUIRED,
        Automation.verifyKey(configDir, vaultId, "brulion://capture?text=Zażółć")
      )

      File(dataDir, "shell-state.json").writeText("""{"uriPolicy":"off"}""", Charsets.UTF_8)
      assertEquals("off", Automation.readUriPolicy(configDir))
      assertEquals(
        Automation.KeyVerdict.LINKS_OFF,
        Automation.verifyKey(configDir, vaultId, "brulion://capture?text=Zażółć&key=$validKey")
      )

      assertEquals(dataDir.absoluteFile, configDir)
      // filesDir itself holds neither file, so reading there would miss both.
      assertEquals("ask", Automation.readUriPolicy(filesDir))
      assertEquals("", Automation.readStoredKey(filesDir, vaultId))
      assertNull(Automation.appConfigDirFromFilesDir(null))
    } finally {
      dataDir.deleteRecursively()
    }
  }

  @Test
  fun automationVerifiesKeysAndPolicyBeforeBackgroundWrites() {
    val dir = Files.createTempDirectory("brulion-auto-key-test").toFile()
    try {
      val secrets = File(dir, "secrets").apply { mkdirs() }
      val validKey = "abcdefghijklmnopqrstuvwxyz234567"
      File(secrets, "automation-keys.json").writeText("""{"vault-1":"$validKey","short-vault":"too-short"}""")

      // Missing key is rejected even under default "ask" policy in background.
      assertEquals(
        Automation.KeyVerdict.KEY_REQUIRED,
        Automation.verifyKey(dir, "vault-1", "brulion://capture?text=hello")
      )
      // Wrong key or short/unconfigured vault key is rejected.
      assertEquals(
        Automation.KeyVerdict.WRONG_KEY,
        Automation.verifyKey(dir, "vault-1", "brulion://capture?text=hello&key=wrongkeywrongkeywrongkey12345678")
      )
      assertEquals(
        Automation.KeyVerdict.WRONG_KEY,
        Automation.verifyKey(dir, "short-vault", "brulion://capture?text=hello&key=too-short")
      )
      // Matching key (case-insensitive with surrounding whitespace) passes.
      assertEquals(
        Automation.KeyVerdict.VALID,
        Automation.verifyKey(dir, "vault-1", "brulion://capture?text=hello&key=${validKey.uppercase(Locale.ROOT)}")
      )
      // Policy "off" rejects even with a valid key.
      File(dir, "shell-state.json").writeText("""{"uriPolicy":"off"}""")
      assertEquals(
        Automation.KeyVerdict.LINKS_OFF,
        Automation.verifyKey(dir, "vault-1", "brulion://capture?text=hello&key=$validKey")
      )
    } finally {
      dir.deleteRecursively()
    }
  }

  @Test
  fun automationQuickAddPreservesTaskTimeAndAlarmAndRefusesLossyParams() {
    val now = YmdDateTime(YmdDate(2026, 12, 12), HmTime(10, 0))
    val validKey = "abcdefghijklmnopqrstuvwxyz234567"

    // Simple note capture works losslessly.
    val note = Automation.toQuickAddAction("brulion://capture?text=Quick+idea&key=$validKey", "req-1", now)
    assertNotNull(note)
    assertEquals(WidgetAction.KIND_NOTE, note!!.kind)
    assertEquals("Quick idea", note.text)

    // Task with due + time + alarm passes time and alarm accurately instead of hardcoding "".
    val timedTask = Automation.toQuickAddAction(
      "brulion://task?text=Call+dentist&due=2026-12-15&time=14:30&alarm=true&key=$validKey",
      "req-2",
      now
    )
    assertNotNull(timedTask)
    assertEquals(WidgetAction.KIND_TASK, timedTask!!.kind)
    assertEquals("2026-12-15", timedTask.date)
    assertEquals("14:30", timedTask.time)
    assertTrue(timedTask.alarm)

    // Task with full remind timestamp also maps cleanly.
    val remindTask = Automation.toQuickAddAction(
      "brulion://task?text=Standup&remind=2026-12-16%2009:15&alarm=true&key=$validKey",
      "req-3",
      now
    )
    assertNotNull(remindTask)
    assertEquals("2026-12-16", remindTask!!.date)
    assertEquals("09:15", remindTask.time)
    assertTrue(remindTask.alarm)

    // Any extra parameter that QuickAdd cannot represent returns null instead of being dropped.
    val lossyUris = listOf(
      "brulion://append?text=Hi&page=Work&key=$validKey",
      "brulion://append?text=Hi&heading=Inbox&key=$validKey",
      "brulion://append?text=Hi&file=notes/a.md&key=$validKey",
      "brulion://append?text=Hi&path=notes/a.md&key=$validKey",
      "brulion://task?text=Hi&priority=high&key=$validKey",
      "brulion://task?text=Hi&every=daily&key=$validKey",
      "brulion://task?text=Hi&scheduled=2026-12-15&key=$validKey",
      "brulion://task?text=Hi&start=2026-12-15&key=$validKey",
      "brulion://task?text=Hi&vault=other&key=$validKey",
      "brulion://task?text=Hi&notebook=work&key=$validKey",
      "brulion://task?text=Hi&alarm=true&key=$validKey", // alarm without time would be dropped
      "brulion://task?text=Hi&remind=10m&key=$validKey", // relative remind needs full parser
      "brulion://note?text=Hi&time=09:00&key=$validKey" // note ignores time
    )
    for (uri in lossyUris) {
      assertNull("Expected null for lossy URI: $uri", Automation.toQuickAddAction(uri, "req-x", now))
    }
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
