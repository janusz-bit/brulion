pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// MonthAtramentSelfTest — dev: the Calendar view's month drawn by Atrament (docs/ATRAMENT.md "The
// views in Atrament (M3)"; qml/planning/CalendarMonthAtramentGrid.qml over views/atrament/
// monthview.h) in the real app, headless (`brulion --demo --route '{"view":"calendar","mode":
// "month"}' --editor-script month-atrament-selftest --atrament-views`, ctest
// tst_views_qml_atrament_month; CalendarView loads it when its month is Atrament's). With real keys
// and clicks through the window: a day selected by a click, → moving it, PageDown / PageUp another
// month and back, a pill of tomorrow's opening its entry. On a phone (`--touch`, the day stacked
// under a narrow grid of icons): a finger's swipe to the next month and back, and a week number
// tapped opening that week's note in place of the pill.
// Prints "SELFTEST PASS|FAIL <what>" lines and quits with the number of failures as exit code.
// Registered only where Atrament is built (it names AtramentView).
Item {
    id: test

    /// CalendarView's parts: the view itself, its model, the agenda drawn by Atrament.
    final property Item calendarView
    final property CalendarModel calendar
    final property AtramentView list

    property int failures: 0
    property int stepIndex: 0
    property int waited: 0
    property int stepTarget: 0
    property int stepCursor: 0
    property bool stepDone: true
    property rect _rect: Qt.rect(0, 0, 0, 0)
    property Item planHeader: null
    property string planWords
    property string planShown
    readonly property string planCapitals: Js.toUpperCase(test.planWords)

    DevEvents { id: events }

    function check(ok: bool, what: string): void {
        if (!ok)
            test.failures += 1
        console.log((ok ? "SELFTEST PASS " : "SELFTEST FAIL ") + what)
    }
    function at(): bool {
        return test.stepCursor++ === test.stepTarget
    }
    function waitFor(ready: bool): void {
        test.stepDone = ready
    }
    function partRect(row: int, part: string): rect {
        test._rect = test.list.viewPartRect(row, part)
        return test._rect
    }
    /// The rows of today and tomorrow, the month shown first.
    property string tomorrow: DatesHelper.addDays(DatesHelper.today, 1)
    /// The day panel drawn by Atrament (CalendarView's side column).
    property AtramentView panel: null
    property rect _panelRect: Qt.rect(0, 0, 0, 0)
    function panelPart(part: string): rect {
        if (test.panel === null)
            return test._rect
        test._panelRect = test.panel.viewPartRect(0, part)
        return test._panelRect
    }
    property int firstMonth: 0
    function rowOf(date: string): int { return test.calendar.rowForDate(date) }
    /// The day stacked under the grid (a phone): no side column; narrow cells with icons, no pills.
    /// Whether the last step leaves the calendar (a pill, or a phone's week number: none on a phone
    /// in the new look).
    readonly property bool leaves: !test.stacked || !test.noWeeks
    /// A phone in the new look: no week numbers.
    readonly property bool noWeeks: Theme.newLook && Theme.compact
    readonly property bool stacked: QmlCall.isTrue(QmlCall.get(test.calendarView, "stackedDay"))
    /// A finger's swipe across the grid's middle, `share` of its width (negative: to the left).
    function swipe(share: real): void {
        const width = test.list.width
        const y = test.list.height / 2
        const dx = width * share
        const x = width / 2 - dx / 2
        events.touchPress(test.list, x, y)
        for (let i = 1; i <= 6; ++i)
            events.touchMove(test.list, x + dx * i / 6, y)
        events.touchRelease(test.list, x + dx, y)
    }

    function runSteps(): void {
        const stacked = test.stacked // (read once: the calls below may change what is read after them)
        if (test.at())
            test.waitFor(test.rowOf(test.tomorrow) >= 0 && test.partRect(test.rowOf(test.tomorrow), "cell").height > 0)
        // (A phone: the day under the grid is the QML panel; its "Plan of the day" in the new look is
        // a sentence-case label, DESIGN.md "Sentence Case", not the old look's capitals.)
        if (stacked && test.at()) {
            test.planHeader = DevTest.findItem(test.calendarView, "dayPlanHeader")
            test.planWords = test.planHeader === null ? "" : "" + QmlCall.get(test.planHeader, "text")
            test.planShown = test.planHeader === null ? "" : "" + QmlCall.get(test.planHeader, "shownText")
            test.check(test.planWords !== "" && test.planShown === (Theme.newLook ? test.planWords : test.planCapitals),
                       "the day's plan label: " + test.planShown)
        }
        if (test.at()) {
            test.check(QmlCall.object(test.calendarView, "atramentMonth") === test.list,
                       "the month is Atrament's (" + test.calendar.mode + ")")
            test.firstMonth = test.calendar.displayMonth
            const r = test.partRect(test.rowOf(test.tomorrow), "cell")
            // (At the cell's top edge: the new look's chips may fill it down to its bottom.)
            events.mouseClick(test.list, r.x + r.width / 2, r.y + 3, Qt.LeftButton, Qt.NoModifier, -1)
        }
        if (test.at())
            test.waitFor(test.calendar.anchorDate === test.tomorrow)
        if (test.at()) {
            test.check(test.calendar.anchorDate === test.tomorrow, "a click selects the day: " + test.calendar.anchorDate)
            test.panel = QmlCall.object(test.calendarView, "atramentPanel") as AtramentView
            if (!stacked)
                test.check(test.panel !== null && QmlCall.integer(QmlCall.get(test.panel, "width")) > 0,
                           "the side column is the day panel drawn by Atrament")
            test.list.forceActiveFocus()
            events.keyClick(Qt.Key_Right, Qt.NoModifier, -1)
        }
        if (test.at())
            test.waitFor(test.calendar.anchorDate === DatesHelper.addDays(test.tomorrow, 1)
                         && (stacked || (test.panelPart("plan").height > 0 && test.panelPart("entry 0").height > 0)))
        if (test.at()) {
            test.check(test.calendar.anchorDate === DatesHelper.addDays(test.tomorrow, 1), "→ moves the selected day")
            if (!stacked)
                test.check(test.panelPart("entry 0").height > 0, "the panel shows the selected day's plan")
            events.keyClick(Qt.Key_PageDown, Qt.NoModifier, -1)
        }
        if (test.at())
            test.waitFor(test.calendar.displayMonth !== test.firstMonth)
        if (test.at()) {
            test.check(test.calendar.displayMonth === test.firstMonth % 12 + 1, "PageDown shows the next month")
            events.keyClick(Qt.Key_PageUp, Qt.NoModifier, -1)
        }
        if (test.at())
            test.waitFor(test.calendar.displayMonth === test.firstMonth
                         && (stacked || test.partRect(test.rowOf(test.tomorrow), "pill 0").height > 0))
        if (test.at()) {
            test.check(test.calendar.displayMonth === test.firstMonth, "PageUp comes back")
            if (stacked) {
                test.swipe(-0.4)
            } else {
                const p = test.partRect(test.rowOf(test.tomorrow), "pill 0")
                events.mouseClick(test.list, p.x + p.width / 2, p.y + p.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
            }
        }
        // (A phone: a finger's swipe to the next month and back, then a week's number tapped.)
        if (stacked && test.at())
            test.waitFor(test.calendar.displayMonth !== test.firstMonth)
        if (stacked && test.at()) {
            test.check(test.calendar.displayMonth === test.firstMonth % 12 + 1, "a swipe to the left shows the next month")
            test.swipe(0.4)
        }
        if (stacked && test.at())
            test.waitFor(test.calendar.displayMonth === test.firstMonth && test.partRect(test.rowOf(test.tomorrow), "cell").height > 0)
        // (A phone in the new look has no week numbers: DESIGN.md's compact month, the remake's
        // decision — the cells get their width.)
        if (stacked && test.at()) {
            test.check(test.calendar.displayMonth === test.firstMonth, "a swipe to the right comes back")
            const w = test.partRect(Math.floor(test.rowOf(test.tomorrow) / 7), "week")
            if (test.noWeeks) {
                test.check(w.width <= 0, "no week numbers on a phone in the new look: " + w.width)
            } else {
                const x = w.x + w.width / 2
                const y = w.y + w.height / 2
                events.touchPress(test.list, x, y)
                events.touchRelease(test.list, x, y)
            }
        }
        if (test.leaves && test.at())
            test.waitFor(AppController.currentView !== "calendar")
        if (test.leaves && test.at())
            test.check(AppController.currentView !== "calendar",
                       (stacked ? "a week's number opens its note: " : "a pill opens its entry: ") + AppController.currentView)
    }

    property bool inStep: false
    Timer {
        id: runner
        interval: 120
        repeat: true
        running: test.list !== null && test.calendar !== null
        onTriggered: {
            if (test.inStep)
                return
            test.inStep = true
            test.stepTarget = test.stepIndex
            test.stepCursor = 0
            test.stepDone = true
            const error = DevTest.callCatching(test, "runSteps")
            test.inStep = false
            if (error !== "")
                test.check(false, "step " + test.stepIndex + " threw: " + error)
            if (test.stepCursor <= test.stepTarget) {
                runner.stop()
                console.log("SELFTEST DONE failures=" + test.failures)
                Qt.exit(test.failures === 0 ? 0 : 1)
                return
            }
            if (!test.stepDone && ++test.waited < 80)
                return
            if (!test.stepDone)
                test.check(false, "step " + test.stepIndex + " timed out")
            test.waited = 0
            test.stepIndex += 1
        }
    }
}
