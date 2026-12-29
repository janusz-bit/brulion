package io.github.januszbit.brulion.mobile

import androidx.compose.ui.graphics.ImageBitmap

/**
 * Decodes validated PNG bytes into a Compose [ImageBitmap], returning `null` if decoding fails
 * or the platform codec rejects the bytes. Always validate bytes with
 * [BrulionPdfPngValidator.validatePngBytes] first.
 */
expect fun decodePngImageBitmap(bytes: ByteArray): ImageBitmap?

/**
 * Reusable vault-jail relative path validator used across clickable `[[wikilink]]` resolution,
 * editable `Bases` row creation, and host-wired `Pdf` page rendering.
 */
object BrulionVaultPathValidator {
    private val blockedSchemes = listOf("file:", "http:", "https:", "ftp:", "javascript:", "data:", "content:")

    /**
     * Returns a sanitized vault-relative path, or `null` if [rawPath] attempts directory
     * traversal, absolute/drive-qualified access, scheme smuggling, backslashes, or control bytes.
     */
    fun validateRelativePath(rawPath: String): String? {
        val trimmed = rawPath.trim()
        if (trimmed.isEmpty()) return null
        if (trimmed.any { it.code < 0x20 || it.code == 0x7F }) return null
        if (trimmed.contains('\\')) return null
        if (trimmed.startsWith('/')) return null
        val lower = trimmed.lowercase()
        if (blockedSchemes.any { lower.startsWith(it) }) return null
        // Windows drive prefix like "C:" or "C:/foo"
        if (trimmed.length >= 2 && trimmed[0].isLetter() && trimmed[1] == ':') return null
        val segments = trimmed.split('/')
        if (segments.any { it == ".." || it.isEmpty() || it == "." }) {
            // Allow single leading "./"? No — keep canonical vault-relative paths strict.
            return null
        }
        return trimmed
    }

    /** Strips `#heading`, `^block`, and `|alias` suffixes from a wikilink target and validates it. */
    fun validateWikilinkTarget(rawTarget: String): String? {
        val beforeAlias = rawTarget.substringBefore('|').trim()
        val beforeBlock = beforeAlias.substringBefore('^').trim()
        val beforeHeading = beforeBlock.substringBefore('#').trim()
        if (beforeHeading.isEmpty()) return null
        return validateRelativePath(beforeHeading)
    }
}

/**
 * Pure-Kotlin Base64 decoder and strict PNG signature/IHDR validator for host-rendered PDF pages.
 * Ensures non-PNG / spoofed / truncated payloads fail closed before ever reaching image decoding.
 */
object BrulionPdfPngValidator {
    val PNG_SIGNATURE: ByteArray = byteArrayOf(
        0x89.toByte(),
        0x50, // 'P'
        0x4E, // 'N'
        0x47, // 'G'
        0x0D, // CR
        0x0A, // LF
        0x1A, // SUB
        0x0A, // LF
    )

    private const val MIN_PNG_BYTES = 24 // 8 signature + 4 len + 4 "IHDR" + 4 width + 4 height
    private const val MAX_PNG_BYTES = 32 * 1024 * 1024 // 32 MiB ceiling

    fun hasValidPngSignature(bytes: ByteArray): Boolean {
        if (bytes.size < PNG_SIGNATURE.size) return false
        for (i in PNG_SIGNATURE.indices) {
            if (bytes[i] != PNG_SIGNATURE[i]) return false
        }
        return true
    }

    /** Validates the 8-byte PNG signature, minimum IHDR chunk header, and positive dimensions. */
    fun validatePngBytes(bytes: ByteArray): Pair<Int, Int>? {
        if (bytes.size < MIN_PNG_BYTES || bytes.size > MAX_PNG_BYTES) return null
        if (!hasValidPngSignature(bytes)) return null
        // IHDR length must be 13 bytes and chunk type must be "IHDR"
        val ihdrLen = readBigEndianUInt32(bytes, 8)
        if (ihdrLen != 13L) return null
        if (
            bytes[12] != 'I'.code.toByte() ||
            bytes[13] != 'H'.code.toByte() ||
            bytes[14] != 'D'.code.toByte() ||
            bytes[15] != 'R'.code.toByte()
        ) {
            return null
        }
        val width = readBigEndianUInt32(bytes, 16)
        val height = readBigEndianUInt32(bytes, 20)
        if (width <= 0L || height <= 0L || width > 32_768L || height > 32_768L) return null
        return width.toInt() to height.toInt()
    }

    private fun readBigEndianUInt32(bytes: ByteArray, offset: Int): Long =
        ((bytes[offset].toLong() and 0xFFL) shl 24) or
            ((bytes[offset + 1].toLong() and 0xFFL) shl 16) or
            ((bytes[offset + 2].toLong() and 0xFFL) shl 8) or
            (bytes[offset + 3].toLong() and 0xFFL)

