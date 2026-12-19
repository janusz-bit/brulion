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
import java.util.concurrent.atomic.AtomicLong

/**
 * Copies vault images to Android's system clipboard (`ClipData` with a `FileProvider` `content://`
 * URI) and shares vault files via Android's native `ACTION_SEND` Sharesheet with thumbnail preview
 * (`clipData`) and scoped read grants.
 *
 * Security boundary: `copyImageClipboard` and `shareFile` are excluded from WebView permissions
 * (`permissions/default.toml`) and invoked solely from Rust (`src-tauri/src/image_actions.rs`)
 * after active-vault jail validation. This object adds defense-in-depth path, symlink, extension,
 * MIME, and filename validation before exposing any file via `BrulionFileProvider`.
 */
internal object MediaShare {
  private const val TAG = "BrulionMediaShare"
  private const val CLIPBOARD_CACHE_DIR = "clipboard"
  private const val SHARE_CACHE_DIR = "share"

  const val STATUS_COPIED = "copied"
  const val STATUS_STARTED = "started"
  const val STATUS_NO_APP = "no_app"
  const val STATUS_FAILED = "failed"

  internal const val MAX_CLIPBOARD_BYTES = 64L * 1024L * 1024L
  internal const val MAX_SHARE_BYTES = 256L * 1024L * 1024L
  internal const val CACHE_MAX_AGE_MS = 5L * 60L * 1000L
  internal const val CACHE_TMP_MAX_AGE_MS = 10L * 60L * 1000L
  internal const val CACHE_MAX_ENTRIES = 8

  private val tmpCounter = AtomicLong(0L)

  private val PRIVATE_APP_SUBDIRS: Set<String> = setOf(
    "files",
    "shared_prefs",
    "databases",
    "no_backup",
    "code_cache",
    "cache",
    "secrets",
    "vaults",
    "logs",
    "models",
    "secret-drops",
  )

  private val HIDDEN_NOTEBOOK_DIRS: Set<String> = setOf(
    ".brulion",
    ".git",
    ".brulion-keystore",
  )

  private val IMAGE_MIME_BY_EXTENSION: Map<String, String> = mapOf(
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
  )

  private val MIME_BY_EXTENSION: Map<String, String> =
    IMAGE_MIME_BY_EXTENSION + ("pdf" to "application/pdf")

  private val DEFAULT_EXT_BY_MIME: Map<String, String> = mapOf(
    "image/png" to ".png",
    "image/apng" to ".apng",
    "image/jpeg" to ".jpg",
    "image/gif" to ".gif",
    "image/webp" to ".webp",
    "image/svg+xml" to ".svg",
    "image/avif" to ".avif",
    "image/bmp" to ".bmp",
    "image/x-icon" to ".ico",
    "image/tiff" to ".tiff",
    "image/heic" to ".heic",
    "image/heif" to ".heif",
    "image/jxl" to ".jxl",
    "application/pdf" to ".pdf",
  )

  data class PreparedFile(
    val uri: Uri,
    val mime: String,
    val displayName: String,
  )

  internal data class AppStoragePaths(
    val dataDir: String? = null,
    val filesDir: String? = null,
    val cacheDir: String? = null,
    val codeCacheDir: String? = null,
    val noBackupFilesDir: String? = null,
    val externalFilesDir: String? = null,
    val externalCacheDir: String? = null,
    val externalStorageDir: String? = null,
  )

  internal data class ValidatedSource(
    val canonicalFile: File,
    val resolvedMime: String,
    val displayName: String,
  )

  internal data class PreparedMedia<T>(
    val uri: T,
    val mime: String,
    val displayName: String,
    val servedFile: File,
    val copiedToCache: Boolean,
  )

  private inline fun <T> safely(block: () -> T?): T? =
    try {
      block()
    } catch (_: Throwable) {
      null
    }

  private fun logWarn(msg: String, error: Throwable? = null) {
    try {
      if (error != null) Log.w(TAG, msg, error) else Log.w(TAG, msg)
    } catch (_: Throwable) {
      // Pure-JVM unit tests use android.jar stubs where android.util.Log throws.
    }
  }

