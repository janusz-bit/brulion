// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Environment
import android.util.Log
import android.webkit.MimeTypeMap
import androidx.core.content.FileProvider
import java.io.File
import java.util.Locale

/**
 * Copies vault images to Android's system clipboard (`ClipData` with a `FileProvider` `content://`
 * URI) and shares vault files via Android's native `ACTION_SEND` Sharesheet with thumbnail preview
 * (`clipData`) and scoped read grants.
 */
internal object MediaShare {
  private const val TAG = "BrulionMediaShare"
  private const val CLIPBOARD_CACHE_DIR = "clipboard"
  private const val SHARE_CACHE_DIR = "share"

  const val STATUS_COPIED = "copied"
  const val STATUS_STARTED = "started"
  const val STATUS_NO_APP = "no_app"
  const val STATUS_FAILED = "failed"

  private val MIME_BY_EXTENSION: Map<String, String> = mapOf(
    "png" to "image/png",
    "apng" to "image/apng",
    "jpg" to "image/jpeg",
    "jpeg" to "image/jpeg",
    "jfif" to "image/jpeg",
    "pjpeg" to "image/jpeg",
    "pjp" to "image/jpeg",
    "gif" to "image/gif",
    "webp" to "image/webp",
    "svg" to "image/svg+xml",
    "avif" to "image/avif",
    "bmp" to "image/bmp",
    "ico" to "image/x-icon",
    "cur" to "image/x-icon",
    "tif" to "image/tiff",
    "tiff" to "image/tiff",
    "heic" to "image/heic",
    "heif" to "image/heif",
    "jxl" to "image/jxl",
    "pdf" to "application/pdf",
  )

  private val DEFAULT_EXT_BY_MIME: Map<String, String> = mapOf(
    "image/png" to ".png",
    "image/jpeg" to ".jpg",
    "image/gif" to ".gif",
    "image/webp" to ".webp",
    "image/svg+xml" to ".svg",
    "image/avif" to ".avif",
    "image/bmp" to ".bmp",
    "image/tiff" to ".tiff",
    "image/heic" to ".heic",
    "image/heif" to ".heif",
    "application/pdf" to ".pdf",
  )

  data class PreparedFile(
    val uri: Uri,
    val mime: String,
    val displayName: String,
  )

  /**
   * Resolves a clean MIME type from an optional explicit header value or the file's extension.
   * Rejects header injection characters (CR/LF/semicolons/spaces) on caller-supplied values.
   */
  fun inferMimeType(path: String, explicitMime: String? = null, fallback: String = "application/octet-stream"): String {
    val cleanExplicit = explicitMime?.trim()?.lowercase(Locale.ROOT)
    if (!cleanExplicit.isNullOrEmpty() && isValidMime(cleanExplicit)) {
      return cleanExplicit
    }
    val fileName = path.substringAfterLast('/').substringAfterLast('\\')
    val dot = fileName.lastIndexOf('.')
    if (dot in 1 until fileName.length - 1) {
      val ext = fileName.substring(dot + 1).lowercase(Locale.ROOT)
      MIME_BY_EXTENSION[ext]?.let { return it }
      try {
        MimeTypeMap.getSingleton().getMimeTypeFromExtension(ext)?.takeIf { isValidMime(it) }?.let { return it }
      } catch (_: Throwable) {
        // Pure-JVM unit tests stub Android's MimeTypeMap as returning null/throwing.
      }
    }
    return fallback
  }

  private fun isValidMime(mime: String): Boolean {
    val slash = mime.indexOf('/')
    if (slash <= 0 || slash >= mime.length - 1) return false
    if (mime.indexOf('/', slash + 1) >= 0) return false
    return mime.all { ch ->
      ch in 'a'..'z' || ch in '0'..'9' || ch == '/' || ch == '-' || ch == '.' || ch == '+' || ch == '*'
    }
  }

  /**
   * Produces a safe single-segment filename for cache copies while preserving Unicode letters
   * (e.g. Polish diacritics) and the file extension.
   */
  fun sanitizeFileName(name: String, fallbackMime: String? = null): String {
    val base = name.substringAfterLast('/').substringAfterLast('\\')
    var clean = base
      .filter { it != '/' && it != '\\' && it >= ' ' && it != '\u007f' }
      .trim()
      .trimStart('.')
    if (clean.isEmpty()) {
      val ext = fallbackMime?.lowercase(Locale.ROOT)?.let { DEFAULT_EXT_BY_MIME[it] }.orEmpty()
      return if (ext.isNotEmpty()) "image$ext" else "file"
    }
    if (clean.length > 120) {
      val dot = clean.lastIndexOf('.')
      val ext = if (dot > 0 && clean.length - dot <= 10) clean.substring(dot) else ""
      clean = clean.substring(0, 120 - ext.length) + ext
    }
    return clean
  }

  fun insideRoots(path: String, roots: List<String>): Boolean =
    roots.any { root -> root.isNotEmpty() && (path == root || path.startsWith(root.trimEnd('/') + "/")) }

