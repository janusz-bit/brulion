// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.nio.file.Files

class MediaShareTest {
  private val samplePng: ByteArray = byteArrayOf(
    0x89.toByte(), 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A,
    0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
  )

  @Test
  fun infersMimeTypeFromExplicitValueAndExtensionsAndRejectsMalformedMime() {
    assertEquals("image/png", MediaShare.inferMimeType("assets/zdjęcie żółw.png"))
    assertEquals("image/jpeg", MediaShare.inferMimeType("assets/IMG_0001.JPG"))
    assertEquals("image/webp", MediaShare.inferMimeType("assets/diagram.webp"))
    assertEquals("image/svg+xml", MediaShare.inferMimeType("assets/schemat.svg"))
    assertEquals("image/avif", MediaShare.inferMimeType("assets/foto.avif"))
    assertEquals("image/heic", MediaShare.inferMimeType("assets/IMG.HEIC"))
    assertEquals("application/pdf", MediaShare.inferMimeType("assets/załącznik-ąćęłńóśźż.pdf"))
    assertEquals("image/png", MediaShare.inferMimeType("assets/noext", explicitMime = "IMAGE/PNG"))

    // Rejects header-injection, double-slash, or malformed explicit MIME types and falls back to extension.
    assertEquals("image/jpeg", MediaShare.inferMimeType("assets/kot.jpg", explicitMime = "image/png\r\nX-Bad: 1"))
    assertEquals("image/jpeg", MediaShare.inferMimeType("assets/kot.jpg", explicitMime = "image/png/extra"))
    assertEquals("image/jpeg", MediaShare.inferMimeType("assets/kot.jpg", explicitMime = "image//png"))
    assertEquals("image/jpeg", MediaShare.inferMimeType("assets/kot.jpg", explicitMime = "image/png;charset=utf-8"))
    assertEquals("image/jpeg", MediaShare.inferMimeType("assets/kot.jpg", explicitMime = "not-a-mime"))
    assertEquals("image/*", MediaShare.inferMimeType("assets/bez-rozszerzenia", fallback = "image/*"))

    assertTrue(MediaShare.isValidMime("image/png"))
    assertTrue(MediaShare.isValidMime("image/svg+xml"))
    assertTrue(MediaShare.isValidMime("image/*"))
    assertTrue(MediaShare.isValidMime("*/*"))
    assertFalse(MediaShare.isValidMime("image/png/extra"))
    assertFalse(MediaShare.isValidMime("image//png"))
    assertFalse(MediaShare.isValidMime("image/p*ng"))
    assertFalse(MediaShare.isValidMime("./."))
    assertFalse(MediaShare.isValidMime("/png"))
    assertFalse(MediaShare.isValidMime("image/"))
    assertFalse(MediaShare.isValidMime("image/png\u0000"))
    assertFalse(MediaShare.isValidMime("image/png\r\n"))
    assertFalse(MediaShare.isValidMime(""))
  }

  @Test
  fun sanitizesFileNamesWithPolishDiacriticsAndControlChars() {
    assertEquals("zdjęcie-ąćęłńóśźż.png", MediaShare.sanitizeFileName("assets/zdjęcie-ąćęłńóśźż.png", "image/png"))
    assertEquals("ZAŻÓŁĆ GĘŚLĄ JAŹŃ.jpg", MediaShare.sanitizeFileName("ZAŻÓŁĆ GĘŚLĄ JAŹŃ.jpg", "image/jpeg"))
    assertEquals("obraz.jpg", MediaShare.sanitizeFileName("../../secret/obraz.jpg", "image/jpeg"))
    assertEquals("kot_pies.png", MediaShare.sanitizeFileName("kot\u0000\r\n\u007f\u0085\u2028_pies.png", "image/png"))
    assertEquals("image.png", MediaShare.sanitizeFileName("\u0000\r\n\u007f", "image/png"))
    assertEquals("image.png", MediaShare.sanitizeFileName("...", "image/png"))
    assertEquals("image.png", MediaShare.sanitizeFileName(".  .  ", "image/png"))
    assertEquals("file", MediaShare.sanitizeFileName("   ", null))

    val longName = "ż".repeat(160) + ".webp"
    val sanitized = MediaShare.sanitizeFileName(longName, "image/webp")
    assertEquals(120, sanitized.length)
    assertTrue(sanitized.endsWith(".webp"))
    assertTrue(sanitized.startsWith("ż"))

    assertEquals("Zażółć gęślą", MediaShare.sanitizeDisplayText("  Zażółć\u0000\r\n gęślą\u007f  ", "fallback.png"))
    assertEquals("fallback.png", MediaShare.sanitizeDisplayText("\r\n\u0000   ", "fallback.png"))
  }

