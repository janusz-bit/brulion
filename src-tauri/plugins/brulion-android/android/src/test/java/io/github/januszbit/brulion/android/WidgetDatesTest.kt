// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Before
import org.junit.Test
import java.util.TimeZone

class WidgetDatesTest {
  private lateinit var savedZone: TimeZone

  @Before
  fun rememberZone() {
    savedZone = TimeZone.getDefault()
  }

  @After
  fun restoreZone() {
    TimeZone.setDefault(savedZone)
  }

  // --- YmdDate.parse ---------------------------------------------------------------------------

  @Test
  fun ymdParseRefusesImpossibleCalendarDays() {
    for (text in listOf("2026-02-30", "2026-02-29", "2027-02-29", "2026-00-10", "2026-13-01",
      "2026-04-31", "2026-06-31", "2026-09-31", "2026-11-31", "2026-01-00", "2026-01-32")) {
      assertNull(text, YmdDate.parse(text))
    }
  }

  @Test
  fun ymdParseAcceptsLeapDaysMonthEndsAndYearBoundaries() {
    assertEquals(YmdDate(2028, 2, 29), YmdDate.parse("2028-02-29"))
    assertEquals(YmdDate(2000, 2, 29), YmdDate.parse("2000-02-29"))
    assertNull(YmdDate.parse("2100-02-29"))
    assertEquals(YmdDate(2026, 12, 31), YmdDate.parse("2026-12-31"))
    assertEquals(YmdDate(2027, 1, 1), YmdDate.parse("2027-01-01"))
    assertEquals(YmdDate(2026, 4, 30), YmdDate.parse("2026-04-30"))
    assertEquals("2028-02-29", YmdDate.parse("2028-02-29").toString())
  }

  @Test
  fun ymdParseRefusesMalformedText() {
    for (text in listOf(null, "", "2026-1-01", "2026-01-1", "2026/01/01", "2026-01-01T", " 2026-01-01",
      "2026-01-01 ", "20260101", "2026-0a-01", "abcd-01-01", "2026--1-01", "2026-ąć-01", "dziś")) {
      assertNull(text.toString(), YmdDate.parse(text))
    }
  }

  @Test
  fun ymdParseRefusesSignsAndNonAsciiDigits() {
    // Regression: toIntOrNull() took a leading sign and any Unicode digit, so these
    // malformed strings parsed as real dates (0026-01-01, 2026-01-05, 2026-01-01).
    for (text in listOf("+026-01-01", "2026-+1-05", "2026-01-+5", "٢٠٢٦-01-01", "2026-０1-01")) {
      assertNull(text, YmdDate.parse(text))
    }
  }

  // --- YmdDate.plusDays ------------------------------------------------------------------------

  @Test
  fun plusDaysCrossesYearAndLeapFebruary() {
    assertEquals(YmdDate(2027, 1, 1), YmdDate(2026, 12, 31).plusDays(1))
    assertEquals(YmdDate(2026, 12, 31), YmdDate(2027, 1, 1).plusDays(-1))
    assertEquals(YmdDate(2026, 12, 31), YmdDate(2027, 1, 1).minusDays(1))
    assertEquals(YmdDate(2028, 2, 29), YmdDate(2028, 2, 28).plusDays(1))
    assertEquals(YmdDate(2028, 3, 1), YmdDate(2028, 2, 28).plusDays(2))
    assertEquals(YmdDate(2027, 3, 1), YmdDate(2027, 2, 28).plusDays(1))
    assertEquals(YmdDate(2028, 2, 29), YmdDate(2028, 3, 1).minusDays(1))
    assertEquals(YmdDate(2027, 12, 16), YmdDate(2026, 12, 16).plusDays(365))
    assertEquals(YmdDate(2026, 12, 16), YmdDate(2026, 12, 16).plusDays(0))
  }

