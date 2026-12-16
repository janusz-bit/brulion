// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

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
}
