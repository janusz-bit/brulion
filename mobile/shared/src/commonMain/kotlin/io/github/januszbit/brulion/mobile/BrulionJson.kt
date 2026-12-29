package io.github.januszbit.brulion.mobile

/**
 * Pure-Kotlin RFC 8259 JSON AST node for `commonMain` (zero external dependencies).
 */
sealed interface BrulionJsonValue {
    data class Obj(val fields: Map<String, BrulionJsonValue>) : BrulionJsonValue
    data class Arr(val items: List<BrulionJsonValue>) : BrulionJsonValue
    data class Str(val value: String) : BrulionJsonValue
    data class Num(val raw: String, val doubleValue: Double, val longValue: Long?) : BrulionJsonValue
    data class Bool(val value: Boolean) : BrulionJsonValue
    data object Null : BrulionJsonValue
}

/**
 * Pure-Kotlin RFC 8259 JSON string escaping, compact object builder, and resilient
 * recursive-descent parser shared across `mobile/shared` (`commonMain`) so user-supplied
 * paths, URLs, prompts, and credentials can never inject JSON keys, and RPC/host replies
 * are safely decoded into typed Kotlin models without ever leaking raw JSON to users.
 */
internal object BrulionJson {
    private const val HEX_DIGITS = "0123456789abcdef"
    private const val MAX_PARSE_DEPTH = 64

    /** Escapes [raw] for inclusion inside a JSON double-quoted string literal (RFC 8259 §7). */
    fun escape(raw: String): String = buildString(raw.length + 8) {
        for (ch in raw) {
            when (ch) {
                '\\' -> append("\\\\")
                '"' -> append("\\\"")
                '\b' -> append("\\b")
                '\u000C' -> append("\\f")
                '\n' -> append("\\n")
                '\r' -> append("\\r")
                '\t' -> append("\\t")
                else -> {
                    val code = ch.code
                    if (code < 0x20) {
                        append("\\u00")
                        append(HEX_DIGITS[(code ushr 4) and 0x0F])
                        append(HEX_DIGITS[code and 0x0F])
                    } else {
                        append(ch)
                    }
                }
            }
        }
    }

    /** Encodes [raw] as a quoted RFC 8259 JSON string literal. */
    fun quote(raw: String): String = "\"${escape(raw)}\""

    /** Builds a compact JSON object from [fields], escaping all keys and string values. */
    fun objectOf(vararg fields: Pair<String, Any?>): String = objectFrom(fields.asList())

    /** Builds a compact JSON object from [fields], escaping all keys and string values. */
    fun objectFrom(fields: List<Pair<String, Any?>>): String = buildString {
        append('{')
        var first = true
        for ((key, value) in fields) {
            if (!first) append(',')
            first = false
            append('"')
            append(escape(key))
            append("\":")
            appendValue(this, value)
        }
        append('}')
    }

    private fun appendValue(out: StringBuilder, value: Any?) {
        when (value) {
            null -> out.append("null")
            is String -> {
                out.append('"')
                out.append(escape(value))
                out.append('"')
            }
            is Boolean -> out.append(value)
            is Int -> out.append(value)
            is Long -> out.append(value)
            is Double -> {
                if (value.isFinite()) {
                    out.append(value)
                } else {
                    out.append("null")
                }
            }
            is Float -> {
                if (value.isFinite()) {
                    out.append(value)
                } else {
                    out.append("null")
                }
            }
            else -> {
                out.append('"')
                out.append(escape(value.toString()))
                out.append('"')
            }
        }
    }

    /** Parses [raw] as RFC 8259 JSON, returning `null` on blank, malformed, truncated, or overly nested input. */
    fun parse(raw: String): BrulionJsonValue? {
        if (raw.isBlank()) return null
        val parser = Parser(raw)
        val value = parser.parseValue(0) ?: return null
        parser.skipWhitespace()
        return if (parser.pos == raw.length) value else null
    }

    /** Extracts a human-readable message from a JSON response, or `null` if none is present. */
    fun extractHumanMessage(raw: String): String? {
        val trimmed = raw.trim()
        if (trimmed.isEmpty()) return null
        if (!trimmed.startsWith('{') && !trimmed.startsWith('[')) return trimmed
        val root = parse(trimmed) as? BrulionJsonValue.Obj ?: return null
        val msg = root.str("error_message", "errorMessage", "message", "detail")
            ?: root.str("error")?.takeIf { !it.trimStart().startsWith('{') }
        if (!msg.isNullOrBlank()) return msg.trim()
        val nested = root.obj("error")
        val nestedMsg = nested?.str("message", "error_message", "errorMessage", "detail")
        if (!nestedMsg.isNullOrBlank()) return nestedMsg.trim()
        return null
    }

