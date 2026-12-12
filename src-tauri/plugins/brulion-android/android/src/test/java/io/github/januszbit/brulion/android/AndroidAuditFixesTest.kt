// Brulion — offline-first Markdown notes. SPDX-License-Identifier: AGPL-3.0-or-later

package io.github.januszbit.brulion.android

import android.media.RingtoneManager
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.io.IOException
import java.io.RandomAccessFile
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.nio.file.Files

/** Pure JVM unit tests for Android audit bug fixes across sounds, audio, lock, SAF sync, spellcheck, and widgets. */
class AndroidAuditFixesTest {
  @Test
  fun reminderSoundsHandleNullDefaultUriAndSilentCurrentUri() {
    // Silent / no-ringtone devices return null from RingtoneManager.getDefaultUri.
    assertNull(ReminderSounds.resolveDefault<String>(SoundKind.REMINDER) { null })
    assertNull(ReminderSounds.resolveDefault<String>(SoundKind.ALARM) { null })

    // Alarm falls back from TYPE_ALARM to TYPE_RINGTONE when TYPE_ALARM is null.
    val alarmFallback = ReminderSounds.resolveDefault(SoundKind.ALARM) { type ->
      if (type == RingtoneManager.TYPE_RINGTONE) "content://ringtone/fallback" else null
    }
    assertEquals("content://ringtone/fallback", alarmFallback)

    // resolveSound returns null cleanly when default URI is null or mode is SILENT / VIBRATE.
    assertNull(
      ReminderSounds.resolveSound(SoundKind.REMINDER, SoundChoice(), { it }, { null })
    )
    assertNull(
      ReminderSounds.resolveSound(SoundKind.ALARM, SoundChoice(SoundChoice.SILENT), { it }, { "content://alarm" })
    )
    assertEquals(
      "content://custom/1",
      ReminderSounds.resolveSound(SoundKind.REMINDER, SoundChoice(SoundChoice.CUSTOM, "content://custom/1"), { it }, { null })
    )

    // fromPicker handles nullable defaultUri without throwing or falsely matching "null".
    assertEquals(SoundChoice(SoundChoice.CUSTOM, "content://ring/1", "Chime"), SoundChoice.fromPicker("content://ring/1", null, "Chime"))
    assertEquals(SoundChoice(SoundChoice.SILENT), SoundChoice.fromPicker(null, null, ""))
    assertEquals(SoundChoice(), SoundChoice.fromPicker("", null, ""))

    // fromCurrentUri treats "silent" as SILENT choice rather than a custom "silent" URI.
    val stored = SoundChoice(SoundChoice.CUSTOM, "content://stored/1", "Stored")
    assertEquals(SoundChoice(SoundChoice.SILENT), SoundChoice.fromCurrentUri("silent", stored))
    assertEquals(SoundChoice(SoundChoice.SILENT), SoundChoice.fromCurrentUri(" SILENT ", stored))
    assertEquals(SoundChoice(SoundChoice.VIBRATE), SoundChoice.fromCurrentUri("vibrate", stored))
    assertEquals(SoundChoice(), SoundChoice.fromCurrentUri("default", stored))
    assertEquals(stored, SoundChoice.fromCurrentUri("", stored))
    assertEquals(stored, SoundChoice.fromCurrentUri(null, stored))
    assertEquals(SoundChoice(SoundChoice.CUSTOM, "content://ring/2", ""), SoundChoice.fromCurrentUri("content://ring/2", stored))

    // Resetting channel from CUSTOM back to DEFAULT rotates channel version so Oreo+ applies default sound.
    val customCh = SoundChannel(SoundKind.ALARM).withChoice(SoundChoice(SoundChoice.CUSTOM, "content://ring/9", "Bell"))
    assertEquals("alarms-v1", customCh.id)
    val resetCh = customCh.withChoice(SoundChoice())
    assertEquals("alarms-v2", resetCh.id)
    assertEquals(SoundChoice.DEFAULT, resetCh.choice.mode)
  }

