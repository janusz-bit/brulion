package io.github.januszbit.brulion.mobile

import java.io.File
import java.nio.file.Files
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneOffset
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertTrue

class BrulionMobileSystemDateTest {

    @Test
    fun openDiskDefaultsToRealLocalDateAndShowsCapturedJournalEntry() {
        val tempRoot = Files.createTempDirectory("brulion-mobile-sysdate-").toFile()
        val configDir = File(tempRoot, "config").apply { mkdirs() }
        val dataDir = File(tempRoot, "data").apply { mkdirs() }
        val vaultDir = File(tempRoot, "vault").apply { mkdirs() }

        try {
            val expectedToday = LocalDate.now().toString()
            JniBrulionEngine.openDisk(
                configDir = configDir.absolutePath,
                dataDir = dataDir.absolutePath,
                vaultDir = vaultDir.absolutePath,
            ).use { engine ->
                assertEquals(
                    expectedToday,
                    engine.todayIso,
                    "JniBrulionEngine.openDisk must default todayIso to real LocalDate.now() instead of hardcoded 2026-12-27",
                )

                val ctrl = BrulionMobileController(engine)
                val polishCapture = "Zażółć gęślą jaźń ąćęłńóśźż"
                ctrl.updateCaptureInput(polishCapture)
                ctrl.submitCapture()

                val utcToday = Instant.now().atOffset(ZoneOffset.UTC).toLocalDate().toString()
                val capturedCard = ctrl.state.journalDays.firstOrNull {
                    it.date == expectedToday || it.date == utcToday
                }
                assertNotNull(
                    capturedCard,
                    "Expected journal card for $expectedToday (or UTC $utcToday), got: ${ctrl.state.journalDays.map { it.date }}",
                )
                assertTrue(
                    capturedCard.blocks.any { it.raw.contains(polishCapture) || it.displayText.contains(polishCapture) },
                    "Captured Polish entry missing from journal card blocks: ${capturedCard.blocks}",
                )

                if (capturedCard.date == expectedToday) {
                    assertTrue(capturedCard.isToday, "Today's journal card must have isToday=true")
                    assertEquals("Today", capturedCard.badge)
                    if (expectedToday != "2026-12-27") {
                        assertFalse(
                            capturedCard.heading.contains("December 27, 2026"),
                            "Today's heading must reflect $expectedToday, not hardcoded December 27, 2026: ${capturedCard.heading}",
                        )
                    }

                    ctrl.setLocale(MobileLocale.Pl)
                    val plToday = ctrl.state.journalDays.first { it.date == expectedToday }
                    assertEquals("Dziś", plToday.badge)
                    if (expectedToday != "2026-12-27") {
                        assertFalse(
                            plToday.heading.contains("27 grudnia 2026"),
                            "Polish today heading must reflect $expectedToday, not hardcoded 27 grudnia 2026: ${plToday.heading}",
                        )
                    }
                }
            }
        } finally {
            tempRoot.deleteRecursively()
        }
    }

    @Test
    fun overdueTasksUseRealLocalDateNotHardcoded20261227() {
        val tempRoot = Files.createTempDirectory("brulion-mobile-overdue-").toFile()
        val configDir = File(tempRoot, "config").apply { mkdirs() }
        val dataDir = File(tempRoot, "data").apply { mkdirs() }
        val vaultDir = File(tempRoot, "vault").apply { mkdirs() }

        try {
            val today = LocalDate.now()
            val yesterdayIso = today.minusDays(1).toString()
            val todayIso = today.toString()
            val tomorrowIso = today.plusDays(1).toString()

            JniBrulionEngine.openDisk(
                configDir = configDir.absolutePath,
                dataDir = dataDir.absolutePath,
                vaultDir = vaultDir.absolutePath,
            ).use { engine ->
                val noteBody = """
                    # Zadania ąćęłńóśźż

                    - [ ] Zaległe zadanie ąćęłńóśźż 📅 $yesterdayIso
                    - [ ] Dzisiejsze zadanie ąćęłńóśźż 📅 $todayIso
                    - [ ] Przyszłe zadanie ąćęłńóśźż 📅 $tomorrowIso
                """.trimIndent() + "\n"
                assertNotNull(engine.createPage("Notes/Zadania.md", noteBody))

                val ctrl = BrulionMobileController(engine)
                val yesterdayTask = ctrl.state.tasks.firstOrNull { it.text.contains("Zaległe zadanie") }
                val todayTask = ctrl.state.tasks.firstOrNull { it.text.contains("Dzisiejsze zadanie") }
                val tomorrowTask = ctrl.state.tasks.firstOrNull { it.text.contains("Przyszłe zadanie") }

                assertNotNull(yesterdayTask, "Missing yesterday task in ${ctrl.state.tasks}")
                assertNotNull(todayTask, "Missing today task in ${ctrl.state.tasks}")
                assertNotNull(tomorrowTask, "Missing tomorrow task in ${ctrl.state.tasks}")

                assertTrue(
                    yesterdayTask.overdue,
                    "Task due $yesterdayIso must be overdue when today is $todayIso",
                )
                assertFalse(
                    todayTask.overdue,
                    "Task due $todayIso must NOT be overdue today",
                )
                assertFalse(
                    tomorrowTask.overdue,
                    "Task due $tomorrowIso must NOT be overdue",
                )
                assertEquals(1, ctrl.state.overdueTaskCount)
            }
        } finally {
            tempRoot.deleteRecursively()
        }
    }

