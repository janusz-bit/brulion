// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class TimerAlarmsTest {
  private val now = 1_800_000_000_000L

  private fun alarm(
    id: Int,
    key: String = "brulion-timer:v1:ext-$id",
    at: Long = now + 60_000L,
    title: String = "Minutnik ąćęłńóśźż $id",
    body: String = "Gotowe żółć"
  ) = TimerAlarm(id = id, key = key, title = title, body = body, at = at, vault = "v1")

  @Test
  fun jsonRoundTripPreservesPolishAndSkipsBrokenEntries() {
    val sample =
      TimerAlarm(
        id = 42,
        key = "brulion-timer:zeszyt-ąę:herbata",
        title = "Zielona herbata żółć",
        body = "Zaparzona — zażółć gęślą jaźń ąćęłńóśźż",
        at = now + 180_000L,
        vault = "zeszyt-ąę",
        path = "Notatki/Łódź.md"
      )
    val decoded = TimerAlarm.fromJson(JSONObject(sample.toJson().toString()))
    assertEquals(sample, decoded)
    assertEquals(listOf(sample), TimerAlarm.listFromJson(TimerAlarm.listToJson(listOf(sample))))

    assertNull(TimerAlarm.fromJson(JSONObject("""{"id":1,"at":10}""")))
    assertTrue(TimerAlarm.listFromJson(null).isEmpty())
    assertTrue(TimerAlarm.listFromJson("nie json").isEmpty())
    assertEquals(
      listOf(7),
      TimerAlarm.listFromJson("""[{"id":1,"at":5},{"id":7,"key":"ok","at":9}]""").map { it.id }
    )
  }

  @Test
  fun upsertReplacesSameIdOrKeyDropsPastAndCapsAtMax() {
    val first = alarm(1, key = "k-1", at = now + 10_000L, title = "Pierwszy")
    val second = alarm(2, key = "k-2", at = now + 20_000L, title = "Drugi")
    val replacedByKey = alarm(3, key = "k-1", at = now + 30_000L, title = "Nowy ąćęłńóśźż")
    val replacedById = alarm(2, key = "k-2b", at = now + 5_000L, title = "Szybszy")
    val past = alarm(4, key = "k-past", at = now)

    var list = TimerAlarmPlan.upsert(emptyList(), first, now)
    list = TimerAlarmPlan.upsert(list, second, now)
    list = TimerAlarmPlan.upsert(list, replacedByKey, now)
    list = TimerAlarmPlan.upsert(list, replacedById, now)
    list = TimerAlarmPlan.upsert(list, past, now)

    assertEquals(listOf(2, 3), list.map { it.id })
    assertEquals("Szybszy", list[0].title)
    assertEquals("Nowy ąćęłńóśźż", list[1].title)

    var capped = emptyList<TimerAlarm>()
    for (i in 1..TimerAlarmPlan.MAX_TIMERS + 10) {
      capped = TimerAlarmPlan.upsert(capped, alarm(i, at = now + i * 1_000L), now)
    }
    assertEquals(TimerAlarmPlan.MAX_TIMERS, capped.size)
    assertEquals(1, capped.first().id)
  }

  @Test
  fun removeCancelsMatchingIdOnly() {
    val list = listOf(alarm(1), alarm(2))
    assertEquals(listOf(2), TimerAlarmPlan.remove(list, 1).map { it.id })
    assertEquals(list, TimerAlarmPlan.remove(list, 999))
  }

  @Test
  fun rearmKeepsElapsedDeadlinesAndSurfacesMissedWithinWindowOnce() {
    val window = TimerAlarmPlan.MISSED_WINDOW_MS
    val future = alarm(1, at = now + 120_000L)
    val missed = alarm(2, at = now - 5_000L)
    val tooOld = alarm(3, at = now - window - 1L)
    val extremeMin = alarm(4, at = Long.MIN_VALUE)

    val first = TimerAlarmPlan.rearm(listOf(future, missed, tooOld, extremeMin), now)
    assertEquals(listOf(1), first.armed.map { it.id })
    assertEquals(listOf(2), first.missed.map { it.id })
    assertTrue(DeliveredReminder(2, missed.at) in first.delivered)

    val second =
      TimerAlarmPlan.rearm(listOf(future, missed), now + 1_000L, delivered = first.delivered)
    assertEquals(listOf(1), second.armed.map { it.id })
    assertTrue(second.missed.isEmpty())
  }

  @Test
  fun recordFiredSuppressesDuplicateDelivery() {
    val due = alarm(10, at = now - 100L)
    val later = alarm(11, at = now + 120_000L)
    val first = TimerAlarmPlan.recordFired(listOf(due, later), emptySet(), due, now)
    assertTrue(first.firstDelivery)
    assertEquals(listOf(11), first.armed.map { it.id })

    val duplicate = TimerAlarmPlan.recordFired(first.armed, first.delivered, due, now + 50L)
    assertFalse(duplicate.firstDelivery)
    assertEquals(listOf(11), duplicate.armed.map { it.id })
  }
}