  @Test
  fun audioEncoderRejectsMalformedFmtChunkWithoutInfiniteLoop() {
    val dir = Files.createTempDirectory("brulion-wav-test").toFile()
    try {
      for (badFmtSize in listOf(0, 4, 8, 15)) {
        val wavFile = File(dir, "bad-fmt-$badFmtSize.wav")
        val m4aFile = File(dir, "bad-fmt-$badFmtSize.m4a")
        wavFile.writeBytes(buildMalformedFmtWav(badFmtSize))

        var threw = false
        try {
          RandomAccessFile(wavFile, "r").use { AudioEncoder.readWav(it) }
        } catch (_: IOException) {
          threw = true
        }
        assertTrue("Expected IOException for fmt size $badFmtSize", threw)

        val err = AudioEncoder.wavToM4a(wavFile.path, m4aFile.path)
        assertTrue("Expected error string for fmt size $badFmtSize", err.isNotEmpty())
        assertFalse(m4aFile.exists())
      }

      // Valid 16-bit mono 44.1kHz WAV header parses cleanly.
      val validFile = File(dir, "valid.wav")
      validFile.writeBytes(buildValidPcmWav(rate = 44_100, channels = 1, pcmBytes = ByteArray(64)))
      val parsed = RandomAccessFile(validFile, "r").use { AudioEncoder.readWav(it) }
      assertEquals(44_100, parsed.rate)
      assertEquals(1, parsed.channels)
      assertEquals(44L, parsed.dataStart)
      assertEquals(64L, parsed.dataSize)
    } finally {
      dir.deleteRecursively()
    }
  }

  @Test
  fun appLockPauseDoesNotTrapFlagSecureOnResume() {
    try {
      // JS sets secure = false, hideRecents = true.
      AppLock.configuredSecure = false
      AppLock.hideRecents = true
      AppLock.pausedHidden = false

      assertFalse(AppLock.onResumeState())
      assertFalse(AppLock.configuredSecure)
      assertFalse(AppLock.pausedHidden)

      // Backgrounding enables FLAG_SECURE temporarily without mutating configuredSecure.
      assertTrue(AppLock.onPauseState())
      assertFalse(AppLock.configuredSecure)
      assertTrue(AppLock.pausedHidden)

      // Resuming clears temporary pausedHidden and drops FLAG_SECURE back to false.
      assertFalse(AppLock.onResumeState())
      assertFalse(AppLock.configuredSecure)
      assertFalse(AppLock.pausedHidden)

      // When JS explicitly requests secure = true, FLAG_SECURE stays enabled across pause/resume.
      AppLock.configuredSecure = true
      assertTrue(AppLock.onPauseState())
      assertTrue(AppLock.onResumeState())
      assertTrue(AppLock.configuredSecure)

      // When both configuredSecure and hideRecents are false, pause keeps FLAG_SECURE off.
      AppLock.configuredSecure = false
      AppLock.hideRecents = false
      assertFalse(AppLock.onPauseState())
      assertFalse(AppLock.pausedHidden)
    } finally {
      AppLock.configuredSecure = false
      AppLock.hideRecents = false
      AppLock.pausedHidden = false
    }
  }