    @Test
    fun reminderChecksUseRealEpochSecondsNotHardcoded1766840500() {
        val tempRoot = Files.createTempDirectory("brulion-mobile-epoch-").toFile()
        val configDir = File(tempRoot, "config").apply { mkdirs() }
        val dataDir = File(tempRoot, "data").apply { mkdirs() }
        val vaultDir = File(tempRoot, "vault").apply { mkdirs() }

        try {
            JniBrulionEngine.openDisk(
                configDir = configDir.absolutePath,
                dataDir = dataDir.absolutePath,
                vaultDir = vaultDir.absolutePath,
            ).use { engine ->
                val ctrl = BrulionMobileController(engine)
                val realNow = Instant.now().epochSecond
                val dueSec = realNow - 30L
                assertTrue(
                    dueSec > 1_766_840_500L,
                    "Sanity check: current system time ($realNow) must be after old hardcoded 1_766_840_500",
                )

                val itemsJson = "[{\"id\":\"rem-real\",\"source\":\"vault\",\"title\":\"Przypomnienie ąćęłńóśźż\",\"body\":\"Treść\",\"due_epoch_sec\":$dueSec,\"snoozed_until_sec\":0,\"dismissed\":false,\"redacted\":false}]"
                val recRep = engine.uiAction(
                    "{\"action\":\"reminders_reconcile\",\"items_json\":\"${itemsJson.replace("\"", "\\\"")}\"}",
                )
                assertTrue(recRep.ok, "reminders_reconcile failed: $recRep")

                // Calling refreshLockStatus() without explicit nowEpochSec must use live system clock!
                ctrl.refreshLockStatus()
                val nextRem = ctrl.state.nextDueReminder
                assertNotNull(
                    nextRem,
                    "refreshLockStatus() must find reminder due at $dueSec using live system epoch, not hardcoded 1_766_840_500",
                )
                assertEquals("Przypomnienie ąćęłńóśźż", nextRem.title)
                assertFalse(nextRem.redacted)

                // Empty vault has zero reminders after reconciliation.
                assertEquals(null, ctrl.reconcileVaultReminders())

                // Calling reconcileVaultReminders() without explicit nowEpochSec must use live system epoch!
                val yesterdayIso = LocalDate.now().minusDays(1).toString()
                assertNotNull(
                    engine.createPage(
                        "Notes/Alarm.md",
                        "# Alarm\n\n- [ ] Zadanie z przypomnieniem ąćęłńóśźż ⏰ 09:00 📅 $yesterdayIso\n",
                    ),
                )
                val realRem = ctrl.reconcileVaultReminders()
                assertNotNull(realRem)
                assertTrue(realRem.title.contains("Zadanie z przypomnieniem ąćęłńóśźż"))
                assertTrue(
                    realRem.dueEpochSec <= Instant.now().epochSecond,
                    "reconcileVaultReminders() must find reminder due before live system clock, got: ${realRem.dueEpochSec}",
                )
            }
        } finally {
            tempRoot.deleteRecursively()
        }
    }

    @Test
    fun injectedClockControlsTodayLabelsOverdueTicksAndEpochChecks() {
        val tempRoot = Files.createTempDirectory("brulion-mobile-injected-clock-").toFile()
        val configDir = File(tempRoot, "config").apply { mkdirs() }
        val dataDir = File(tempRoot, "data").apply { mkdirs() }
        val vaultDir = File(tempRoot, "vault").apply { mkdirs() }

        try {
            val injectedClock = FixedBrulionClock(todayIsoValue = "2026-12-28", epochSecValue = 1_800_000_000L)
            JniBrulionEngine.openDisk(
                configDir = configDir.absolutePath,
                dataDir = dataDir.absolutePath,
                vaultDir = vaultDir.absolutePath,
                clock = injectedClock,
            ).use { engine ->
                assertEquals("2026-12-28", engine.todayIso)

                assertNotNull(
                    engine.createPage(
                        "journals/2026-12-28.md",
                        "# 2026-12-28\n- [ ] Dzisiaj w poniedziałek ąćęłńóśźż 📅 2026-12-28\n- [ ] Wczorajsze zaległe ąćęłńóśźż 📅 2026-12-27\n",
                    ),
                )
                assertNotNull(
                    engine.createPage(
                        "journals/2026-12-27.md",
                        "# 2026-12-27\n- Niedzielny wpis\n",
                    ),
                )

                val ctrl = BrulionMobileController(engine, clock = injectedClock)
                assertEquals("2026-12-28", ctrl.state.todayIso)

                val todayCard = ctrl.state.journalDays.first { it.date == "2026-12-28" }
                val yesterdayCard = ctrl.state.journalDays.first { it.date == "2026-12-27" }
                assertTrue(todayCard.isToday)
                assertEquals("Today · Monday", todayCard.eyebrow)
                assertEquals("December 28, 2026", todayCard.heading)
                assertEquals("Today", todayCard.badge)
                assertFalse(yesterdayCard.isToday)
                assertEquals("Yesterday · Sunday", yesterdayCard.eyebrow)
                assertEquals("December 27, 2026", yesterdayCard.heading)
                assertEquals("Yesterday", yesterdayCard.badge)

                // Check Polish & German dynamic localization for injected non-2026-12-27 date
                ctrl.setLocale(MobileLocale.Pl)
                val plToday = ctrl.state.journalDays.first { it.date == "2026-12-28" }
                assertEquals("Dziś · Poniedziałek", plToday.eyebrow)
                assertEquals("28 grudnia 2026", plToday.heading)
                assertEquals("Dziś", plToday.badge)

                ctrl.setLocale(MobileLocale.De)
                val deToday = ctrl.state.journalDays.first { it.date == "2026-12-28" }
                assertEquals("Heute · Montag", deToday.eyebrow)
                assertEquals("28. Dezember 2026", deToday.heading)
                assertEquals("Heute", deToday.badge)

                // Overdue task status + note-editor block parser using state.todayIso
                val overdueTask = ctrl.state.tasks.first { it.text.contains("Wczorajsze zaległe") }
                val todayTask = ctrl.state.tasks.first { it.text.contains("Dzisiaj w poniedziałek") }
                assertTrue(overdueTask.overdue)
                assertFalse(todayTask.overdue)

                val parsedOverdue = BrulionBlockParser.parseBlock(
                    lineIdx = 0,
                    raw = "- [ ] Wczorajsze zaległe ąćęłńóśźż 📅 2026-12-27",
                    todayIso = ctrl.state.todayIso,
                    isEditing = false,
                )
                assertEquals(MarginTickKind.Overdue, parsedOverdue.tick)

                // Injected epoch seconds used by reconcileVaultReminders() and lockAppNow()
                val rem = ctrl.reconcileVaultReminders()
                assertNotNull(rem)
                assertEquals(BrulionIsoDates.toEpochSecondsUtc("2026-12-27", 9, 0), rem.dueEpochSec)
                assertFalse(rem.redacted)

                ctrl.lockAppNow()
                assertTrue(ctrl.state.appLocked)
                assertTrue(ctrl.state.nextDueReminder?.redacted == true)
            }
        } finally {
            tempRoot.deleteRecursively()
        }
    }

    @Test
    fun isoDatesCalendarMathHandlesLeapYearsAndInvalidInputs() {
        assertEquals("2028-03-01", BrulionIsoDates.addDays("2028-02-29", 1L))
        assertEquals("2028-02-28", BrulionIsoDates.addDays("2028-02-29", -1L))
        assertEquals("2025-03-01", BrulionIsoDates.addDays("2025-02-28", 1L))
        assertEquals("2027-01-01", BrulionIsoDates.addDays("2026-12-31", 1L))
        assertEquals("2025-12-31", BrulionIsoDates.addDays("2026-01-01", -1L))
        assertEquals(null, BrulionIsoDates.parse("2025-02-29"))
        assertEquals(null, BrulionIsoDates.parse("2026-13-01"))
        assertEquals(null, BrulionIsoDates.parse("bad"))
        assertEquals(0, BrulionIsoDates.dayOfWeek(BrulionIsoDates.parse("2026-12-27")!!)) // Sunday
        assertEquals(1, BrulionIsoDates.dayOfWeek(BrulionIsoDates.parse("2026-12-28")!!)) // Monday
        assertEquals(2, BrulionIsoDates.dayOfWeek(BrulionIsoDates.parse("2026-12-29")!!)) // Tuesday
    }
}
