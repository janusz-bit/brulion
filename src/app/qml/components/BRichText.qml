pragma ComponentBehavior: Bound
import QtQuick
import Brulion

// BRichText — rendered note text outside the block editor's own blocks (escaped rich text from
// the core InlineRenderer, never a note's own HTML): linked references (ContentRefRow), Tasks
// (TasksRow), embeds (TransclusionView), table cells (TableBlockView), query results
// (QueryBlockView) and the link preview (BLinkPreview). As in the editor's blocks (BlockText),
// tinted spans — #tags and the date / reminder / done / recurrence chips, inline `code`,
// ==highlights== — are rounded shapes, not Qt's square backgrounds, and the text keeps a fixed
// line height.
//
// A plain text (no tint, within the line limit) is a QML Text: the cheap row. A text with tinted
// spans, or one longer than `maximumLineCount` lines, is a read-only rich-text TextEdit whose
// RichTextPills sets the HTML, takes the square backgrounds off before they are painted, cuts the
// text after `maximumLineCount` lines with "…" (QML Text ignores maximumLineCount and elide for
// rich text) and gives the rectangles drawn under it. Either way the item has its final height
// when it is created (docs/UI.md "Scrolling performance").
//
// It takes no pointer input: the caller's handlers ask `linkAt(x, y)` (its own coordinates) and
// put the link under the pointer in `hoveredLink` (underlined: TextHelper.hoveredLinkHtml). For
// screen readers, BLinkTargets { textItem: rich.textItem; html: rich.html; lineHeight: … }.
// `selectable` (the AI chat's messages) is the exception: the TextEdit shows the text and the mouse
// selects in it as in a text field — a drag, a double click a word, a triple click its paragraph —,
// Ctrl+C copying the selection; a finger only in the caller's selection mode (`touchSelecting`:
// it drags handles at the selection's ends — a finger's drag scrolls the list otherwise). A click
// over the text is the TextEdit's then: a click on a link emits `linkActivated` (the caller's
// handlers still get a finger's taps, and the mouse's beside the text).
//
//   BRichText { width: parent.width; html: model.html; hoveredLink: row.hoveredLink
//               font.family: Theme.fontEditor; font.pixelSize: Theme.textBase
//               lineHeight: 22; maximumLineCount: 4; color: Theme.fg }
Item {
    id: root

    /// The rendered rich text (InlineRenderer's escaped HTML).
    property string html
    /// The link to underline ("" = none).
    property string hoveredLink
    /// The fixed line height in pixels (0: the font's; then no line limit).
    property real lineHeight: 0
    /// Lines shown at most (0: all); a longer text ends with "…".
    property int maximumLineCount: 0
    property font font: Theme.fontUiBase
    property color color: Theme.fg
    property color linkColor: Theme.link
    property int horizontalAlignment: Text.AlignLeft
    /// The renderer's hint how often the text changes (Item.mutabilityGroup, on the items that
    /// draw it): Item.DynamicMutabilityGroup for one that changes many times a second — an answer
    /// being written —, so that the text around it is not uploaded again with it.
    property int mutability: Item.AutoMutabilityGroup
    /// What a screen reader says for the text ("": the text is ignored by it, the caller's item
    /// speaks for it).
    property string accessibleName
    /// The implicit width is the text's own (unwrapped) also while the TextEdit shows it — for an
    /// item as wide as its text (a chat's bubble). Off, a tinted text is not laid out a second time
    /// to be measured and its implicit width is 0: the callers that set the width need none.
    property bool measured: false
    /// The text can be selected (see above): with the mouse, and with a finger while
    /// `touchSelecting`.
    property bool selectable: false
    property bool touchSelecting: false
    /// A click on a link of a `selectable` text (the TextEdit takes the mouse's presses then).
    signal linkActivated(string link)
    /// The selected text, plain ("" none).
    readonly property string selectedText: root.richEdit !== null ? root.richEdit.selectedText : ""

    /// Selects the whole text (`selectable`).
    function selectAll(): void {
        if (root.richEdit !== null)
            root.richEdit.selectAll()
    }
    function deselect(): void {
        if (root.richEdit !== null)
            root.richEdit.deselect()
    }
    /// The selection to the clipboard, rich and plain (what Ctrl+C copies); false when nothing is
    /// selected.
    function copySelection(): bool {
        const edit = root.richEdit
        if (edit === null || edit.selectedText === "")
            return false
        edit.copy()
        return true
    }

    /// The shown rich text: the hovered link underlined.
    readonly property string shownHtml: TextHelper.hoveredLinkHtml(root.html, root.hoveredLink)
    /// The text has a span with a background colour (chips, tags, inline code, highlights).
    readonly property bool tinted: Js.indexOf(shownHtml, "background-color:") >= 0
    /// A plain text longer than the line limit (measured by the Text, which shows every line).
    readonly property bool overflows: !tinted && maximumLineCount > 0 && lineHeight > 0
                                      && plain.implicitHeight > (maximumLineCount + 0.5) * lineHeight
    /// The mouse, or a finger in the caller's selection mode, selects in the text now.
    readonly property bool selecting: selectable && (!Theme.touchUi || touchSelecting)
    /// Shown by the TextEdit (tinted, cut or being selected in), not by the Text.
    readonly property bool rich: tinted || overflows || selecting
    /// The item showing the text (BLinkTargets' textItem, the anchor of a link's menu).
    readonly property Item textItem: rich && richEdit !== null ? richEdit : plain
    /// The text was cut after maximumLineCount lines.
    readonly property bool truncated: rich && richEdit !== null ? richEdit.cut : false
    /// The TextEdit (null while the Text shows the text).
    readonly property RichEdit richEdit: richLoader.item !== null ? (richLoader.item as RichBox).edit : null

    /// The link at (x, y) of this item ("" = none).
    function linkAt(x: real, y: real): string {
        const edit = root.richEdit
        return root.rich && edit ? edit.linkAt(x, y) : plain.linkAt(x, y)
    }

    implicitWidth: plain.implicitWidth
    // In whole fixed-height lines (a rich-text Text gives its last line the font's own height).
    implicitHeight: root.lineHeight > 0 ? Math.max(1, Math.round(textItem.implicitHeight / root.lineHeight)) * root.lineHeight
                                        : textItem.implicitHeight

    Text {
        id: plain
        mutabilityGroup: root.mutability
        width: root.width
        // Its implicit height, but never 0: a rich text's height growing from 0 makes QQuickText lay
        // it out a second time (QQuickText::geometryChange, Qt 6.11); from 1 px its first layout
        // gives it the rest without another.
        height: Math.max(1, implicitHeight)
        visible: !root.rich
        // Measured while it overflows (the TextEdit shows it); empty when the TextEdit shows a tint
        // or a text being selected in, unless the width is wanted (`measured`: its spans' square
        // backgrounds are as wide).
        text: (root.tinted || root.selecting) && !root.measured ? "" : root.shownHtml
        textFormat: Text.RichText
        wrapMode: Text.Wrap
        horizontalAlignment: root.horizontalAlignment
        font: root.font
        color: root.color
        linkColor: root.linkColor
        lineHeightMode: root.lineHeight > 0 ? Text.FixedHeight : Text.ProportionalHeight
        lineHeight: root.lineHeight > 0 ? root.lineHeight : 1
        Accessible.role: Accessible.StaticText
        Accessible.name: root.accessibleName
        Accessible.ignored: root.accessibleName === "" || root.rich
    }

    Loader {
        id: richLoader
        width: root.width
        active: root.rich
        visible: active
        sourceComponent: RichBox {}
    }

    // The TextEdit inside an item of its own: a Loader reads its item's implicit width, which makes
    // a wrapped TextEdit lay its text out twice more (unwrapped for the width, then wrapped again).
    component RichBox: Item {
        readonly property RichEdit edit: richBoxEdit
        width: root.width
        implicitHeight: richBoxEdit.implicitHeight
        RichEdit { id: richBoxEdit }
    }

    /// The tinted, cut or selectable text: a read-only TextEdit, its text set by RichTextPills.
    component RichEdit: TextEdit {
        id: edit
        readonly property bool cut: tints.truncated
        mutabilityGroup: root.mutability
        width: root.width
        // No input of its own but a selection (the caller's handlers decide what a press does).
        enabled: root.selecting
        readOnly: true
        selectByMouse: edit.enabled
        selectByKeyboard: false
        // (The keys while selected: Ctrl+C. A finger's selection is kept while a button copies it.)
        activeFocusOnPress: edit.selectByMouse
        persistentSelection: root.touchSelecting
        onLinkActivated: (link) => root.linkActivated(link)
        selectionColor: Theme.selection
        selectedTextColor: Theme.selectionFg
        activeFocusOnTab: false
        cursorVisible: false
        textMargin: 0
        textFormat: TextEdit.RichText
        wrapMode: TextEdit.Wrap
        horizontalAlignment: root.horizontalAlignment
        font: root.font
        color: root.color
        Accessible.role: Accessible.StaticText
        Accessible.name: root.accessibleName
        Accessible.ignored: root.accessibleName === ""

        RichTextPills {
            id: tints
            textDocument: edit.textDocument
            html: root.shownHtml
            lineHeight: root.lineHeight
            maximumLineCount: root.maximumLineCount
            font: edit.font
            width: edit.width
        }
        BTintShapes { pills: tints }

        SelectionHandle { start: true; edit: edit }
        SelectionHandle { start: false; edit: edit }
    }

    /// An end of a finger's selection (`touchSelecting`): a drop under the line, dragged to move
    /// that end.
    component SelectionHandle: Rectangle {
        id: handle
        required property bool start
        required property TextEdit edit
        /// The end's position in the text, and its caret's rectangle.
        readonly property int at: handle.start ? handle.edit.selectionStart : handle.edit.selectionEnd
        /// (Set by place(): a method's QRectF is stored only so in compiled QML, docs/UI.md "Compiled QML".)
        property rect caret
        objectName: handle.start ? "richTextSelectionStart" : "richTextSelectionEnd"
        function place(): void {
            handle.caret = handle.edit.positionToRectangle(handle.at)
        }
        onAtChanged: handle.place()
        onVisibleChanged: if (handle.visible) handle.place()
        Connections {
            target: handle.edit
            function onWidthChanged(): void {
                handle.place()
            }
        }
        visible: root.touchSelecting && handle.edit.selectionEnd > handle.edit.selectionStart
        x: handle.caret.x - width / 2
        y: handle.caret.y + handle.caret.height - 2
        width: 20
        height: 20
        radius: width / 2
        color: Theme.accent
        DragHandler {
            target: null
            onCentroidChanged: {
                const edit = handle.edit
                if (!active)
                    return
                // (The point a line above the finger: the line it holds the handle under.)
                const at = handle.mapToItem(edit, centroid.position.x, centroid.position.y - handle.height)
                const position = edit.positionAt(at.x, at.y)
                if (handle.start)
                    edit.select(Math.min(position, edit.selectionEnd - 1), edit.selectionEnd)
                else
                    edit.select(edit.selectionStart, Math.max(position, edit.selectionStart + 1))
            }
        }
    }
}