  @Test
  fun plusDaysIsExactAcrossDstChangesInWarsaw() {
    TimeZone.setDefault(TimeZone.getTimeZone("Europe/Warsaw"))
    // Spring forward: 2026-03-29 has 23 hours.
    assertEquals(YmdDate(2026, 3, 29), YmdDate(2026, 3, 28).plusDays(1))
    assertEquals(YmdDate(2026, 3, 30), YmdDate(2026, 3, 29).plusDays(1))
    assertEquals(YmdDate(2026, 3, 28), YmdDate(2026, 3, 29).minusDays(1))
    assertEquals(YmdDate(2026, 3, 29), YmdDate(2026, 3, 30).minusDays(1))
    // Fall back: 2026-10-25 has 25 hours.
    assertEquals(YmdDate(2026, 10, 25), YmdDate(2026, 10, 24).plusDays(1))
    assertEquals(YmdDate(2026, 10, 26), YmdDate(2026, 10, 25).plusDays(1))
    assertEquals(YmdDate(2026, 10, 24), YmdDate(2026, 10, 25).minusDays(1))
    // A whole year of single steps lands exactly 365 days later, never skipping or repeating a day.
    var day = YmdDate(2026, 1, 1)
    val seen = HashSet<YmdDate>()
    repeat(365) {
      seen.add(day)
      val next = day.plusDays(1)
      assertEquals(day, next.minusDays(1))
      day = next
    }
    assertEquals(365, seen.size)
    assertEquals(YmdDate(2027, 1, 1), day)
  }

  @Test
  fun plusDaysIsExactInAZoneWhoseDstStartsAtMidnight() {
    // America/Santiago moves the clock from 00:00 to 01:00, so midnight of that day does not exist.
    TimeZone.setDefault(TimeZone.getTimeZone("America/Santiago"))
    assertEquals(YmdDate(2026, 9, 6), YmdDate(2026, 9, 5).plusDays(1))
    assertEquals(YmdDate(2026, 9, 7), YmdDate(2026, 9, 6).plusDays(1))
    assertEquals(YmdDate(2026, 9, 5), YmdDate(2026, 9, 6).minusDays(1))
  }

  @Test
  fun dayOfWeekIsIso() {
    assertEquals(3, YmdDate(2026, 12, 16).dayOfWeek) // Wednesday
    assertEquals(1, YmdDate(2026, 12, 14).dayOfWeek) // Monday
    assertEquals(7, YmdDate(2026, 12, 20).dayOfWeek) // Sunday
    assertEquals(2, YmdDate(2028, 2, 29).dayOfWeek) // Tuesday
  }

  // --- YmMonth ---------------------------------------------------------------------------------

  @Test
  fun ymMonthShiftsAcrossYears() {
    assertEquals(YmMonth(2025, 11), YmMonth(2026, 12).plusMonths(-13))
    assertEquals(YmMonth(2025, 12), YmMonth(2026, 1).plusMonths(-1))
    assertEquals(YmMonth(2027, 1), YmMonth(2026, 12).plusMonths(1))
    assertEquals(YmMonth(2028, 2), YmMonth(2026, 12).plusMonths(14))
    assertEquals(YmMonth(2024, 12), YmMonth(2026, 12).plusMonths(-24))
    assertEquals(YmMonth(2026, 3), YmMonth(2026, 3).plusMonths(0))
    assertEquals(YmMonth(-1, 12), YmMonth(0, 1).plusMonths(-1))
  }

  @Test
  fun ymMonthDaysRespectMonthLengthAndLeapYears() {
    assertEquals(YmdDate(2028, 2, 29), YmMonth(2028, 2).atDay(29))
    assertEquals(YmdDate(2028, 3, 1), YmMonth(2028, 2).atDay(29).plusDays(1))
    assertEquals(YmdDate(2027, 3, 1), YmMonth(2027, 2).atDay(28).plusDays(1))
    assertEquals(YmMonth(2028, 2), YmMonth.from(YmdDate(2028, 2, 29)))
    assertEquals("2028-02", YmMonth(2028, 2).toString())
  }

