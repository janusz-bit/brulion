// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

import android.content.Context
import android.content.res.Configuration
import java.util.Calendar
import java.util.GregorianCalendar
import java.util.Locale
import java.util.TimeZone

/**
 * The number written in [text] from [start] to [end] (exclusive) with ASCII digits only — no sign
 * and no other scripts' digits, which `toIntOrNull()` would take ("+026", "٢٠٢٦").
 */
private fun asciiNumber(text: String, start: Int, end: Int): Int? {
  var value = 0
  for (i in start until end) {
    val c = text[i]
    if (c !in '0'..'9') return null
    value = value * 10 + (c - '0')
  }
  return value
}

/**
 * Lightweight API-24-compatible civil date (`YYYY-MM-DD`) so widget code runs on Android 7.0+
 * without requiring core-library desugaring for `java.time`.
 */
internal data class YmdDate(val year: Int, val month: Int, val day: Int) : Comparable<YmdDate> {
  /** ISO day of week: 1 = Monday .. 7 = Sunday. */
  val dayOfWeek: Int
    get() {
      val cal = GregorianCalendar(year, month - 1, day)
      return when (cal.get(Calendar.DAY_OF_WEEK)) {
        Calendar.MONDAY -> 1
        Calendar.TUESDAY -> 2
        Calendar.WEDNESDAY -> 3
        Calendar.THURSDAY -> 4
        Calendar.FRIDAY -> 5
        Calendar.SATURDAY -> 6
        else -> 7
      }
    }

  fun plusDays(days: Int): YmdDate {
    val cal = GregorianCalendar(year, month - 1, day)
    cal.add(Calendar.DAY_OF_MONTH, days)
    return YmdDate(cal.get(Calendar.YEAR), cal.get(Calendar.MONTH) + 1, cal.get(Calendar.DAY_OF_MONTH))
  }

  fun minusDays(days: Int): YmdDate = plusDays(-days)

  fun isBefore(other: YmdDate): Boolean = compareTo(other) < 0

  fun isAfter(other: YmdDate): Boolean = compareTo(other) > 0

  override fun compareTo(other: YmdDate): Int {
    if (year != other.year) return year.compareTo(other.year)
    if (month != other.month) return month.compareTo(other.month)
    return day.compareTo(other.day)
  }

  override fun toString(): String =
    String.format(Locale.US, "%04d-%02d-%02d", year, month, day)

  companion object {
    fun today(): YmdDate {
      val cal = Calendar.getInstance()
      return YmdDate(cal.get(Calendar.YEAR), cal.get(Calendar.MONTH) + 1, cal.get(Calendar.DAY_OF_MONTH))
    }

    /** Strict `YYYY-MM-DD`, validating calendar day bounds (rejects e.g. 2026-02-30). */
    fun parse(text: String?): YmdDate? {
      if (text == null || text.length != 10 || text[4] != '-' || text[7] != '-') return null
      val y = asciiNumber(text, 0, 4) ?: return null
      val m = asciiNumber(text, 5, 7) ?: return null
      val d = asciiNumber(text, 8, 10) ?: return null
      if (m !in 1..12 || d !in 1..31) return null
      val cal = GregorianCalendar(y, m - 1, d)
      cal.isLenient = false
      return try {
        if (cal.get(Calendar.YEAR) == y && cal.get(Calendar.MONTH) + 1 == m && cal.get(Calendar.DAY_OF_MONTH) == d) {
          YmdDate(y, m, d)
        } else {
          null
        }
      } catch (_: IllegalArgumentException) {
        null
      }
    }
  }
}

/** Lightweight civil year-month (`YYYY-MM`). */
internal data class YmMonth(val year: Int, val month: Int) {
  fun plusMonths(delta: Int): YmMonth {
    val total = year * 12 + (month - 1) + delta
    val y = Math.floorDiv(total, 12)
    val m = Math.floorMod(total, 12) + 1
    return YmMonth(y, m)
  }

  fun atDay(day: Int): YmdDate = YmdDate(year, month, day)

  override fun toString(): String = String.format(Locale.US, "%04d-%02d", year, month)