    /**
     * Unwraps common RPC / HostReply / uiAction envelopes (`result_json`, `result`, `data`,
     * `payload`, `snapshot`, `value`), including stringified nested JSON payloads.
     */
    fun unwrap(raw: String, maxUnwraps: Int = 4): BrulionJsonValue? {
        var current = parse(raw) ?: return null
        repeat(maxUnwraps) {
            when (current) {
                is BrulionJsonValue.Str -> {
                    val inner = current.value.trim()
                    if ((inner.startsWith('{') && inner.endsWith('}')) || (inner.startsWith('[') && inner.endsWith(']'))) {
                        current = parse(inner) ?: return current
                    } else {
                        return current
                    }
                }
                is BrulionJsonValue.Obj -> {
                    val next = current.fields["result_json"]
                        ?: current.fields["resultJson"]
                        ?: current.fields["result"]
                        ?: current.fields["data"]
                        ?: current.fields["payload"]
                        ?: current.fields["snapshot"]
                    if (next != null) {
                        current = next
                    } else {
                        return current
                    }
                }
                else -> return current
            }
        }
        return current
    }

    private class Parser(private val src: String) {
        var pos: Int = 0

        fun skipWhitespace() {
            while (pos < src.length) {
                when (src[pos]) {
                    ' ', '\t', '\n', '\r' -> pos++
                    else -> return
                }
            }
        }

        fun parseValue(depth: Int): BrulionJsonValue? {
            if (depth > MAX_PARSE_DEPTH) return null
            skipWhitespace()
            if (pos >= src.length) return null
            return when (src[pos]) {
                '{' -> parseObject(depth + 1)
                '[' -> parseArray(depth + 1)
                '"' -> parseString()?.let { BrulionJsonValue.Str(it) }
                't' -> if (src.startsWith("true", pos)) {
                    pos += 4; BrulionJsonValue.Bool(true)
                } else null
                'f' -> if (src.startsWith("false", pos)) {
                    pos += 5; BrulionJsonValue.Bool(false)
                } else null
                'n' -> if (src.startsWith("null", pos)) {
                    pos += 4; BrulionJsonValue.Null
                } else null
                '-', in '0'..'9' -> parseNumber()
                else -> null
            }
        }

        private fun parseObject(depth: Int): BrulionJsonValue.Obj? {
            if (pos >= src.length || src[pos] != '{') return null
            pos++
            skipWhitespace()
            val map = LinkedHashMap<String, BrulionJsonValue>()
            if (pos < src.length && src[pos] == '}') {
                pos++
                return BrulionJsonValue.Obj(map)
            }
            while (pos < src.length) {
                skipWhitespace()
                val key = parseString() ?: return null
                skipWhitespace()
                if (pos >= src.length || src[pos] != ':') return null
                pos++
                val value = parseValue(depth) ?: return null
                map[key] = value
                skipWhitespace()
                if (pos >= src.length) return null
                when (src[pos]) {
                    ',' -> pos++
                    '}' -> {
                        pos++
                        return BrulionJsonValue.Obj(map)
                    }
                    else -> return null
                }
            }
            return null
        }

        private fun parseArray(depth: Int): BrulionJsonValue.Arr? {
            if (pos >= src.length || src[pos] != '[') return null
            pos++
            skipWhitespace()
            val items = mutableListOf<BrulionJsonValue>()
            if (pos < src.length && src[pos] == ']') {
                pos++
                return BrulionJsonValue.Arr(items)
            }
            while (pos < src.length) {
                val value = parseValue(depth) ?: return null
                items.add(value)
                skipWhitespace()
                if (pos >= src.length) return null
                when (src[pos]) {
                    ',' -> pos++
                    ']' -> {
                        pos++
                        return BrulionJsonValue.Arr(items)
                    }
                    else -> return null
                }
            }
            return null
        }

        private fun parseString(): String? {
            if (pos >= src.length || src[pos] != '"') return null
            pos++
            val sb = StringBuilder()
            while (pos < src.length) {
                val c = src[pos++]
                when (c) {
                    '"' -> return sb.toString()
                    '\\' -> {
                        if (pos >= src.length) return null
                        when (val esc = src[pos++]) {
                            '"', '\\', '/' -> sb.append(esc)
                            'b' -> sb.append('\b')
                            'f' -> sb.append('\u000C')
                            'n' -> sb.append('\n')
                            'r' -> sb.append('\r')
                            't' -> sb.append('\t')
                            'u' -> {
                                if (pos + 4 > src.length) return null
                                val code = src.substring(pos, pos + 4).toIntOrNull(16) ?: return null
                                pos += 4
                                sb.append(code.toChar())
                            }
                            else -> return null
                        }
                    }
                    else -> {
                        if (c.code < 0x20) return null
                        sb.append(c)
                    }
                }
            }
            return null
        }

