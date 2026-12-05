pragma ComponentBehavior: Bound
import QtQuick
import Brulion

// BlockText — the text of a block: rendered rich text (escaped HTML from the core
// InlineRenderer: links, tags, chips) while the block is not edited, an InlineEditor with the raw
// Markdown while it is. Both use the same font and fixed line height, so the block does not
// move when it switches (the rendered text's height is counted in whole lines: a rich-text Text
// gives its last line the font's own height, the editor the fixed one). `centered` centres both
// (a formula block: the rendered formula and, while it is edited, its LaTeX source).
// Tinted spans (InlineRenderer's chips and #tags, inline `code`, ==highlights==) are rounded
// shapes under the text: a text with any is shown by a read-only rich-text TextEdit whose
// RichTextPills takes Qt's square backgrounds off before they are painted and gives the
// rectangles BTintShapes draws (pills for chips and tags, small radii for code and highlights);
// the fixed line height is the same. Any other text stays a Text (cheaper rows). With
// BRULION_TEXT_ITEM=1 (EditorInput.textItem, off by default) a block whose RenderedText the item can
// draw is shown by a RenderedTextItem instead — one C++ item laid out from the runs and drawn
// through the scene graph, in the same Loader (docs/UI.md "Rendered text without rich text").
// Clicks on links are handled (page:, tag:, block:, ext:, task:,
// reminder:, day:); a click elsewhere — also on a date, 🔁 or priority chip — starts editing with
// the caret at the clicked position. Shift+click selects the blocks from the edited or selected one
// to this one; on touch UIs a long press selects the block (the editor's selection mode, where a
// tap moves the selection's end instead). A right-click or a long press on a token (📅 ⏳ 🛫 ➕ ✅
// ❌ ⏰ 🔁, a priority, a [[day]] link) opens its menu (DateChipMenu), on another link
// ([[page]], a path part of [[Folder/Page]], #tag, ((block)), a web address) the link's menu
// (LinkMenu); a right-click elsewhere the block menu. The link under the mouse — or under the
// finger or button while it presses — is underlined (hoveredLink, TextHelper.hoveredLinkHtml: the
// shown text only), so each path part of [[A/B/C]] shows what a click opens; with a screen reader
// on every link is an accessible item of its own (BLinkTargets). The mouse pointer resting on a
// [[page]] or ((block)) link (or a day's link) shows its preview (LinkPreviews).
// Spell checking in the whole page (SpellCheck.wholePage, docs/UI.md "Spell checking"): the
// rendered text's misspelled words are underlined (PageController.spellMarkedHtml: the words of
// the block's Markdown put on its rendering; such a text is shown by the tinted TextEdit), and a
// right-click on one opens its corrections, Add to dictionary and Ignore
// (BlockEditor.openRenderedSpellingMenu; a correction edits the block, one undo step). Not in the
// RenderedTextItem.
Item {
    id: root

    final property BlockDelegate block: blockItem as BlockDelegate
    /// The block as an Item: what BlockDelegate gives (a file cannot give its own root to a
    /// property of its own type in compiled code); `block` follows it unless set directly.
    property Item blockItem
    /// Quote style (muted, italic) for blockquotes.
    property bool quoted: false
    /// Centres the text (a formula block: ```math, MathBlockView).
    property bool centered: false
    /// Shows and edits the block's text (BlockDelegate keeps one for text blocks; false while the
    /// block is shown by another view or hidden: no text, no inline editor).
    property bool live: true

    /// (null for a moment while a released block goes with an editor being deleted: a day of a
    /// journal stream kept hidden by the shell, its note deleted.)
    final property BlockEditor editor: block.editor
    /// The editor's controller and find bar (typed here: looked into below).
    readonly property PageController controller: editor ? editor.controller : null
    readonly property NoteFind find: editor ? editor.find : null
    readonly property int level: block.shownHeadingLevel
    readonly property int fontSize: editor ? editor.headingSize(level) : 0
    readonly property int lineHeightPx: editor ? editor.headingLineHeight(level) : 0
    readonly property real firstLineCenter: editor ? editor.firstLineCenter(level) : 0
    readonly property bool mono: block.view === "html"
    readonly property bool editing: live && block.editing
    readonly property int align: root.centered ? Text.AlignHCenter : Text.AlignLeft
    // Shared by the rendered text, the tinted text and (the font) the editor.
    readonly property string fontFamily: root.mono ? Theme.fontMono : Theme.fontEditor
    readonly property int fontPx: root.mono ? Theme.textSm : root.fontSize
    readonly property int fontWeight: root.level > 0 ? Theme.weightSemiBold : Theme.weightNormal
    readonly property color textColor: root.block.closedTask ? Theme.fgFaint : root.quoted ? Theme.fgMuted : Theme.fg
    /// The rendered text. While the block is edited the editor shows it: the rendered text is
    /// neither asked for (a keystroke would render the block again) nor laid out again (a hidden
    /// Text or TextEdit still lays its rich text out), but kept as it was; when editing stops it
    /// takes the latest. (The block's height while edited is the editor's: implicitHeight.)
    readonly property string html: root.editing ? root.keptHtml : root.liveHtml
    readonly property string liveHtml: root.live && !root.editing && !root.textItem ? root.block.rowData.html : ""
    /// liveHtml as it was when editing started (followed while the block is not edited).
    property string keptHtml
    onLiveHtmlChanged: {
        if (!root.editing)
            root.keptHtml = root.liveHtml
    }
    Component.onCompleted: {
        root.keptRuns = root.liveRuns
        root.keptHtml = root.liveHtml
    }
    /// The rendered text drawn by a RenderedTextItem from its runs instead of rich text
    /// (BRULION_TEXT_ITEM=1, docs/UI.md "Rendered text without rich text"): not with a screen
    /// reader on (BLinkTargets' links are the rich text's), not for the html view's fixed-pitch
    /// text, and only for text the item draws (RenderedText::drawable: no formula with fonts of
    /// its own, nothing that is not well formed) — any other block keeps the rich text.
    readonly property bool textItemWanted: EditorInput.textItem && !DeviceInfo.screenReader && !root.mono
    readonly property renderedText liveRuns: root.textItemWanted && root.live && !root.editing
                                             ? root.block.rowData.renderedText : root.noRuns
    /// liveRuns as they were when editing started (followed while the block is not edited).
    property renderedText keptRuns
    /// (No runs: what liveRuns is without the item.)
    property renderedText noRuns
    onLiveRunsChanged: {
        if (!root.editing)
            root.keptRuns = root.liveRuns
    }
    readonly property renderedText runs: root.editing ? root.keptRuns : root.liveRuns
    readonly property bool textItem: root.textItemWanted && root.runs.drawable
    /// Misspelled words are underlined in the rendered text too (not by the RenderedTextItem).
    readonly property bool spellMarks: SpellCheck.active && SpellCheck.wholePage && root.live && !root.editing
                                       && SpellCheck.languages.length >= 0
                                       && (root.controller === null || SpellCheck.checksLanguage(root.controller.noteLanguage))
                                       && !root.textItem && root.controller !== null
    /// The rendered text with them (SpellCheck.revision: new verdicts).
    readonly property string spelledHtml: root.spellMarks
                                          ? root.controller.spellMarkedHtml(root.block.index, root.html, SpellCheck.revision,
                                                                            Theme.danger)
                                          : root.html
    /// The text has a misspelled word underlined.
    readonly property bool spellMarked: root.spellMarks && root.spelledHtml.length !== root.html.length
    /// The rendered text with the find bar's matches tinted (docs/UI.md "Find and replace").
    readonly property string findHtml: {
        const find = root.find
        return find !== null && find.appliedQuery !== "" && root.live
                ? TextHelper.findHighlightedHtml(root.spelledHtml, find.appliedQuery, find.matchCase, find.matchDiacritics,
                                                 find.wholeWord, root.editor.findHitColor.toString())
                : root.spelledHtml
    }
    /// The text has a span with a background colour (InlineRenderer's chips and tags, inline code,
    /// highlights) or a misspelled word: the TextEdit (rounded shapes, positions for the spelling's
    /// menu) shows it.
    readonly property bool tinted: !root.textItem && (root.spellMarked || Js.indexOf(findHtml, "background-color:") >= 0)
    /// The item showing the rendered text: linkAt(), the anchor of the token and link menus.
    readonly property Item renderedItem: root.textItem && runsItem !== null ? runsItem
                                         : tinted && tintedEdit !== null ? tintedEdit : rendered
    /// The tinted text's TextEdit (null while the text has no tints).
    readonly property TextEdit tintedEdit: tintedHolder !== null ? tintedHolder.edit : null
    readonly property TintedText tintedHolder: tintedLoader.item as TintedText
    /// The RenderedTextItem (null unless `textItem`). (While the Loader changes its component the
    /// item may be the other one: the casts give null.)
    readonly property RenderedTextItem runsItem: runsHolder !== null && root.textItem ? runsHolder.text : null
    readonly property RunsText runsHolder: tintedLoader.item as RunsText
    /// Where the shown text ends — its last line's end and that line's top (endX < 0: not known, a
    /// rich text of several lines), as measureEnd() found it last: a folded block's count follows
    /// it (BlockPartFoldCount, which measures again when the text's size or HTML changes).
    property real endX: -1
    property real endY: 0
    function measureEnd(): void {
        if (root.textItem && root.runsItem !== null) {
            root._end = root.runsItem.endRect
        } else if (root.tinted && root.tintedEdit !== null) {
            // (Stored first: a method's QRectF is read so in compiled QML, docs/UI.md "Compiled QML".)
            root._end = root.tintedEdit.positionToRectangle(root.tintedEdit.length)
        } else if (rendered.lineCount === 1) {
            // (A rich text's contentWidth is the document's, the whole column: its natural width
            // is the implicit one.)
            const natural = Math.min(rendered.implicitWidth, rendered.width)
            root._end = Qt.rect(root.centered ? (rendered.width + natural) / 2 : natural, 0, 0, root.lineHeightPx)
        } else {
            root._end = Qt.rect(-1, 0, 0, 0)
        }
        root.endX = root._end.x
        root.endY = root._end.y
    }
    property rect _end

    /// The link at a point of the rendered text ("" = none).
    function linkAt(x: real, y: real): string {
        const runs = root.runsItem
        if (root.textItem && runs)
            return runs.linkAt(x, y)
        const edit = root.tintedEdit
        return root.tinted && edit ? edit.linkAt(x, y) : rendered.linkAt(x, y)
    }
    /// The link under the mouse, or under the finger / button while it presses ("" = none): shown
    /// underlined. Not the task checkbox nor a chip a click edits (dates, 🔁, priorities).
    property string hoveredLink: ""
    /// Where a right-click or a long press on the text was (in the text, in the scene): kept here
    /// while the menus are asked for (compiled code reads no event values after other calls).
    property point menuAt
    property point menuScene
    function setMenuPoints(at: point, scene: point): void {
        menuAt = at
        menuScene = scene
    }
    /// The misspelled word at a point of the rendered text (PageController.misspelledInRendered),
    /// kept for the menu.
    MapHolder { id: misspelling }
    property int spellPosition: -1
    /// The spelling's menu for a misspelled word at (x, y) of the rendered text; false when there
    /// is none.
    function openSpellingAt(x: real, y: real): bool {
        if (!root.spellMarked || root.tintedEdit === null || root.controller === null)
            return false
        root.spellPosition = root.tintedEdit.positionAt(x, y)
        misspelling.map = root.controller.misspelledInRendered(root.block.index, root.spellPosition)
        if (misspelling.map.word === undefined)
            return false
        return root.editor.openRenderedSpellingMenu(root.block.index, root.tintedEdit, misspelling.map, x, y)
    }
    /// The shown rich text: the rendered HTML with hoveredLink underlined.
    /// (With the RenderedTextItem: its text while a link is hovered — the item underlines it itself;
    /// "" else, so nothing is made for rows nobody points at.)
    readonly property string shownHtml: root.textItem
                                        ? (root.hoveredLink !== "" && root.runsItem !== null ? root.runsItem.text : "")
                                        : TextHelper.hoveredLinkHtml(root.findHtml, root.hoveredLink)
    function trackLink(x: real, y: real): void {
        const link = root.editing ? "" : root.linkAt(x, y)
        const hovered = link !== "" && !Js.startsWith(link, "task:") && !root.editor.editsOnClick(link) ? link : ""
        if (hovered !== root.hoveredLink)
            root.hoveredLink = hovered
    }
    onEditingChanged: {
        root.hoveredLink = ""
        LinkPreviews.leave(root)
    }
    /// The link whose preview the resting pointer asks for (LinkPreviews: page: and block:; a day
    /// of the journal, a day: chip here, by the page it names).
    readonly property string previewLink: Js.startsWith(root.hoveredLink, "day:") && root.controller !== null
                                          ? root.controller.dateChipUrl(root.block.index, root.hoveredLink)
                                          : root.hoveredLink

    /// The rendered text's height in whole fixed-height lines.
    readonly property real renderedHeight: lineHeightPx > 0 ? Math.max(1, Math.round(renderedItem.implicitHeight / lineHeightPx)) * lineHeightPx
                                                            : renderedItem.implicitHeight
    implicitHeight: Math.max(lineHeightPx, editing && editorLoader.item ? (editorLoader.item as Item).implicitHeight : renderedHeight)
    height: implicitHeight

    Text {
        id: rendered
        width: parent.width
        // Its implicit height, but never 0: a rich text's height growing from 0 makes QQuickText lay
        // it out a second time (QQuickText::geometryChange, Qt 6.11); from 1 px its first layout
        // gives it the rest without another.
        height: Math.max(1, implicitHeight)
        visible: !root.editing && !root.tinted && !root.textItem
        textFormat: Text.RichText
        text: root.tinted || root.textItem ? "" : root.shownHtml
        wrapMode: Text.Wrap
        horizontalAlignment: root.align
        font.family: root.fontFamily
        font.pixelSize: root.fontPx
        font.weight: root.fontWeight
        font.italic: root.quoted
        font.strikeout: root.block.taskStatus === "cancelled"
        lineHeightMode: Text.FixedHeight
        lineHeight: root.lineHeightPx
        color: root.textColor
        linkColor: Theme.link
        Accessible.role: Accessible.StaticText
        Accessible.name: root.live ? root.block.plainText : ""
    }
    // A text with tinted spans: the same text, font, colours and line height in a read-only
    // rich-text TextEdit (it exposes its document), the spans' rounded shapes drawn under it.
    // (The same Loader shows a RenderedTextItem: no other object per row.)
    Loader {
        id: tintedLoader
        width: parent.width
        active: root.tinted || root.textItem
        visible: !root.editing
        sourceComponent: root.textItem ? runsComponent : tintedComponent
    }
    Component {
        id: tintedComponent
        TintedText {}
    }
    Component {
        id: runsComponent
        RunsText {}
    }
    // The rendered text drawn from its runs (RenderedTextItem): the same font, colours and line
    // height; the hovered link and the find bar's matches drawn over the same layout; page icons
    // (rare) by a Repeater of BIcon at the places the item reserves.
    component RunsText: Item {
        readonly property RenderedTextItem text: runsText
        width: tintedLoader.width
        implicitHeight: runsText.implicitHeight
        RenderedTextItem {
            id: runsText
            width: parent.width
            renderedText: root.runs
            font.family: root.fontFamily
            font.pixelSize: root.fontPx
            font.weight: root.fontWeight
            font.italic: root.quoted
            font.strikeout: root.block.taskStatus === "cancelled"
            lineHeight: root.lineHeightPx
            horizontalAlignment: root.align
            color: root.textColor
            linkColor: Theme.link
            boxRadius: Theme.radiusXs
            hoveredLink: root.hoveredLink
            findQuery: root.find !== null && root.live ? root.find.appliedQuery : ""
            findMatchCase: root.find !== null && root.find.matchCase
            findMatchDiacritics: root.find !== null && root.find.matchDiacritics
            findWholeWord: root.find !== null && root.find.wholeWord
            findColor: root.editor !== null ? root.editor.findHitColor : root.textColor
            Accessible.role: Accessible.StaticText
            Accessible.name: root.live ? root.block.plainText : ""

            Repeater {
                model: runsText.iconShapes
                delegate: BIcon {
                    required property richTextPill modelData
                    x: modelData.x + (modelData.width - width) / 2
                    y: modelData.y + (modelData.height - height) / 2
                    name: modelData.icon
                    size: Math.round(Math.min(modelData.width, modelData.height) * 0.9)
                    color: modelData.color
                }
            }
        }
    }
    // The TextEdit inside an item of its own: a Loader reads its item's implicit width, which makes
    // a wrapped TextEdit lay its text out twice more (unwrapped for the width, then wrapped again).
    component TintedText: Item {
        readonly property TextEdit edit: tintedText
        width: tintedLoader.width
        implicitHeight: tintedText.implicitHeight
        TextEdit {
            id: tintedText
            width: parent.width
            readOnly: true
            selectByMouse: false
            selectByKeyboard: false
            activeFocusOnPress: false
            activeFocusOnTab: false
            cursorVisible: false
            textMargin: 0
            textFormat: TextEdit.RichText
            text: root.shownHtml
            wrapMode: TextEdit.Wrap
            horizontalAlignment: root.align
            font.family: root.fontFamily
            font.pixelSize: root.fontPx
            font.weight: root.fontWeight
            font.italic: root.quoted
            font.strikeout: root.block.taskStatus === "cancelled"
            color: root.textColor
            Accessible.role: Accessible.StaticText
            Accessible.name: root.live ? root.block.plainText : ""
            onWidthChanged: tints.refresh()

            RichTextPills {
                id: tints
                textDocument: tintedText.textDocument
                lineHeight: root.lineHeightPx
            }
            BTintShapes { pills: tints }
        }
    }
    // Clicks on the rendered text: on an item of their own above it, not on the Text itself. A
    // rich-text Text accepts the left mouse button and un-accepts every press it does not take
    // for a connected linkActivated, which handed the press to the editor's ListView: with a
    // mouse, clicks on text never started editing and links never opened (touch was not
    // affected). The overlay takes the press first, so the Text (or the tinted text's TextEdit)
    // never sees it.
    Item {
        width: root.renderedItem.width
        height: root.renderedItem.height
        visible: !root.editing
        HoverHandler {
            id: textHover
            enabled: !Theme.touchUi
            // (A click on a 🔁 or priority chip edits the text: its menu is the right button's; one
            // on a date chip opens the date dialog.)
            cursorShape: {
                if (!root.editor)
                    return Qt.ArrowCursor
                const link = root.linkAt(point.position.x, point.position.y)
                return link !== "" && (!root.editor.editsOnClick(link) || root.editor.opensDateDialog(link))
                       ? Qt.PointingHandCursor : root.editor.readOnly ? Qt.ArrowCursor : Qt.IBeamCursor
            }
            onPointChanged: {
                root.trackLink(point.position.x, point.position.y)
                // The link under the resting pointer: its preview (docs/UI.md "Link previews").
                const controller = root.controller
                LinkPreviews.hover(root, tap.pressed ? "" : root.previewLink, controller ? controller.path : "",
                                   controller ? controller.host : null, point.position.x, point.position.y)
            }
            onHoveredChanged: {
                if (!hovered) {
                    LinkPreviews.leave(root)
                    if (!tap.pressed)
                        root.hoveredLink = ""
                }
            }
        }
        TapHandler {
            id: tap
            gesturePolicy: TapHandler.ReleaseWithinBounds
            // The press feedback (phones have no hover): the link under the finger is underlined
            // until it lifts or the press turns into a flick.
            onPressedChanged: {
                if (pressed)
                    root.trackLink(tap.point.position.x, tap.point.position.y)
                else if (!textHover.hovered)
                    root.hoveredLink = ""
            }
            onTapped: (eventPoint) => {
                const x = eventPoint.position.x
                const y = eventPoint.position.y
                // Shift+click, the touch selection mode (BlockEditor.blockTapped).
                if (root.editor.blockTappedWith(root.block.index, tap.point.modifiers))
                    return
                const link = root.linkAt(x, y)
                if (root.editor.openDateDialogAt(root.block.index, link))
                    return
                if (link !== "" && !root.editor.editsOnClick(link))
                    root.editor.activateLink(root.block.index, link)
                else
                    root.editor.editAt(root.block.index, x, y)
            }
        }
        // A middle click on a page, tag or block link: that link in a new tab (OpenIn; the app's
        // shell — Ctrl+click picks blocks here, docs/UI.md "Tabs, split view and windows").
        TapHandler {
            acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
            acceptedButtons: Qt.MiddleButton
            enabled: OpenIn.tabs
            onTapped: (eventPoint) => {
                const link = root.linkAt(eventPoint.position.x, eventPoint.position.y)
                root.editor.openLinkInTab(root.block.index, link)
            }
        }
        // A right-click: a token's menu, a link's menu, a misspelled word's, else the block menu (as
        // the list's handler opens it; WithinBounds takes the press, so that one does not open it too).
        TapHandler {
            acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad | PointerDevice.Stylus
            acceptedButtons: Qt.RightButton
            gesturePolicy: TapHandler.WithinBounds
            onTapped: (eventPoint) => {
                root.setMenuPoints(eventPoint.position, eventPoint.scenePosition)
                const link = root.linkAt(root.menuAt.x, root.menuAt.y)
                if (!root.editor.openDateMenu(root.block.index, link, root.renderedItem, root.menuAt.x, root.menuAt.y)
                        && !root.editor.openBlockLinkMenu(root.block.index, link, root.renderedItem, root.menuAt.x,
                                                          root.menuAt.y)
                        && !root.openSpellingAt(root.menuAt.x, root.menuAt.y))
                    root.editor.openBlockMenuAt(root.block.index, root.menuScene)
            }
        }
        // A finger held on the text: the block selection (never the block menu: that is the
        // bullet's) — on a token or a link, outside the selection mode, its menu.
        TapHandler {
            id: hold
            acceptedDevices: PointerDevice.TouchScreen
            enabled: Theme.touchUi
            onLongPressed: {
                root.menuAt = hold.point.position
                const link = root.linkAt(root.menuAt.x, root.menuAt.y)
                if (!root.editor.selectionMode
                        && (root.editor.openDateMenu(root.block.index, link, root.renderedItem, root.menuAt.x, root.menuAt.y)
                            || root.editor.openBlockLinkMenu(root.block.index, link, root.renderedItem, root.menuAt.x,
                                                             root.menuAt.y)))
                    return
                root.editor.longPressText(root.block.index)
            }
        }
    }

    // Screen readers: every link of the shown text an accessible link item (a press does what a
    // click does: a date chip opens the date dialog; a 🔁 or priority chip its menu).
    BLinkTargets {
        textItem: root.renderedItem
        html: root.html
        lineHeight: root.lineHeightPx
        shown: root.live && !root.editing
        onActivated: (href, x, y) => {
            if (root.editor.openDateDialogAt(root.block.index, href))
                return
            if (root.editor.editsOnClick(href))
                root.editor.openDateMenu(root.block.index, href, root.renderedItem, x, y)
            else
                root.editor.activateLink(root.block.index, href)
        }
    }

    Loader {
        id: editorLoader
        width: parent.width
        active: root.editing
        sourceComponent: InlineEditor {
            width: editorLoader.width
            block: root.block
            font.family: root.fontFamily
            font.pixelSize: root.fontPx
            font.weight: root.fontWeight
            lineHeightPx: root.lineHeightPx
            multiline: root.block.view === "html" || root.block.view === "quote" || root.block.view === "callout"
                       || root.block.view === "math"
            continuation: root.block.view === "quote" || root.block.view === "callout" ? "> " : ""
            horizontalAlignment: root.align
            placeholderText: root.block.view === "math" ? "LaTeX"
                             : root.block.listItem || root.block.view === "text" ? qsTr("Type / for commands") : ""
        }
    }
}