    /** Pure-Kotlin RFC 4648 Base64 decoder (ignores ASCII whitespace, fails closed on invalid chars). */
    fun decodeBase64(raw: String): ByteArray? {
        val cleaned = buildString(raw.length) {
            for (ch in raw) {
                if (ch != ' ' && ch != '\n' && ch != '\r' && ch != '\t') append(ch)
            }
        }
        if (cleaned.isEmpty()) return null
        if (cleaned.length % 4 != 0) return null
        val out = ByteArray((cleaned.length / 4) * 3)
        var outPos = 0
        var i = 0
        while (i < cleaned.length) {
            val c0 = base64Index(cleaned[i])
            val c1 = base64Index(cleaned[i + 1])
            val p2 = cleaned[i + 2] == '='
            val p3 = cleaned[i + 3] == '='
            val c2 = if (p2) 0 else base64Index(cleaned[i + 2])
            val c3 = if (p3) 0 else base64Index(cleaned[i + 3])
            if (c0 < 0 || c1 < 0 || c2 < 0 || c3 < 0) return null
            if (p2 && !p3) return null
            if ((p2 || p3) && i + 4 != cleaned.length) return null
            val triple = (c0 shl 18) or (c1 shl 12) or (c2 shl 6) or c3
            out[outPos++] = ((triple ushr 16) and 0xFF).toByte()
            if (!p2) out[outPos++] = ((triple ushr 8) and 0xFF).toByte()
            if (!p3) out[outPos++] = (triple and 0xFF).toByte()
            i += 4
        }
        return out.copyOf(outPos)
    }

    private fun base64Index(ch: Char): Int = when (ch) {
        in 'A'..'Z' -> ch - 'A'
        in 'a'..'z' -> ch - 'a' + 26
        in '0'..'9' -> ch - '0' + 52
        '+' -> 62
        '/' -> 63
        else -> -1
    }

    /** Decodes Base64 and validates exact 8-byte PNG signature + IHDR dimensions. */
    fun decodeAndValidatePng(base64: String): Triple<ByteArray, Int, Int>? {
        val bytes = decodeBase64(base64) ?: return null
        val (w, h) = validatePngBytes(bytes) ?: return null
        return Triple(bytes, w, h)
    }
}

/** Block kinds produced by [BrulionMarkdownCodec] for the interactive Compose outliner. */
enum class OutlinerBlockKind {
    Frontmatter,
    Heading,
    Task,
    Bullet,
    OrderedList,
    Quote,
    Callout,
    CodeFence,
    Table,
    MathBlock,
    HorizontalRule,
    Blank,
    Plain,
}

/**
 * Lossless Markdown block node. Every node stores its exact [rawLines] and [lineEndings]
 * so serialization reproduces the original text byte-for-byte including LF/CRLF mix,
 * malformed/unclosed fences, frontmatter, and Polish UTF-8 diacritics (`ąćęłńóśźż`).
 */
data class OutlinerBlock(
    val id: Int,
    val kind: OutlinerBlockKind,
    val startLineIdx: Int,
    val endLineIdx: Int,
    val rawLines: List<String>,
    val indentColumns: Int,
    val indentPrefix: String,
    val headingLevel: Int = 0,
    val listMarker: String = "",
    val taskChecked: Boolean? = null,
    val calloutType: String = "",
    val displayText: String = "",
) {
    val isFoldable: Boolean
        get() = kind == OutlinerBlockKind.Heading ||
            kind == OutlinerBlockKind.Frontmatter ||
            kind == OutlinerBlockKind.CodeFence ||
            kind == OutlinerBlockKind.MathBlock ||
            kind == OutlinerBlockKind.Callout ||
            kind == OutlinerBlockKind.Bullet ||
            kind == OutlinerBlockKind.OrderedList ||
            kind == OutlinerBlockKind.Task

    val lineCount: Int
        get() = rawLines.size
}

data class ParsedMarkdownDocument(
    val blocks: List<OutlinerBlock>,
    val lineEnding: String,
    val perLineEndings: List<String>,
    val hasTrailingNewline: Boolean,
)

/**
 * Lossless Markdown block parser, serializer, and outliner mutation engine.
 */
