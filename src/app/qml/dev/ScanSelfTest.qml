pragma ComponentBehavior: Bound
import QtCore
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Templates as T
import Brulion

// ScanSelfTest — "/Scan document" (docs/UI.md "Photo and scan") with real input, in the editor
// playground (`brulion --editor --editor-script scantest`; ctest tst_editor_qml_scan, desktop, and
// tst_editor_qml_scan_touch, a phone with --touch): "/skan" typed with real keys and Enter open the
// scan view (no camera here: its picture picker, which the test answers with the sample photo —
// a sheet in perspective stored sideways with its EXIF orientation); the sheet's corners are found
// where it lies, a corner dragged with the mouse / a finger follows it, Done makes the first page,
// Save puts one PDF of it into the note at the caret (`![[Skan ….pdf]]`) and closes the view; a
// second scan with a page asks before Escape throws it away ("Keep scanning" keeps it), then goes
// with its folder.
// Steps run on the playground's step runner (EditorPlayground.runSteps).
QtObject {
    id: test

    required property ApplicationWindow appWindow
    readonly property EditorPlayground window: test.appWindow as EditorPlayground
    required property BlockEditor editor
    required property PageController page
    required property FakeEditorHost host

    readonly property string path: "Skany.md"
    readonly property string content: "- Faktura za prąd\n- Ostatni blok\n"
    readonly property string sample: StandardPaths.writableLocation(StandardPaths.TempLocation)
                                     + "/brulion-scantest-" + (Theme.touchUi ? "touch" : "desktop") + ".jpg"
    property ScanView view: null
    property Item stage: null
    property real fromX: 0
    property real fromY: 0
    property string folderBefore: ""

    function check(ok: bool, what: string): void { window.check(ok, what) }
    function info(r: int): DevBlock { return window.info(r) }
    function fileText(): string { return host.file(test.path) }
    function findView(): ScanView {
        const d = editor.dialogs as EditorDialogs
        return d ? d.scanView : null
    }
    function handle2(): Item { return window.findItem(test.stage, "scanCorner2") }
    function photoItem(): Image { return window.findItem(test.stage, "scanPhoto") as Image }
    function item(name: string): Item { return window.findItem(test.view.contentItem, name) }
    function viewReady(): bool { return test.view !== null && test.view.opened && test.view.cropping && test.stage !== null
                                       && window.findItem(test.stage, "scanCorner2") !== null }

    /// "/skan" typed at the end of the first block, Enter: the scan view opens with its picker.
    function openScan(): void {
        if (window.at()) {
            editor.startEditing(0, -1)
        }
        if (window.at()) window.waitStep(editor.activeEditor !== null, "the first block is edited")
        if (window.at()) {
            editor.activeEditor.cursorPosition = editor.activeEditor.length
            window.typeKeys(" /skan")
        }
        if (window.at()) window.waitStep(editor.suggestionsOpen && window.suggestionAt(0, "command") === "scan",
                                          "“/skan” offers “Skan dokumentu” first")
        if (window.at()) window.realKey(Qt.Key_Return, 0, "")
        if (window.at()) {
            test.view = test.findView()
            window.waitStep(test.view !== null && test.view.opened, "Enter opens the scan view")
        }
        if (window.at()) {
            const picker = test.view.filePicker
            check(!test.view.cameraHere && picker.visible, "no camera here: the picture picker is open")
            // The picker's answer: the sample photo.
            test.view.openFile(test.sample)
            picker.reject()
            test.stage = test.item("scanStage")
        }
        if (window.at()) window.waitStep(test.viewReady(), "the photo is shown with its corners")
    }

    function steps(): void {
        if (window.at()) {
            host.setFile(test.path, test.content)
            page.path = test.path
            const s = Qt.createQmlObject("import Brulion; ScanSession {}", test.appWindow) as ScanSession
            check(s.writeSample(test.sample), "the sample photo is written")
            s.destroy()
        }
        if (window.at()) window.waitStep(page.loaded && page.blocks.count === 2, "the page is shown")
        // ---- 1. "/skan": the view, the corners found -----------------------------------------
        test.openScan()
        if (window.at()) {
            const s = test.view.session
            check(s.found, "the sheet is found on the photo")
            check(s.cornersNearSample(0.02), "the corners where the sheet's are")
            check(test.editor.dialogs !== null && (test.editor.dialogs as EditorDialogs).anyOpen, "the editor knows a dialog is open")
        }
        // ---- 2. a corner dragged with the mouse / a finger --------------------------------------
        if (window.at()) {
            const handle = test.handle2()
            test.fromX = handle.x + handle.width / 2
            test.fromY = handle.y + handle.height / 2
            window.pointerDown(test.stage, test.fromX, test.fromY)
        }
        if (window.at()) window.pointerMove(test.stage, test.fromX - 10, test.fromY - 6)
        if (window.at()) window.pointerMove(test.stage, test.fromX - 25, test.fromY - 15)
        if (window.at()) window.pointerMove(test.stage, test.fromX - 40, test.fromY - 24)
        if (window.at()) window.pointerUp(test.stage, test.fromX - 40, test.fromY - 24)
        if (window.at()) {
            const photo = test.photoItem()
            const left = (photo.width - photo.paintedWidth) / 2
            const top = (photo.height - photo.paintedHeight) / 2
            check(test.view.session.cornerNear(2, (test.fromX - 40 - left) / photo.paintedWidth,
                                               (test.fromY - 24 - top) / photo.paintedHeight, 3 / photo.paintedWidth),
                  "the corner follows the drag")
            const handle = test.handle2()
            check(Math.abs(handle.x + handle.width / 2 - test.fromX + 40) < 3
                  && Math.abs(handle.y + handle.height / 2 - test.fromY + 24) < 3, "and its handle is drawn there")
            check(test.view.session.cornersValid, "the corners still make a page")
        }
        // ---- 3. Done: the first page --------------------------------------------------------
        if (window.at()) window.tapItem(test.item("scanDone"))
        if (window.at()) window.waitStep(test.view.session.pageCount === 1 && !test.view.cropping, "Done makes the first page")
        if (window.at()) {
            check(test.view.opened, "the view stays for the next page")
            check(test.item("scanSave").visible && test.item("scanAddPage").visible, "with Save and Add page")
            check(Js.indexOf((test.item("scanViewTitle") as Text).text, "1") >= 0, "the title counts the page")
        }
        // ---- 4. Save: one PDF at the caret --------------------------------------------------
        if (window.at()) window.tapItem(test.item("scanSave"))
        if (window.at()) window.waitStep(!test.view.opened, "Save closes the view")
        if (window.at() && !window.waiting(Js.test(test.fileText(), "^- Faktura za prąd ?!\\[\\[(assets/)?Skan [0-9-]+ [0-9.]+\\.pdf\\]\\]", "")))
            window.checkWait("the PDF is embedded where “/skan” was typed: " + Js.stringify(test.fileText()))
        if (window.at()) {
            check(Js.indexOf(test.fileText(), "/skan") < 0, "the typed command is gone")
            check(Js.indexOf(test.fileText(), "- Ostatni blok\n") > 0, "the other block as it was")
            check(test.view.session.id === "", "the scan's folder is gone")
        }
        // ---- 5. a second scan: Escape with a page asks first ---------------------------------
        if (window.at()) page.stopEditing()
        test.openScan()
        if (window.at()) window.tapItem(test.item("scanDone"))
        if (window.at()) window.waitStep(test.view.session.pageCount === 1, "the second scan has a page")
        if (window.at()) {
            test.folderBefore = test.view.session.id
            test.view.contentItem.forceActiveFocus()
            window.realKey(Qt.Key_Escape, 0, "")
        }
        if (window.at()) window.waitStep(test.view.confirmingClose && test.item("scanConfirmClose").visible,
                                          "Escape with a page asks before throwing it away")
        if (window.at()) window.tapItem(test.item("scanKeep"))
        if (window.at()) window.waitStep(!test.view.confirmingClose && test.view.opened, "“Keep scanning” keeps it")
        if (window.at()) window.tapItem(test.item("scanViewClose"))
        if (window.at()) window.waitStep(test.item("scanDiscard").visible, "× asks too")
        if (window.at()) window.tapItem(test.item("scanDiscard"))
        if (window.at()) window.waitStep(!test.view.opened, "“Throw away” closes the view")
        if (window.at()) {
            check(test.view.session.id === "" && test.view.session.pageCount === 0, "the scan is thrown away")
            const first = 0 + Js.indexOf(test.fileText(), "Skan")
            const last = 0 + Js.lastIndexOf(test.fileText(), "Skan")
            check(first === last, "nothing more is written")
        }
    }

    Component.onCompleted: window.runSteps("scantest")
}
