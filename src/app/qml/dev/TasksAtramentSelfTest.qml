pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// TasksAtramentSelfTest — dev: the Tasks view's list drawn by Atrament (docs/ATRAMENT.md "The views
// in Atrament (M3)"; qml/planning/TasksAtramentList.qml over views/atrament/tasksview.h) in the real
// app, headless (`brulion --demo --route tasks --editor-script tasks-atrament-selftest
// --atrament-views`, ctest tst_views_qml_atrament; TasksView loads it when its rows are Atrament's).
// With real clicks and keys through the window: the rows drawn by Atrament (the ListView keeping only
// its header), a task's box ticking the task off in its file and again opening it, a right-click
// opening the task's status menu, a section's header folding it, an "Add date" chip's quick date
// menu giving a task its due date, ↓ making the first task current,
// Space ticking it off (the task at its place current then), Enter opening its page; in the new look
// on a phone (`--new-look --touch`) a swipe left on a task and its "Tomorrow" (the date in its file)
// and "Delete" (the task gone from it).
// Prints "SELFTEST PASS|FAIL <what>" lines and quits with the number of failures as exit code.
// Registered only where Atrament is built (it names AtramentView).
Item {
    id: test

    /// TasksView's parts: the view itself (its functions and menus), its model, the list drawn by
    /// Atrament.
    property Item tasksView
    property TaskListModel model
    property AtramentView list

    property int failures: 0
    property int stepIndex: 0
    property int waited: 0
    property int stepTarget: 0
    property int stepCursor: 0
    property bool stepDone: true

    property int taskRow: -1
    property string taskPath: ""
    property int taskLine: -1
    property string taskText: ""
    property string section: ""
    property rect _rect: Qt.rect(0, 0, 0, 0)
    property list<string> fileLines: []
    property string deletedLine: ""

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
    function rowType(row: int): string {
        rowInfo.map = test.model.get(row)
        return AppController.routeText(rowInfo.map, "rowType")
    }
    function rowText(row: int, key: string): string {
        rowInfo.map = test.model.get(row)
        return AppController.routeText(rowInfo.map, key)
    }
    /// The first open task's row (−1: none).
    function firstOpenTask(): int {
        for (let r = 0; r < test.model.rowCount(); ++r)
            if (test.rowType(r) === "task" && test.rowText(r, "status") === "todo")
                return r
        return -1
    }
    /// Shows `row` and says whether its part is drawn.
    function shown(row: int, part: string): bool {
        if (test.partRect(row, part).width > 0)
            return true
        test.list.viewRevealRow(row)
        return false
    }
    function partRect(row: int, part: string): rect {
        test._rect = test.list.viewPartRect(row, part)
        return test._rect
    }
    function click(row: int, part: string, button: int): void {
        const r = test.partRect(row, part)
        events.mouseClick(test.list, r.x + Math.min(r.width / 2, 40), r.y + r.height / 2, button, Qt.NoModifier, -1)
    }
    /// The task's line in its file is ticked off (`done`) or open.
    function lineIs(done: bool): bool {
        test.fileLines = Js.split(Workspace.readFile(test.taskPath), "\n")
        return test.taskLine >= 0 && test.taskLine < test.fileLines.length
               && Js.indexOf(test.fileLines[test.taskLine], done ? "[x]" : "[ ]") >= 0
    }
    /// The model's first open task without a date (−1: none).
    function datelessTask(): int {
        for (let r = 0; r < test.model.rowCount(); ++r) {
            rowInfo.map = test.model.get(r)
            const status = AppController.routeText(rowInfo.map, "status")
            if (AppController.routeText(rowInfo.map, "rowType") === "task" && AppController.routeText(rowInfo.map, "due") === ""
                && AppController.routeText(rowInfo.map, "scheduled") === "" && status !== "done" && status !== "cancelled")
                return r
        }
        return -1
    }
    /// Its "Add date" chip drawn inside the list (rows a little past its bottom are drawn too).
    function chipInSight(row: int): bool {
        return test.partRect(row, "addDate").width > 0 && test._rect.y >= 0 && test._rect.y + test._rect.height <= test.list.height
    }
    function quickDateMenu(): BMenu {
        const tokens = QmlCall.object(test.tasksView, "planningMenu")
        return tokens !== null ? QmlCall.object(tokens, "quickDateMenu") as BMenu : null
    }
    function quickDateOpen(): bool {
        const menu = test.quickDateMenu()
        return menu !== null && menu.opened
    }
    /// The menu's "Tomorrow" shown (null: not yet). (Clicked, not ↓ Enter: on a loaded machine the
    /// keys went to the list now and then, before the menu had them, or Enter found no current item.)
    function tomorrowItem(): Item {
        const menu = test.quickDateMenu()
        const item = menu !== null && menu.opened ? DevTest.findItem(menu.contentItem, "quickDateTomorrow") : null
        return item !== null && item.visible && item.width > 0 ? item : null
    }
    function lineHas(part: string): bool {
        test.fileLines = Js.split(Workspace.readFile(test.taskPath), "\n")
        return test.taskLine >= 0 && test.taskLine < test.fileLines.length && Js.indexOf(test.fileLines[test.taskLine], part) >= 0
    }
    /// The new look on a phone: a row's swipe left reveals its actions (docs/REDESIGN.md "Screens →
    /// Tasks"), run by `--new-look` on touch (ctest tst_views_qml_atrament_newlook_phone).
    readonly property bool swipes: Theme.newLook && Theme.touchUi
    function lineHasTomorrow(): bool {
        return test.lineHas(DatesHelper.addDays(DatesHelper.today, 1))
    }
    /// The first open task whose line has no date of tomorrow (−1: none).
    function openTaskNotTomorrow(): int {
        for (let r = 0; r < test.model.rowCount(); ++r) {
            if (test.rowType(r) !== "task" || test.rowText(r, "status") !== "todo")
                continue
            rowInfo.map = test.model.get(r)
            test.taskPath = AppController.routeText(rowInfo.map, "path")
            test.taskLine = AppController.routeInt(rowInfo.map, "line", -1)
            if (!test.lineHasTomorrow())
                return r
        }
        return -1
    }
    /// A finger across `row` to the left, one stage a step: 0 down near its end, 1 moved, 2 lifted.
    function swipeLeft(row: int, stage: int): void {
        const r = test.partRect(row, "row")
        const x = r.x + r.width - 40
        const y = r.y + r.height / 2
        if (stage === 0)
            events.touchPress(test.list, x, y)
        else if (stage === 1)
            for (let i = 1; i <= 8; ++i)
                events.touchMove(test.list, x - 20 * i, y)
        else
            events.touchRelease(test.list, x - 160, y)
    }
    /// A swipe left on the task, then a tap on its action `part` (a step after step, until `done`):
    /// again when the action is not there or the file did not change. (A model's refresh, the file
    /// changed a moment before, puts a swiped row back: on a loaded machine it came between the swipe
    /// and the tap, which then hit nothing — tst_views_qml_atrament_newlook_phone failed now and then.)
    property int swipeStage: 0
    property int swipeTicks: 0
    property int swipeTries: 0
    property bool actionSeen: false
    function swipeTapped(part: string, done: bool): bool {
        if (done) {
            test.swipeStage = 0
            test.swipeTries = 0
            return true
        }
        const row = test.model.rowOfKey(test.taskPath + ":" + test.taskLine)
        if (test.swipeStage < 3)
            test.swipeStep(row)
        else if (test.swipeStage === 3)
            test.tapAction(row, part)
        else if (++test.swipeTicks > 24)
            test.swipeAgain()
        return false
    }
    /// The swipe's next stage (its press only on a row in sight).
    function swipeStep(row: int): void {
        if (test.swipeStage === 0 && (row < 0 || !test.shown(row, "row")))
            return
        test.swipeLeft(row, test.swipeStage)
        test.swipeStage += 1
        test.swipeTicks = 0
    }
    /// A tap on the action as soon as it is drawn (checked just before it: no tap on a row put back).
    function tapAction(row: int, part: string): void {
        if (row >= 0 && test.partRect(row, part).width > 0) {
            test.actionSeen = true
            test.tap(row, part)
            test.swipeStage = 4
            test.swipeTicks = 0
        } else if (++test.swipeTicks > 8) {
            test.swipeAgain()
        }
    }
    /// The swipe once more, with the step's time from the start (five tries at most).
    function swipeAgain(): void {
        test.swipeStage = 0
        test.swipeTicks = 0
        if (++test.swipeTries < 5)
            test.waited = 0
    }
    function lineDeleted(): bool {
        return Js.indexOf(Workspace.readFile(test.taskPath), test.deletedLine) < 0
    }
    /// A finger's tap on a part of `row`.
    /// A phone in the new look.
    readonly property bool phoneLook: Theme.newLook && Theme.compact && Theme.touchUi
    property Item _named: null
    property point _middle: Qt.point(0, 0)
    /// Whether the item named `name` in the view is shown (visible, with a size).
    function shownNamed(name: string): bool {
        test._named = DevTest.findItem(test.tasksView, name)
        return test._named !== null && test._named.visible && test._named.width > 0 && test._named.height > 0
    }
    /// Whether the item named `name` is in the view and hidden.
    function hiddenNamed(name: string): bool {
        return DevTest.findItem(test.tasksView, name) !== null && !test.shownNamed(name)
    }
    /// A finger's tap at the middle of the item named `name` in the view.
    function tapNamed(name: string): void {
        test._named = DevTest.findItem(test.tasksView, name)
        if (test._named === null)
            return
        test._middle = test._named.mapToItem(test.list, test._named.width / 2, test._named.height / 2)
        events.touchPress(test.list, test._middle.x, test._middle.y)
        events.touchRelease(test.list, test._middle.x, test._middle.y)
    }
    function tap(row: int, part: string): void {
        const r = test.partRect(row, part)
        const x = r.x + r.width / 2
        const y = r.y + r.height / 2
        events.touchPress(test.list, x, y)
        events.touchRelease(test.list, x, y)
    }
    function menuOpen(): bool {
        const menu = QmlCall.object(test.tasksView, "atramentMenu")
        return menu !== null && QmlCall.isTrue(QmlCall.get(menu, "opened"))
    }

    /// The section is folded in the model.
    function collapsed(section: string): bool {
        const sections = test.model.collapsedSections
        for (let i = 0; i < sections.length; ++i)
            if (sections[i] === section)
                return true
        return false
    }

    function runSteps(): void {
        if (test.at())
            test.waitFor(test.list !== null && test.model.rowCount() > 0 && test.partRect(0, "row").height > 0)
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
        // A phone in the new look (docs/REDESIGN.md "Tasks", the remake's phone-capture/tasks mockup):
        // the add field above the list, one row of chips fading at its edge, the text filter
        // behind a magnifier that opens it.
        if (test.phoneLook && test.at()) {
            test.check(test.shownNamed("tasksQuickAdd"), "the add field above the list")
            test.check(test.hiddenNamed("tasksFilterField"), "the text filter closed")
            test.check(test.shownNamed("tasksChipsFade"), "the row of chips fades at its edge")
            test.tapNamed("tasksSearchButton")
        }
        if (test.phoneLook && test.at())
            test.waitFor(test.shownNamed("tasksFilterField"))
        if (test.phoneLook && test.at())
            test.check(test.shownNamed("tasksFilterField"), "the magnifier opens the text filter")
        if (test.at()) {
            const listView = QmlCall.object(test.tasksView, "listView")
            test.check(listView === null || QmlCall.integer(QmlCall.get(listView, "count")) === 0,
                       "the ListView keeps only its header: its rows are Atrament's")
            test.taskRow = test.firstOpenTask()
            test.check(test.taskRow > 0, "the demo notebook has an open task, row " + test.taskRow)
            test.taskPath = test.rowText(test.taskRow, "path")
            rowInfo.map = test.model.get(test.taskRow)
            test.taskLine = AppController.routeInt(rowInfo.map, "line", -1)
            test.taskText = AppController.routeText(rowInfo.map, "text")
            test.check(test.partRect(test.taskRow, "box").width > 0, "its box is drawn: " + test._rect.width + " px")
        }
        if (test.at())
            test.click(test.taskRow, "box", Qt.LeftButton)
        if (test.at())
            test.waitFor(test.lineIs(true))
        if (test.at()) {
            test.check(test.lineIs(true), "a click on the box ticks the task off in its file")
            // (Done is folded by default: unfolded, the task shows there.)
            if (test.collapsed("done"))
                test.model.toggleSection("done")
        }
        if (test.at())
            test.waitFor(test.shown(test.model.rowOfKey(test.taskPath + ":" + test.taskLine), "box"))
        if (test.at())
            test.click(test.model.rowOfKey(test.taskPath + ":" + test.taskLine), "box", Qt.LeftButton)
        if (test.at())
            test.waitFor(test.lineIs(false))
        if (test.at()) {
            test.check(test.lineIs(false), "a click on the ticked box opens the task again")
            if (!test.collapsed("done"))
                test.model.toggleSection("done")
        }
        // ---- The task's menu --------------------------------------------------------------------
        if (test.at()) {
            test.taskRow = test.model.rowOfKey(test.taskPath + ":" + test.taskLine)
            test.waitFor(test.shown(test.taskRow, "row"))
        }
        if (test.at())
            test.click(test.taskRow, "row", Qt.RightButton)
        if (test.at())
            test.waitFor(test.menuOpen())
        if (test.at()) {
            test.check(test.menuOpen(), "a right-click on the task opens its status menu")
            QmlCall.call(QmlCall.object(test.tasksView, "atramentMenu"), "close")
        }
        if (test.at())
            test.waitFor(!test.menuOpen())
        // ---- A section folded -------------------------------------------------------------------
        if (test.at())
            test.waitFor(test.shown(0, "row"))
        if (test.at()) {
            test.section = test.rowText(0, "section")
            test.click(0, "row", Qt.LeftButton)
        }
        if (test.at())
            test.waitFor(test.collapsed(test.section))
        if (test.at()) {
            test.check(test.collapsed(test.section), "a click on a header folds its section: " + test.section)
            test.click(0, "row", Qt.LeftButton)
        }
        if (test.at())
            test.waitFor(!test.collapsed(test.section))
        // ---- "Add date" ------------------------------------------------------------------------------
        if (test.at()) {
            test.taskRow = test.datelessTask()
            test.list.viewRevealRow(test.taskRow)
        }
        if (test.at())
            test.waitFor(test.chipInSight(test.taskRow))
        if (test.at()) {
            test.check(test.chipInSight(test.taskRow), "an open task without a date has its \"Add date\" chip: row " + test.taskRow)
            rowInfo.map = test.model.get(test.taskRow)
            test.taskPath = AppController.routeText(rowInfo.map, "path")
            test.taskLine = AppController.routeInt(rowInfo.map, "line", -1)
            test.click(test.taskRow, "addDate", Qt.LeftButton)
        }
        if (test.at())
            test.waitFor(test.tomorrowItem() !== null)
        if (test.at()) {
            test.check(test.quickDateOpen() && test.tomorrowItem() !== null, "its click opens the quick date menu")
            const tomorrow = test.tomorrowItem()
            events.mouseClick(tomorrow, tomorrow.width / 2, tomorrow.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
        }
        if (test.at())
            test.waitFor(test.lineHas("📅"))
        if (test.at())
            test.check(test.lineHas("📅"), "a date picked there is the task's due date in its file: " + test.fileLines[test.taskLine])
        // ---- A swipe (the new look on a phone): "Tomorrow", then "Delete" ------------------------------
        if (test.swipes && test.at()) {
            test.taskRow = test.openTaskNotTomorrow()
            test.check(test.taskRow >= 0, "an open task without tomorrow's date: row " + test.taskRow)
            rowInfo.map = test.model.get(test.taskRow)
            test.taskPath = AppController.routeText(rowInfo.map, "path")
            test.taskLine = AppController.routeInt(rowInfo.map, "line", -1)
            test.taskText = AppController.routeText(rowInfo.map, "text")
            test.waitFor(test.shown(test.taskRow, "row"))
        }
        if (test.swipes && test.at())
            test.waitFor(test.swipeTapped("tomorrow", test.lineHasTomorrow()))
        if (test.swipes && test.at()) {
            test.check(test.actionSeen, "a swipe left reveals \"Tomorrow\" and \"Delete\"")
            test.check(test.lineHasTomorrow(),
                       "\"Tomorrow\" gives the task tomorrow's date in its file: " + test.fileLines[test.taskLine])
            test.deletedLine = test.fileLines[test.taskLine]
            test.waitFor(test.shown(test.model.rowOfKey(test.taskPath + ":" + test.taskLine), "row"))
        }
        if (test.swipes && test.at())
            test.waitFor(test.swipeTapped("delete", test.lineDeleted()))
        if (test.swipes && test.at())
            test.check(test.deletedLine !== "" && test.lineDeleted(), "\"Delete\" deletes the task from its file: " + test.deletedLine)
        // ---- Keys ---------------------------------------------------------------------------------
        if (test.at()) {
            test.list.forceActiveFocus()
            events.keyClick(Qt.Key_Down, Qt.NoModifier, -1)
        }
        if (test.at())
            test.waitFor(test.list.viewCurrentRow() >= 0)
        if (test.at()) {
            test.taskRow = test.list.viewCurrentRow()
            test.check(test.rowType(test.taskRow) === "task", "↓ makes the first task current: row " + test.taskRow)
            rowInfo.map = test.model.get(test.taskRow)
            test.taskPath = AppController.routeText(rowInfo.map, "path")
            test.taskLine = AppController.routeInt(rowInfo.map, "line", -1)
            events.keyClick(Qt.Key_Space, Qt.NoModifier, -1)
        }
        if (test.at())
            test.waitFor(test.lineIs(true))
        if (test.at()) {
            test.check(test.lineIs(true), "Space ticks the current task off in its file")
            // (It went into Done, folded: the task now at its place is current.)
            test.check(test.list.viewCurrentRow() >= 0 && test.rowType(test.list.viewCurrentRow()) === "task",
                       "the task now at its place is current: row " + test.list.viewCurrentRow())
            test.list.forceActiveFocus()
            events.keyClick(Qt.Key_Return, Qt.NoModifier, -1)
        }
        if (test.at())
            test.waitFor(AppController.currentView !== "tasks")
        if (test.at())
            test.check(AppController.currentView !== "tasks", "Enter opens the current task's page: " + AppController.currentView)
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
