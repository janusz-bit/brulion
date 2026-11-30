pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// TagsAtramentSelfTest — dev: the tag list drawn by Atrament (docs/ATRAMENT.md "Views of the
// notebook", Tags; qml/content/TagsAtramentList.qml over views/atrament/tagsview.h) in the real app,
// headless (`brulion --demo --route tags --editor-script tags-atrament-selftest --atrament-views`,
// ctest tst_views_qml_atrament_tags; TagsView loads it when its tags are Atrament's). With real keys
// and clicks through the window: the tags drawn by Atrament (the ListView without rows), ↓ from the
// filter making the first tag current and the keyboard the list's, ↓ the next, a click on a tag
// opening its page.
// Prints "SELFTEST PASS|FAIL <what>" lines and quits with the number of failures as exit code.
// Registered only where Atrament is built (it names AtramentView).
Item {
    id: test

    /// TagsView's list of every tag, its model, the tags drawn by Atrament.
    property Item tagsView
    property TagListModel model
    property AtramentView list

    property int failures: 0
    property int stepIndex: 0
    property int waited: 0
    property int stepTarget: 0
    property int stepCursor: 0
    property bool stepDone: true
    property rect _rect: Qt.rect(0, 0, 0, 0)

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
        if (test.at()) {
            test.check(test.partRect(1, "row").height > 0, "the tags are drawn by Atrament: " + test.model.count)
            const listView = QmlCall.object(test.tagsView, "listView")
            test.check(listView === null || QmlCall.integer(QmlCall.get(listView, "count")) === 0,
                       "the ListView has no rows: the tags are Atrament's")
            QmlCall.call(test.tagsView, "enterList")
        }
        if (test.at())
            test.waitFor(test.list.viewCurrentRow() === 0 && test.list.activeFocus)
        if (test.at()) {
            test.check(test.list.viewCurrentRow() === 0 && test.list.activeFocus,
                       "↓ from the filter: the first tag current, the keyboard the list's")
            events.keyClick(Qt.Key_Down, Qt.NoModifier, -1)
        }
        if (test.at())
            test.waitFor(test.list.viewCurrentRow() === 1)
        if (test.at()) {
            test.check(test.list.viewCurrentRow() === 1, "↓ makes the next tag current")
            // (A tag's page, not its overview: the overview is this view's other route, which would
            // take the list and this test with it.)
            const r = test.partRect(0, "title")
            events.mouseClick(test.list, r.x + 20, r.y + r.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
        }
        if (test.at())
            test.waitFor(AppController.currentView !== "tags")
        if (test.at())
            test.check(AppController.currentView !== "tags", "a click on a tag opens its page: " + AppController.currentView)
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
