package io.github.januszbit.brulion.mobile

/**
 * Pure-Kotlin RFC 8259 JSON string escaping and compact object builder shared across
 * `mobile/shared` (`commonMain`) so user-supplied paths, URLs, prompts, and credentials
 * can never inject JSON keys or produce malformed JSON payloads.
 */
internal object BrulionJson {
    private const val HEX_DIGITS = "0123456789abcdef"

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
            else -> {
                out.append('"')
                out.append(escape(value.toString()))
                out.append('"')
            }
        }
    }
}