  @Test
  fun treeFolderAtomicWriteErrorParsingAndPulledSkip() {
    val dir = Files.createTempDirectory("brulion-saf-test").toFile()
    try {
      val target = File(dir, "sub/note.md")
      val content = "Hello atomic sync".toByteArray(Charsets.UTF_8)
      TreeFolderPaths.writeAtomic(target, content)
      assertArrayEquals(content, target.readBytes())
      assertTrue(target.parentFile!!.listFiles()!!.none { it.name.startsWith(".brulion-tmp-") })

      val updated = "Updated content".toByteArray(Charsets.UTF_8)
      TreeFolderPaths.writeAtomic(target, updated)
      assertArrayEquals(updated, target.readBytes())

      assertNull(TreeFolderPaths.parseError("""{"exists":true,"dir":false}"""))
      assertEquals("not-allowed: no access", TreeFolderPaths.parseError("""{"error":"not-allowed","message":"no access"}"""))
      assertEquals("failed", TreeFolderPaths.parseError("""{"error":"failed"}"""))

      // Files just pulled in the same sync pass are never re-pushed even when setLastModified failed.
      val pulled = setOf("sub/note.md")
      assertFalse(TreeFolderPaths.shouldPush("sub/note.md", pulled, localMtime = 999_999L, remoteMtime = 1000L))
      assertTrue(TreeFolderPaths.shouldPush("other.md", pulled, localMtime = 999_999L, remoteMtime = 1000L))
      assertFalse(TreeFolderPaths.shouldPush("other.md", pulled, localMtime = 2000L, remoteMtime = 1000L))
    } finally {
      dir.deleteRecursively()
    }
  }

  @Test
  fun spellCheckChunksLargeWordListsAndWidgetSmallCalendarUsesToday() {
    val text = (1..150).joinToString(" ") { "word$it" }.replace(Regex("\\d+"), "")
    // 150 pure-letter words ("word" repeated 150 times) -> 64 + 64 + 22 chunks.
    val chunks = SpellCheck.extractWordChunks(text, SpellCheck.BATCH_SIZE)
    assertEquals(3, chunks.size)
    assertEquals(64, chunks[0].size)
    assertEquals(64, chunks[1].size)
    assertEquals(22, chunks[2].size)

    // Small calendar widget ignores stale selectedDay and queries today directly.
    val today = YmdDate(2026, 12, 12)
    val staleSelected = YmdDate(2026, 11, 1)
    assertEquals(today, calendarStartDay(tall = false, today = today) { staleSelected })
    assertEquals(staleSelected, calendarStartDay(tall = true, today = today) { staleSelected })
  }

  private fun buildMalformedFmtWav(fmtSize: Int): ByteArray {
    // 12-byte RIFF header + 8-byte fmt header + 24 bytes padding so readFully(16) wouldn't EOF immediately.
    val buf = ByteBuffer.allocate(12 + 8 + 24).order(ByteOrder.LITTLE_ENDIAN)
    buf.put("RIFF".toByteArray(Charsets.US_ASCII))
    buf.putInt(36)
    buf.put("WAVE".toByteArray(Charsets.US_ASCII))
    buf.put("fmt ".toByteArray(Charsets.US_ASCII))
    buf.putInt(fmtSize)
    // PCM format = 1, 1 channel, 44100 Hz, 16-bit
    buf.putShort(1)
    buf.putShort(1)
    buf.putInt(44_100)
    buf.putInt(88_200)
    buf.putShort(2)
    buf.putShort(16)
    return buf.array()
  }

  private fun buildValidPcmWav(rate: Int, channels: Int, pcmBytes: ByteArray): ByteArray {
    val buf = ByteBuffer.allocate(44 + pcmBytes.size).order(ByteOrder.LITTLE_ENDIAN)
    buf.put("RIFF".toByteArray(Charsets.US_ASCII))
    buf.putInt(36 + pcmBytes.size)
    buf.put("WAVE".toByteArray(Charsets.US_ASCII))
    buf.put("fmt ".toByteArray(Charsets.US_ASCII))
    buf.putInt(16)
    buf.putShort(1)
    buf.putShort(channels.toShort())
    buf.putInt(rate)
    buf.putInt(rate * channels * 2)
    buf.putShort((channels * 2).toShort())
    buf.putShort(16)
    buf.put("data".toByteArray(Charsets.US_ASCII))
    buf.putInt(pcmBytes.size)
    buf.put(pcmBytes)
    return buf.array()
  }
}
