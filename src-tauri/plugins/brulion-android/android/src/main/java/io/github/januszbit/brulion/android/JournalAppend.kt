// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.nio.ByteBuffer
import java.nio.charset.CharacterCodingException
import java.nio.charset.CodingErrorAction
import java.util.UUID

/**
 * Atomic append of a widget quick-add entry into today's daily note while Brulion is closed.
 * Mirrors `brulion-app-widgets::widget_action_block()` and `brulion-vault::append_block()`.
 */
internal object JournalAppend {
  private const val TEMP_PREFIX = ".brulion-tmp-"

  /** A note encrypted as a whole (`brulion-markdown::is_encrypted_note_path()`). */
  private val ENCRYPTED_EXTENSIONS = listOf(".mdenc", ".encrypted")

  fun actionBlock(action: WidgetAction): String {
    if (qtTrim(action.text).isEmpty()) return ""
    if (action.kind == WidgetAction.KIND_NOTE) return blockFromText(action.text)
    val date = parseDate(action.date) ?: return taskLine(action.text)
    val time = parseTime(action.time)
    return if (time != null) {
      taskLine(action.text, null, "${date} ${hhmm(time)}", action.alarm)
    } else {
      taskLine(action.text, date.toString(), null, false)
    }
  }

  fun taskLine(text: String, due: String? = null, reminder: String? = null, alarm: Boolean = false): String {
    val line = StringBuilder("- [ ] ").append(cleanItemText(text))
    if (!due.isNullOrEmpty()) line.append(" 📅 ").append(due)
    if (!reminder.isNullOrEmpty()) line.append(if (alarm) " ⏰! " else " ⏰ ").append(reminder)
    return line.toString()
  }

  private val ITEM_MARKER = Regex("^\\s*(?:[-*+]|\\d+[.)])\\s+")
  private val ITEM_CHECKBOX = Regex("^\\[[ xX/>\\-]\\]\\s*")
  private val LINE_BREAKS = Regex("\\s*[\\r\\n]+\\s*")
  private val LIST_MARKER = Regex("^([-*+]|\\d+[.)])\\s")
  private val EMPTY_BULLET = Regex("^\\s*[-*+]\\s*$")

  fun cleanItemText(text: String): String {
    var t = qtTrim(LINE_BREAKS.replace(text, " "))
    t = ITEM_MARKER.replaceFirst(t, "")
    t = ITEM_CHECKBOX.replaceFirst(t, "")
    return qtTrim(t)
  }

  fun blockFromText(text: String): String {
    val lines = text.replace("\r", "").split('\n').toMutableList()
    while (lines.isNotEmpty() && qtTrim(lines.first()).isEmpty()) lines.removeAt(0)
    while (lines.isNotEmpty() && qtTrim(lines.last()).isEmpty()) lines.removeAt(lines.size - 1)
    if (lines.isEmpty()) return ""
    var first = qtTrim(lines.first())
    if (!LIST_MARKER.containsMatchIn(first)) first = "- $first"
    val block = StringBuilder(first)
    for (i in 1 until lines.size) block.append("\n  ").append(qtTrim(lines[i]))
    return block.toString()
  }

  data class Line(val text: String, val eol: String)

  fun splitLines(content: String): List<Line> {
    val lines = ArrayList<Line>()
    var start = 0
    var i = 0
    val n = content.length
    while (i < n) {
      val c = content[i]
      if (c != '\n' && c != '\r') {
        i++
        continue
      }
      val eol = if (c == '\r' && i + 1 < n && content[i + 1] == '\n') "\r\n" else c.toString()
      lines.add(Line(content.substring(start, i), eol))
      i += eol.length
      start = i
    }
    lines.add(Line(content.substring(start), ""))
    return lines
  }

  fun detectEol(content: String): String {
    val i = content.indexOfFirst { it == '\n' || it == '\r' }
    if (i < 0 || content[i] == '\n') return "\n"
    return if (i + 1 < content.length && content[i + 1] == '\n') "\r\n" else "\r"
  }

