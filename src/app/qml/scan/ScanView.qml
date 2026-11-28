pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import QtQuick.Shapes
import QtQuick.Templates as T
import Brulion

// ScanView — a document scanned into a PDF (docs/UI.md "Photo and scan"; the editor's "/Scan",
// EditorDialogs.scanDocument, and the shell for a scan whose photo came to a new process): over
// the whole window, a photo of a page with its four corners (found on it — ScanSession — or at the
// photo's edges), each dragged where the page's corner is; the look of the page (Original,
// Document — the light evened out —, Black and white); Done straightens it into a page, and the
// pages so far stand in a row with "Add page" (the camera again, or a picture file) and Save, which
// writes them as one PDF and hands it to the owner (finished(file): stored and embedded there).
// The photo comes from the camera (Workspace.camera.takeScanPage: the system's camera app, on
// Android) or, without one, from a picture file. Close (×, Escape, Back) with pages asks first;
// the scan's folder goes when it is saved or thrown away.
//
//   ScanView { onFinished: (file) => controller.insertRecording(row, cursor, cursor, file) }
//   view.begin(controller.path)   // or view.resumeScan(id) for a scan left waiting
T.Popup {
    id: view

    objectName: "scanView"

    /// The PDF of the scan (the cache; the owner stores it, which removes it from there).
    signal finished(string file)
    /// Closed, the scan saved or thrown away: the owner may destroy the view.
    signal released()

    /// The scan (its session: corners, pages; the self-tests read it).
    final readonly property ScanSession session: scan
    /// The picture picker (the self-tests answer it).
    final readonly property FilePicker filePicker: picker
    /// A photo is being cropped.
    readonly property bool cropping: "" + scan.photo !== ""
    /// The camera app was asked for a photo and has not answered yet.
    property bool waitingForCamera: false
    /// Close was asked with pages scanned: the bar asks whether to throw them away.
    property bool confirmingClose: false
    readonly property bool cameraHere: Workspace.camera !== null && Workspace.camera.available()

    /// A new scan for the note `page`, its first photo asked for at once (the camera's, else the
    /// picture picker's).
    function begin(page: string): void {
        scan.start(page)
        view.open()
        view.addPage()
    }
    /// The scan `id` as it was left (its pages, the photo that came for it).
    function resumeScan(id: string): void {
        if (!scan.resume(id))
            return
        view.open()
    }
    /// The next page: a photo from the camera, or a picture file.
    function addPage(): void {
        view.confirmingClose = false
        if (view.cameraHere && Workspace.camera.takeScanPage(scan.id, scan.page)) {
            view.waitingForCamera = true
            return
        }
        view.pickPicture()
    }
    function pickPicture(): void {
        picker.open()
    }
    /// The picture `file` (a path or a file:// URL) as the photo to crop.
    function openFile(file: string): void {
        view.waitingForCamera = false
        if (!scan.openPhoto(file))
            AppController.toast(scan.error, "error")
    }
    function accept(): void {
        if (!scan.acceptPage())
            AppController.toast(scan.error, "error")
    }
    function save(): void {
        const file = scan.writePdf(qsTr("Scan", "a scanned PDF's file name: Scan 2026-11-28 10.15.pdf"))
        if (file === "") {
            AppController.toast(scan.error, "error")
            return
        }
        view.finished(file)
        scan.discard()
        view.close()
    }
    /// Close: at once without pages, else asked in the bar first.
    function requestClose(): void {
        if (scan.pageCount > 0 && !view.confirmingClose) {
            view.confirmingClose = true
            return
        }
        scan.discard()
        view.close()
    }

    parent: T.Overlay.overlay
    modal: true
    dim: false
    focus: true
    closePolicy: T.Popup.NoAutoClose
    x: 0
    y: 0
    width: parent ? parent.width : Theme.windowWidth
    height: parent ? parent.height : Theme.windowHeight
    padding: 0

    onClosed: {
        view.waitingForCamera = false
        view.confirmingClose = false
        view.released()
    }

    readonly property real safeTop: view.parent ? view.parent.SafeArea.margins.top : 0
    readonly property real safeBottom: view.parent ? view.parent.SafeArea.margins.bottom : 0

    ScanSession { id: scan }

    Connections {
        target: Workspace.camera
        function onScanPhotoTaken(id: string, file: string) {
            if (id === scan.id)
                view.openFile(file)
        }
        function onCaptureFailed(page: string, why: string) {
            if (!view.waitingForCamera || page !== scan.page)
                return
            view.waitingForCamera = false
            if (why !== "")
                AppController.toast(why, "error")
            else if (scan.pageCount === 0 && !view.cropping)
                view.close() // (no photo at all: the scan was not wanted)
        }
    }

    FilePicker {
        id: picker
        title: qsTr("A picture of the page")
        fileMode: FilePicker.OpenFile
        nameFilters: [qsTr("Pictures (*.jpg *.jpeg *.png *.webp *.bmp *.heic)"), qsTr("All files (*)")]
        dark: Theme.dark
        colors: Theme.colors
        onAccepted: view.openFile("" + picker.selectedFile)
        onRejected: {
            if (scan.pageCount === 0 && !view.cropping)
                view.close()
        }
    }

    background: Rectangle { color: Theme.bg }

    contentItem: Item {
        // Escape and Back (Android) close — asked first with pages (requestClose()).
        focus: true
        Keys.onEscapePressed: view.requestClose()
        Keys.onBackPressed: view.requestClose()

        // ---- the bar: the title, the pages so far, Close ------------------------------------------
        Rectangle {
            id: bar

            width: parent.width
            implicitHeight: barRow.implicitHeight + Theme.space3 * 2 + view.safeTop
            color: Theme.bg

            Rectangle {
                y: parent.height - 1
                width: parent.width
                height: 1
                color: Theme.borderSubtle
            }

            RowLayout {
                id: barRow

                anchors.left: parent.left
                anchors.right: parent.right
                anchors.bottom: parent.bottom
                anchors.bottomMargin: Theme.space3
                anchors.leftMargin: Theme.compact ? Theme.space3 : Theme.space4
                anchors.rightMargin: Theme.compact ? Theme.space2 : Theme.space4
                spacing: Theme.space3

                BIcon {
                    name: "scan-text"
                    size: Theme.iconSize
                    color: Theme.fgMuted
                    Layout.alignment: Qt.AlignVCenter
                }
                Text {
                    objectName: "scanViewTitle"
                    Layout.fillWidth: true
                    Layout.alignment: Qt.AlignVCenter
                    text: scan.pageCount > 0 ? qsTr("Scan · %n page(s)", "", scan.pageCount) : qsTr("Scan")
                    textFormat: Text.PlainText
                    elide: Text.ElideRight
                    font.family: Theme.fontUi
                    font.pixelSize: Theme.textMd
                    font.weight: Font.DemiBold
                    color: Theme.fg
                }
                BIconButton {
                    objectName: "scanViewClose"
                    size: "small"
                    iconName: "x"
                    label: qsTr("Close")
                    Layout.alignment: Qt.AlignVCenter
                    onClicked: view.requestClose()
                }
            }
        }

        // ---- the photo with its corners, or the pages ----------------------------------------------
        Item {
            id: stage

            objectName: "scanStage"
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.top: bar.bottom
            anchors.bottom: tools.top
            anchors.margins: Theme.space4

            Image {
                id: photo

                objectName: "scanPhoto"
                anchors.fill: parent
                visible: view.cropping
                source: view.cropping ? scan.photo : ""
                autoTransform: true // (the corners are of the upright photo)
                fillMode: Image.PreserveAspectFit
                sourceSize: Qt.size(2048, 2048)
                asynchronous: true
                smooth: true
            }

            /// Where the photo is drawn in the stage.
            readonly property rect painted: Qt.rect((width - photo.paintedWidth) / 2, (height - photo.paintedHeight) / 2,
                                                    photo.paintedWidth, photo.paintedHeight)
            /// Corner `i` in the stage's coordinates.
            function pointOf(i: int): point {
                const revision = scan.cornersRevision
                const c = revision >= 0 ? scan.corner(i) : Qt.point(0, 0)
                return Qt.point(stage.painted.x + c.x * stage.painted.width, stage.painted.y + c.y * stage.painted.height)
            }
            /// The stage's point `p` as fractions of the photo.
            function fractionOf(p: point): point {
                return Qt.point((p.x - stage.painted.x) / Math.max(1, stage.painted.width),
                                (p.y - stage.painted.y) / Math.max(1, stage.painted.height))
            }
            readonly property point p0: stage.pointOf(0)
            readonly property point p1: stage.pointOf(1)
            readonly property point p2: stage.pointOf(2)
            readonly property point p3: stage.pointOf(3)
            readonly property bool ready: view.cropping && photo.status === Image.Ready && photo.paintedWidth > 0

            // The page's outline between the corners.
            Shape {
                anchors.fill: parent
                visible: stage.ready
                preferredRendererType: Shape.CurveRenderer
                ShapePath {
                    strokeColor: scan.cornersValid ? Theme.accent : Theme.danger
                    strokeWidth: 2
                    fillColor: Theme.alpha(Theme.accent, 0.12)
                    startX: stage.p0.x
                    startY: stage.p0.y
                    PathLine { x: stage.p1.x; y: stage.p1.y }
                    PathLine { x: stage.p2.x; y: stage.p2.y }
                    PathLine { x: stage.p3.x; y: stage.p3.y }
                    PathLine { x: stage.p0.x; y: stage.p0.y }
                }
            }

            Repeater {
                model: stage.ready ? 4 : 0
                delegate: Item {
                    id: handle

                    required property int index
                    readonly property point at: stage.pointOf(handle.index)
                    objectName: "scanCorner" + handle.index
                    width: Theme.touchTarget
                    height: Theme.touchTarget
                    x: handle.at.x - width / 2
                    y: handle.at.y - height / 2

                    Rectangle {
                        anchors.centerIn: parent
                        width: drag.pressed ? 30 : 22
                        height: width
                        radius: width / 2
                        color: Theme.alpha(Theme.bg, 0.6)
                        border.width: 3
                        border.color: Theme.accent
                    }
                    MouseArea {
                        id: drag

                        anchors.fill: parent
                        preventStealing: true
                        cursorShape: Qt.SizeAllCursor
                        onPositionChanged: (mouse) => {
                            if (!drag.pressed)
                                return
                            const f = stage.fractionOf(handle.mapToItem(stage, mouse.x, mouse.y))
                            scan.setCorner(handle.index, f.x, f.y)
                        }
                    }
                    Accessible.role: Accessible.Indicator
                    Accessible.name: qsTr("Corner %1 of the page").arg(handle.index + 1)
                }
            }

            BSpinner {
                anchors.centerIn: parent
                size: Theme.iconSizeLg
                running: view.cropping && photo.status === Image.Loading
                visible: running
            }

            // The pages so far, and what comes next.
            ColumnLayout {
                anchors.fill: parent
                visible: !view.cropping
                spacing: Theme.space4

                ListView {
                    id: pages

                    objectName: "scanPages"
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    visible: scan.pageCount > 0
                    orientation: ListView.Horizontal
                    spacing: Theme.space4
                    clip: true
                    model: scan.pageCount
                    delegate: Item {
                        id: pageItem

                        required property int index
                        width: Math.min(pages.height * 0.71, pages.width * 0.8)
                        height: pages.height

                        Image {
                            anchors.fill: parent
                            anchors.bottomMargin: Theme.space6
                            source: scan.pagesRevision >= 0 ? scan.pageUrl(pageItem.index) : ""
                            fillMode: Image.PreserveAspectFit
                            sourceSize: Qt.size(800, 800)
                            asynchronous: true
                        }
                        Text {
                            anchors.bottom: parent.bottom
                            anchors.horizontalCenter: parent.horizontalCenter
                            text: qsTr("Page %1").arg(pageItem.index + 1)
                            textFormat: Text.PlainText
                            font.family: Theme.fontUi
                            font.pixelSize: Theme.textSm
                            color: Theme.fgMuted
                        }
                        BIconButton {
                            objectName: "scanRemovePage" + pageItem.index
                            anchors.top: parent.top
                            anchors.right: parent.right
                            size: "small"
                            variant: "secondary"
                            iconName: "trash-2"
                            label: qsTr("Remove page %1").arg(pageItem.index + 1)
                            onClicked: scan.removePage(pageItem.index)
                        }
                    }
                }
                Text {
                    objectName: "scanHint"
                    textFormat: Text.PlainText
                    Layout.fillWidth: true
                    Layout.fillHeight: scan.pageCount === 0
                    horizontalAlignment: Text.AlignHCenter
                    verticalAlignment: Text.AlignVCenter
                    wrapMode: Text.Wrap
                    text: view.waitingForCamera ? qsTr("Waiting for the camera…")
                          : scan.pageCount === 0 ? qsTr("Take a photo of the page, or pick a picture of it.")
                          : qsTr("Add the next page, or save the scan as a PDF.")
                    font.family: Theme.fontUi
                    font.pixelSize: Theme.textSm
                    color: Theme.fgMuted
                }
            }
        }

        // ---- the tools: the photo's (look, whole photo, Done) or the scan's (Add page, Save) ------
        Rectangle {
            id: tools

            anchors.left: parent.left
            anchors.right: parent.right
            anchors.bottom: parent.bottom
            implicitHeight: toolsColumn.implicitHeight + Theme.space3 * 2 + view.safeBottom
            height: implicitHeight
            color: Theme.bg

            Rectangle {
                width: parent.width
                height: 1
                color: Theme.borderSubtle
            }

            ColumnLayout {
                id: toolsColumn

                anchors.left: parent.left
                anchors.right: parent.right
                anchors.top: parent.top
                anchors.margins: Theme.space3
                spacing: Theme.space2

                BSegmented {
                    objectName: "scanLook"
                    visible: view.cropping
                    Layout.alignment: Qt.AlignHCenter
                    size: "small"
                    model: [{ value: "original", text: qsTr("Original"), icon: "image" },
                            { value: "document", text: qsTr("Document"), icon: "file-text" },
                            { value: "blackwhite", text: qsTr("Black and white"), icon: "sun-moon" }]
                    currentValue: scan.look
                    accessibleName: qsTr("Look of the page")
                    onActivated: (value) => scan.look = "" + value
                }
                Text {
                    objectName: "scanConfirmClose"
                    textFormat: Text.PlainText
                    visible: view.confirmingClose
                    Layout.fillWidth: true
                    horizontalAlignment: Text.AlignHCenter
                    wrapMode: Text.Wrap
                    text: qsTr("Throw away the %n scanned page(s)?", "", scan.pageCount)
                    font.family: Theme.fontUi
                    font.pixelSize: Theme.textSm
                    color: Theme.fg
                }
                Flow {
                    Layout.alignment: Qt.AlignHCenter
                    Layout.maximumWidth: toolsColumn.width
                    spacing: Theme.space2

                    // While cropping.
                    BButton {
                        objectName: "scanRetake"
                        visible: view.cropping
                        variant: "ghost"
                        iconName: view.cameraHere ? "camera" : "folder-open"
                        text: view.cameraHere ? qsTr("Retake") : qsTr("Another picture")
                        onClicked: {
                            scan.dropPhoto()
                            view.addPage()
                        }
                    }
                    BButton {
                        objectName: "scanWholePhoto"
                        visible: view.cropping
                        variant: "ghost"
                        iconName: "maximize"
                        text: scan.found ? qsTr("Whole photo") : qsTr("Corners at the edges")
                        onClicked: scan.wholePhoto()
                    }
                    BButton {
                        objectName: "scanFoundCorners"
                        visible: view.cropping && scan.found
                        variant: "ghost"
                        iconName: "scan-text"
                        text: qsTr("Corners found")
                        onClicked: scan.resetCorners()
                    }
                    BButton {
                        objectName: "scanDone"
                        visible: view.cropping
                        variant: "primary"
                        iconName: "check"
                        text: qsTr("Done")
                        enabled: scan.cornersValid
                        onClicked: view.accept()
                    }

                    // Between photos.
                    BButton {
                        objectName: "scanDiscard"
                        visible: view.confirmingClose
                        variant: "danger"
                        iconName: "trash-2"
                        text: qsTr("Throw away")
                        onClicked: view.requestClose()
                    }
                    BButton {
                        objectName: "scanKeep"
                        visible: view.confirmingClose
                        variant: "ghost"
                        text: qsTr("Keep scanning")
                        onClicked: view.confirmingClose = false
                    }
                    BButton {
                        objectName: "scanPick"
                        visible: !view.cropping && !view.confirmingClose && view.cameraHere
                        variant: "ghost"
                        iconName: "folder-open"
                        text: qsTr("Pick a picture")
                        onClicked: view.pickPicture()
                    }
                    BButton {
                        objectName: "scanAddPage"
                        visible: !view.cropping && !view.confirmingClose
                        iconName: view.cameraHere ? "camera" : "plus"
                        text: scan.pageCount === 0 ? (view.cameraHere ? qsTr("Take a photo") : qsTr("Pick a picture"))
                                                   : qsTr("Add page")
                        onClicked: view.addPage()
                    }
                    BButton {
                        objectName: "scanSave"
                        visible: !view.cropping && !view.confirmingClose
                        variant: "primary"
                        iconName: "file-text"
                        text: qsTr("Save PDF")
                        enabled: scan.pageCount > 0
                        onClicked: view.save()
                    }
                }
            }
        }
    }
}