  /**
   * Resolves a clean MIME type from an optional explicit header value or the file's extension.
   * Rejects header injection characters (CR/LF/semicolons/spaces) and double slashes on caller-supplied values.
   */
  fun inferMimeType(path: String, explicitMime: String? = null, fallback: String = "application/octet-stream"): String {
    val cleanExplicit = explicitMime?.trim()?.lowercase(Locale.ROOT)
    if (!cleanExplicit.isNullOrEmpty() && isValidMime(cleanExplicit)) {
      return cleanExplicit
    }
    val ext = fileExtension(path.substringAfterLast('/').substringAfterLast('\\'))
    if (ext.isNotEmpty()) {
      MIME_BY_EXTENSION[ext]?.let { return it }
      try {
        MimeTypeMap.getSingleton()
          .getMimeTypeFromExtension(ext)
          ?.trim()
          ?.lowercase(Locale.ROOT)
          ?.takeIf { isValidMime(it) }
          ?.let { return it }
      } catch (_: Throwable) {
        // Pure-JVM unit tests stub Android's MimeTypeMap as returning null/throwing.
      }
    }
    return fallback
  }

  internal fun isValidMime(mime: String): Boolean {
    if (mime.isEmpty() || mime.length > 128) return false
    val slash = mime.indexOf('/')
    if (slash <= 0 || slash >= mime.length - 1) return false
    if (mime.indexOf('/', slash + 1) >= 0) return false
    val type = mime.substring(0, slash)
    val subtype = mime.substring(slash + 1)
    return isValidMimeToken(type) && isValidMimeToken(subtype)
  }

  private fun isValidMimeToken(token: String): Boolean {
    if (token.isEmpty()) return false
    if (token == "*") return true
    if (token.contains('*')) return false
    val first = token[0]
    if (first !in 'a'..'z' && first !in '0'..'9') return false
    return token.all { ch ->
      ch in 'a'..'z' || ch in '0'..'9' || ch == '-' || ch == '.' || ch == '+'
    }
  }

  internal fun fileExtension(fileName: String): String {
    val dot = fileName.lastIndexOf('.')
    if (dot <= 0 || dot >= fileName.length - 1) return ""
    return fileName.substring(dot + 1).lowercase(Locale.ROOT)
  }

  internal fun isAllowedImageExtension(fileName: String): Boolean =
    fileExtension(fileName) in IMAGE_MIME_BY_EXTENSION

  /**
   * Produces a safe single-segment filename for cache copies while preserving Unicode letters
   * (e.g. Polish diacritics `ąćęłńóśźż`) and the file extension, stripping path separators and
   * control characters (`\0`, `\r`, `\n`, `\x7f`, C1 controls, line/paragraph separators).
   */
  fun sanitizeFileName(name: String, fallbackMime: String? = null): String {
    val base = name.substringAfterLast('/').substringAfterLast('\\')
    var clean = base
      .filter { ch ->
        ch != '/' &&
          ch != '\\' &&
          !Character.isISOControl(ch) &&
          ch != '\u2028' &&
          ch != '\u2029'
      }
      .trimStart { it == '.' || it.isWhitespace() }
      .trimEnd()
    if (clean.isEmpty()) {
      val ext = fallbackMime?.lowercase(Locale.ROOT)?.let { DEFAULT_EXT_BY_MIME[it] }.orEmpty()
      return if (ext.isNotEmpty()) "image$ext" else "file"
    }
    if (clean.length > 120) {
      val dot = clean.lastIndexOf('.')
      val ext = if (dot > 0 && clean.length - dot <= 10) clean.substring(dot) else ""
      var cut = 120 - ext.length
      if (cut > 0 && clean[cut - 1].isHighSurrogate()) {
        cut -= 1
      }
      clean = clean.substring(0, cut) + ext
    }
    return clean
  }

  internal fun sanitizeDisplayText(raw: String?, fallback: String): String {
    val clean = raw
      ?.filter { ch -> !Character.isISOControl(ch) && ch != '\u2028' && ch != '\u2029' }
      ?.trim()
    return if (clean.isNullOrEmpty()) fallback else clean
  }