object BrulionMarkdownCodec {
    private val orderedListRegex = Regex("^(\\d+[.)])\\s+(.*)$")
    private val taskPrefixRegex = Regex("^([-*+])\\s+\\[([ xX])]\\s*(.*)$")
    private val bulletPrefixRegex = Regex("^([-*+])\\s+(.*)$")
    private val headingRegex = Regex("^(#{1,6})\\s+(.*)$")
    private val calloutRegex = Regex("^>\\s*\\[!([A-Za-z0-9_-]+)](.*)$")
    private val hrRegex = Regex("^\\s*(?:(-\\s*){3,}|(\\*\\s*){3,}|(_\\s*){3,})\\s*$")

    /** Splits [raw] while recording each line's exact ending (`"\r\n"`, `"\n"`, or `""`). */
    private fun splitPreservingEndings(raw: String): Triple<List<String>, List<String>, Boolean> {
        if (raw.isEmpty()) {
            return Triple(emptyList(), emptyList(), false)
        }
        val lines = mutableListOf<String>()
        val endings = mutableListOf<String>()
        var start = 0
        var i = 0
        while (i < raw.length) {
            when (raw[i]) {
                '\r' -> {
                    lines.add(raw.substring(start, i))
                    if (i + 1 < raw.length && raw[i + 1] == '\n') {
                        endings.add("\r\n")
                        i += 2
                    } else {
                        endings.add("\r")
                        i++
                    }
                    start = i
                }
                '\n' -> {
                    lines.add(raw.substring(start, i))
                    endings.add("\n")
                    i++
                    start = i
                }
                else -> i++
            }
        }
        val hasTrailingNewline = start == raw.length && endings.isNotEmpty()
        if (start < raw.length) {
            lines.add(raw.substring(start))
            endings.add("")
        }
        return Triple(lines, endings, hasTrailingNewline)
    }

    fun detectDominantLineEnding(raw: String): String {
        var crlf = 0
        var lf = 0
        var i = 0
        while (i < raw.length) {
            if (raw[i] == '\r' && i + 1 < raw.length && raw[i + 1] == '\n') {
                crlf++
                i += 2
            } else if (raw[i] == '\n') {
                lf++
                i++
            } else {
                i++
            }
        }
        return if (crlf > lf) "\r\n" else "\n"
    }

    fun parse(raw: String): ParsedMarkdownDocument {
        if (raw.isEmpty()) {
            return ParsedMarkdownDocument(
                blocks = emptyList(),
                lineEnding = "\n",
                perLineEndings = emptyList(),
                hasTrailingNewline = false,
            )
        }
        val dominant = detectDominantLineEnding(raw)
        val (lines, endings, hasTrailing) = splitPreservingEndings(raw)
        val blocks = parseLines(lines)
        return ParsedMarkdownDocument(
            blocks = blocks,
            lineEnding = dominant,
            perLineEndings = endings,
            hasTrailingNewline = hasTrailing,
        )
    }

    /** Serializes [doc] back to Markdown preserving original LF/CRLF line endings and trailing newline. */
    fun serialize(doc: ParsedMarkdownDocument): String {
        if (doc.blocks.isEmpty()) return ""
        val allLines = doc.blocks.flatMap { it.rawLines }
        val sb = StringBuilder()
        allLines.forEachIndexed { idx, line ->
            sb.append(line)
            val ending = if (idx < doc.perLineEndings.size) {
                doc.perLineEndings[idx]
            } else if (idx < allLines.lastIndex || doc.hasTrailingNewline) {
                doc.lineEnding
            } else {
                ""
            }
            sb.append(ending)
        }
        return sb.toString()
    }

    /** Serializes a flat line list with explicit [lineEnding] and [hasTrailingNewline]. */
    fun serializeLines(
        lines: List<String>,
        lineEnding: String = "\n",
        hasTrailingNewline: Boolean = true,
    ): String {
        if (lines.isEmpty()) return ""
        val sb = StringBuilder()
        lines.forEachIndexed { idx, line ->
            sb.append(line)
            if (idx < lines.lastIndex || hasTrailingNewline) {
                sb.append(lineEnding)
            }
        }
        return sb.toString()
    }

