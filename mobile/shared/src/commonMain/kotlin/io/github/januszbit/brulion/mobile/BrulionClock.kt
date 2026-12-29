package io.github.januszbit.brulion.mobile

/**
 * Wall-clock abstraction for local ISO calendar dates and Unix epoch seconds.
 * Production code defaults to [systemBrulionClock]; tests may inject [FixedBrulionClock].
 */
interface BrulionClock {
    /** Current local date in ISO-8601 `YYYY-MM-DD` format. */
    fun todayIso(): String

    /** Current Unix timestamp in whole seconds. */
    fun nowEpochSec(): Long
}

/** Deterministic clock for unit and integration tests. */
class FixedBrulionClock(
    private val todayIsoValue: String,
    private val epochSecValue: Long,
) : BrulionClock {
    override fun todayIso(): String = todayIsoValue
    override fun nowEpochSec(): Long = epochSecValue
}

expect fun systemBrulionClock(): BrulionClock

/** Pure-Kotlin Gregorian ISO-8601 (`YYYY-MM-DD`) calendar utilities for `commonMain`. */
object BrulionIsoDates {
    data class IsoDateParts(
        val year: Int,
        val month: Int,
        val day: Int,
    )

    fun isLeapYear(year: Int): Boolean =
        (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)

    fun daysInMonth(year: Int, month: Int): Int = when (month) {
        1, 3, 5, 7, 8, 10, 12 -> 31
        4, 6, 9, 11 -> 30
        2 -> if (isLeapYear(year)) 29 else 28
        else -> 0
    }

    fun parse(iso: String): IsoDateParts? {
        if (iso.length != 10 || iso[4] != '-' || iso[7] != '-') return null
        val year = iso.substring(0, 4).toIntOrNull() ?: return null
        val month = iso.substring(5, 7).toIntOrNull() ?: return null
        val day = iso.substring(8, 10).toIntOrNull() ?: return null
        val maxDay = daysInMonth(year, month)
        if (year !in 1..9999 || maxDay == 0 || day !in 1..maxDay) return null
        return IsoDateParts(year, month, day)
    }

    fun format(year: Int, month: Int, day: Int): String =
        "${year.toString().padStart(4, '0')}-${month.toString().padStart(2, '0')}-${day.toString().padStart(2, '0')}"

    /**
     * Proleptic Gregorian civil date to days since 1970-01-01 (Howard Hinnant's algorithm).
     */
    fun toEpochDays(parts: IsoDateParts): Long {
        val y = parts.year.toLong() - if (parts.month <= 2) 1L else 0L
        val era = (if (y >= 0L) y else y - 399L) / 400L
        val yoe = y - era * 400L
        val m = parts.month.toLong()
        val doy = (153L * (m + if (m > 2L) -3L else 9L) + 2L) / 5L + parts.day.toLong() - 1L
        val doe = yoe * 365L + yoe / 4L - yoe / 100L + doy
        return era * 146097L + doe - 719468L
    }

    /**
     * Days since 1970-01-01 to proleptic Gregorian civil date (Howard Hinnant's algorithm).
     */
    fun fromEpochDays(epochDays: Long): IsoDateParts {
        val z = epochDays + 719468L
        val era = (if (z >= 0L) z else z - 146096L) / 146097L
        val doe = z - era * 146097L
        val yoe = (doe - doe / 1460L + doe / 36524L - doe / 146096L) / 365L
        val y = yoe + era * 400L
        val doy = doe - (365L * yoe + yoe / 4L - yoe / 100L)
        val mp = (5L * doy + 2L) / 153L
        val d = doy - (153L * mp + 2L) / 5L + 1L
        val m = mp + if (mp < 10L) 3L else -9L
        val year = y + if (m <= 2L) 1L else 0L
        return IsoDateParts(year.toInt(), m.toInt(), d.toInt())
    }

    fun addDays(iso: String, deltaDays: Long): String? {
        val parsed = parse(iso) ?: return null
        val shifted = fromEpochDays(toEpochDays(parsed) + deltaDays)
        return format(shifted.year, shifted.month, shifted.day)
    }

    /** Day of week: `0 = Sunday, 1 = Monday, ..., 6 = Saturday`. */
    fun dayOfWeek(parts: IsoDateParts): Int {
        val days = toEpochDays(parts)
        return (((days + 4L) % 7L + 7L) % 7L).toInt()
    }

    /** Parses a strict 24-hour `HH:MM` clock string into `(hour, minute)`. */
    fun parseHourMinute(raw: String): Pair<Int, Int>? {
        val trimmed = raw.trim()
        if (trimmed.length != 5 || trimmed[2] != ':') return null
        val hour = trimmed.substring(0, 2).toIntOrNull() ?: return null
        val minute = trimmed.substring(3, 5).toIntOrNull() ?: return null
        if (hour !in 0..23 || minute !in 0..59) return null
        return hour to minute
    }

    /** Converts an ISO date (`YYYY-MM-DD`) and 24-hour time into UTC Unix epoch seconds. */
    fun toEpochSecondsUtc(isoDate: String, hour: Int = 9, minute: Int = 0): Long? {
        val parts = parse(isoDate) ?: return null
        if (hour !in 0..23 || minute !in 0..59) return null
        return toEpochDays(parts) * 86_400L + hour * 3600L + minute * 60L
    }
}
