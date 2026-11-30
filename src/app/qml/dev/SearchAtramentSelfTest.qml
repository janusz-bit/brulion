pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Templates as T
import Brulion

// SearchAtramentSelfTest — dev: the Search view's results drawn by Atrament (docs/ATRAMENT.md "The
// views in Atrament (M3)"; qml/content/SearchAtramentList.qml over views/atrament/searchview.h) in
// the real app, headless (`brulion --demo --route search --editor-script search-atrament-selftest
// --atrament-views`, ctest tst_views_qml_atrament_search; SearchView loads it when its results are
// Atrament's). With real keys and clicks through the window: a query typed in the field, its results
// drawn by Atrament (the ListView without rows), ↓ in the field making the next result current, a
// click on a result opening its page. In the new look (`--new-look`, ctest
// tst_views_qml_atrament_search_newlook): the notes' excerpts rendered by the model (excerptHtml: a
// date chip not as typed), Replace in the ⋯ menu by its name instead of its own button; in the old
// look none of that.
// Prints "SELFTEST PASS|FAIL <what>" lines and quits with the number of failures as exit code.
// Registered only where Atrament is built (it names AtramentView).
Item {
    id: test

    /// SearchView's parts: the view itself, its model, the results drawn by Atrament.
    property Item searchView
    property SearchResultModel model
    property AtramentView list

    property int failures: 0
    property int stepIndex: 0
    property int waited: 0
    property int stepTarget: 0
    property int stepCursor: 0
    property bool stepDone: true
    property rect _rect: Qt.rect(0, 0, 0, 0)
    /// The ⋯ button found (the new look).
    property Item found: null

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
    function current(): int { return QmlCall.integer(QmlCall.get(test.searchView, "currentResult")) }

    function query(): string { return QmlCall.text(QmlCall.get(test.searchView, "query")) }
    MapHolder { id: rowInfo }
    /// The results' notes whose excerpt the model rendered, and those it did not.
    function renderedExcerpts(rendered: bool): int {
        let n = 0
        for (let row = 0; row < test.model.count; ++row) {
            rowInfo.map = test.model.get(row)
            if (AppController.routeText(rowInfo.map, "kind") === "note"
                    && (AppController.routeText(rowInfo.map, "excerptHtml") !== "") === rendered)
                n += 1
        }
        return n
    }
    /// A result's excerpt with a date chip as typed in its rendering (none in the new look).
    function rawChips(): int {
        let n = 0
        for (let row = 0; row < test.model.count; ++row) {
            rowInfo.map = test.model.get(row)
            const html = "" + AppController.routeText(rowInfo.map, "excerptHtml")
            if (Js.includes(html, "📅 2026-"))
                n += 1
        }
        return n
    }
    function shown(name: string): bool { return DevTest.findShown(test.searchView, name) !== null }
    /// The ⋯ menu's Replace while the menu is open (null: not shown).
    function menuItem(): Item { return DevTest.findShown(T.Overlay.overlay, "searchMoreReplace") }
    function runSteps(): void {
        // The field drawn by Atrament has the keyboard: a key typed is the query, Escape clears it.
        if (test.at()) {
            QmlCall.call(test.searchView, "focusField")
            events.keyClick(Qt.Key_K, Qt.NoModifier, -1)
        }
        if (test.at())
            test.waitFor(test.query() === "k")
        if (test.at()) {
            test.check(test.query() === "k", "a key typed into the field drawn by Atrament is the query: \"" + test.query() + "\"")
            events.keyClick(Qt.Key_Escape, Qt.NoModifier, -1)
        }
        if (test.at())
            test.waitFor(test.query() === "")
        if (test.at())
            test.check(test.query() === "", "Escape clears it")
        // Nothing typed yet: the recent searches drawn by Atrament; a click on one searches it.
        if (test.at())
            QmlCall.call1(test.searchView, "remember", "remont")
        if (test.at())
            test.waitFor(test.partRect(0, "recent").height > 0)
        if (test.at()) {
            test.check(test.partRect(0, "recent").height > 0, "nothing typed: the recent searches are drawn by Atrament")
            const r = test.partRect(0, "recent")
            events.mouseClick(test.list, r.x + 20, r.y + r.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
        }
        if (test.at())
            test.waitFor(test.model.count > 1 && test.partRect(1, "row").height > 0)
        if (test.at())
            test.check(QmlCall.text(QmlCall.get(test.searchView, "query")) === "remont", "a recent search clicked is the query")
        if (test.at()) {
            const listView = QmlCall.object(test.searchView, "listView")
            test.check(listView === null || QmlCall.integer(QmlCall.get(listView, "count")) === 0,
                       "the ListView has no rows: the results are Atrament's (" + test.model.count + ")")
            test.check(test.current() === 0, "the first result is current")
            // (On touch a recent search picked leaves the keyboard to the results — SearchView's
            // applyRecent —: the field is tapped first, as a phone's hardware keyboard needs.)
            if (Theme.touchUi)
                QmlCall.call(test.searchView, "focusField")
            events.keyClick(Qt.Key_Down, Qt.NoModifier, -1)
        }
        if (test.at())
            test.waitFor(test.current() === 1 && test.list.viewCurrentRow() === 1)
        if (test.at()) {
            test.check(test.list.viewCurrentRow() === 1, "↓ in the field makes the next result current, drawn so")
            // The new look: the notes' excerpts rendered as the note renders them, none in the old.
            const rendered = test.renderedExcerpts(true)
            const plain = test.renderedExcerpts(false)
            const newLook = Theme.newLook
            test.check(newLook ? plain === 0 && rendered > 0 : rendered === 0 && plain > 0,
                       "the notes' excerpts rendered: " + rendered + ", plain: " + plain)
            const raw = test.rawChips()
            test.check(raw === 0, "no date chip as typed in a rendered excerpt")
            // Replace: its own button in the old look, in ⋯ by its name in the new one.
            const replaceShown = test.shown("searchReplace")
            const moreShown = test.shown("searchMore")
            test.check(replaceShown !== newLook && moreShown === newLook,
                       "Replace's own button only in the old look, ⋯ only in the new one")
            test.found = DevTest.findShown(test.searchView, "searchMore")
            if (test.found !== null)
                events.mouseClick(test.found, test.found.width / 2, test.found.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
        }
        if (test.at())
            test.waitFor(!Theme.newLook || test.menuItem() !== null)
        if (test.at() && Theme.newLook) {
            test.found = test.menuItem()
            const name = test.found !== null ? QmlCall.text(QmlCall.get(test.found, "text")) : "none"
            test.check(name === "Zamień w notatniku…", "⋯ holds Replace by its name: " + name)
            events.keyClick(Qt.Key_Escape, Qt.NoModifier, -1)
        }
        if (test.at())
            test.waitFor(!Theme.newLook || test.menuItem() === null)
        if (test.at()) {
            const r = test.partRect(0, "title")
            events.mouseClick(test.list, r.x + 20, r.y + r.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
        }
        if (test.at())
            test.waitFor(AppController.currentView !== "search")
        if (test.at())
            test.check(AppController.currentView !== "search", "a click on a result opens it: " + AppController.currentView)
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
