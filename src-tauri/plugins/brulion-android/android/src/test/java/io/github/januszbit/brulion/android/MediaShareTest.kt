// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class MediaShareTest {
  @Test
  fun infersMimeTypeFromExplicitValueAndExtensions() {
    assertEquals("image/png", MediaShare.inferMimeType("assets/zdjęcie żółw.png"))
    assertEquals("image/jpeg", MediaShare.inferMimeType("assets/IMG_0001.JPG"))
    assertEquals("image/webp", MediaShare.inferMimeType("assets/diagram.webp"))
    assertEquals("image/svg+xml", MediaShare.inferMimeType("assets/schemat.svg"))
    assertEquals("image/avif", MediaShare.inferMimeType("assets/foto.avif"))
    assertEquals("image/heic", MediaShare.inferMimeType("assets/IMG.HEIC"))
    assertEquals("image/png", MediaShare.inferMimeType("assets/noext", explicitMime = "IMAGE/PNG"))
    // Rejects header-injection or malformed explicit MIME types and falls back to extension.
    assertEquals("image/jpeg", MediaShare.inferMimeType("assets/kot.jpg", explicitMime = "image/png\r\nX-Bad: 1"))
    assertEquals("image/jpeg", MediaShare.inferMimeType("assets/kot.jpg", explicitMime = "not-a-mime"))
    assertEquals("image/*", MediaShare.inferMimeType("assets/bez-rozszerzenia", fallback = "image/*"))
  }

  @Test
  fun sanitizesFileNamesPreservingPolishDiacriticsAndExtension() {
    assertEquals("zdjęcie żółwia.png", MediaShare.sanitizeFileName("assets/zdjęcie żółwia.png", "image/png"))
    assertEquals("obraz.jpg", MediaShare.sanitizeFileName("../../secret/obraz.jpg", "image/jpeg"))
    assertEquals("image.png", MediaShare.sanitizeFileName("...", "image/png"))
    assertEquals("file", MediaShare.sanitizeFileName("   ", null))
    val longName = "a".repeat(160) + ".webp"
    val sanitized = MediaShare.sanitizeFileName(longName, "image/webp")
    assertEquals(120, sanitized.length)
    assertTrue(sanitized.endsWith(".webp"))
  }

  @Test
  fun checksRootContainmentWithoutPrefixConfusion() {
    val roots = listOf("/storage/emulated/0", "/data/user/0/io.github.januszbit.brulion/files")
    assertTrue(MediaShare.insideRoots("/storage/emulated/0/Brulion/assets/żółw.png", roots))
    assertTrue(MediaShare.insideRoots("/data/user/0/io.github.januszbit.brulion/files/vault/a.jpg", roots))
    assertFalse(MediaShare.insideRoots("/storage/emulated/00/other.png", roots))
    assertFalse(MediaShare.insideRoots("/storage/sdcard1/Brulion/a.png", roots))
  }
}
