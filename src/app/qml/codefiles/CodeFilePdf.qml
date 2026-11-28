pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Templates as T
import Brulion

// CodeFilePdf — a project's PDF in the Files tab (docs/CODE-FILES.md "PDF files"): its pages one under
// another, as wide as the panel, through the notebook PDF viewer's model (PdfViewModel: pages laid out
// and drawn off the GUI thread, only those near the view). No zoom, search or drawing here: "Open in
// another app" is the header's.
//
//   CodeFilePdf { file: doc.absolutePath; version: "" + doc.size }
Item {
    id: root
    objectName: "codeFilePdf"

    /// The PDF's absolute path ("" none) and what changes when it does (a reload).
    property string file
    property string version
    /// Ready, failed or not to be shown here (no renderer in this build).
    readonly property bool shown: pdf.status === PdfViewModel.Ready
    /// Page `page`'s picture (1-based).
    function pageUrl(page: int): url {
        return pdf.pageUrl(page)
    }

    PdfViewModel {
        id: pdf
        file: root.file
        version: root.version
        viewportWidth: flick.width
        viewportHeight: flick.height
        devicePixelRatio: Screen.devicePixelRatio > 0 ? Screen.devicePixelRatio : 1
        margin: Theme.space3
        gap: Theme.space3
        maxFitWidth: 1e6
    }

    Rectangle {
        anchors.fill: parent
        color: Theme.bgSunken
    }
    Flickable {
        id: flick
        anchors.fill: parent
        clip: true
        contentWidth: pdf.contentWidth
        contentHeight: pdf.contentHeight
        boundsBehavior: Flickable.StopAtBounds
        T.ScrollBar.vertical: BScrollBar {}
        onContentXChanged: pdf.setViewport(flick.contentX, flick.contentY)
        onContentYChanged: pdf.setViewport(flick.contentX, flick.contentY)
        onMovementEnded: pdf.settle()
        Repeater {
            model: pdf.pages
            delegate: Rectangle {
                id: pageItem
                required property int page
                required property real pageX
                required property real pageY
                required property real pageWidth
                required property real pageHeight
                objectName: "codeFilePdfPage"
                x: pageItem.pageX
                y: pageItem.pageY
                width: pageItem.pageWidth
                height: pageItem.pageHeight
                color: "white"
                border.color: Theme.border
                border.width: 1
                Image {
                    anchors.fill: parent
                    anchors.margins: 1
                    asynchronous: true
                    source: root.pageUrl(pageItem.page)
                    fillMode: Image.Stretch
                }
            }
        }
    }
    BEmptyState {
        objectName: "codeFilePdfMessage"
        anchors.centerIn: parent
        width: Math.min(parent.width - 2 * Theme.space4, maximumWidth)
        visible: pdf.status === PdfViewModel.Failed || pdf.status === PdfViewModel.Unsupported || pdf.locked
        compact: true
        iconName: "file"
        title: pdf.locked ? qsTr("This PDF has a password") : qsTr("This PDF cannot be shown here")
        description: pdf.locked ? qsTr("Open it in another app to read it.")
                                : pdf.error !== "" ? pdf.error : qsTr("Open it in another app to read it.")
    }
    BSpinner {
        anchors.centerIn: parent
        visible: pdf.status === PdfViewModel.Loading
    }
}