  fun insideRoots(path: String, roots: List<String>): Boolean =
    roots.any { root -> root.isNotEmpty() && (path == root || path.startsWith(root.trimEnd('/') + "/")) }

  internal fun hasHiddenOrTraversalSegment(path: String): Boolean =
    path.split('/', '\\')
      .filter { it.isNotEmpty() }
      .any { seg -> seg == ".." || seg == "." || seg in HIDDEN_NOTEBOOK_DIRS || seg.startsWith(".") }

  internal fun isInsidePrivateAppStorage(candidatePath: String, storage: AppStoragePaths): Boolean {
    val normalized = candidatePath.trimEnd('/')
    if (normalized.isEmpty()) return true

    val directForbidden = listOfNotNull(
      storage.filesDir,
      storage.cacheDir,
      storage.codeCacheDir,
      storage.noBackupFilesDir,
      storage.externalCacheDir,
    ).flatMap { expandCanonicalVariants(it) }
    if (insideRoots(normalized, directForbidden)) return true

    val dataDirVariants = storage.dataDir?.let { expandCanonicalVariants(it) }.orEmpty()
    for (root in dataDirVariants) {
      val trimmedRoot = root.trimEnd('/')
      if (trimmedRoot.isEmpty()) continue
      if (normalized == trimmedRoot) return true
      if (normalized.startsWith("$trimmedRoot/")) {
        val rel = normalized.substring(trimmedRoot.length + 1)
        // Reject direct top-level app files like `<dataDir>/shell-state.json`.
        if (!rel.contains('/')) return true
        val firstSeg = rel.substringBefore('/')
        if (firstSeg in PRIVATE_APP_SUBDIRS || firstSeg.startsWith("app_") || firstSeg.startsWith(".")) {
          return true
        }
      }
    }

    // Fallback Android internal-storage pattern check even when `storage.dataDir` is absent or aliased.
    val segs = normalized.split('/').filter { it.isNotEmpty() }
    val appChildIndex = when {
      segs.size >= 4 && segs[0] == "data" && segs[1] == "data" -> 3
      segs.size >= 5 && segs[0] == "data" && segs[1] == "user" -> 4
      else -> -1
    }
    if (appChildIndex >= 0) {
      // Direct file inside `/data/data/<pkg>/<file>` or `/data/user/<uid>/<pkg>/<file>`.
      if (segs.size == appChildIndex + 1) return true
      val child = segs[appChildIndex]
      if (child in PRIVATE_APP_SUBDIRS || child.startsWith("app_") || child.startsWith(".")) {
        return true
      }
    }

    return false
  }

  private fun expandCanonicalVariants(path: String): List<String> {
    val out = mutableListOf<String>()
    val trimmed = path.trimEnd('/')
    if (trimmed.isNotEmpty()) out.add(trimmed)
    val canonical = safely { File(path).canonicalPath }?.trimEnd('/')
    if (!canonical.isNullOrEmpty() && canonical !in out) out.add(canonical)
    return out
  }

