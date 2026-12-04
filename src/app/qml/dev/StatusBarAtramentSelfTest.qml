pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// StatusBarAtramentSelfTest — dev: the status bar drawn by Atrament (docs/ATRAMENT.md step 12, the
// shell's slice 2; qml/shell/ShellStatusBarAtrament.qml over views/atrament/statusbar.h) in the real
// app on a wide window (`brulion --demo --route journals --editor-script statusbar-atrament-selftest
// --atrament-views --size 1280x800`, ctest tst_views_qml_atrament_statusbar): an extension with a
// status bar item written and run, the sync state at the start, the palette's key at the end, the
// extension's item before it; a click on the extension's item running its command and leaving the
// keyboard where it was, a click on the palette's key asking for the palette, one on the sync state
// opening the sync center.
// Prints "SELFTEST PASS|FAIL <what>" lines and quits with the number of failures as exit code.
// Registered only where Atrament is built (it names AtramentView).
Item {
    id: test

    property AtramentView bar
    property ShellStatusBar statusBar

    readonly property string extensionPage: "Pasek samotestu.md"
    readonly property string extensionText: "---\ntags: [rozszerzenie]\nuprawnienia: [aplikacja]\n---\n```luau\n"
                                            + "brulion.command(\"klik\", function(ctx) brulion.log(\"klik paska samotestu\") end, { label = \"Samotest: klik\" })\n"
                                            + "brulion.app.contribute(\"statusbar\", { id = \"licznik\", label = \"Licznik samotestu\", "
                                            + "icon = \"flame\", tone = \"success\", command = \"klik\" })\n```\n"

    property int failures: 0
    property int stepIndex: 0
    property int waited: 0
    property int stepTarget: 0
    property int stepCursor: 0
    property bool stepDone: true
    property rect _rect: Qt.rect(0, 0, 0, 0)
    property Item _focus
    property int paletteAsked: 0
    property int _ticks: 0

    DevEvents { id: events }
    Connections {
        target: test.statusBar
        function onPaletteRequested() { test.paletteAsked += 1 }
    }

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
    // The bar's items by their index in ShellStatusBar.statusItems(): the sync state 0, Vim's mode 1,
    // the position 2, the words 3, the extension's item 4, the palette's key 5.
    function itemRect(index: int): rect {
        test._rect = test.bar.viewPartRect(index, "item")
        return test._rect
    }
    function clickItem(index: int): void {
        test.itemRect(index)
        events.mouseClick(test.bar, test._rect.x + test._rect.width / 2, test._rect.y + test._rect.height / 2,
                          Qt.LeftButton, Qt.NoModifier, -1)
    }
    function extensionState(): string {
        return Workspace.extensions.pageState(test.extensionPage)
    }
    function ran(): bool {
        return Js.includes(Workspace.extensions.console.text(), "klik paska samotestu")
    }

    function runSteps(): void {
        if (test.at())
            test.check(Workspace.writeFile(test.extensionPage, test.extensionText), "an extension with a status bar item written")
        if (test.at())
            test.waitFor(test.extensionState() === "approval" || test.extensionState() === "running")
        if (test.at() && test.extensionState() === "approval")
            test.check(Workspace.extensions.approveVersion(test.extensionPage, Workspace.extensions.pageHash(test.extensionPage)) === "",
                       "approved, it runs")
        if (test.at())
            test.waitFor(test.itemRect(4).width > 0 && test.itemRect(5).width > 0)
        if (test.at()) {
            const syncX = test.itemRect(0).x
            const syncWidth = test._rect.width
            const paletteX = test.itemRect(5).x
            const paletteEnd = paletteX + test._rect.width
            const extensionX = test.itemRect(4).x
            const extensionEnd = extensionX + test._rect.width
            const barWidth = test.bar.width, barHeight = test.bar.height, statusHeight = test.statusBar.height
            const end = barWidth - Theme.space3
            test.check(syncWidth > 0 && syncX <= Theme.space2 + 1, "the sync state at the start: " + syncX)
            test.check(paletteEnd >= end - 1 && paletteEnd <= end + 1, "the palette's key at the end: " + paletteEnd + " / " + barWidth)
            test.check(extensionEnd < paletteX && extensionX > barWidth / 2, "the extension's item before it: " + extensionX)
            test.check(barHeight === statusHeight, "as tall as the bar: " + barHeight)
            test._focus = test.bar.Window.activeFocusItem
            test.clickItem(4)
        }
        if (test.at())
            test.waitFor(test.ran())
        if (test.at()) {
            test.check(test.ran(), "a click on the extension's item runs its command")
            test.check(test.bar.Window.activeFocusItem === test._focus && !test.bar.activeFocus,
                       "and leaves the keyboard where it was")
            test.clickItem(5)
        }
        if (test.at())
            test.waitFor(test.paletteAsked > 0)
        if (test.at()) {
            test.check(test.paletteAsked === 1, "a click on the palette's key asks for the palette")
            events.keyClick(Qt.Key_Escape, Qt.NoModifier, -1)
        }
        if (test.at())
            test.waitFor(++test._ticks > 4) // (the palette closed)
        if (test.at())
            test.clickItem(0)
        if (test.at())
            test.waitFor(AppController.currentView === "sync")
        if (test.at())
            test.check(AppController.currentView === "sync", "a click on the sync state opens the sync center: " + AppController.currentView)
    }

    property bool inStep: false
    Timer {
        id: runner
        interval: 120
        repeat: true
        running: test.bar !== null && test.statusBar !== null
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