  @Test
  fun checksRootContainmentWithoutPrefixConfusion() {
    val roots = listOf("/storage/emulated/0", "/data/user/0/io.github.januszbit.brulion/files")
    assertTrue(MediaShare.insideRoots("/storage/emulated/0/Brulion/assets/żółw.png", roots))
    assertTrue(MediaShare.insideRoots("/data/user/0/io.github.januszbit.brulion/files/vault/a.jpg", roots))
    assertFalse(MediaShare.insideRoots("/storage/emulated/00/other.png", roots))
    assertFalse(MediaShare.insideRoots("/storage/sdcard1/Brulion/a.png", roots))
  }

  @Test
  fun rejectsPrivateAppDataHiddenDirsTraversalSymlinksDirectoriesAndNonImages() {
    val tmpRoot = Files.createTempDirectory("brulion-mediashare-jail").toFile()
    try {
      val dataDir = File(tmpRoot, "app-data").apply { mkdirs() }
      val filesDir = File(dataDir, "files").apply { mkdirs() }
      val cacheDir = File(dataDir, "cache").apply { mkdirs() }
      val codeCacheDir = File(dataDir, "code_cache").apply { mkdirs() }
      val noBackupDir = File(dataDir, "no_backup").apply { mkdirs() }
      val sharedPrefsDir = File(dataDir, "shared_prefs").apply { mkdirs() }
      val databasesDir = File(dataDir, "databases").apply { mkdirs() }
      val secretsDir = File(dataDir, "secrets").apply { mkdirs() }
      val vaultsStateDir = File(dataDir, "vaults/deadbeef").apply { mkdirs() }
      val webviewDir = File(dataDir, "app_webview").apply { mkdirs() }
      val keystoreDir = File(dataDir, ".brulion-keystore").apply { mkdirs() }

      val externalRoot = File(tmpRoot, "external").apply { mkdirs() }
      val vault = File(externalRoot, "Brulion").apply { mkdirs() }
      val assets = File(vault, "assets").apply { mkdirs() }
      val hiddenBrulion = File(vault, ".brulion").apply { mkdirs() }
      val hiddenGit = File(vault, ".git").apply { mkdirs() }

      val storage = MediaShare.AppStoragePaths(
        dataDir = dataDir.path,
        filesDir = filesDir.path,
        cacheDir = cacheDir.path,
        codeCacheDir = codeCacheDir.path,
        noBackupFilesDir = noBackupDir.path,
        externalStorageDir = externalRoot.path,
      )

      // Private app-data targets (even with `.png` extension!) must all be rejected.
      val privateTargets = listOf(
        File(dataDir, "shell-state.json").apply { writeText("""{"secret":"1"}""") },
        File(dataDir, "shell-state.png").apply { writeBytes(samplePng) },
        File(filesDir, "share-in/leak.png").apply { parentFile!!.mkdirs(); writeBytes(samplePng) },
        File(sharedPrefsDir, "plugin.xml").apply { writeText("<map/>") },
        File(sharedPrefsDir, "spoofed.png").apply { writeBytes(samplePng) },
        File(databasesDir, "app.db").apply { writeText("sqlite") },
        File(databasesDir, "spoofed.png").apply { writeBytes(samplePng) },
        File(noBackupDir, "token.png").apply { writeBytes(samplePng) },
        File(codeCacheDir, "dex.png").apply { writeBytes(samplePng) },
        File(cacheDir, "cached.png").apply { writeBytes(samplePng) },
        File(secretsDir, "automation-keys.png").apply { writeBytes(samplePng) },
        File(vaultsStateDir, "lock.png").apply { writeBytes(samplePng) },
        File(webviewDir, "cookies.png").apply { writeBytes(samplePng) },
        File(keystoreDir, "key.png").apply { writeBytes(samplePng) },
      )
      for (target in privateTargets) {
        assertNull(
          "prepareForClipboard must reject private path ${target.path}",
          MediaShare.validateSourceFile(target.path, storage, requireImageExtension = true, explicitMime = "image/png"),
        )
        assertNull(
          "prepareForShare must reject private path ${target.path}",
          MediaShare.validateSourceFile(target.path, storage, requireImageExtension = false, explicitMime = "image/png"),
        )
      }

      // Android /data/user/0/... fallback detection works even when storage.dataDir is null.
      val emptyStorage = MediaShare.AppStoragePaths()
      assertTrue(MediaShare.isInsidePrivateAppStorage("/data/user/0/io.github.januszbit.brulion/shell-state.json", emptyStorage))
      assertTrue(MediaShare.isInsidePrivateAppStorage("/data/user/0/io.github.januszbit.brulion/shared_prefs/a.png", emptyStorage))
      assertTrue(MediaShare.isInsidePrivateAppStorage("/data/data/io.github.januszbit.brulion/databases/a.png", emptyStorage))
      assertTrue(MediaShare.isInsidePrivateAppStorage("/data/data/io.github.januszbit.brulion/files/a.png", emptyStorage))
      assertFalse(MediaShare.isInsidePrivateAppStorage("/data/user/0/io.github.januszbit.brulion/Brulion/assets/kot.png", emptyStorage))
      assertFalse(MediaShare.isInsidePrivateAppStorage("/storage/emulated/0/Brulion/databases/er-diagram.png", emptyStorage))

      // Hidden notebook dirs & dot-files rejected.
      val brulionHiddenImg = File(hiddenBrulion, "cache.png").apply { writeBytes(samplePng) }
      val gitHiddenImg = File(hiddenGit, "logo.png").apply { writeBytes(samplePng) }
      val dotFileImg = File(assets, ".secret.png").apply { writeBytes(samplePng) }
      for (hidden in listOf(brulionHiddenImg, gitHiddenImg, dotFileImg)) {
        assertNull("must reject hidden path ${hidden.path}", MediaShare.validateSourceFile(hidden.path, storage, true))
      }

      // Directory disguised with `.png` extension rejected.
      val fakeDir = File(assets, "katalog.png").apply { mkdirs() }
      assertNull(MediaShare.validateSourceFile(fakeDir.path, storage, true))

      // Valid file for traversal & symlink tests.
      val validImg = File(assets, "zdjęcie-żółć.png").apply { writeBytes(samplePng) }
      val traversalPath = "${assets.path}/../assets/zdjęcie-żółć.png"
      assertNull(MediaShare.validateSourceFile(traversalPath, storage, true))
      assertNull(MediaShare.validateSourceFile("relative/zdjęcie-żółć.png", storage, true))
      assertNull(MediaShare.validateSourceFile("${assets.path}\\..\\zdjęcie-żółć.png", storage, true))
      assertNull(MediaShare.validateSourceFile("${validImg.path}\u0000", storage, true))
      assertNull(MediaShare.validateSourceFile("${validImg.path}\n", storage, true))

      // Symlink escaping or redirecting to another file is rejected.
      val symlinkFile = File(assets, "escape.png")
      Files.createSymbolicLink(symlinkFile.toPath(), validImg.toPath())
      assertNull(MediaShare.validateSourceFile(symlinkFile.path, storage, true))

      // Directory symlinks redirecting into private app dirs or hidden notebook dirs are rejected.
      val symlinkToPrefs = File(assets, "link-prefs")
      Files.createSymbolicLink(symlinkToPrefs.toPath(), sharedPrefsDir.toPath())
      assertNull(MediaShare.validateSourceFile(File(symlinkToPrefs, "spoofed.png").path, storage, true))
      val symlinkToHidden = File(assets, "link-hidden")
      Files.createSymbolicLink(symlinkToHidden.toPath(), hiddenBrulion.toPath())
      assertNull(MediaShare.validateSourceFile(File(symlinkToHidden, "cache.png").path, storage, true))

      assertTrue(MediaShare.isAllowedImageExtension("zdjęcie-żółć.PNG"))
      assertFalse(MediaShare.isAllowedImageExtension("dokument.pdf"))
      assertFalse(MediaShare.isAllowedImageExtension("Notatka.md"))

      // Disallowed extensions & mismatched MIME rejected.
      val noteMd = File(vault, "Notatka.md").apply { writeText("# Tajne") }
      val docPdf = File(assets, "dokument-ąćęłńóśźż.pdf").apply { writeText("%PDF-1.4") }
      val noExt = File(assets, "bezrozszerzenia").apply { writeBytes(samplePng) }
      assertNull(MediaShare.validateSourceFile(noteMd.path, storage, requireImageExtension = true))
      assertNull(MediaShare.validateSourceFile(noteMd.path, storage, requireImageExtension = false))
      assertNull(MediaShare.validateSourceFile(noExt.path, storage, requireImageExtension = true, explicitMime = "image/png"))
      assertNull(MediaShare.validateSourceFile(noExt.path, storage, requireImageExtension = false, explicitMime = "image/png"))
      assertNull(MediaShare.validateSourceFile(docPdf.path, storage, requireImageExtension = true))
      assertNull(MediaShare.validateSourceFile(docPdf.path, storage, requireImageExtension = false, explicitMime = "image/png"))
      // Malformed explicit MIME with double slash rejected.
      assertNull(MediaShare.validateSourceFile(validImg.path, storage, requireImageExtension = true, explicitMime = "image/png/extra"))
      // Oversized file rejected.
      assertNull(MediaShare.validateSourceFile(validImg.path, storage, requireImageExtension = true, maxBytes = 4L))

      // Valid PDF succeeds for share (non-image MIME) while rejected for clipboard.
      val validPdf = MediaShare.validateSourceFile(docPdf.path, storage, requireImageExtension = false, explicitMime = "application/pdf")
      assertNotNull(validPdf)
      assertEquals("application/pdf", validPdf!!.resolvedMime)
      assertEquals("dokument-ąćęłńóśźż.pdf", validPdf.displayName)
    } finally {
      tmpRoot.deleteRecursively()
    }
  }