  companion object {
    fun from(date: YmdDate): YmMonth = YmMonth(date.year, date.month)

    fun parse(text: String?): YmMonth? {
      if (text == null || text.length != 7 || text[4] != '-') return null
      val y = asciiNumber(text, 0, 4) ?: return null
      val m = asciiNumber(text, 5, 7) ?: return null
      if (m !in 1..12) return null
      return YmMonth(y, m)
    }
  }
}

/** Lightweight wall-clock time (`HH:mm`). */
internal data class HmTime(val hour: Int, val minute: Int) : Comparable<HmTime> {
  fun toMinutes(): Int = hour * 60 + minute

  override fun compareTo(other: HmTime): Int = toMinutes().compareTo(other.toMinutes())

  override fun toString(): String = String.format(Locale.US, "%02d:%02d", hour, minute)

  companion object {
    fun parse(text: String?): HmTime? {
      if (text == null || text.length != 5 || text[2] != ':') return null
      val h = asciiNumber(text, 0, 2) ?: return null
      val m = asciiNumber(text, 3, 5) ?: return null
      if (h !in 0..23 || m !in 0..59) return null
      return HmTime(h, m)
    }
  }
}

/** Lightweight local date-time (`YYYY-MM-DDTHH:mm`). */
internal data class YmdDateTime(val date: YmdDate, val time: HmTime) : Comparable<YmdDateTime> {
  fun toEpochMilli(zone: TimeZone = TimeZone.getDefault()): Long {
    val cal = GregorianCalendar(zone)
    cal.set(date.year, date.month - 1, date.day, time.hour, time.minute, 0)
    cal.set(Calendar.MILLISECOND, 0)
    return cal.timeInMillis
  }

  override fun compareTo(other: YmdDateTime): Int {
    val cmp = date.compareTo(other.date)
    return if (cmp != 0) cmp else time.compareTo(other.time)
  }

  override fun toString(): String = "${date}T${time}"

  companion object {
    fun now(): YmdDateTime {
      val cal = Calendar.getInstance()
      return YmdDateTime(
        YmdDate(cal.get(Calendar.YEAR), cal.get(Calendar.MONTH) + 1, cal.get(Calendar.DAY_OF_MONTH)),
        HmTime(cal.get(Calendar.HOUR_OF_DAY), cal.get(Calendar.MINUTE))
      )
    }
  }
}

/**
 * Dates in the widgets in the app's language (the snapshot's `locale`, which may differ from the
 * phone's system language).
 */
internal object WidgetDates {
  private val PL_WEEKDAYS = listOf("poniedziałek", "wtorek", "środa", "czwartek", "piątek", "sobota", "niedziela")
  private val PL_WEEKDAYS_SHORT = listOf("pn", "wt", "śr", "czw", "pt", "sob", "nd")
  private val PL_MONTHS =
    listOf("styczeń", "luty", "marzec", "kwiecień", "maj", "czerwiec", "lipiec", "sierpień", "wrzesień",
      "październik", "listopad", "grudzień")
  private val PL_MONTHS_GEN =
    listOf("stycznia", "lutego", "marca", "kwietnia", "maja", "czerwca", "lipca", "sierpnia", "września",
      "października", "listopada", "grudnia")
  private val PL_MONTHS_SHORT = listOf("sty", "lut", "mar", "kwi", "maj", "cze", "lip", "sie", "wrz", "paź", "lis", "gru")

  private val DE_WEEKDAYS = listOf("Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag", "Sonntag")
  private val DE_WEEKDAYS_SHORT = listOf("Mo", "Di", "Mi", "Do", "Fr", "Sa", "So")
  private val DE_MONTHS =
    listOf("Januar", "Februar", "März", "April", "Mai", "Juni", "Juli", "August", "September",
      "Oktober", "November", "Dezember")
  private val DE_MONTHS_SHORT = listOf("Jan", "Feb", "Mär", "Apr", "Mai", "Jun", "Jul", "Aug", "Sep", "Okt", "Nov", "Dez")

  private val EN_WEEKDAYS = listOf("Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday")
  private val EN_WEEKDAYS_SHORT = listOf("Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun")
  private val EN_MONTHS =
    listOf("January", "February", "March", "April", "May", "June", "July", "August", "September", "October",
      "November", "December")
  private val EN_MONTHS_SHORT = listOf("Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec")