        private fun parseNumber(): BrulionJsonValue.Num? {
            val start = pos
            if (pos < src.length && src[pos] == '-') pos++
            if (pos >= src.length || src[pos] !in '0'..'9') return null
            if (src[pos] == '0') {
                pos++
            } else {
                while (pos < src.length && src[pos] in '0'..'9') pos++
            }
            var isFloat = false
            if (pos < src.length && src[pos] == '.') {
                isFloat = true
                pos++
                if (pos >= src.length || src[pos] !in '0'..'9') return null
                while (pos < src.length && src[pos] in '0'..'9') pos++
            }
            if (pos < src.length && (src[pos] == 'e' || src[pos] == 'E')) {
                isFloat = true
                pos++
                if (pos < src.length && (src[pos] == '+' || src[pos] == '-')) pos++
                if (pos >= src.length || src[pos] !in '0'..'9') return null
                while (pos < src.length && src[pos] in '0'..'9') pos++
            }
            val raw = src.substring(start, pos)
            val d = raw.toDoubleOrNull() ?: return null
            val l = if (!isFloat) raw.toLongOrNull() else null
            return BrulionJsonValue.Num(raw, d, l)
        }
    }
}

internal fun BrulionJsonValue.Obj.str(vararg keys: String): String? {
    for (k in keys) {
        when (val v = fields[k]) {
            is BrulionJsonValue.Str -> return v.value
            is BrulionJsonValue.Num -> return v.raw
            is BrulionJsonValue.Bool -> return v.value.toString()
            else -> {}
        }
    }
    return null
}

internal fun BrulionJsonValue.Obj.long(vararg keys: String): Long? {
    for (k in keys) {
        when (val v = fields[k]) {
            is BrulionJsonValue.Num -> return v.longValue ?: v.doubleValue.toLong()
            is BrulionJsonValue.Str -> v.value.trim().toLongOrNull()?.let { return it }
            else -> {}
        }
    }
    return null
}

internal fun BrulionJsonValue.Obj.double(vararg keys: String): Double? {
    for (k in keys) {
        when (val v = fields[k]) {
            is BrulionJsonValue.Num -> return v.doubleValue.takeIf { it.isFinite() }
            is BrulionJsonValue.Str -> v.value.trim().replace(',', '.').toDoubleOrNull()?.takeIf { it.isFinite() }?.let { return it }
            else -> {}
        }
    }
    return null
}

internal fun BrulionJsonValue.Obj.bool(vararg keys: String): Boolean? {
    for (k in keys) {
        when (val v = fields[k]) {
            is BrulionJsonValue.Bool -> return v.value
            is BrulionJsonValue.Str -> when (v.value.trim().lowercase()) {
                "true", "1", "yes" -> return true
                "false", "0", "no" -> return false
            }
            is BrulionJsonValue.Num -> return v.doubleValue != 0.0
            else -> {}
        }
    }
    return null
}

internal fun BrulionJsonValue.Obj.obj(vararg keys: String): BrulionJsonValue.Obj? {
    for (k in keys) {
        when (val v = fields[k]) {
            is BrulionJsonValue.Obj -> return v
            is BrulionJsonValue.Str -> {
                val parsed = BrulionJson.parse(v.value) as? BrulionJsonValue.Obj
                if (parsed != null) return parsed
            }
            else -> {}
        }
    }
    return null
}

internal fun BrulionJsonValue.Obj.arr(vararg keys: String): List<BrulionJsonValue> {
    for (k in keys) {
        when (val v = fields[k]) {
            is BrulionJsonValue.Arr -> return v.items
            is BrulionJsonValue.Str -> {
                val parsed = BrulionJson.parse(v.value) as? BrulionJsonValue.Arr
                if (parsed != null) return parsed.items
            }
            else -> {}
        }
    }
    return emptyList()
}

internal fun BrulionJsonValue.Obj.stringList(vararg keys: String): List<String> =
    arr(*keys).mapNotNull { item ->
        when (item) {
            is BrulionJsonValue.Str -> item.value
            is BrulionJsonValue.Num -> item.raw
            else -> null
        }
    }
