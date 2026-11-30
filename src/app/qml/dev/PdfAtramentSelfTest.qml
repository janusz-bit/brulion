pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// PdfAtramentSelfTest — dev: the PDF viewer's pages drawn by Atrament (docs/ATRAMENT.md "Views of the
// notebook", PDF; qml/content/ContentPdfAtramentPages.qml over views/atrament/pdfpagesview.h) in the
// real app, headless (`brulion --vault <a folder with wyklad.pdf> --route '{"view":"page","path":"wyklad.pdf"}'
// --editor-script pdf-atrament-selftest --atrament-views`, ctest tst_views_qml_atrament_pdf and
// _pdf_phone; ContentPdfView loads it when its pages are Atrament's). The first page drawn by
// Atrament where the model lays it out (the QML delegates without their pictures), the pages
// following the Flickable's scroll, Ctrl+= zooming in (the page wider, drawn again at its place).
// Prints "SELFTEST PASS|FAIL <what>" lines and quits with the number of failures as exit code.
// Registered only where Atrament is built (it names AtramentView).
Item {
    id: test

    /// ContentPdfView, its model, the pages drawn by Atrament.
    property Item pdfView
    property PdfViewModel model
    property AtramentView list
    property Flickable flick

    property int failures: 0
    property int stepIndex: 0
    property int waited: 0
    property int stepTarget: 0
    property int stepCursor: 0
    property bool stepDone: true
    property rect _rect: Qt.rect(0, 0, 0, 0)
    property rect _page: Qt.rect(0, 0, 0, 0)
    property real widthBefore: 0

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
    function drawn(page: int): rect {
        test._rect = test.list.viewPartRect(page, "page")
        return test._rect
    }
    /// Page `page` drawn where the model lays it out, less the scroll (1 px either way).
    function inPlace(page: int): bool {
        const d = test.drawn(page)
        const dx = d.x
        const dy = d.y
        const dw = d.width
        test._page = test.model.pageRect(page)
        const x = test._page.x - test.flick.contentX
        const y = test._page.y - test.flick.contentY
        const w = test._page.width
        return dw > 0 && Math.abs(dx - x) <= 1 && Math.abs(dy - y) <= 1 && Math.abs(dw - w) <= 1
    }

    function runSteps(): void {
        if (test.at())
            test.waitFor(test.model.status === PdfViewModel.Ready && test.inPlace(1))
        if (test.at()) {
            const placed = test.inPlace(1)
            const image = DevTest.findItem(test.pdfView, "pdfPageImage")
            const source = image === null ? "" : "" + DevTest.property(image, "source")
            test.check(placed, "the first page is drawn by Atrament at the model's place")
            test.check(source === "", "the QML delegate draws no picture of its own")
            test._page = test.model.pageRect(2)
            const second = test._page.y
            test.flick.contentY = second - 40
        }
        if (test.at())
            test.waitFor(test.inPlace(2))
        if (test.at()) {
            const placed = test.inPlace(2)
            const top = test._rect.y
            test.check(placed, "scrolled: the second page follows the Flickable: " + top)
            test.widthBefore = test._rect.width
            test.pdfView.forceActiveFocus()
            events.keyClick(Qt.Key_Equal, Qt.ControlModifier, -1)
        }
        if (test.at())
            test.waitFor(test.drawn(2).width > test.widthBefore + 1 && test.inPlace(2))
        if (test.at()) {
            const w = test.drawn(2).width
            const placed = test.inPlace(2)
            test.check(w > test.widthBefore + 1 && placed, "Ctrl+= zooms in: the page wider at its place: " + w)
        }
    }

    property bool inStep: false
    Timer {
        id: runner
        interval: 120
        repeat: true
        running: test.list !== null && test.pdfView !== null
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
