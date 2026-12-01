pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// AllPagesAtramentSelfTest — dev: All pages drawn by Atrament (docs/ATRAMENT.md "The views in
// Atrament (M3)", All pages; qml/content/AllPagesAtramentList.qml over views/atrament/pagesview.h) in
// the real app, headless (`brulion --demo --route allPages --editor-script pages-atrament-selftest
// --atrament-views`, ctest tst_views_qml_atrament_pages; AllPagesView loads it when its pages are
// Atrament's). With real keys and clicks through the window: the pages drawn by Atrament (the
// ListView without rows), ↓ from the filter making the first page current and the keyboard the
// list's, ↓ the next, a click on a page opening it.
// Prints "SELFTEST PASS|FAIL <what>" lines and quits with the number of failures as exit code.
// Registered only where Atrament is built (it names AtramentView).
Item {
    id: test

    /// AllPagesView's parts: the view itself, its model, the pages drawn by Atrament.
    property Item pagesView
    property PageListModel model
    property AtramentView list

    property int failures: 0
    property int stepIndex: 0
    property int waited: 0
    property int stepTarget: 0
    property int stepCursor: 0
    property bool stepDone: true
    property rect _rect: Qt.rect(0, 0, 0, 0)
    property Item _named: null
    property Item _chip: null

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

    function runSteps(): void {
        if (test.at())
            test.waitFor(test.model.count > 1 && test.partRect(1, "row").height > 0)
        // The new look switched on while the view lives (Settings → Appearance → New look) and off
        // again: its filters (in one row on a phone in the new look) follow without a binding loop.
        // (Not in a run with `--new-look`: that keeps the new look whatever the setting.)
        if (test.at() && DevTools.newLook !== true) {
            AppSettings.newLook = true
            test.waitFor(Theme.newLook === true)
        }
        if (test.at() && DevTools.newLook !== true) {
            AppSettings.newLook = false
            test.waitFor(Theme.newLook === false)
        }
        if (test.at() && DevTools.newLook !== true)
            test.check(Theme.newLook === false, "the new look switched on and off while the view lives")
        // A phone in the new look: the row of chips fades at its edge, and every capsule in it is a
        // chip's (the sort too).
        if (Theme.newLook && Theme.compact && test.at()) {
            test._named = DevTest.findItem(test.pagesView, "allPagesChipsFade")
            test.check(test._named !== null && test._named.visible && test._named.width > 0, "the row of chips fades at its edge")
            // (A button's capsule is taller than a chip's: the sort is a chip in the row.)
            test._named = DevTest.findItem(test.pagesView, "allPagesSort")
            test._chip = DevTest.findItem(test.pagesView, "allPagesSortChip")
            test.check(test._named !== null && !test._named.visible && test._chip !== null && test._chip.visible,
                       "the sort a chip in the row, not a button")
            test._named = DevTest.findItem(test.pagesView, "allPagesNewPage")
            test._chip = DevTest.findItem(test.pagesView, "allPagesNewPageChip")
            test.check(test._named !== null && !test._named.visible && test._chip !== null && test._chip.visible,
                       "\"New page\" a chip in the row, not a button")
        }
        if (test.at()) {
            test.check(test.partRect(1, "row").height > 0, "the pages are drawn by Atrament: " + test.model.count)
            const listView = QmlCall.object(test.pagesView, "listView")
            test.check(listView === null || QmlCall.integer(QmlCall.get(listView, "count")) === 0,
                       "the ListView has no rows: the pages are Atrament's")
            QmlCall.call(test.pagesView, "enterList")
        }
        if (test.at())
            test.waitFor(test.list.viewCurrentRow() === 0 && test.list.activeFocus)
        if (test.at()) {
            test.check(test.list.viewCurrentRow() === 0 && test.list.activeFocus,
                       "↓ from the filter: the first page current, the keyboard the list's")
            events.keyClick(Qt.Key_Down, Qt.NoModifier, -1)
        }
        if (test.at())
            test.waitFor(test.list.viewCurrentRow() === 1)
        if (test.at()) {
            test.check(test.list.viewCurrentRow() === 1, "↓ makes the next page current")
            const r = test.partRect(0, "title")
            events.mouseClick(test.list, r.x + 20, r.y + r.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
        }
        if (test.at())
            test.waitFor(AppController.currentView !== "allPages")
        if (test.at())
            test.check(AppController.currentView !== "allPages", "a click on a page opens it: " + AppController.currentView)
    }

    property bool inStep: false
    Timer {
        id: runner
        interval: 120
        repeat: true
        running: test.list !== null && test.model !== null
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