  @Test
  fun preparesDirectAndCachedMediaForSharedPrivateAndRemovableVaults() {
    val tmpRoot = Files.createTempDirectory("brulion-mediashare-prep").toFile()
    try {
      val dataDir = File(tmpRoot, "app-data").apply { mkdirs() }
      val cacheDir = File(dataDir, "cache").apply { mkdirs() }
      val externalRoot = File(tmpRoot, "external").apply { mkdirs() }
      val sdCardRoot = File(tmpRoot, "sdcard1").apply { mkdirs() }

      val storage = MediaShare.AppStoragePaths(
        dataDir = dataDir.path,
        filesDir = File(dataDir, "files").apply { mkdirs() }.path,
        cacheDir = cacheDir.path,
        externalStorageDir = externalRoot.path,
      )

      // 1. Shared-storage vault image (including a user folder named `databases` — must NOT false-positive!).
      val sharedImg = File(externalRoot, "Brulion/databases/zdjęcie-ąćęłńóśźż.png").apply {
        parentFile!!.mkdirs()
        writeBytes(samplePng)
      }
      val direct = MediaShare.prepareMedia(
        path = sharedImg.path,
        explicitMime = "image/png",
        storage = storage,
        cacheSubdir = "clipboard",
        requireImageExtension = true,
        fallbackMime = "image/*",
      ) { f -> "content://io.github.januszbit.brulion.brulionprovider/${f.name}" }
      assertNotNull(direct)
      assertFalse(direct!!.copiedToCache)
      assertEquals("image/png", direct.mime)
      assertEquals("zdjęcie-ąćęłńóśźż.png", direct.displayName)
      assertEquals(sharedImg.canonicalFile, direct.servedFile)

      // 2. Private default Android vault (`<dataDir>/Brulion/...`) is allowed and copied to cacheDir.
      val privateVaultImg = File(dataDir, "Brulion/assets/widok-żółć.jpg").apply {
        parentFile!!.mkdirs()
        writeBytes(samplePng)
      }
      val cachedPrivate = MediaShare.prepareMedia(
        path = privateVaultImg.path,
        explicitMime = null,
        storage = storage,
        cacheSubdir = "share",
        requireImageExtension = false,
        fallbackMime = "*/*",
      ) { f -> "content://io.github.januszbit.brulion.brulionprovider/cache/${f.name}" }
      assertNotNull(cachedPrivate)
      assertTrue(cachedPrivate!!.copiedToCache)
      assertEquals("image/jpeg", cachedPrivate.mime)
      assertEquals("widok-żółć.jpg", cachedPrivate.displayName)
      assertTrue(cachedPrivate.servedFile.path.startsWith(File(cacheDir, "share").path))
      assertArrayEquals(samplePng, cachedPrivate.servedFile.readBytes())

      // 3. Removable SD card image outside direct provider roots is copied to cacheDir.
      val sdImg = File(sdCardRoot, "Notatki/schemat-łódź.webp").apply {
        parentFile!!.mkdirs()
        writeBytes(samplePng)
      }
      val cachedSd = MediaShare.prepareMedia(
        path = sdImg.path,
        explicitMime = "image/webp",
        storage = storage,
        cacheSubdir = "clipboard",
        requireImageExtension = true,
        fallbackMime = "image/*",
      ) { f -> "content://io.github.januszbit.brulion.brulionprovider/cache/${f.name}" }
      assertNotNull(cachedSd)
      assertTrue(cachedSd!!.copiedToCache)
      assertEquals("image/webp", cachedSd.mime)
      assertEquals("schemat-łódź.webp", cachedSd.displayName)
      assertArrayEquals(samplePng, cachedSd.servedFile.readBytes())
    } finally {
      tmpRoot.deleteRecursively()
    }
  }