    /** Parses a list of lines (without line endings) into structured [OutlinerBlock] nodes. */
    fun parseLines(lines: List<String>): List<OutlinerBlock> {
        if (lines.isEmpty()) return emptyList()
        val out = mutableListOf<OutlinerBlock>()
        var i = 0
        var nextId = 0

        // 1. YAML frontmatter anchored at index 0
        if (lines[0].trim() == "---") {
            var closeIdx = -1
            for (j in 1 until lines.size) {
                val t = lines[j].trim()
                if (t == "---" || t == "...") {
                    closeIdx = j
                    break
                }
            }
            if (closeIdx > 0) {
                val slice = lines.subList(0, closeIdx + 1).toList()
                out.add(
                    OutlinerBlock(
                        id = nextId++,
                        kind = OutlinerBlockKind.Frontmatter,
                        startLineIdx = 0,
                        endLineIdx = closeIdx,
                        rawLines = slice,
                        indentColumns = 0,
                        indentPrefix = "",
                        displayText = slice.drop(1).dropLast(1).joinToString(" · "),
                    ),
                )
                i = closeIdx + 1
            }
        }

        while (i < lines.size) {
            val line = lines[i]
            val trimmed = line.trim()
            val (indentPrefix, indentCols) = measureIndent(line)

            // Blank line
            if (trimmed.isEmpty()) {
                out.add(
                    OutlinerBlock(
                        id = nextId++,
                        kind = OutlinerBlockKind.Blank,
                        startLineIdx = i,
                        endLineIdx = i,
                        rawLines = listOf(line),
                        indentColumns = 0,
                        indentPrefix = "",
                        displayText = "",
                    ),
                )
                i++
                continue
            }

            // Fenced code block (``` or ~~~)
            val fenceMarker = detectCodeFence(trimmed)
            if (fenceMarker != null) {
                val start = i
                var end = i
                i++
                while (i < lines.size) {
                    end = i
                    val candidate = lines[i].trim()
                    if (isClosingFence(candidate, fenceMarker)) {
                        i++
                        break
                    }
                    i++
                }
                val slice = lines.subList(start, end + 1).toList()
                out.add(
                    OutlinerBlock(
                        id = nextId++,
                        kind = OutlinerBlockKind.CodeFence,
                        startLineIdx = start,
                        endLineIdx = end,
                        rawLines = slice,
                        indentColumns = indentCols,
                        indentPrefix = indentPrefix,
                        displayText = slice.first().trim(),
                    ),
                )
                continue
            }

            // Math block ($$ ... $$)
            if (trimmed.startsWith("$$")) {
                val start = i
                var end = i
                if (trimmed.length > 2 && trimmed.endsWith("$$")) {
                    i++
                } else {
                    i++
                    while (i < lines.size) {
                        end = i
                        if (lines[i].trim().endsWith("$$")) {
                            i++
                            break
                        }
                        i++
                    }
                }
                val slice = lines.subList(start, end + 1).toList()
                out.add(
                    OutlinerBlock(
                        id = nextId++,
                        kind = OutlinerBlockKind.MathBlock,
                        startLineIdx = start,
                        endLineIdx = end,
                        rawLines = slice,
                        indentColumns = indentCols,
                        indentPrefix = indentPrefix,
                        displayText = slice.joinToString("\n"),
                    ),
                )
                continue
            }

            // Table block (2+ consecutive pipe lines, or single line with leading & trailing pipe + separator)
            if (looksLikeTableRow(trimmed) && i + 1 < lines.size && looksLikeTableSeparator(lines[i + 1].trim())) {
                val start = i
                var end = i + 1
                i += 2
                while (i < lines.size && looksLikeTableRow(lines[i].trim())) {
                    end = i
                    i++
                }
                val slice = lines.subList(start, end + 1).toList()
                out.add(
                    OutlinerBlock(
                        id = nextId++,
                        kind = OutlinerBlockKind.Table,
                        startLineIdx = start,
                        endLineIdx = end,
                        rawLines = slice,
                        indentColumns = indentCols,
                        indentPrefix = indentPrefix,
                        displayText = slice.first().trim(),
                    ),
                )
                continue
            }

            // Horizontal rule
            if (hrRegex.matches(line)) {
                out.add(
                    OutlinerBlock(
                        id = nextId++,
                        kind = OutlinerBlockKind.HorizontalRule,
                        startLineIdx = i,
                        endLineIdx = i,
                        rawLines = listOf(line),
                        indentColumns = indentCols,
                        indentPrefix = indentPrefix,
                        displayText = trimmed,
                    ),
                )
                i++
                continue
            }

            val withoutIndent = line.substring(indentPrefix.length)

            // Heading (H1-H6)
            val headingMatch = headingRegex.matchEntire(withoutIndent)
            if (headingMatch != null) {
                val level = headingMatch.groupValues[1].length
                val text = headingMatch.groupValues[2]
                out.add(
                    OutlinerBlock(
                        id = nextId++,
                        kind = OutlinerBlockKind.Heading,
                        startLineIdx = i,
                        endLineIdx = i,
                        rawLines = listOf(line),
                        indentColumns = indentCols,
                        indentPrefix = indentPrefix,
                        headingLevel = level,
                        displayText = text,
                    ),
                )
                i++
                continue
            }

            // Callout (> [!TYPE] title)
            val calloutMatch = calloutRegex.matchEntire(withoutIndent)
            if (calloutMatch != null) {
                val type = calloutMatch.groupValues[1].uppercase()
                val title = calloutMatch.groupValues[2].trim()
                out.add(
                    OutlinerBlock(
                        id = nextId++,
                        kind = OutlinerBlockKind.Callout,
                        startLineIdx = i,
                        endLineIdx = i,
                        rawLines = listOf(line),
                        indentColumns = indentCols,
                        indentPrefix = indentPrefix,
                        calloutType = type,
                        displayText = title.ifBlank { type },
                    ),
                )
                i++
                continue
            }

            // Quote
            if (withoutIndent.startsWith(">")) {
                val text = withoutIndent.removePrefix(">").removePrefix(" ")
                out.add(
                    OutlinerBlock(
                        id = nextId++,
                        kind = OutlinerBlockKind.Quote,
                        startLineIdx = i,
                        endLineIdx = i,
                        rawLines = listOf(line),
                        indentColumns = indentCols,
                        indentPrefix = indentPrefix,
                        displayText = text,
                    ),
                )
                i++
                continue
            }

            // Task checkbox (- [ ] / - [x] / * [X] / + [x])
            val taskMatch = taskPrefixRegex.matchEntire(withoutIndent)
            if (taskMatch != null) {
                val marker = taskMatch.groupValues[1]
                val checked = taskMatch.groupValues[2].equals("x", ignoreCase = true)
                val body = taskMatch.groupValues[3]
                out.add(
                    OutlinerBlock(
                        id = nextId++,
                        kind = OutlinerBlockKind.Task,
                        startLineIdx = i,
                        endLineIdx = i,
                        rawLines = listOf(line),
                        indentColumns = indentCols,
                        indentPrefix = indentPrefix,
                        listMarker = marker,
                        taskChecked = checked,
                        displayText = body,
                    ),
                )
                i++
                continue
            }

            // Bullet list
            val bulletMatch = bulletPrefixRegex.matchEntire(withoutIndent)
            if (bulletMatch != null) {
                out.add(
                    OutlinerBlock(
                        id = nextId++,
                        kind = OutlinerBlockKind.Bullet,
                        startLineIdx = i,
                        endLineIdx = i,
                        rawLines = listOf(line),
                        indentColumns = indentCols,
                        indentPrefix = indentPrefix,
                        listMarker = bulletMatch.groupValues[1],
                        displayText = bulletMatch.groupValues[2],
                    ),
                )
                i++
                continue
            }

            // Ordered list
            val ordMatch = orderedListRegex.matchEntire(withoutIndent)
            if (ordMatch != null) {
                out.add(
                    OutlinerBlock(
                        id = nextId++,
                        kind = OutlinerBlockKind.OrderedList,
                        startLineIdx = i,
                        endLineIdx = i,
                        rawLines = listOf(line),
                        indentColumns = indentCols,
                        indentPrefix = indentPrefix,
                        listMarker = ordMatch.groupValues[1],
                        displayText = ordMatch.groupValues[2],
                    ),
                )
                i++
                continue
            }

            // Plain paragraph line
            out.add(
                OutlinerBlock(
                    id = nextId++,
                    kind = OutlinerBlockKind.Plain,
                    startLineIdx = i,
                    endLineIdx = i,
                    rawLines = listOf(line),
                    indentColumns = indentCols,
                    indentPrefix = indentPrefix,
                    displayText = withoutIndent,
                ),
            )
            i++
        }

        return out
    }

