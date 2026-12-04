pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Templates as T
import Brulion

// ChatSegment — one part of an AI message with a drawing (ChatSegments; docs/UI.md "AI chat"):
// its text as the bubble's rich text, or its drawing — a ```chart by ChartView (the numbers of the
// message's own table: ChatMessageModel's chartData), a ```mermaid diagram by MermaidView (scaled
// down to the bubble, never up), a display formula as rich text, centred and larger — as the
// editor draws them: Brulion's own renderers, nothing of the message is run. A diagram that cannot
// be drawn after all (MermaidView's status) shows its block as written, as a message without
// drawings does. A block of code ("code") is a code block: Layer 2, its language and Copy over its
// text in mono, in the syntax colours of its fence's language (CodeHighlighter: a block being
// written — ChatView's live tail — is appended to and lexed line by line as it grows), a diff's
// added and removed lines tinted across the block; selectable, long lines scroll sideways (never
// wrap — also on the phone: indentation and a diff's columns carry meaning; docs/REDESIGN.md),
// a fade at the edge where more of a line is hidden. Takes no pointer input but Copy and the
// code's sideways scroll: ChatSegments asks linkAt() and whether a drawing is shown.
Item {
    id: part

    /// ChatMessageModel's segment: {kind: "text" | "chart" | "diagram" | "math" | "code", html,
    /// code, source, chartData, lang}.
    required property var modelData
    required property int index
    property string hoveredLink
    /// Numbers of a chart's axis in English (`12.5`).
    property bool english
    /// A text part's text can be selected (BRichText.selectable).
    property bool selectable
    /// A click on a link of its selectable text (BRichText.linkActivated).
    signal linkActivated(string link)
    /// The text's font (ChatView: the reading font, Inter in a Code thread of Agenci).
    property string fontFamily: Theme.fontEditor
    property int fontPixelSize: Theme.textBase

    readonly property string kind: AppController.routeText(part.modelData, "kind")
    readonly property string html: AppController.routeText(part.modelData, "html")
    readonly property string code: AppController.routeText(part.modelData, "code")
    /// The block as written (Copy source).
    readonly property string source: AppController.routeText(part.modelData, "source")
    readonly property string lang: AppController.routeText(part.modelData, "lang")
    readonly property MapHolder rec: MapHolder { map: part.modelData }
    readonly property ChartView chart: chartLoader.item as ChartView
    readonly property MermaidView diagram: diagramLoader.item as MermaidView
    /// The drawing is shown (else the block as written: a text part, or a diagram Brulion cannot draw).
    readonly property bool drawn: part.kind === "math"
                                  || (part.kind === "chart" && part.chart !== null && part.chart.status === "ok")
                                  || (part.kind === "diagram" && part.diagram !== null && part.diagram.status === "ok")
    /// The part's own width (the bubble is as wide as its widest part): a chart takes all the
    /// room it is given, a diagram its natural width.
    final property real naturalWidth: part.kind === "chart" && part.drawn ? 100000
                                      : part.kind === "diagram" && part.drawn ? part.diagram.diagramSize.width
                                      : part.kind === "math" ? formula.implicitWidth
                                      : part.kind === "code" ? Math.max(codeText.implicitWidth + 2 * Theme.space3, codeHead.implicitWidth + Theme.space3)
                                      : text.implicitWidth
    /// What a screen reader says of a drawing ("" for text).
    readonly property string description: part.kind === "chart" && part.chart !== null
                                          ? part.chart.typeName + ": " + part.chart.description
                                          : part.kind === "diagram" && part.diagram !== null ? part.diagram.description
                                          : ""

    implicitHeight: part.kind === "math" ? formula.implicitHeight
                    : part.kind === "code" ? codeBlock.height
                    : part.kind === "chart" && part.drawn ? chartLoader.height
                    : part.kind === "diagram" && part.drawn ? diagramLoader.height
                    : text.implicitHeight
    height: implicitHeight

    /// The link at (x, y) of this part ("" none, also on a drawing).
    function linkAt(x: real, y: real): string {
        return text.visible ? text.linkAt(x, y) : ""
    }

    // The text, or the block as written (a diagram that cannot be drawn).
    BRichText {
        id: text
        measured: true // (the bubble is as wide as its text)
        width: parent.width
        visible: part.kind !== "math" && part.kind !== "code" && !part.drawn
        selectable: part.selectable && part.kind !== "math" && !part.drawn
        onLinkActivated: (link) => part.linkActivated(link)
        html: part.kind !== "math" && part.kind !== "code" ? part.html : ""
        hoveredLink: part.hoveredLink
        font.family: part.fontFamily
        font.pixelSize: part.fontPixelSize
        color: Theme.fg
    }

    // A display formula: centred, a little larger than the text.
    BRichText {
        id: formula
        objectName: "chatSegmentMath"
        measured: true
        width: parent.width
        visible: part.kind === "math"
        html: part.kind === "math" ? part.html : ""
        horizontalAlignment: Text.AlignHCenter
        font.family: Theme.fontEditor
        font.pixelSize: Theme.textLg
        color: Theme.fg
        accessibleName: part.code
    }

    // A block of code: its language and Copy above its text.
    Rectangle {
        id: codeBlock
        objectName: "chatSegmentCode"
        /// One line's height (a mono font, no wrapping: every line the same).
        readonly property real lineHeight: codeText.lineCount > 0 ? codeText.contentHeight / codeText.lineCount : 0
        /// Lines cut at the right edge: a fade says there is more (scroll sideways).
        readonly property bool moreRight: codeFlick.interactive && codeFlick.contentX + codeFlick.width < codeFlick.contentWidth - 1
        readonly property CodeHighlighter codeHighlighter: highlighter
        width: parent.width
        visible: part.kind === "code"
        height: visible ? codeHead.height + codeFlick.height : 0
        radius: Theme.radius
        color: Theme.bgSunken
        clip: true
        Accessible.role: Accessible.StaticText
        Accessible.name: (part.lang !== "" ? qsTr("Code, %1").arg(part.lang) : qsTr("Code")) + ": " + part.code
        CodeHighlighter {
            id: highlighter
            textDocument: codeText.textDocument
            language: part.kind === "code" ? part.lang : ""
            // (Written into the TextEdit by the highlighter: a growing block is appended to.)
            text: part.kind === "code" ? part.code : ""
            palette: Theme.syntaxPalette
        }
        // A diff's added and removed lines, across the block (the Changes panel's tints).
        Repeater {
            model: highlighter.tints
            delegate: Rectangle {
                objectName: "chatSegmentCodeTint"
                required property var modelData
                readonly property string tintKind: AppController.routeText(modelData, "kind")
                x: 0
                y: codeFlick.y + AppController.routeInt(modelData, "from", 0) * codeBlock.lineHeight
                width: codeBlock.width
                height: AppController.routeInt(modelData, "count", 0) * codeBlock.lineHeight
                color: tintKind === "inserted" ? Theme.diffAddBg : Theme.diffDelBg
            }
        }
        Item {
            id: codeHead
            width: parent.width
            height: 30
            implicitWidth: codeLang.implicitWidth + codeCopy.implicitWidth + Theme.space2
            BText {
                id: codeLang
                x: Theme.space3
                anchors.verticalCenter: parent.verticalCenter
                text: part.lang
                variant: "caption"
                color: Theme.fgMuted
                font.family: Theme.fontMono
            }
            BButton {
                id: codeCopy
                objectName: "chatSegmentCodeCopy"
                anchors.right: parent.right
                anchors.rightMargin: Theme.space1
                anchors.verticalCenter: parent.verticalCenter
                visible: part.kind === "code"
                size: "small"
                variant: "ghost"
                iconName: "copy"
                text: qsTr("Copy")
                onClicked: {
                    if (CodeFiles.copyText(part.code))
                        AppController.toast(qsTr("Copied"), "success")
                }
            }
        }
        Flickable {
            id: codeFlick
            objectName: "chatSegmentCodeScroll"
            x: Theme.space3
            y: codeHead.height
            width: parent.width - Theme.space3
            // (Room under the last line for the sideways scroll bar.)
            height: codeText.implicitHeight + Theme.space2
            contentWidth: codeText.implicitWidth + Theme.space3
            contentHeight: height
            clip: true
            flickableDirection: Flickable.HorizontalFlick
            boundsBehavior: Flickable.StopAtBounds
            interactive: contentWidth > width
            T.ScrollBar.horizontal: BScrollBar {}
            TextEdit {
                id: codeText
                objectName: "chatSegmentCodeText"
                readOnly: true
                selectByMouse: !Theme.touchUi
                // Plain text: the model's words, never markup (CodeHighlighter writes it).
                textFormat: TextEdit.PlainText
                wrapMode: TextEdit.NoWrap
                color: Theme.fg
                selectionColor: Theme.selection
                selectedTextColor: Theme.selectionFg
                font.family: Theme.fontMono
                font.pixelSize: Theme.textSm
            }
        }
        // More of a line to the right: the code fades into the block's edge.
        Rectangle {
            objectName: "chatSegmentCodeFade"
            anchors.right: parent.right
            y: codeFlick.y
            width: 28
            height: codeText.implicitHeight
            visible: codeBlock.moreRight
            gradient: Gradient {
                orientation: Gradient.Horizontal
                GradientStop { position: 0; color: Theme.bgSunken.alpha(0) }
                GradientStop { position: 1; color: Theme.bgSunken }
            }
        }
    }

    Loader {
        id: chartLoader
        width: parent.width
        height: active && item !== null ? (item as Item).implicitHeight : 0
        active: part.kind === "chart"
        visible: part.drawn
        sourceComponent: ChartView {
            objectName: "chatSegmentChart"
            width: chartLoader.width
            source: part.code
            chartData: part.rec.map.chartData
            english: part.english
            fontFamily: Theme.fontUi
            fontPixelSize: Theme.textSm
            textColor: Theme.fg
            mutedColor: Theme.fgMuted
            backgroundColor: Theme.bgElevated
            borderColor: Theme.border
            accentColor: Theme.accent
            dark: Theme.dark
            Accessible.role: Accessible.Graphic
            Accessible.name: typeName
            Accessible.description: description
        }
    }

    Loader {
        id: diagramLoader
        width: parent.width
        height: active && item !== null ? (item as Item).implicitHeight : 0
        active: part.kind === "diagram"
        visible: part.drawn
        sourceComponent: MermaidView {
            objectName: "chatSegmentDiagram"
            width: diagramLoader.width
            source: part.code
            fontFamily: Theme.fontUi
            fontPixelSize: Theme.textSm + 1
            textColor: Theme.fg
            mutedColor: Theme.fgMuted
            backgroundColor: Theme.bgElevated
            borderColor: Theme.border
            accentColor: Theme.accent
            dark: Theme.dark
            Accessible.role: Accessible.Graphic
            Accessible.name: description
        }
    }

    HoverHandler {
        enabled: part.drawn && !Theme.touchUi
        cursorShape: Qt.PointingHandCursor
    }
}