  @Test
  fun ymMonthParse() {
    assertEquals(YmMonth(2026, 12), YmMonth.parse("2026-12"))
    assertEquals(YmMonth(2026, 1), YmMonth.parse("2026-01"))
    for (text in listOf(null, "", "2026-00", "2026-13", "2026-1", "2026/12", "2026-12-01", "+026-12",
      "2026-+1", "٢٠٢٦-12")) {
      assertNull(text.toString(), YmMonth.parse(text))
    }
  }

  // --- HmTime ----------------------------------------------------------------------------------

  @Test
  fun hmTimeParseBoundaries() {
    assertEquals(HmTime(0, 0), HmTime.parse("00:00"))
    assertEquals(HmTime(23, 59), HmTime.parse("23:59"))
    assertEquals(HmTime(12, 0), HmTime.parse("12:00"))
    assertEquals(1439, HmTime.parse("23:59")!!.toMinutes())
    assertEquals("07:05", HmTime(7, 5).toString())
    for (text in listOf(null, "", "24:00", "-01:00", "12:60", "ab:cd", "1:00", "12:0", "12-00", "12:00 ",
      "12:00:00", "+1:30", "12:+5", "٠٧:٠٠")) {
      assertNull(text.toString(), HmTime.parse(text))
    }
  }

  @Test
  fun ymdDateTimeOrdersByDateThenTime() {
    val a = YmdDateTime(YmdDate(2026, 12, 31), HmTime(23, 59))
    val b = YmdDateTime(YmdDate(2027, 1, 1), HmTime(0, 0))
    assertEquals(-1, Integer.signum(a.compareTo(b)))
    assertEquals("2026-12-31T23:59", a.toString())
  }

  // --- WidgetDates -----------------------------------------------------------------------------

  @Test
  fun longUsesPolishGenitiveMonths() {
    assertEquals("środa, 16 grudnia", WidgetDates.long(YmdDate(2026, 12, 16), "pl"))
    assertEquals("piątek, 1 stycznia", WidgetDates.long(YmdDate(2027, 1, 1), "pl"))
    assertEquals("wtorek, 29 lutego", WidgetDates.long(YmdDate(2028, 2, 29), "pl"))
    assertEquals("wtorek, 27 października", WidgetDates.long(YmdDate(2026, 10, 27), "pl"))
    assertEquals("środa, 11 listopada", WidgetDates.long(YmdDate(2026, 11, 11), "pl"))
    assertEquals("czwartek, 31 grudnia", WidgetDates.long(YmdDate(2026, 12, 31), "pl"))
    assertEquals("poniedziałek, 14 września", WidgetDates.long(YmdDate(2026, 9, 14), "pl"))
    assertEquals("niedziela, 20 grudnia", WidgetDates.long(YmdDate(2026, 12, 20), "pl"))
    val genitive = listOf("stycznia", "lutego", "marca", "kwietnia", "maja", "czerwca", "lipca",
      "sierpnia", "września", "października", "listopada", "grudnia")
    for (month in 1..12) {
      assertEquals(genitive[month - 1], WidgetDates.long(YmdDate(2026, month, 1), "pl").substringAfter(" 1 "))
    }
  }

  @Test
  fun longInGermanAndEnglish() {
    assertEquals("Mittwoch, 16. Dezember", WidgetDates.long(YmdDate(2026, 12, 16), "de"))
    assertEquals("Sonntag, 1. März", WidgetDates.long(YmdDate(2026, 3, 1), "de"))
    assertEquals("Wednesday, December 16", WidgetDates.long(YmdDate(2026, 12, 16), "en"))
    // Unknown and odd-cased languages: English, and " PL " still counts as Polish.
    assertEquals("Wednesday, December 16", WidgetDates.long(YmdDate(2026, 12, 16), "fr"))
    assertEquals("środa, 16 grudnia", WidgetDates.long(YmdDate(2026, 12, 16), " PL "))
  }