  /**
   * Defense-in-depth validation of a source file before creating a `FileProvider` URI or copying
   * it to cache. Rejects relative/traversal paths, symlinks, directories, hidden `.brulion/`/`.git/`
   * paths, private app-internal data directories (`filesDir`, `shared_prefs`, `databases`,
   * `no_backup`, `code_cache`, `cache`, `vaults`, `secrets`, `app_webview`, direct `<dataDir>` files),
   * oversized files, malformed explicit MIME types, and disallowed extensions.
   */
  internal fun validateSourceFile(
    path: String,
    storage: AppStoragePaths,
    requireImageExtension: Boolean,
    explicitMime: String? = null,
    fallbackMime: String = if (requireImageExtension) "image/*" else "*/*",
    maxBytes: Long = if (requireImageExtension) MAX_CLIPBOARD_BYTES else MAX_SHARE_BYTES,
  ): ValidatedSource? {
    if (path.isBlank() || path.any { it == '\u0000' || it == '\r' || it == '\n' }) {
      logWarn("rejected blank or control-character path")
      return null
    }
    if (!path.startsWith("/") || path.contains('\\') || hasHiddenOrTraversalSegment(path)) {
      logWarn("rejected unsafe lexical path: $path")
      return null
    }
    val file = File(path)
    if (!file.exists() || file.isDirectory || !file.isFile || !file.canRead()) {
      logWarn("cannot read regular file: $path")
      return null
    }
    val canonicalFile = try {
      file.canonicalFile
    } catch (e: Exception) {
      logWarn("cannot canonicalize $path: $e")
      return null
    }
    if (!canonicalFile.isFile || canonicalFile.isDirectory || !canonicalFile.canRead()) {
      logWarn("canonical target is not a readable regular file: $path")
      return null
    }
    // Reject file symlinks while allowing OS ancestor symlinks (e.g. `/sdcard` -> `/storage/emulated/0`).
    val parentCanonical = try {
      file.absoluteFile.parentFile?.canonicalFile
    } catch (e: Exception) {
      logWarn("cannot canonicalize parent of $path: $e")
      return null
    }
    val expectedInCanonicalParent = if (parentCanonical != null) File(parentCanonical, file.name) else file.absoluteFile
    if (expectedInCanonicalParent.path != canonicalFile.path) {
      logWarn("rejected symlink source: $path -> ${canonicalFile.path}")
      return null
    }
    if (hasHiddenOrTraversalSegment(canonicalFile.path)) {
      logWarn("rejected hidden canonical path: ${canonicalFile.path}")
      return null
    }
    if (isInsidePrivateAppStorage(file.absolutePath, storage) || isInsidePrivateAppStorage(canonicalFile.path, storage)) {
      logWarn("rejected private app-data path: ${canonicalFile.path}")
      return null
    }
    if (canonicalFile.length() > maxBytes) {
      logWarn("rejected oversized media file (${canonicalFile.length()} > $maxBytes): ${canonicalFile.path}")
      return null
    }

    val cleanExplicit = explicitMime?.trim()?.lowercase(Locale.ROOT)?.takeIf { it.isNotEmpty() }
    if (cleanExplicit != null && !isValidMime(cleanExplicit)) {
      logWarn("rejected malformed explicit MIME: $explicitMime")
      return null
    }
    val resolvedMime = inferMimeType(canonicalFile.path, cleanExplicit, fallback = fallbackMime)
    if (!isValidMime(resolvedMime)) {
      logWarn("rejected resolved MIME: $resolvedMime")
      return null
    }

    val rawExt = fileExtension(file.name)
    val canonicalExt = fileExtension(canonicalFile.name)
    val allowed = if (requireImageExtension) {
      resolvedMime.startsWith("image/") &&
        rawExt in IMAGE_MIME_BY_EXTENSION &&
        canonicalExt in IMAGE_MIME_BY_EXTENSION
    } else if (resolvedMime.startsWith("image/")) {
      rawExt in IMAGE_MIME_BY_EXTENSION && canonicalExt in IMAGE_MIME_BY_EXTENSION
    } else if (resolvedMime == "application/pdf") {
      rawExt == "pdf" && canonicalExt == "pdf"
    } else {
      false
    }
    if (!allowed) {
      logWarn("rejected disallowed extension/MIME ($canonicalExt / $resolvedMime) for ${canonicalFile.path}")
      return null
    }

    return ValidatedSource(
      canonicalFile = canonicalFile,
      resolvedMime = resolvedMime,
      displayName = sanitizeFileName(canonicalFile.name, resolvedMime),
    )
  }

  /**
   * Prepares a `BrulionFileProvider` `content://` URI for `path`, copying into `cacheDir/<subdir>`
   * only when the validated file sits outside the direct external provider roots (such as removable
   * SD storage or a private `<dataDir>/Brulion` notebook). Call off the main thread.
   */
  fun prepareForClipboard(context: Context, path: String, mime: String?): PreparedFile? {
    val authority = context.packageName + ".brulionprovider"
    val appCtx = context.applicationContext
    val prepared = prepareMedia(
      path = path,
      explicitMime = mime,
      storage = storagePathsFrom(appCtx),
      cacheSubdir = CLIPBOARD_CACHE_DIR,
      requireImageExtension = true,
      fallbackMime = "image/*",
      maxBytes = MAX_CLIPBOARD_BYTES,
    ) { target -> uriOf(appCtx, authority, target) } ?: return null
    return PreparedFile(uri = prepared.uri, mime = prepared.mime, displayName = prepared.displayName)
  }