    /** Returns `true` if [lineIdx] is hidden inside a folded ancestor block. */
    fun hiddenLineIndices(blocks: List<OutlinerBlock>, foldedStartLines: Set<Int>): Set<Int> {
        if (foldedStartLines.isEmpty() || blocks.isEmpty()) return emptySet()
        val hidden = mutableSetOf<Int>()
        var idx = 0
        while (idx < blocks.size) {
            val blk = blocks[idx]
            if (blk.startLineIdx in foldedStartLines) {
                when (blk.kind) {
                    OutlinerBlockKind.Frontmatter,
                    OutlinerBlockKind.CodeFence,
                    OutlinerBlockKind.MathBlock,
                    -> {
                        for (lineNo in (blk.startLineIdx + 1)..blk.endLineIdx) {
                            hidden.add(lineNo)
                        }
                        idx++
                    }
                    OutlinerBlockKind.Heading -> {
                        var j = idx + 1
                        while (j < blocks.size) {
                            val next = blocks[j]
                            if (next.kind == OutlinerBlockKind.Heading && next.headingLevel <= blk.headingLevel) {
                                break
                            }
                            for (lineNo in next.startLineIdx..next.endLineIdx) {
                                hidden.add(lineNo)
                            }
                            j++
                        }
                        idx = j
                    }
                    OutlinerBlockKind.Bullet,
                    OutlinerBlockKind.OrderedList,
                    OutlinerBlockKind.Task,
                    -> {
                        var j = idx + 1
                        while (j < blocks.size) {
                            val next = blocks[j]
                            if (next.kind == OutlinerBlockKind.Blank) {
                                break
                            }
                            if (next.indentColumns <= blk.indentColumns) {
                                break
                            }
                            for (lineNo in next.startLineIdx..next.endLineIdx) {
                                hidden.add(lineNo)
                            }
                            j++
                        }
                        idx = j
                    }
                    OutlinerBlockKind.Callout -> {
                        var j = idx + 1
                        while (j < blocks.size) {
                            val next = blocks[j]
                            if (next.kind != OutlinerBlockKind.Quote) break
                            for (lineNo in next.startLineIdx..next.endLineIdx) {
                                hidden.add(lineNo)
                            }
                            j++
                        }
                        idx = j
                    }
                    else -> idx++
                }
            } else {
                idx++
            }
        }
        return hidden
    }