  @Test
  fun copyToCacheDirAndPrunePreserveActiveTempAndRecentFilesWhileEvictingStaleAndOverflow() {
    val tmpRoot = Files.createTempDirectory("brulion-mediashare-cache").toFile()
    try {
      val cacheRoot = File(tmpRoot, "cache").apply { mkdirs() }
      val shareDir = File(cacheRoot, "share").apply { mkdirs() }
      val srcDir = File(tmpRoot, "src").apply { mkdirs() }
      val now = 1_700_000_000_000L

      // Active concurrent `.tmp-*` file (fresh: 1s old) MUST NOT be deleted.
      val activeTmp = File(shareDir, ".tmp-999-concurrent.png").apply {
        writeBytes(samplePng)
        setLastModified(now - 1_000L)
      }
      // Abandoned `.tmp-*` file (15 min old > 10 min threshold) MUST be deleted.
      val staleTmp = File(shareDir, ".tmp-111-orphan.png").apply {
        writeBytes(samplePng)
        setLastModified(now - 15L * 60L * 1000L)
      }
      // Stale regular cached image (6 min old > 5 min threshold) MUST be deleted.
      val staleRegular = File(shareDir, "stare-zdjęcie.png").apply {
        writeBytes(samplePng)
        setLastModified(now - 6L * 60L * 1000L)
      }
      // 9 fresh parallel images (1..9 seconds old); together with newly copied image = 10 > CACHE_MAX_ENTRIES (8).
      val freshFiles = (1..9).map { idx ->
        File(shareDir, "równoległe-$idx.png").apply {
          writeBytes(samplePng)
          // Higher idx = newer mtime (idx=9 is 1s old, idx=1 is 9s old).
          setLastModified(now - (10 - idx) * 1_000L)
        }
      }

      val newSrc = File(srcDir, "nowe-zdjęcie-ąćęłńóśźż.png").apply { writeBytes(samplePng) }
      val copied = MediaShare.copyToCacheDir(cacheRoot, newSrc, "share", "image/png", nowMs = now)
      assertNotNull(copied)
      assertEquals("nowe-zdjęcie-ąćęłńóśźż.png", copied!!.name)
      assertArrayEquals(samplePng, copied.readBytes())

      assertTrue("active .tmp-* file must survive concurrent cache copy", activeTmp.exists())
      assertFalse("abandoned old .tmp-* file must be pruned", staleTmp.exists())
      assertFalse("stale >5min cache file must be pruned", staleRegular.exists())

      // Newest 7 of the 9 fresh files (idx 3..9) + copied = 8 total kept; oldest 2 (idx 1..2) evicted.
      assertFalse("oldest overflow file #1 should be evicted", freshFiles[0].exists())
      assertFalse("oldest overflow file #2 should be evicted", freshFiles[1].exists())
      for (idx in 2 until freshFiles.size) {
        assertTrue("recent parallel file #${idx + 1} must be kept", freshFiles[idx].exists())
      }
    } finally {
      tmpRoot.deleteRecursively()
    }
  }

  @Test
  fun dispatchShareMapsStartedNoAppAndFailureCleanly() {
    assertEquals(MediaShare.STATUS_STARTED, MediaShare.dispatchShare { })
    assertEquals(
      MediaShare.STATUS_NO_APP,
      MediaShare.dispatchShare(isNoApp = { it is IllegalStateException }) {
        throw IllegalStateException("no share handler")
      },
    )
    assertEquals(
      MediaShare.STATUS_FAILED,
      MediaShare.dispatchShare(isNoApp = { false }) {
        throw SecurityException("denied")
      },
    )
  }
}
