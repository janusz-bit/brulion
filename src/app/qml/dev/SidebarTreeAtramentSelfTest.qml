pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// SidebarTreeAtramentSelfTest — dev: the sidebar's page tree drawn by Atrament (docs/ATRAMENT.md "the
// shell's slice 5", step a; qml/shell/ShellSidebarAtramentTree.qml over views/atrament/pagetree.h) in
// the real app (`brulion --demo --route journals --editor-script sidebar-tree-atrament-selftest
// --atrament-views --size 1280x800`, ctest tst_views_qml_atrament_pagetree): no current row on the
// journals (no page); a closed folder clicked opens (its children under it) and
// closed again; a page clicked opens it, then the current row; ↑ and ↓ move it, Enter opens.
// Prints "SELFTEST PASS|FAIL <what>" lines and quits with the number of failures as exit code.
// Registered only where Atrament is built (it names AtramentView).
Item {
    id: test

    property AtramentView view
    property FolderTreeModel model

    property int failures: 0
    property int stepIndex: 0
    property int waited: 0
    property int stepTarget: 0
    property int stepCursor: 0
    property bool stepDone: true
    property rect _rect: Qt.rect(0, 0, 0, 0)
    property int folderRow: -1
    property string folderPath
    property int countBefore: 0
    property int pageRow: -1
    property string pagePath

    DevEvents { id: events }
    MapHolder { id: rowInfo }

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
    function rowRect(row: int): rect {
        test._rect = test.view.viewPartRect(row, "row")
        return test._rect
    }
    function click(row: int): void {
        test.rowRect(row)
        events.mouseClick(test.view, test._rect.x + test._rect.width / 2, test._rect.y + test._rect.height / 2,
                          Qt.LeftButton, Qt.NoModifier, -1)
    }
    function rowPath(row: int): string {
        rowInfo.map = test.model.get(row)
        return "" + AppController.routeText(rowInfo.map, "path")
    }
    function rowFlag(row: int, key: string): bool {
        rowInfo.map = test.model.get(row)
        return AppController.routeFlag(rowInfo.map, key) === true
    }
    // The first row drawn whose folder is closed (with pages in it), or whose page is no journal.
    function findRows(): void {
        for (let r = 0; r < test.model.count; ++r) {
            const drawn = test.rowRect(r).height > 0
            const dir = test.rowFlag(r, "isDir")
            if (drawn && dir && !test.rowFlag(r, "expanded") && test.folderRow < 0) {
                test.folderRow = r
                test.folderPath = test.rowPath(r)
            } else if (drawn && !dir && test.pageRow < 0 && !Js.startsWith(test.rowPath(r), "journals/")) {
                test.pageRow = r
                test.pagePath = test.rowPath(r)
            }
        }
    }
    function currentPath(): string {
        return "" + AppController.routeText(AppController.currentRoute, "path")
    }

    function runSteps(): void {
        if (test.at())
            test.waitFor(test.model.count > 0 && test.rowRect(0).height > 0)
        if (test.at()) {
            const current = 0 + test.view.viewCurrentRow()
            const currentRowPath = "" + (current >= 0 ? test.rowPath(current) : "")
            const route = "" + test.currentPath()
            const shown = current >= 0 && test.rowRect(current).height > 0
            // (The journals' route has no page: no current row.)
            test.check(route === "" ? current === -1 : currentRowPath === route,
                       "the current page is the tree's current row: " + current + " " + route)
            test.check(route === "" || shown, "and shown")
            test.findRows()
            const folder = 0 + test.folderRow
            test.check(folder >= 0, "a closed folder is drawn: " + test.folderPath)
            test.countBefore = test.model.count
            if (folder >= 0)
                test.click(folder)
        }
        if (test.at())
            test.waitFor(test.model.count > test.countBefore)
        if (test.at()) {
            const opened = test.rowFlag(test.folderRow, "expanded")
            const count = 0 + test.model.count
            const childShown = test.rowRect(test.folderRow + 1).height > 0
            test.check(opened, "a click opens it: " + count + " rows")
            test.check(childShown, "its first child drawn under it")
            test.click(test.folderRow)
        }
        if (test.at())
            test.waitFor(test.model.count === test.countBefore)
        if (test.at()) {
            const closed = !test.rowFlag(test.folderRow, "expanded")
            test.check(closed, "a second click closes it")
            test.pageRow = -1
            test.findRows()
            const page = 0 + test.pageRow
            test.check(page >= 0, "a page is drawn: " + test.pagePath)
            if (page >= 0)
                test.click(page)
        }
        if (test.at())
            test.waitFor(test.currentPath() === test.pagePath)
        if (test.at()) {
            const route = "" + test.currentPath()
            const current = 0 + test.view.viewCurrentRow()
            test.check(route === test.pagePath, "a click on a page opens it")
            test.check(current === test.pageRow, "and it is the current row: " + current)
            test.view.forceActiveFocus()
            events.keyClick(Qt.Key_Up, Qt.NoModifier, -1)
        }
        if (test.at())
            test.waitFor(test.view.viewCurrentRow() === test.pageRow - 1)
        if (test.at()) {
            const current = 0 + test.view.viewCurrentRow()
            test.check(current === test.pageRow - 1, "↑ makes the row above current: " + current)
            events.keyClick(Qt.Key_Down, Qt.NoModifier, -1)
        }
        if (test.at())
            test.waitFor(test.view.viewCurrentRow() === test.pageRow)
        if (test.at()) {
            const current = 0 + test.view.viewCurrentRow()
            test.check(current === test.pageRow, "↓ the page again: " + current)
            events.keyClick(Qt.Key_Return, Qt.NoModifier, -1)
            const route = "" + test.currentPath()
            test.check(route === test.pagePath, "Enter on it keeps it open")
        }
    }

    property bool inStep: false
    Timer {
        id: runner
        interval: 120
        repeat: true
        running: test.view !== null && test.model !== null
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