  fun prepareForShare(context: Context, path: String, mime: String?): PreparedFile? {
    val authority = context.packageName + ".brulionprovider"
    val appCtx = context.applicationContext
    val prepared = prepareMedia(
      path = path,
      explicitMime = mime,
      storage = storagePathsFrom(appCtx),
      cacheSubdir = SHARE_CACHE_DIR,
      requireImageExtension = false,
      fallbackMime = "*/*",
      maxBytes = MAX_SHARE_BYTES,
    ) { target -> uriOf(appCtx, authority, target) } ?: return null
    return PreparedFile(uri = prepared.uri, mime = prepared.mime, displayName = prepared.displayName)
  }

  internal fun <T> prepareMedia(
    path: String,
    explicitMime: String?,
    storage: AppStoragePaths,
    cacheSubdir: String,
    requireImageExtension: Boolean,
    fallbackMime: String,
    maxBytes: Long = if (requireImageExtension) MAX_CLIPBOARD_BYTES else MAX_SHARE_BYTES,
    nowMs: Long = System.currentTimeMillis(),
    uriForFile: (File) -> T?,
  ): PreparedMedia<T>? {
    val validated = validateSourceFile(
      path = path,
      storage = storage,
      requireImageExtension = requireImageExtension,
      explicitMime = explicitMime,
      fallbackMime = fallbackMime,
      maxBytes = maxBytes,
    ) ?: return null

    val canonicalDirectRoots = directProviderRoots(storage).mapNotNull {
      safely { File(it).canonicalPath }
    }
    if (insideRoots(validated.canonicalFile.path, canonicalDirectRoots)) {
      val directUri = uriForFile(validated.canonicalFile)
      if (directUri != null) {
        return PreparedMedia(
          uri = directUri,
          mime = validated.resolvedMime,
          displayName = validated.displayName,
          servedFile = validated.canonicalFile,
          copiedToCache = false,
        )
      }
    }

    val cacheRoot = storage.cacheDir?.let { File(it) } ?: run {
      logWarn("cacheDir unavailable for $cacheSubdir copy of $path")
      return null
    }
    val cachedFile = copyToCacheDir(cacheRoot, validated.canonicalFile, cacheSubdir, validated.resolvedMime, nowMs)
      ?: return null
    val cachedUri = uriForFile(cachedFile) ?: run {
      logWarn("cannot build FileProvider URI for $path")
      return null
    }
    return PreparedMedia(
      uri = cachedUri,
      mime = validated.resolvedMime,
      displayName = validated.displayName,
      servedFile = cachedFile,
      copiedToCache = true,
    )
  }

