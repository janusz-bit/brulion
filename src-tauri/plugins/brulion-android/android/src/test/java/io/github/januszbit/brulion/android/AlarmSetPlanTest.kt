// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

import java.util.TimeZone
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class AlarmSetPlanTest {
  private val now = 1_800_000_000_000L

  private fun reminder(id: Int, at: Long, title: String = "Przypomnienie $id", snoozed: Boolean = false) =
    Reminder(id, title, "Treść żółć", at, false, "Dziennik/2026-12-16.md", id, snoozed = snoozed)

  private fun ids(list: List<Reminder>) = list.map { it.id }

  @Test
  fun lastDuplicateWinsAndIsNeverASnooze() {
    val next = AlarmSetPlan.merge(
      emptyList(),
      listOf(
        reminder(1, now + 10, "pierwszy"),
        reminder(2, now + 20),
        reminder(1, now + 30, "Zadzwonić do mamy ąćęłńóśźż", snoozed = true)
      ),
      now
    )
    assertEquals(listOf(2, 1), ids(next))
    assertEquals("Zadzwonić do mamy ąćęłńóśźż", next[1].title)
    assertEquals(now + 30, next[1].at)
    assertFalse(next[1].snoozed)
  }

  @Test
  fun aLaterPastDuplicateRemovesAnEarlierFutureOne() {
    // The last entry of an id wins even when it is already due: the id is not armed at all.
    val next = AlarmSetPlan.merge(emptyList(), listOf(reminder(1, now + 60_000), reminder(1, now - 1)), now)
    assertTrue(next.isEmpty())
  }

  @Test
  fun dueRemindersAreDroppedAtTheExactBoundary() {
    val next = AlarmSetPlan.merge(
      emptyList(),
      listOf(reminder(1, now - 1), reminder(2, now), reminder(3, now + 1), reminder(4, Long.MIN_VALUE)),
      now
    )
    assertEquals(listOf(3), ids(next))
  }

  @Test
  fun pendingSnoozesStayUnlessSentAgain() {
    val previous = listOf(
      reminder(10, now + 5 * 60_000, "Drzemka łóżko", snoozed = true),
      reminder(11, now + 6 * 60_000, snoozed = true),
      reminder(12, now, snoozed = true), // due now: dropped
      reminder(13, now + 7 * 60_000, snoozed = false), // a plain reminder no longer sent: dropped
      reminder(14, now + 8 * 60_000, snoozed = true)
    )
    val incoming = listOf(
      reminder(11, now + 60 * 60_000, "Nowa godzina"), // sent again: replaces the snooze
      reminder(14, now - 60_000) // sent again but already due: the snooze still stands
    )
    val next = AlarmSetPlan.merge(previous, incoming, now)
    assertEquals(listOf(10, 14, 11), ids(next))
    assertEquals("Drzemka łóżko", next[0].title)
    assertTrue(next[0].snoozed)
    assertTrue(next[1].snoozed)
    assertEquals(now + 8 * 60_000, next[1].at)
    assertEquals("Nowa godzina", next[2].title)
    assertFalse(next[2].snoozed)
  }

  @Test
  fun emptyIncomingKeepsOnlyPendingSnoozes() {
    val previous = listOf(reminder(1, now + 1, snoozed = true), reminder(2, now + 2))
    assertEquals(listOf(1), ids(AlarmSetPlan.merge(previous, emptyList(), now)))
    assertTrue(AlarmSetPlan.merge(emptyList(), emptyList(), now).isEmpty())
  }

  @Test
  fun sortedByTimeThenId() {
    val next = AlarmSetPlan.merge(
      listOf(reminder(5, now + 100, snoozed = true)),
      listOf(reminder(9, now + 300), reminder(3, now + 100), reminder(7, now + 100), reminder(1, now + 200)),
      now
    )
    assertEquals(listOf(3, 5, 7, 1, 9), ids(next))
  }

  @Test
  fun cappedAtMaxAlarmsKeepingTheEarliest() {
    val max = AlarmScheduler.MAX_ALARMS
    assertEquals(400, max)
    // Given latest-first, with a snooze that falls in the middle of the set.
    val incoming = (1..max + 50).map { reminder(it, now + it * 1_000L, "Zadanie ąćęłńóśźż $it") }.reversed()
    val snooze = reminder(100_000, now + 150_500L, "Drzemka", snoozed = true)
    val next = AlarmSetPlan.merge(listOf(snooze), incoming, now)
    assertEquals(max, next.size)
    assertEquals(1, next.first().id)
    assertEquals(now + 1_000L, next.first().at)
    assertEquals((1..150).toList() + 100_000 + (151 until max).toList(), ids(next))
    assertEquals("Zadanie ąćęłńóśźż 1", next.first().title)
    assertTrue(next.zipWithNext().all { (a, b) -> a.at <= b.at })
    // Exactly at the cap nothing is cut.
    assertEquals(max, AlarmSetPlan.merge(emptyList(), incoming.takeLast(max), now).size)
  }

  @Test
  fun keepsEveryOtherFieldOfTheWinningEntry() {
    val sent = Reminder(
      7, "Budzik ąćęłńóśźż", "Wstawać!", now + 1, true, "Notatnik/Żółw.md", 42,
      ringMinutes = 3, vault = "Prywatny", provisional = true, key = "k-ż", local = "2027-01-01T07:00", task = true
    )
    assertEquals(listOf(sent), AlarmSetPlan.merge(emptyList(), listOf(sent), now))
  }

  @Test
  fun undeliveredLateReminderInPreviousLandsInMissedPreservingPolishText() {
    val late = Reminder(
      id = 42,
      title = "Zadzwonić do Łucji ąę",
      body = "Podsumowanie spotkania — zażółć gęślą jaźń ąćęłńóśźż",
      at = now - 5 * 60_000L,
      alarm = true,
      path = "Dziennik/Łódź-2026-12-17.md",
      line = 14,
      ringMinutes = 15,
      vault = "Główny",
      task = true
    )
    val future = reminder(99, now + 30 * 60_000L, "Spotkanie jutro źdźbło")

    // Startup `schedule_reminders` only sends future reminders (`at > now`); the delayed 9:00 entry
    // lives in `previous` (`ReminderStore`).
    val plan = AlarmSetPlan.plan(previous = listOf(late), incoming = listOf(future), now = now)

    assertEquals(listOf(future), plan.armed)
    assertEquals(listOf(late), plan.missed)
    assertEquals("Zadzwonić do Łucji ąę", plan.missed.single().title)
    assertEquals("Podsumowanie spotkania — zażółć gęślą jaźń ąćęłńóśźż", plan.missed.single().body)
    assertEquals("Dziennik/Łódź-2026-12-17.md", plan.missed.single().path)
    assertTrue(DeliveredReminder(42, late.at) in plan.delivered)
  }

  @Test
  fun alreadyDeliveredEntryNeverFiresAgainAcrossSubsequentReplacesOrInFlightStore() {
    val late = reminder(42, now - 5 * 60_000L, "Zadzwonić do Łucji ąę")

    // First replaceAll on app open surfaces the missed reminder once and drops it from `armed`.
    val first = AlarmSetPlan.plan(previous = listOf(late), incoming = emptyList(), now = now)
    assertEquals(listOf(late), first.missed)
    assertTrue(first.armed.isEmpty())

    // Next replaceAll (using persisted `first.armed` and `first.delivered`) must not repeat it,
    // even if a caller also includes the past entry in `incoming`.
    val second = AlarmSetPlan.plan(
      previous = first.armed,
      incoming = listOf(late),
      now = now + 60_000L,
      delivered = first.delivered
    )
    assertTrue(second.missed.isEmpty())
    assertTrue(second.armed.isEmpty())

    // Explicit delivery dedupe: even if `previous` still carried `late` (e.g. already fired by
    // ReminderReceiver or stale snapshot), `delivered` prevents re-firing the same `(id, at)`.
    val duplicate = AlarmSetPlan.plan(
      previous = listOf(late),
      incoming = emptyList(),
      now = now + 30_000L,
      delivered = setOf(DeliveredReminder(late.id, late.at))
    )
    assertTrue(duplicate.missed.isEmpty())

    // A later snooze of the same id has a distinct `at` and still fires once when missed.
    val missedSnooze = late.copy(at = now - 60_000L, snoozed = true)
    val afterSnooze = AlarmSetPlan.plan(
      previous = listOf(missedSnooze),
      incoming = emptyList(),
      now = now,
      delivered = setOf(DeliveredReminder(late.id, late.at))
    )
    assertEquals(listOf(missedSnooze), afterSnooze.missed)
  }

  @Test
  fun missedWindowBoundariesDropEntriesOlderThan24HoursWithoutOverflow() {
    val window = AlarmScheduler.MISSED_WINDOW_MS
    val tooOldBy1Ms = reminder(1, now - window - 1, "Sprzed doby + 1 ms")
    val exact24h = reminder(2, now - window, "Dokładnie 24 h temu ąę")
    val fiveMinAgo = reminder(3, now - 5 * 60_000L, "Zadzwonić do Łucji ąę")
    val exactNow = reminder(4, now, "Dokładnie teraz żółć", snoozed = true)
    val extremeMin = reminder(5, Long.MIN_VALUE, "Skrajny znacznik czasu")
    val futureBy1Ms = reminder(6, now + 1, "Za chwilę")

    val staleDelivered = DeliveredReminder(77, now - window - 1)
    val recentDelivered = DeliveredReminder(88, now - window)

    val plan = AlarmSetPlan.plan(
      previous = listOf(exactNow, tooOldBy1Ms, fiveMinAgo, extremeMin, exact24h, futureBy1Ms),
      incoming = listOf(futureBy1Ms),
      now = now,
      delivered = setOf(staleDelivered, recentDelivered)
    )

    assertEquals(listOf(6), ids(plan.armed))
    // Sorted chronologically (at, then id), containing only entries within [now - 24h, now].
    assertEquals(listOf(2, 3, 4), ids(plan.missed))
    assertFalse(staleDelivered in plan.delivered)
    assertTrue(recentDelivered in plan.delivered)
  }

  @Test
  fun rescheduledFutureAndPendingSnoozeAndUnscheduledIncomingAreNotMarkedMissed() {
    val previous = listOf(
      reminder(10, now - 5 * 60_000L, "Przesunięte w przyszłość"),
      reminder(14, now + 8 * 60_000L, "Aktywna drzemka", snoozed = true)
    )
    val incoming = listOf(
      reminder(10, now + 30 * 60_000L, "Przesunięte w przyszłość"),
      reminder(14, now - 60_000L, "Oryginalna godzina drzemki"),
      reminder(20, now - 2 * 60_000L, "Nigdy wcześniej nieuzbrojone")
    )

    val plan = AlarmSetPlan.plan(previous = previous, incoming = incoming, now = now)

    assertEquals(listOf(14, 10), ids(plan.armed))
    assertTrue(plan.missed.isEmpty())
  }

  @Test
  fun shiftZoneKeepsLocalWallClockBeforeEvaluatingMissedWindow() {
    val warsaw = TimeZone.getTimeZone("Europe/Warsaw")
    val london = TimeZone.getTimeZone("Europe/London")
    val nineInWarsaw = java.time.Instant.parse("2026-12-24T08:00:00Z").toEpochMilli() // 09:00 CET
    val nineInLondon = java.time.Instant.parse("2026-12-24T09:00:00Z").toEpochMilli() // 09:00 GMT
    val eightThirtyInLondon = java.time.Instant.parse("2026-12-24T08:30:00Z").toEpochMilli()
    val nineOhFiveInLondon = java.time.Instant.parse("2026-12-24T09:05:00Z").toEpochMilli()

    val storedWallClock = reminder(1, nineInWarsaw, "Zadzwonić do Łucji ąę", snoozed = false)
    val storedSnooze = reminder(2, nineInWarsaw + 20 * 60_000L, "Drzemka 10 min", snoozed = true)

    val shifted = AlarmSetPlan.shiftZone(listOf(storedWallClock, storedSnooze), warsaw.id, london)
    assertEquals(nineInLondon, shifted[0].at)
    // Snoozes are relative elapsed delays, not wall-clock times.
    assertEquals(storedSnooze.at, shifted[1].at)

    // At 08:30 London time, 09:00 local has not happened yet (while the 08:20 UTC snooze came due).
    val beforeNineLondon = AlarmSetPlan.plan(
      previous = shifted,
      incoming = listOf(storedWallClock.copy(at = nineInLondon)),
      now = eightThirtyInLondon
    )
    assertEquals(listOf(1), ids(beforeNineLondon.armed))
    assertEquals(listOf(2), ids(beforeNineLondon.missed))

    // At 09:05 London time, 09:00 local is 5 minutes overdue and surfaces with the London timestamp.
    val afterNineLondon = AlarmSetPlan.plan(
      previous = listOf(shifted[0]),
      incoming = emptyList(),
      now = nineOhFiveInLondon
    )
    assertEquals(listOf(shifted[0]), afterNineLondon.missed)
    assertEquals(nineInLondon, afterNineLondon.missed.single().at)
  }

  @Test
  fun recordFiredAndRearmCoordinateWithReplaceAllSoNeitherRepeatsADelivery() {
    val nineAm = now - 5 * 60_000L
    val tenAm = now + 55 * 60_000L
    val due = reminder(42, nineAm, "Zadzwonić do Łucji ąę")
    val later = reminder(43, tenAm, "Spotkanie zespołu źdźbło")

    // Path A: AlarmManager fired on time at 09:00 before the user opened the app at 09:05.
    val firedOnTime = AlarmSetPlan.recordFired(
      previous = listOf(due, later),
      delivered = emptySet(),
      fired = due,
      now = nineAm
    )
    assertTrue(firedOnTime.firstDelivery)
    assertEquals(listOf(later), firedOnTime.armed)
    val openAfterOnTimeFire = AlarmSetPlan.plan(
      previous = firedOnTime.armed,
      incoming = listOf(later),
      now = now,
      delivered = firedOnTime.delivered
    )
    assertTrue(openAfterOnTimeFire.missed.isEmpty())
    assertEquals(listOf(later), openAfterOnTimeFire.armed)

    // Path B: AlarmManager was deferred; app open at 09:05 surfaces `due` as missed first, and an
    // already-in-flight broadcast arriving right afterwards is suppressed (`firstDelivery == false`).
    val openFirst = AlarmSetPlan.plan(
      previous = listOf(due, later),
      incoming = listOf(later),
      now = now
    )
    assertEquals(listOf(due), openFirst.missed)
    val lateBroadcast = AlarmSetPlan.recordFired(
      previous = openFirst.armed,
      delivered = openFirst.delivered,
      fired = due,
      now = now + 500L
    )
    assertFalse(lateBroadcast.firstDelivery)
    assertEquals(listOf(later), lateBroadcast.armed)

    // Path C: rearmFromStore also surfaces undelivered due items within 24h once and skips delivered ones.
    val rearmed = AlarmSetPlan.rearm(
      stored = listOf(due, later, reminder(99, now - AlarmScheduler.MISSED_WINDOW_MS - 1, "Za stare")),
      now = now
    )
    assertEquals(listOf(later), rearmed.armed)
    assertEquals(listOf(due), rearmed.missed)
    val rearmedAgain = AlarmSetPlan.rearm(
      stored = listOf(due, later),
      now = now + 1_000L,
      delivered = rearmed.delivered
    )
    assertTrue(rearmedAgain.missed.isEmpty())
  }
}
