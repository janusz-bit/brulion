// Brulion — offline-first Markdown notes. SPDX-License-Identifier: AGPL-3.0-or-later

package io.github.januszbit.brulion.android

import org.json.JSONArray
import org.json.JSONObject

/**
 * Pure logic of "Share -> Brulion" ([ShareActivity]): supported MIME/extensions (text, images,
 * PDFs), safe filenames, inbox expiry, and JSON payload construction for the WebView intake sheet.
 */
internal object ShareIntent {
  /** Largest file copied (bytes): 20 MiB to accommodate photos and PDFs safely. */
  const val MAX_BYTES = 20L * 1024 * 1024

  /** Most files of one share that are copied; excess files get `"tooMany"`. */
  const val MAX_FILES = 20

  /** Most characters of shared text kept. */
  const val MAX_TEXT_CHARS = 1_000_000

  /** Folder of copied shared files under app filesDir. */
  const val INBOX = "share-in"

  /** Copies older than 24 h are removed on the next share. */
  const val KEEP_MS = 24L * 60 * 60 * 1000

  private const val MAX_NAME = 100

  private val TEXT_EXTENSIONS = setOf("md", "markdown", "mdown", "mkd", "txt", "text")
  private val MEDIA_EXTENSIONS = setOf("png", "jpg", "jpeg", "webp", "gif", "heic", "pdf")

  fun isOwnAuthority(authority: String?, packageName: String): Boolean {
    val host = (authority ?: "").substringAfterLast('@')
    return host.isEmpty() || host == packageName || host.startsWith("$packageName.")
  }

  fun isText(name: String?, mime: String?): Boolean {
    val extension = name?.substringAfterLast('.', "")?.lowercase() ?: ""
    if (extension in TEXT_EXTENSIONS) return true
    return mime?.trim()?.lowercase()?.startsWith("text/") == true
  }

  fun isMediaOrPdf(name: String?, mime: String?): Boolean {
    val extension = name?.substringAfterLast('.', "")?.lowercase() ?: ""
    if (extension in MEDIA_EXTENSIONS) return true
    val normalized = mime?.trim()?.lowercase() ?: ""
    return normalized.startsWith("image/") || normalized == "application/pdf"
  }

  fun isSupported(name: String?, mime: String?): Boolean = isText(name, mime) || isMediaOrPdf(name, mime)

  fun copyName(displayName: String?, index: Int): String {
    val cleaned =
      (displayName ?: "")
        .map { c -> if (c == '/' || c == '\\' || c == ':' || c.code < 0x20 || c.code == 0x7F) '_' else c }
        .joinToString("")
        .trim()
        .trimStart('.')
        .trim()
    if (cleaned.isEmpty() || cleaned.all { it == '_' }) return "shared-$index.txt"
    if (cleaned.length <= MAX_NAME) return cleaned
    val dot = cleaned.lastIndexOf('.')
    val extension = if (dot > 0 && cleaned.length - dot <= 12) cleaned.substring(dot) else ""
    var stem = cleaned.substring(0, MAX_NAME - extension.length)
    if (stem.isNotEmpty() && Character.isHighSurrogate(stem.last())) stem = stem.dropLast(1)
    return stem + extension
  }

  fun folderName(nowMs: Long, n: Int): String = "$nowMs-$n"

  fun isExpired(name: String, nowMs: Long): Boolean {
    val stamp = name.substringBefore('-').toLongOrNull() ?: return true
    if (!Regex("""\d+-\d+""").matches(name)) return true
    return stamp > nowMs + 60_000 || nowMs - stamp > KEEP_MS
  }

  fun limitText(text: String?): String? {
    if (text == null || text.length <= MAX_TEXT_CHARS) return text
    var end = MAX_TEXT_CHARS
    if (Character.isHighSurrogate(text[end - 1])) end -= 1
    return text.substring(0, end)
  }

  data class SharedFile(
    val path: String?,
    val name: String?,
    val mime: String?,
    val size: Long,
    val error: String? = null
  ) {
    fun toJson(): JSONObject {
      val json = JSONObject()
      if (!path.isNullOrEmpty()) json.put("path", path)
      if (!name.isNullOrEmpty()) json.put("name", name)
      if (!mime.isNullOrEmpty()) json.put("mime", mime)
      if (size >= 0) json.put("size", size)
      if (!error.isNullOrEmpty()) json.put("error", error)
      return json
    }
  }

  fun isPreview(file: SharedFile, onlyInClipData: Boolean, subject: String?, text: String?): Boolean =
    onlyInClipData && file.error != null && !isText(file.name, file.mime) &&
      !(subject.isNullOrBlank() && text.isNullOrBlank())

  fun isEmpty(subject: String?, text: String?, files: List<SharedFile>): Boolean =
    subject.isNullOrBlank() && text.isNullOrBlank() && files.isEmpty()

  fun toJson(
    subject: String?,
    text: String?,
    dir: String?,
    files: List<SharedFile>,
    sourceApp: String? = null
  ): JSONObject {
    val json = JSONObject()
    if (!subject.isNullOrEmpty()) json.put("subject", subject)
    if (!text.isNullOrEmpty()) json.put("text", text)
    if (!dir.isNullOrEmpty()) json.put("dir", dir)
    if (!sourceApp.isNullOrEmpty()) json.put("sourceApp", sourceApp)
    if (files.isNotEmpty()) json.put("files", JSONArray().apply { files.forEach { put(it.toJson()) } })
    return json
  }
}