  /**
   * Writes the prepared image URI onto Android's system clipboard. Must run on the main thread.
   */
  fun setClipboardUri(context: Context, prepared: PreparedFile, label: String?): Boolean {
    val clipboard = context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager ?: return false
    val clipLabel = sanitizeDisplayText(label, prepared.displayName)
    val clip = ClipData(
      ClipDescription(clipLabel, arrayOf(prepared.mime)),
      ClipData.Item(prepared.uri),
    )
    return try {
      clipboard.setPrimaryClip(clip)
      true
    } catch (e: RuntimeException) {
      logWarn("cannot place image URI on clipboard", e)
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
    val effectiveTitle = sanitizeDisplayText(title, prepared.displayName)
    val effectiveChooser = chooserTitle?.let { sanitizeDisplayText(it, "") }?.takeIf { it.isNotEmpty() }
    val sendIntent = Intent(Intent.ACTION_SEND).apply {
      type = prepared.mime
      putExtra(Intent.EXTRA_STREAM, prepared.uri)
      putExtra(Intent.EXTRA_TITLE, effectiveTitle)
      // Android 10+ Sharesheet renders a rich thumbnail preview and grants URI read access from clipData.
      clipData = ClipData.newRawUri(effectiveTitle, prepared.uri)
      addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    }
    val chooser = Intent.createChooser(sendIntent, effectiveChooser).apply {
      addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
      if (context !is Activity) addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    }
    return dispatchShare { context.startActivity(chooser) }
  }

  internal fun dispatchShare(
    isNoApp: (Exception) -> Boolean = { it is ActivityNotFoundException },
    start: () -> Unit,
  ): String =
    try {
      start()
      STATUS_STARTED
    } catch (e: Exception) {
      if (isNoApp(e)) {
        STATUS_NO_APP
      } else {
        logWarn("cannot open share sheet: $e")
        STATUS_FAILED
      }
    }

  @Suppress("DEPRECATION")
  internal fun storagePathsFrom(context: Context): AppStoragePaths = AppStoragePaths(
    dataDir = Automation.appConfigDir(context)?.path,
    filesDir = safely { context.filesDir?.path },
    cacheDir = safely { context.cacheDir?.path },
    codeCacheDir = safely { context.codeCacheDir?.path },
    noBackupFilesDir = safely { context.noBackupFilesDir?.path },
    externalFilesDir = safely { context.getExternalFilesDir(null)?.path },
    externalCacheDir = safely { context.externalCacheDir?.path },
    externalStorageDir = safely { Environment.getExternalStorageDirectory()?.path },
  )

  internal fun directProviderRoots(storage: AppStoragePaths): List<String> = listOfNotNull(
    storage.externalFilesDir,
    storage.externalStorageDir,
  )

  private fun uriOf(context: Context, authority: String, file: File): Uri? =
    try {
      FileProvider.getUriForFile(context, authority, file)
    } catch (_: IllegalArgumentException) {
      null
    }

  internal fun copyToCacheDir(
    cacheRoot: File,
    source: File,
    subdir: String,
    mime: String,
    nowMs: Long = System.currentTimeMillis(),
  ): File? {
    var tmp: File? = null
    return try {
      val dir = File(cacheRoot, subdir)
      if (!dir.isDirectory && !dir.mkdirs()) {
        logWarn("cannot create cache dir ${dir.path}")
        return null
      }
      val targetName = sanitizeFileName(source.name, mime)
      val tmpFile = File(dir, ".tmp-${System.nanoTime()}-${tmpCounter.incrementAndGet()}.part")
      tmp = tmpFile
      source.inputStream().use { input -> tmpFile.outputStream().use { input.copyTo(it) } }
      val target = File(dir, targetName)
      if (!tmpFile.renameTo(target)) {
        tmpFile.copyTo(target, overwrite = true)
        tmpFile.delete()
      }
      tmp = null
      target.setLastModified(nowMs)
      pruneCacheDir(dir, target.name, nowMs)
      target
    } catch (e: Exception) {
      tmp?.delete()
      logWarn("cannot copy ${source.path} to cache/$subdir: $e")
      null
    }
  }

  /**
   * Prunes stale cache entries while keeping active `.tmp-*` files and recent parallel copies intact
   * so concurrent clipboard/share requests never delete each other's files while receiving apps read them.
   */
  internal fun pruneCacheDir(
    dir: File,
    keepName: String,
    nowMs: Long = System.currentTimeMillis(),
  ) {
    val entries = dir.listFiles() ?: return
    val freshRegular = mutableListOf<File>()
    for (existing in entries) {
      if (existing.name == keepName) continue
      val ageMs = nowMs - existing.lastModified()
      if (existing.name.startsWith(".tmp-")) {
        if (ageMs > CACHE_TMP_MAX_AGE_MS) {
          existing.delete()
        }
        continue
      }
      if (ageMs > CACHE_MAX_AGE_MS) {
        existing.delete()
      } else {
        freshRegular.add(existing)
      }
    }
    val maxOtherEntries = (CACHE_MAX_ENTRIES - 1).coerceAtLeast(0)
    if (freshRegular.size > maxOtherEntries) {
      freshRegular
        .sortedWith(compareByDescending<File> { it.lastModified() }.thenByDescending { it.name })
        .drop(maxOtherEntries)
        .forEach { it.delete() }
    }
  }
}