  fun appendBlock(content: String, block: String): String {
    if (qtTrim(block).isEmpty()) return content
    val eol = detectEol(content)
    val existing = splitLines(content).toMutableList()
    while (existing.isNotEmpty() && qtTrim(existing.last().text).isEmpty()) existing.removeAt(existing.size - 1)
    if (existing.isNotEmpty() && EMPTY_BULLET.containsMatchIn(existing.last().text)) existing.removeAt(existing.size - 1)
    val out = StringBuilder()
    for (line in existing) out.append(line.text).append(line.eol)
    if (out.isNotEmpty() && !out.endsWith("\n") && !out.endsWith("\r")) out.append(eol)
    out.append(block.replace("\r", "").replace("\n", eol)).append(eol)
    return out.toString()
  }

  data class Result(
    val ok: Boolean,
    val file: File? = null,
    val line: Int = -1,
    val error: String = ""
  )

  fun appendToFile(root: File, path: String, newText: String, block: String): Result {
    if (qtTrim(block).isEmpty()) return Result(false, error = "empty")
    if (!path.endsWith(".md", ignoreCase = true)) return Result(false, error = "not a note")
    try {
      if (!root.isDirectory) return Result(false, error = "no notebook folder")
    } catch (e: SecurityException) {
      return Result(false, error = e.toString())
    }
    val target = resolveInside(root, path) ?: return Result(false, error = "outside the notebook")
    try {
      val exists = target.exists()
      if (exists && !target.isFile) return Result(false, error = "not a file")
      // The snapshot may be older than the day's encryption (another device's, synced since).
      if (!exists && encryptedTwin(target)) return Result(false, error = "encrypted")
      val size = if (exists) target.length() else -1L
      val mtime = if (exists) target.lastModified() else 0L
      val content = if (exists) decodeUtf8(target.readBytes()) ?: return Result(false, error = "not UTF-8") else newText
      val out = appendBlock(content, block)
      val parent = target.parentFile ?: return Result(false, error = "no folder")
      if (!parent.isDirectory && !parent.mkdirs()) return Result(false, error = "cannot create the folder")
      val temp = File(parent, TEMP_PREFIX + UUID.randomUUID().toString())
      try {
        FileOutputStream(temp).use { stream ->
          stream.write(out.toByteArray(Charsets.UTF_8))
          stream.fd.sync()
        }
        val unchanged = if (exists) target.isFile && target.length() == size && target.lastModified() == mtime else !target.exists()
        if (!unchanged) return Result(false, error = "changed meanwhile")
        if (!temp.renameTo(target)) return Result(false, error = "cannot replace the note")
      } finally {
        if (temp.exists()) temp.delete()
      }
      val blockLines = block.replace("\r", "").split('\n').size
      val line = splitLines(out).size - 1 - blockLines
      return Result(true, target, line)
    } catch (e: IOException) {
      return Result(false, error = e.toString())
    } catch (e: SecurityException) {
      return Result(false, error = e.toString())
    }
  }

  /** Whether the note [target] is there as an encrypted file, which only the app can add to. */
  private fun encryptedTwin(target: File): Boolean {
    val stem = target.path.dropLast(".md".length)
    return ENCRYPTED_EXTENSIONS.any { File(stem + it).exists() }
  }

  fun resolveInside(root: File, path: String): File? {
    if (path.isEmpty() || path.startsWith("/") || path.contains('\u0000')) return null
    return try {
      val base = root.canonicalFile
      val file = File(base, path).canonicalFile
      if (file.path.startsWith(base.path + File.separator)) file else null
    } catch (_: IOException) {
      null
    }
  }

  private fun decodeUtf8(bytes: ByteArray): String? =
    try {
      Charsets.UTF_8.newDecoder()
        .onMalformedInput(CodingErrorAction.REPORT)
        .onUnmappableCharacter(CodingErrorAction.REPORT)
        .decode(ByteBuffer.wrap(bytes))
        .toString()
    } catch (_: CharacterCodingException) {
      null
    }

  fun isQtSpace(c: Char): Boolean =
    c == ' ' || c in '\t'..'\r' || c == '\u0085' || c == '\u00A0' ||
      Character.getType(c).let {
        it == Character.SPACE_SEPARATOR.toInt() || it == Character.LINE_SEPARATOR.toInt() ||
          it == Character.PARAGRAPH_SEPARATOR.toInt()
      }

  fun qtTrim(s: String): String = s.trim { isQtSpace(it) }

  fun parseDate(text: String?): YmdDate? = YmdDate.parse(text)

  fun parseTime(text: String?): HmTime? = HmTime.parse(text)

  fun hhmm(time: HmTime): String = time.toString()
}