    /** Returns the index range of the frontmatter block anchored at line 0, or `null` if none. */
    fun frontmatterLineRange(lines: List<String>): IntRange? {
        if (lines.isEmpty() || lines[0].trim() != "---") return null
        for (j in 1 until lines.size) {
            val t = lines[j].trim()
            if (t == "---" || t == "...") return 0..j
        }
        return null
    }

    fun indentLine(line: String): String = "  $line"

    fun outdentLine(line: String): String = when {
        line.startsWith("  ") -> line.drop(2)
        line.startsWith("\t") -> line.drop(1)
        line.startsWith(" ") -> line.drop(1)
        else -> line
    }

    fun toggleTaskLine(line: String): String {
        val (prefix, _) = measureIndent(line)
        val rest = line.substring(prefix.length)
        val taskMatch = taskPrefixRegex.matchEntire(rest)
        if (taskMatch != null) {
            val marker = taskMatch.groupValues[1]
            val checked = taskMatch.groupValues[2].equals("x", ignoreCase = true)
            val body = taskMatch.groupValues[3]
            val nextBox = if (checked) "[ ]" else "[x]"
            return "$prefix$marker $nextBox $body".trimEnd()
        }
        val bulletMatch = bulletPrefixRegex.matchEntire(rest)
        if (bulletMatch != null) {
            val marker = bulletMatch.groupValues[1]
            val body = bulletMatch.groupValues[2]
            return "$prefix$marker [ ] $body"
        }
        return "$prefix- [ ] ${rest.trimStart()}"
    }

    private fun measureIndent(line: String): Pair<String, Int> {
        var cols = 0
        var i = 0
        while (i < line.length) {
            when (line[i]) {
                ' ' -> {
                    cols++
                    i++
                }
                '\t' -> {
                    cols += 2
                    i++
                }
                else -> break
            }
        }
        return line.substring(0, i) to cols
    }

    private fun detectCodeFence(trimmed: String): Pair<Char, Int>? {
        val ch = trimmed.firstOrNull() ?: return null
        if (ch != '`' && ch != '~') return null
        var count = 0
        while (count < trimmed.length && trimmed[count] == ch) count++
        return if (count >= 3) ch to count else null
    }

    private fun isClosingFence(trimmed: String, opening: Pair<Char, Int>): Boolean {
        val (ch, minLen) = opening
        var count = 0
        while (count < trimmed.length && trimmed[count] == ch) count++
        if (count < minLen) return false
        return trimmed.substring(count).isBlank()
    }

    private fun looksLikeTableRow(trimmed: String): Boolean =
        trimmed.contains('|') && trimmed.length >= 2

    private fun looksLikeTableSeparator(trimmed: String): Boolean {
        if (!trimmed.contains('|') || !trimmed.contains('-')) return false
        val stripped = trimmed.trim('|', ' ', '\t')
        if (stripped.isEmpty()) return false
        return stripped.split('|').all { cell ->
            val c = cell.trim()
            c.isNotEmpty() && c.all { it == '-' || it == ':' }
        }
    }
}

/** Inline Markdown AST produced by [BrulionInlineParser]. */
sealed interface BrulionInlineSpan {
    val raw: String

    data class Text(val text: String) : BrulionInlineSpan {
        override val raw: String get() = text
    }

    data class Wikilink(
        override val raw: String,
        val target: String,
        val alias: String,
        val heading: String = "",
        val blockId: String = "",
    ) : BrulionInlineSpan {
        val display: String get() = alias.ifBlank { target }
    }

    data class Tag(
        override val raw: String,
        val tag: String,
    ) : BrulionInlineSpan