  @Test
  fun shortInEachLanguageAndAnotherYear() {
    val date = YmdDate(2026, 10, 27)
    assertEquals("wt 27 paź", WidgetDates.short(date, "pl"))
    assertEquals("wt 27 paź", WidgetDates.short(date, "pl", 2026))
    assertEquals("27 paź 2026", WidgetDates.short(date, "pl", 2027))
    assertEquals("Di, 27. Okt", WidgetDates.short(date, "de", 2026))
    assertEquals("27. Okt 2026", WidgetDates.short(date, "de", 2025))
    assertEquals("Tue, Oct 27", WidgetDates.short(date, "en", 2026))
    assertEquals("Oct 27, 2026", WidgetDates.short(date, "en", 2025))
    assertEquals("śr 16 gru", WidgetDates.short(YmdDate(2026, 12, 16), "pl"))
    assertEquals("Mi, 4. Mär", WidgetDates.short(YmdDate(2026, 3, 4), "de"))
    assertEquals("nd 20 gru", WidgetDates.short(YmdDate(2026, 12, 20), "pl"))
  }

  @Test
  fun weekdayShortClampsOutOfRange() {
    assertEquals("pn", WidgetDates.weekdayShort(0, "pl"))
    assertEquals("nd", WidgetDates.weekdayShort(8, "pl"))
    assertEquals("Sun", WidgetDates.weekdayShort(7, "en"))
    assertEquals("Mo", WidgetDates.weekdayShort(1, "de"))
  }

  @Test
  fun monthTitleIsCapitalised() {
    assertEquals("Październik 2026", WidgetDates.monthTitle(2026, 10, "pl"))
    assertEquals("Luty 2028", WidgetDates.monthTitle(2028, 2, "pl"))
    assertEquals("März 2026", WidgetDates.monthTitle(2026, 3, "de"))
    assertEquals("December 2026", WidgetDates.monthTitle(2026, 12, "en"))
  }

  @Test
  fun relativeNamesYesterdayTodayTomorrowAcrossBoundaries() {
    val today = YmdDate(2026, 12, 31)
    assertEquals("dziś", WidgetDates.relative(today, today, "pl"))
    assertEquals("jutro", WidgetDates.relative(YmdDate(2027, 1, 1), today, "pl"))
    assertEquals("wczoraj", WidgetDates.relative(YmdDate(2026, 12, 30), today, "pl"))
    assertEquals("heute", WidgetDates.relative(today, today, "de"))
    assertEquals("morgen", WidgetDates.relative(YmdDate(2027, 1, 1), today, "de"))
    assertEquals("gestern", WidgetDates.relative(YmdDate(2026, 12, 30), today, "de"))
    assertEquals("today", WidgetDates.relative(today, today, "en"))
    assertEquals("tomorrow", WidgetDates.relative(YmdDate(2027, 1, 1), today, "en"))
    assertEquals("yesterday", WidgetDates.relative(YmdDate(2026, 12, 30), today, "en"))
    // Two days away: the short form, with the year once it differs from today's.
    assertEquals("2 sty 2027", WidgetDates.relative(YmdDate(2027, 1, 2), today, "pl"))
    assertEquals("pn 28 gru", WidgetDates.relative(YmdDate(2026, 12, 28), today, "pl"))
    assertEquals("Jan 2, 2027", WidgetDates.relative(YmdDate(2027, 1, 2), today, "en"))
    assertEquals("Tue, Dec 29", WidgetDates.relative(YmdDate(2026, 12, 29), today, "en"))
    // Leap day: 2028-02-29 is "tomorrow" from the 28th and "yesterday" from 1 March.
    assertEquals("jutro", WidgetDates.relative(YmdDate(2028, 2, 29), YmdDate(2028, 2, 28), "pl"))
    assertEquals("wczoraj", WidgetDates.relative(YmdDate(2028, 2, 29), YmdDate(2028, 3, 1), "pl"))
  }
}