  private fun lang(locale: String): String =
    when (locale.trim().lowercase(Locale.US)) {
      "pl" -> "pl"
      "de" -> "de"
      else -> "en"
    }

  /** "pn" … "nd" / "Mon" … "Sun" / "Mo" … "So" for ISO day 1 … 7. */
  fun weekdayShort(day: Int, locale: String): String {
    val idx = (day - 1).coerceIn(0, 6)
    return when (lang(locale)) {
      "pl" -> PL_WEEKDAYS_SHORT[idx]
      "de" -> DE_WEEKDAYS_SHORT[idx]
      else -> EN_WEEKDAYS_SHORT[idx]
    }
  }

  /** "wtorek, 27 października" / "Tuesday, October 27" / "Dienstag, 27. Oktober". */
  fun long(date: YmdDate, locale: String): String {
    val weekday = date.dayOfWeek - 1
    val month = date.month - 1
    return when (lang(locale)) {
      "pl" -> "${PL_WEEKDAYS[weekday]}, ${date.day} ${PL_MONTHS_GEN[month]}"
      "de" -> "${DE_WEEKDAYS[weekday]}, ${date.day}. ${DE_MONTHS[month]}"
      else -> "${EN_WEEKDAYS[weekday]}, ${EN_MONTHS[month]} ${date.day}"
    }
  }

  /** "wt 27 paź" / "Tue, Oct 27"; another year: "27 paź 2027" / "Oct 27, 2027". */
  fun short(date: YmdDate, locale: String, currentYear: Int? = null): String {
    val weekday = weekdayShort(date.dayOfWeek, locale)
    val month = date.month - 1
    val sameYear = currentYear == null || currentYear == date.year
    return when (lang(locale)) {
      "pl" ->
        if (sameYear) "$weekday ${date.day} ${PL_MONTHS_SHORT[month]}"
        else "${date.day} ${PL_MONTHS_SHORT[month]} ${date.year}"
      "de" ->
        if (sameYear) "$weekday, ${date.day}. ${DE_MONTHS_SHORT[month]}"
        else "${date.day}. ${DE_MONTHS_SHORT[month]} ${date.year}"
      else ->
        if (sameYear) "$weekday, ${EN_MONTHS_SHORT[month]} ${date.day}"
        else "${EN_MONTHS_SHORT[month]} ${date.day}, ${date.year}"
    }
  }

  /** "Październik 2026" / "October 2026" / "Oktober 2026". */
  fun monthTitle(year: Int, month: Int, locale: String): String {
    val idx = (month - 1).coerceIn(0, 11)
    val name = when (lang(locale)) {
      "pl" -> PL_MONTHS[idx]
      "de" -> DE_MONTHS[idx]
      else -> EN_MONTHS[idx]
    }
    return name.replaceFirstChar { it.uppercaseChar() } + " " + year
  }

  /** "dziś" / "jutro" / "wczoraj" (relative to [today]), else [short]. */
  fun relative(date: YmdDate, today: YmdDate, locale: String): String =
    when (date) {
      today -> when (lang(locale)) {
        "pl" -> "dziś"
        "de" -> "heute"
        else -> "today"
      }
      today.plusDays(1) -> when (lang(locale)) {
        "pl" -> "jutro"
        "de" -> "morgen"
        else -> "tomorrow"
      }
      today.minusDays(1) -> when (lang(locale)) {
        "pl" -> "wczoraj"
        "de" -> "gestern"
        else -> "yesterday"
      }
      else -> short(date, locale, today.year)
    }

  /** [context] with the app's language (Polish default in `values/`, EN in `values-en`, DE in `values-de`). */
  fun localized(context: Context, locale: String): Context {
    val config = Configuration(context.resources.configuration)
    val target = when (lang(locale)) {
      "pl" -> Locale.forLanguageTag("pl")
      "de" -> Locale.GERMAN
      else -> Locale.ENGLISH
    }
    config.setLocale(target)
    return context.createConfigurationContext(config)
  }
}