    data class Bold(
        override val raw: String,
        val text: String,
    ) : BrulionInlineSpan

    data class Italic(
        override val raw: String,
        val text: String,
    ) : BrulionInlineSpan

    data class Code(
        override val raw: String,
        val code: String,
    ) : BrulionInlineSpan

    data class Link(
        override val raw: String,
        val label: String,
        val url: String,
    ) : BrulionInlineSpan

    data class BlockRef(
        override val raw: String,
        val ref: String,
    ) : BrulionInlineSpan

    data class BlockId(
        override val raw: String,
        val id: String,
    ) : BrulionInlineSpan
}

/**
 * Safe single-pass inline Markdown parser supporting wikilinks (`[[target|alias]]`),
 * Unicode/nested `#tags` (ignoring code spans and mid-word `#`), `**bold**`/`__bold__`,
 * `*italic*`/`_italic_`, inline code, `[label](url)`, `((block-ref))`, and `^block-id`.
 * Unclosed delimiters fall back cleanly to literal text (never throws, never drops characters).
 */
object BrulionInlineParser {
    private val safeUrlSchemes = listOf("https://", "http://", "mailto:")

    fun isSafeExternalUrl(url: String): Boolean {
        val trimmed = url.trim().lowercase()
        return safeUrlSchemes.any { trimmed.startsWith(it) }
    }