  /**
   * Prepares a `BrulionFileProvider` `content://` URI for `path`, copying into `cacheDir/<subdir>`
   * only when the file sits outside the provider's configured roots (such as removable SD storage).
   * Call off the main thread.
   */
  fun prepareForClipboard(context: Context, path: String, mime: String?): PreparedFile? =
    prepareUri(context, path, inferMimeType(path, mime, fallback = "image/*"), CLIPBOARD_CACHE_DIR)

  fun prepareForShare(context: Context, path: String, mime: String?): PreparedFile? =
    prepareUri(context, path, inferMimeType(path, mime, fallback = "*/*"), SHARE_CACHE_DIR)

  private fun prepareUri(context: Context, path: String, resolvedMime: String, cacheSubdir: String): PreparedFile? {
    val file = File(path)
    if (!file.isFile || !file.canRead()) {
      Log.w(TAG, "cannot read file for $cacheSubdir: $path")
      return null
    }
    val authority = context.packageName + ".brulionprovider"
    val canonicalFile = try {
      file.canonicalFile
    } catch (e: Exception) {
      Log.w(TAG, "cannot canonicalize $path: $e")
      return null
    }
    val canonicalRoots = providerRoots(context).mapNotNull {
      try {
        File(it).canonicalPath
      } catch (_: Exception) {
        null
      }
    }
    val direct = if (insideRoots(canonicalFile.path, canonicalRoots)) {
      uriOf(context, authority, canonicalFile)
    } else {
      null
    }
    val uri = direct ?: copyToCache(context.applicationContext, canonicalFile, cacheSubdir, resolvedMime)
      ?.let { uriOf(context.applicationContext, authority, it) }
    if (uri == null) {
      Log.w(TAG, "cannot build FileProvider URI for $path")
      return null
    }
    return PreparedFile(uri = uri, mime = resolvedMime, displayName = file.name.ifBlank { sanitizeFileName(path, resolvedMime) })
  }

  /**
   * Writes the prepared image URI onto Android's system clipboard. Must run on the main thread.
   */
  fun setClipboardUri(context: Context, prepared: PreparedFile, label: String?): Boolean {
    val clipboard = context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager ?: return false
    val clipLabel = label?.takeIf { it.isNotBlank() } ?: prepared.displayName
    val clip = ClipData(
      ClipDescription(clipLabel, arrayOf(prepared.mime)),
      ClipData.Item(prepared.uri),
    )
    return try {
      clipboard.setPrimaryClip(clip)
      true
    } catch (e: RuntimeException) {
      Log.w(TAG, "cannot place image URI on clipboard", e)
      false
    }
  }

  /**
   * Launches Android's native `ACTION_SEND` Sharesheet for the prepared file. Must run on the UI thread.
   */
  fun launchShareSheet(
    context: Context,
    prepared: PreparedFile,
    title: String?,
    chooserTitle: String?,
  ): String {
    val effectiveTitle = title?.takeIf { it.isNotBlank() } ?: prepared.displayName
    val sendIntent = Intent(Intent.ACTION_SEND).apply {
      type = prepared.mime
      putExtra(Intent.EXTRA_STREAM, prepared.uri)
      putExtra(Intent.EXTRA_TITLE, effectiveTitle)
      // Android 10+ Sharesheet renders a rich thumbnail preview and grants URI read access from clipData.
      clipData = ClipData.newRawUri(effectiveTitle, prepared.uri)
      addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    }
    val chooser = Intent.createChooser(sendIntent, chooserTitle?.takeIf { it.isNotBlank() }).apply {
      addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
      if (context !is Activity) addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    }
    return try {
      context.startActivity(chooser)
      STATUS_STARTED
    } catch (_: ActivityNotFoundException) {
      STATUS_NO_APP
    } catch (e: Exception) {
      Log.w(TAG, "cannot open share sheet: $e")
      STATUS_FAILED
    }
  }

  @Suppress("DEPRECATION")
  private fun providerRoots(context: Context): List<String> = listOfNotNull(
    context.filesDir?.path,
    context.cacheDir?.path,
    context.getExternalFilesDir(null)?.path,
    context.externalCacheDir?.path,
    Environment.getExternalStorageDirectory()?.path,
  )

  private fun uriOf(context: Context, authority: String, file: File): Uri? =
    try {
      FileProvider.getUriForFile(context, authority, file)
    } catch (_: IllegalArgumentException) {
      null
    }

  private fun copyToCache(context: Context, source: File, subdir: String, mime: String): File? {
    return try {
      val dir = File(context.cacheDir, subdir)
      dir.mkdirs()
      val targetName = sanitizeFileName(source.name, mime)
      val tmp = File(dir, ".tmp-${System.nanoTime()}-$targetName")
      source.inputStream().use { input -> tmp.outputStream().use { input.copyTo(it) } }
      val target = File(dir, targetName)
      if (target.exists()) target.delete()
      if (!tmp.renameTo(target)) {
        tmp.copyTo(target, overwrite = true)
        tmp.delete()
      }
      // Remove stale cache entries from previous copies/shares so cacheDir stays bounded.
      dir.listFiles()?.forEach { existing ->
        if (existing.name != target.name) existing.delete()
      }
      target
    } catch (e: Exception) {
      Log.w(TAG, "cannot copy ${source.path} to cache/$subdir: $e")
      null
    }
  }
}