    fun parse(input: String): List<BrulionInlineSpan> {
        if (input.isEmpty()) return emptyList()
        val spans = mutableListOf<BrulionInlineSpan>()
        val textBuf = StringBuilder()
        var i = 0

        fun flushText() {
            if (textBuf.isNotEmpty()) {
                spans.add(BrulionInlineSpan.Text(textBuf.toString()))
                textBuf.clear()
            }
        }

        while (i < input.length) {
            val ch = input[i]

            // 1. Inline code span (`...` or ``...``) — wins over all inner syntax
            if (ch == '`') {
                var tickCount = 0
                while (i + tickCount < input.length && input[i + tickCount] == '`') tickCount++
                val marker = "`".repeat(tickCount)
                val close = input.indexOf(marker, startIndex = i + tickCount)
                if (close > i + tickCount) {
                    flushText()
                    val code = input.substring(i + tickCount, close)
                    val raw = input.substring(i, close + tickCount)
                    spans.add(BrulionInlineSpan.Code(raw = raw, code = code))
                    i = close + tickCount
                    continue
                }
                textBuf.append(marker)
                i += tickCount
                continue
            }

            // 2. Wikilink [[target#heading|alias]]
            if (ch == '[' && i + 1 < input.length && input[i + 1] == '[') {
                val close = input.indexOf("]]", startIndex = i + 2)
                if (close > i + 2) {
                    val inner = input.substring(i + 2, close)
                    if (!inner.contains('\n') && inner.isNotBlank()) {
                        val pipeIdx = inner.indexOf('|')
                        val targetPart = (if (pipeIdx >= 0) inner.substring(0, pipeIdx) else inner).trim()
                        val aliasPart = if (pipeIdx >= 0) inner.substring(pipeIdx + 1).trim() else ""
                        val blockIdx = targetPart.indexOf('^')
                        val headingIdx = targetPart.indexOf('#')
                        val target = when {
                            headingIdx >= 0 -> targetPart.substring(0, headingIdx)
                            blockIdx >= 0 -> targetPart.substring(0, blockIdx)
                            else -> targetPart
                        }.trim()
                        val heading = if (headingIdx >= 0) {
                            val endIdx = if (blockIdx > headingIdx) blockIdx else targetPart.length
                            targetPart.substring(headingIdx + 1, endIdx).trim()
                        } else {
                            ""
                        }
                        val blockId = if (blockIdx >= 0) targetPart.substring(blockIdx + 1).trim() else ""
                        flushText()
                        spans.add(
                            BrulionInlineSpan.Wikilink(
                                raw = input.substring(i, close + 2),
                                target = target,
                                alias = aliasPart.ifBlank { targetPart },
                                heading = heading,
                                blockId = blockId,
                            ),
                        )
                        i = close + 2
                        continue
                    }
                }
                textBuf.append("[[")
                i += 2
                continue
            }

            // 3. Block reference ((block-ref))
            if (ch == '(' && i + 1 < input.length && input[i + 1] == '(') {
                val close = input.indexOf("))", startIndex = i + 2)
                if (close > i + 2) {
                    val inner = input.substring(i + 2, close).trim()
                    if (inner.isNotEmpty() && !inner.contains('\n') && !inner.contains(' ')) {
                        flushText()
                        spans.add(BrulionInlineSpan.BlockRef(raw = input.substring(i, close + 2), ref = inner))
                        i = close + 2
                        continue
                    }
                }
                textBuf.append("((")
                i += 2
                continue
            }

            // 4. Markdown link [label](url)
            if (ch == '[') {
                val closeBracket = input.indexOf(']', startIndex = i + 1)
                if (closeBracket > i + 1 && closeBracket + 1 < input.length && input[closeBracket + 1] == '(') {
                    val closeParen = input.indexOf(')', startIndex = closeBracket + 2)
                    if (closeParen > closeBracket + 2) {
                        val label = input.substring(i + 1, closeBracket)
                        val url = input.substring(closeBracket + 2, closeParen).trim()
                        if (!label.contains('\n') && !url.contains('\n')) {
                            flushText()
                            spans.add(
                                BrulionInlineSpan.Link(
                                    raw = input.substring(i, closeParen + 1),
                                    label = label,
                                    url = url,
                                ),
                            )
                            i = closeParen + 1
                            continue
                        }
                    }
                }
                textBuf.append(ch)
                i++
                continue
            }

            // 5. Bold (**text** or __text__)
            if ((ch == '*' || ch == '_') && i + 1 < input.length && input[i + 1] == ch) {
                val delim = "$ch$ch"
                val close = input.indexOf(delim, startIndex = i + 2)
                if (close > i + 2) {
                    val inner = input.substring(i + 2, close)
                    if (!inner.startsWith(' ') && !inner.endsWith(' ') && !inner.contains('\n')) {
                        flushText()
                        spans.add(BrulionInlineSpan.Bold(raw = input.substring(i, close + 2), text = inner))
                        i = close + 2
                        continue
                    }
                }
                textBuf.append(delim)
                i += 2
                continue
            }

            // 6. Italic (*text* or _text_)
            if (ch == '*' || ch == '_') {
                val prevIsWord = i > 0 && isWordChar(input[i - 1])
                if (!(ch == '_' && prevIsWord)) {
                    val close = findClosingSingleDelim(input, i + 1, ch)
                    if (close > i + 1) {
                        val inner = input.substring(i + 1, close)
                        if (!inner.startsWith(' ') && !inner.endsWith(' ') && !inner.contains('\n')) {
                            flushText()
                            spans.add(BrulionInlineSpan.Italic(raw = input.substring(i, close + 1), text = inner))
                            i = close + 1
                            continue
                        }
                    }
                }
                textBuf.append(ch)
                i++
                continue
            }

            // 7. Tag #unicode/nested (must be at start or preceded by whitespace/opening punct)
            if (ch == '#' && isValidTagBoundary(input, i)) {
                var end = i + 1
                while (end < input.length && isTagChar(input[end])) end++
                val tagBody = input.substring(i + 1, end)
                if (tagBody.isNotEmpty() && !tagBody.all { it.isDigit() } && !tagBody.startsWith('/') && !tagBody.endsWith('/')) {
                    flushText()
                    spans.add(BrulionInlineSpan.Tag(raw = input.substring(i, end), tag = tagBody))
                    i = end
                    continue
                }
            }

            // 8. Trailing block ID ^block-id
            if (ch == '^' && (i == 0 || input[i - 1].isWhitespace())) {
                var end = i + 1
                while (end < input.length && isBlockIdChar(input[end])) end++
                val idBody = input.substring(i + 1, end)
                if (idBody.isNotEmpty() && (end == input.length || input[end].isWhitespace())) {
                    flushText()
                    spans.add(BrulionInlineSpan.BlockId(raw = input.substring(i, end), id = idBody))
                    i = end
                    continue
                }
            }

            textBuf.append(ch)
            i++
        }

        flushText()
        return spans
    }

    private fun findClosingSingleDelim(input: String, start: Int, ch: Char): Int {
        var j = start
        while (j < input.length) {
            if (input[j] == ch) {
                if (j + 1 < input.length && input[j + 1] == ch) {
                    j += 2
                    continue
                }
                return j
            }
            if (input[j] == '\n') return -1
            j++
        }
        return -1
    }

    private fun isValidTagBoundary(input: String, hashIdx: Int): Boolean {
        if (hashIdx == 0) return true
        val prev = input[hashIdx - 1]
        return prev.isWhitespace() || prev == '(' || prev == '[' || prev == '{' || prev == ',' || prev == ';'
    }

    private fun isWordChar(ch: Char): Boolean = ch.isLetterOrDigit() || ch == '_'

    private fun isTagChar(ch: Char): Boolean =
        ch.isLetterOrDigit() || ch == '_' || ch == '-' || ch == '/'

    private fun isBlockIdChar(ch: Char): Boolean =
        ch.isLetterOrDigit() || ch == '-' || ch == '_'
}
