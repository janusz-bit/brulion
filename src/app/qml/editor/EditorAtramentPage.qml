pragma ComponentBehavior: Bound
import QtQuick
import Brulion

// EditorAtramentPage — a page's blocks drawn by Atrament (AppSettings.editorAtrament, Settings →
// Editor; docs/ATRAMENT.md "The block editor in Atrament (M2)", step 1 "Reading"). BlockEditor
// loads it by file name where Atrament is built (DeviceInfo.atrament) and shows it instead of its
// ListView's rows; the list stays, empty, as the holder of the keyboard (as for PageItemView).
// Text rows are Atrament's, drawn and edited (step 2: a click edits a block at the character under
// it, the editor's keys go to the controller); every other row (code, tables, math, pictures,
// queries, the properties…) is the editor's BlockDelegate placed over its place in the list, as are
// the page's header (the title, the first property's draft, the zoom's breadcrumb) and footer
// (docs/ATRAMENT.md "Rows Atrament does not draw yet").
AtramentView {
    id: root

    /// The editor as an Item (a file cannot give its own root type to a property in compiled code).
    property Item editorItem
    final property BlockEditor editor: editorItem as BlockEditor

    pageModel: editor && editor.controller ? editor.controller.blocks : null
    pageController: editor ? editor.controller : null
    caretColor: Theme.accent
    selectionColor: Theme.selection
    placeholderText: qsTr("Type / for commands")
    editLabel: qsTr("Block text")
    highlighterPalette: editor ? editor.highlighterPalette : ({})
    // Code blocks drawn and edited by Atrament (CodeBlockView's look), with its line numbers when
    // the device's setting or the note's `line-numbers` asks for them.
    drawsCode: true
    readonly property bool codeLineNumbers: editor && editor.controller && editor.controller.codeLineNumbers >= 0
                                            ? editor.controller.codeLineNumbers > 0 : AppSettings.codeLineNumbers
    codeLook: ({
        background: Theme.bgSunken,
        border: Theme.borderSubtle,
        label: Theme.fgFaint,
        radius: Theme.radius,
        fontSize: Theme.textSm,
        lineHeight: Theme.lineHeightPx(Theme.textSm, 1.5),
        labelSize: Theme.textXs,
        lineNumbers: root.codeLineNumbers
    })
    ruleColor: Theme.border
    // Calculations drawn and edited by Atrament (CalcBlockView's look).
    drawsCalc: true
    calcLook: ({
        background: Theme.bgSunken,
        frame: Theme.alpha(Theme.focusRing, 0.5),
        separator: Theme.borderSubtle,
        rule: Theme.borderStrong,
        label: Theme.fgFaint,
        muted: Theme.fgMuted,
        error: Theme.dangerText,
        radius: Theme.radius,
        labelSize: Theme.textXs,
        errorSize: Theme.textSm,
        uiFamily: Theme.fontUi,
        title: qsTr("Calculation")
    })
    // Charts, Mermaid diagrams and math formulas drawn and edited by Atrament (drawsDiagrams,
    // drawsMath: on), in ChartBlockView's, MermaidBlockView's and MathBlockView's look.
    diagramLook: ({
        panel: Theme.bgSunken,
        panelBorder: Theme.borderSubtle,
        editingBorder: Theme.alpha(Theme.focusRing, 0.5),
        label: Theme.fgFaint,
        text: Theme.fg,
        muted: Theme.fgMuted,
        border: Theme.border,
        accent: Theme.accent,
        danger: Theme.dangerText,
        dark: Theme.dark,
        radius: Theme.radius,
        framedPad: Theme.space2,
        codeSize: Theme.textSm,
        codeLineHeight: Theme.lineHeightPx(Theme.textSm, 1.5),
        labelSize: Theme.textXs,
        chartFontSize: Theme.textSm,
        mermaidFontSize: Theme.textSm + 1,
        family: Theme.fontUi,
        english: editor !== null && editor.controller !== null && editor.controller.locale === "en"
    })
    // Tables drawn and edited by Atrament (TableBlockView's look), their filter row too.
    drawsTables: true
    tableLook: ({
        background: Theme.bgElevated,
        header: Theme.bgSunken,
        border: Theme.border,
        borderStrong: Theme.borderStrong,
        borderSubtle: Theme.borderSubtle,
        focusRing: Theme.focusRing,
        formula: Theme.alpha(Theme.info, Theme.dark ? 0.07 : 0.06),
        error: Theme.dangerText,
        input: Theme.bgElevated2,
        hover: Theme.bgHover,
        fontFamily: Theme.fontUi,
        monoFamily: Theme.fontMono,
        fontSize: Theme.textBase,
        lineHeight: Theme.lineHeightPx(Theme.textBase, 1.4),
        rowHeight: Theme.touchUi ? 40 : 32,
        cellPadding: Theme.space3,
        radius: Theme.radius,
        buttonHeight: Theme.controlHeightSm,
        buttonTextSize: Theme.textSm,
        picked: Theme.alpha(Theme.accent, Theme.dark ? 0.26 : 0.16),
        accent: Theme.accent,
        muted: Theme.fgMuted,
        filterHeight: Theme.touchUi ? 48 : 36,
        fieldTextSize: Theme.textControl,
        statusTextSize: Theme.textXs
    })
    // The toasts of a table's cell selection (copied, cut, pasted cells; nothing to paste).
    onNoticeRequested: (text, level) => {
        if (root.editor)
            root.editor.notice(text, level, null)
    }
    // A database view's cell edited by Atrament: DatabaseView.report's toasts, another file's edit
    // with an Undo on the view's model.
    onDatabaseEdited: (row, answer) => {
        viewEdit.map = answer
        root.reportViewEdit(row, AppController.routeInt(viewEdit.map, "embed", -1))
    }
    /// The toast of a database view's edit (viewEdit.map: ViewResultModel's answer) — the view of
    /// block `row`, or of its `embed`-th embedded base.
    function reportViewEdit(row: int, embed: int): void {
        if (!root.editor)
            return
        if (viewEdit.map.ok === true) {
            if (viewEdit.map.undo === true)
                root.editor.notice(qsTranslate("DatabaseView", "Changed “%1”").arg("" + viewEdit.map.title), "success",
                                   root.editor.viewUndoAction(root.databaseModel(row, embed) as ViewResultModel))
            return
        }
        const error = "" + viewEdit.map.error
        if (error !== "" && error !== "undefined")
            root.editor.notice(error, "warning", null)
    }
    MapHolder { id: viewEdit }
    // A database view drawn by Atrament asks for a menu: DatabaseView's own (DatabaseMenus) over
    // the view's model, at the point Atrament gives.
    onDatabaseMenuRequested: (row, menu, args, x, y) => {
        viewMenus.row = row
        viewMenuArgs.map = args
        // (An embedded base's menus: its own model, by the embed's index.)
        viewMenus.embed = AppController.routeInt(viewMenuArgs.map, "embed", -1)
        viewMenus.results = root.databaseModel(row, viewMenus.embed) as ViewResultModel
        if (viewMenus.results === null)
            return
        viewMenus.language = viewMenus.results.language
        if (menu === "views")
            viewMenus.openViews(root, x, y)
        else if (menu === "columns")
            viewMenus.openColumns(root, x, y)
        else if (menu === "header")
            viewMenus.openHeader(viewMenuArgs.map.column, root, x, y)
        else if (menu === "choice")
            viewMenus.openChoice(viewMenuArgs.map.row, viewMenuArgs.map.column, viewMenuArgs.map.status === true, root, x, y)
    }
    MapHolder { id: viewMenuArgs }
    readonly property DatabaseMenus databaseMenus: viewMenus
    DatabaseMenus {
        id: viewMenus
        objectName: "atramentDatabaseMenus" // (the self-tests)
        property int row: -1
        property int embed: -1
        onChoiceChosen: (viewRow, column, value) => {
            if (viewMenus.results === null)
                return
            viewEdit.map = viewMenus.results.editCell(viewRow, column, value)
            root.reportViewEdit(viewMenus.row, viewMenus.embed)
        }
    }
    // A click on a cell edits it (Shift / Ctrl+click and the touch selection mode select blocks).
    onTableCellTapped: (row, tableRow, column, cursor, modifiers) => {
        if (!root.editor || root.editor.blockTappedWith(row, modifiers) || root.editor.readOnlyRefuses())
            return
        root.editTableCell(row, tableRow, column, cursor)
    }
    // A link of a cell (TableBlockView's): a date chip opens the date dialog, a reminder, recurrence or
    // priority chip edits the cell (its menu is the right button's), any other link opens.
    onTableLinkClicked: (row, tableRow, column, link, x, y) => {
        if (!root.editor || root.editor.openCellTokenDialog(row, tableRow, column, link))
            return
        if (Js.startsWith(link, "reminder:") || root.editor.editsOnClick(link))
            root.editTableCell(row, tableRow, column, -1)
        else
            root.editor.activateLink(row, link)
    }
    onTableCellMenuRequested: (row, tableRow, column, rowCount, columnCount, align, sceneX, sceneY) => {
        if (root.editor)
            root.editor.openCellBlockMenuAt(row, Qt.point(sceneX, sceneY), tableRow, column, rowCount, columnCount, align)
    }
    // A chip's or a link's own menu in a cell (a right-click, a finger held on it): a date,
    // reminder, recurrence or priority chip's (the cell's text changes), else the link's.
    onTableLinkMenuRequested: (row, tableRow, column, link, x, y) => {
        if (root.editor && !root.editor.openCellTokenMenu(row, tableRow, column, link, root, x, y))
            root.editor.openBlockLinkMenu(row, link, root, x, y)
    }
    // The table whose cell is edited here is the editor's editingTable (TableBlockView's): its
    // touch toolbar's cell tools, the block menu's "More", the current block.
    onTableEditingChanged: {
        if (root.editor)
            root.editor.setEditingTable(root.editedTable())
    }
    Component.onDestruction: {
        if (root.editor && root.editor.editingTable !== null && QmlCall.hasProperty(root.editor.editingTable, "cellHasKeys"))
            root.editor.setEditingTable(null)
    }
    // Pictures, files, embedded blocks and query results drawn by Atrament (docs/ATRAMENT.md M2
    // step 5; drawsPictures, drawsFiles, drawsTransclusions, drawsQueries: on), in EmbedView's,
    // TransclusionView's and QueryBlockView's look. Pictures get their hairline frame and, in a
    // dark theme, their light backing by the note's own option, else the device's setting.
    readonly property int notePictureFrames: editor && editor.controller ? editor.controller.pictureFrames : -1
    readonly property int notePictureBacking: editor && editor.controller ? editor.controller.pictureBacking : -1
    mediaLook: ({
        frame: Theme.borderSubtle,
        border: Theme.border,
        borderStrong: Theme.borderStrong,
        faint: Theme.fgFaint,
        linkMissing: Theme.linkMissing,
        danger: Theme.dangerText,
        backing: Theme.pictureBacking,
        chipBackground: Theme.chipBg("neutral"),
        chipText: Theme.chipFg("neutral"),
        embedFill: Theme.alpha(Theme.bgSunken, Theme.dark ? 0.55 : 0.7),
        queryBackground: Theme.bgElevated,
        hover: Theme.bgHover,
        focusRing: Theme.focusRing,
        radius: Theme.radius,
        radiusSm: Theme.radiusSm,
        spacing: Theme.space2,
        smallSize: Theme.textSm,
        tinySize: Theme.textXs,
        bodySize: Theme.textEditor,
        h1Size: Theme.textLg,
        h2Size: Theme.textMd,
        headerHeight: Theme.touchUi ? 36 : 28,
        indentStep: Theme.compact ? 16 : 20,
        taskBoxWidth: editor ? editor.taskBoxWidth : 24,
        queryItems: Theme.touchUi ? 20 : 50,
        frames: notePictureFrames >= 0 ? notePictureFrames > 0 : AppSettings.pictureFrames,
        lightBacking: Theme.dark && (notePictureBacking >= 0 ? notePictureBacking > 0 : AppSettings.lightPictureBacking),
        dark: Theme.dark,
        uiFamily: Theme.fontUi,
        // (The new look of the database views: pageview.h MediaLook.)
        newLook: Theme.newLook,
        accent: Theme.accentText,
        monoFamily: Theme.fontMono
    })
    // The new look's margin and Linie (BlockEditor's values: BlockPartMargin's, BlockPartBullet's,
    // BlockDelegate's guide lines; pageview.h MarginLook, OutlineLook).
    marginLook: ({
        shown: editor ? editor.marginShown : false,
        labels: editor ? editor.marginLabels : true,
        atEdge: Theme.compact,
        reminder: Theme.marginTickReminder,
        overdue: Theme.marginTickOverdue,
        agent: Theme.marginTickAgent,
        conflict: Theme.marginTickConflict,
        edit: Theme.marginTickEdit,
        reminderText: Theme.warningText,
        overdueText: Theme.dangerText,
        agentText: Theme.agent,
        conflictText: Theme.marginTickConflict,
        ground: Theme.bg,
        ruleGap: editor ? editor.marginGap : 38,
        ruleEdge: editor ? editor.marginEdge : 10,
        tickWidth: editor ? editor.marginTickWidth : 11,
        tickHeight: editor ? editor.marginTickHeight : 3,
        tickRadius: editor ? editor.marginTickRadius : 2,
        dotSize: editor ? editor.marginDotSize : 9,
        dotRing: editor ? editor.marginDotRing : 2,
        labelGap: editor ? editor.marginLabelGap : 5.5,
        labelSize: Theme.textXs,
        labelFamily: Theme.fontMono,
        target: Theme.touchUi ? Theme.touchTarget : 24,
        slide: editor ? editor.marginSlide : 4,
        duration: Theme.duration,
        lines: editor ? editor.outlineLines : false,
        line: Theme.fgFaint,
        todayLine: Theme.accent,
        lineWidth: editor ? editor.guideLineWidth : 3,
        ring: editor ? editor.linesRing : 9,
        ringStroke: editor ? editor.linesRingStroke : 2,
        station: editor ? editor.linesStation : 16
    })
    // A tick of the margin: what it marks opens (BlockEditor.openMarginTick); a finger held on it
    // names every state of its block, in a tooltip over it.
    onMarginTickActivated: (row, kind, link, named, x, y) => {
        if (!root.editor)
            return
        if (!named) {
            root.editor.openMarginTick(row, kind, link, root, x, y)
            return
        }
        tickTipAnchor.x = x
        tickTipAnchor.y = y
        tickTip.text = root.editor.marginNamesAt(row)
        tickTip.open()
    }
    Item {
        id: tickTipAnchor
        BToolTip { id: tickTip }
    }
    // The edited text's spell marks (and the drawn rows' with SpellCheck.wholePage), its Vim keys.
    spellCheck: SpellCheck
    spellColor: Theme.danger
    vimSession: editor ? editor.vimSession : null
    onSpellingMenuRequested: (row, edited, spelling, x, y) => {
        if (root.editor)
            root.editor.openAtramentSpellingMenu(row, edited, spelling, root, x, y)
    }
    // A right-click in the edited text: the editor's text menu acting on this field (Cut, Copy,
    // Paste, Highlight…, the AI, Select all; a misspelled word's corrections first).
    onTextMenuRequested: (row, spelling, x, y) => {
        if (root.editor)
            root.editor.openAtramentTextMenu(row, spelling, root, x, y)
    }
    /// The text menu's "Highlight…" and "Block…" once it has closed: the colours, or the block's
    /// menu, under the edited text's caret (BlockEditor.openAfterTextMenu's).
    function openMenuAtCaret(highlight: bool): void {
        if (!root.editor || root.editRow < 0)
            return
        const caret = root.editCaretRect
        const x = caret.x
        const bottom = caret.y + caret.height
        if (highlight)
            root.editor.openHighlightMenu(null, root, x, bottom)
        else
            root.editor.openBlockMenu(root.editRow, root, x, bottom)
    }
    // A link's or a chip's menu inside an embedded block or a query result (TransclusionView's,
    // QueryBlockView's): the token's menu in its own file, else the link's, whose "Open" follows
    // the link their way (onLinkMenuOpenRequested below).
    property int menuRow: -1
    /// A query result's item (−1: an embedded block's link).
    property int menuItem: -1
    property string menuPath: ""
    property int menuLine: -1
    property string menuRaw: ""
    function openPartLinkMenu(row: int, item: int, link: string, path: string, line: int, raw: string, x: real,
                              y: real): void {
        if (!root.editor || root.editor.openTokenMenuIn(path, line, raw, link, root, x, y))
            return
        root.menuRow = row
        root.menuItem = item
        root.menuPath = path
        root.menuLine = line
        root.menuRaw = raw
        root.editor.openLinkMenu(link, path, row, root, root, x, y)
    }
    onEmbeddedLinkMenuRequested: (row, link, path, line, raw, x, y) => root.openPartLinkMenu(row, -1, link, path, line, raw, x, y)
    onQueryLinkMenuRequested: (row, item, link, path, line, raw, x, y) => root.openPartLinkMenu(row, item, link, path, line, raw, x, y)
    // A reminder chip of the edited text: its dialog, or (a right-click, a finger held on it) its menu.
    onReminderChipActivated: (row, from, to, menu, x, y) => {
        if (!root.editor)
            return
        if (menu)
            root.editor.openReminderMenuAt(row, from, to, root, x, y)
        else
            root.editor.editReminderInText(row, from, to)
    }
    onVimKeyHandled: {
        if (root.editor)
            root.editor.afterVimKey()
    }
    /// The touch toolbar's highlight (BlockEditor.applyHighlight for the block edited here): the
    /// selection highlighted in `color` (a palette name; "" removes), one undo step, the
    /// highlighted text selected again.
    function applyHighlight(color: string): void {
        if (!root.editor || !root.editor.controller || root.editRow < 0)
            return
        root.commitComposition()
        const row = root.editRow
        highlighted.map = root.editor.controller.setHighlight(row, root.editSelectionStart, root.editSelectionEnd, color)
        if (!highlighted.changed()) {
            root.editor.highlightNotice(color, highlighted.refused())
            return
        }
        const from = highlighted.from()
        const to = highlighted.to()
        root.selectInEdited(row, from, to)
    }
    /// PageController.setHighlight's result.
    MapHolder {
        id: highlighted
        function changed(): bool { return highlighted.map.changed === true }
        function refused(): bool { return highlighted.map.refused === true }
        function from(): int { return highlighted.map.from }
        function to(): int { return highlighted.map.to }
    }
    bandColor: Theme.bgSelected
    ringColor: Theme.focusRing
    bandRadius: Theme.radiusSm
    calloutInfo: Theme.info
    calloutSuccess: Theme.success
    calloutWarning: Theme.warning
    calloutDanger: Theme.marginRed
    calloutQuote: Theme.fgFaint
    calloutFill: Theme.dark ? 0.12 : 0.10
    calloutRadius: Theme.radius
    fontSize: editor ? editor.fontSize : 16
    lineHeight: editor ? editor.lineHeight : 24
    indentStep: editor ? editor.indentStep : 26
    gutter: editor ? editor.gutter : 16
    bulletColumn: editor ? editor.bulletColumn : 20
    documentMode: editor ? editor.documentMode : false
    listIndent: editor ? editor.listIndent : 27
    contentX: editor ? editor.contentX : 0
    contentWidth: editor ? editor.contentWidth : 0
    arrowColumn: editor ? editor.arrowColumn : 16
    touchUi: Theme.touchUi
    // The notes' font for the text, the code font for code (as BlockEditor's).
    fontFamily: Theme.fontEditor
    codeFamily: Theme.fontMono
    textColor: Theme.fg
    mutedColor: Theme.fgMuted
    linkColor: Theme.link
    guideColor: Theme.guide
    backgroundColor: Theme.bg
    view: "page"
    onLinkActivated: (row, link) => {
        if (root.editor)
            root.editor.activateLink(row, link)
    }
    // A click on a link of a block's text (BlockText's): a date chip opens the date dialog, a recurrence or
    // a priority chip its menu at the chip, any other link opens.
    onLinkClicked: (row, link, x, y) => {
        if (!root.editor || root.editor.openDateDialogAt(row, link))
            return
        if (!root.editor.editsOnClick(link) || !root.editor.openDateMenu(row, link, root, x, y))
            root.editor.activateLink(row, link)
    }
    // A chip's or a link's own menu (a right-click, a finger held on it).
    onLinkMenuRequested: (row, link, x, y) => {
        if (root.editor && !root.editor.openDateMenu(row, link, root, x, y))
            root.editor.openBlockLinkMenu(row, link, root, x, y)
    }
    // The mouse pointer on a link of the page (a block's, a cell's, an embedded block's, a query
    // result's): its preview (LinkPreviews, docs/UI.md "Link previews"); "" when it left the link.
    onLinkHovered: (row, link, fromPath, x, y) => {
        const controller = root.editor ? root.editor.controller : null
        LinkPreviews.hover(root, link, fromPath, controller ? controller.host : null, x, y)
    }
    // A table cell's tooltip (its formula's error, its text cut short: TableBlockView's), over it.
    onToolTipRequested: (tip, tipX, tipY, tipWidth, tipHeight) => {
        cellTipAnchor.x = tipX
        cellTipAnchor.y = tipY
        cellTipAnchor.width = tipWidth
        cellTipAnchor.height = tipHeight
        cellTip.text = tip
    }
    Item {
        id: cellTipAnchor
        BToolTip {
            id: cellTip
            visible: text !== ""
        }
    }
    onTaskMenuRequested: (row, x, y) => {
        if (root.editor)
            root.editor.openTaskStatusMenu(row, root, x, y)
    }
    onTaskMenuAtCaretRequested: (row, x, y) => {
        if (!root.editor || !root.editor.canHaveTaskStatus(row))
            return
        root.editor.openTaskStatusMenu(row, root, x, y)
        if (root.editor.taskMenu)
            QmlCall.call(root.editor.taskMenu, "highlightStatus")
    }
    onTaskToggled: row => {
        if (root.editor && root.editor.controller)
            root.editor.controller.toggleTask(row)
    }
    // Editing (docs/ATRAMENT.md M2, step 2): what the QML editor decides around Atrament's field.
    onEditRequested: (row, cursor, modifiers) => {
        if (!root.editor || root.editor.blockTappedWith(row, modifiers))
            return
        root.editor.startEditing(row, cursor)
    }
    onEscapePressed: {
        if (root.editor)
            root.editor.stopEditing(true)
    }
    onUndoRequested: redo => {
        if (root.editor)
            root.editor.undoStep(redo)
    }
    onFollowLinkRequested: (row, cursor, newPane) => {
        if (root.editor)
            root.editor.followLinkAtCursor(row, cursor, newPane && !Theme.narrow)
    }
    // The editor's suggestions (links, tags, slash commands, dates) follow the field's text and
    // caret; their keys come back while the list is open.
    suggestionsOpen: editor ? editor.suggestionsOpen : false
    onEditStateChanged: {
        if (!root.editor || root.editRow < 0)
            return
        // (Code, a calculation, a diagram's or a formula's source: no suggestions, as their QML views.)
        if (root.editProse)
            root.editor.updateCompletionAt(root, root.editRow, root.editText, root.editCursor, root.editCaretRect)
        else
            root.editor.closeSuggestions()
        // A journal day (autoHeight) does not scroll: the journal list keeps the caret in view.
        if (root.editor.autoHeight && root.activeFocus)
            root.editor.ensureVisible(root, root.editCaretRect)
    }
    // A journal day is as tall as its blocks (BlockEditor.atramentContentHeight, ContentJournalDay).
    onContentHeightChanged: {
        if (root.editor)
            root.editor.atramentContentHeight = root.contentHeight
    }
    onBulletClicked: row => {
        if (root.editor && root.editor.controller && !root.editor.blockTapped(row))
            root.editor.controller.zoomInto(row)
    }
    onDragSelectRequested: (anchor, focus) => {
        if (!root.editor || !root.editor.controller)
            return
        root.editor.leaveEditingForSelection()
        root.editor.controller.selectRange(anchor, focus)
    }
    // (A block Atrament draws: its release clicks nothing, the next tap is one — no flag to eat it.)
    onRowLongPressed: row => {
        if (root.editor)
            root.editor.longPressBlock(row)
    }
    onBlockMenuRequested: (row, sceneX, sceneY) => {
        if (root.editor)
            root.editor.openBlockMenuAt(row, Qt.point(sceneX, sceneY))
    }
    onSelectionExtendRequested: (row, step) => {
        if (root.editor)
            root.editor.extendBlocksFrom(row, step)
    }
    onSelectAllBlocksRequested: {
        if (root.editor)
            root.editor.selectAllBlocks()
    }
    onEditingStarted: {
        if (root.editor && !root.editor.findKeepsKeyboard && !root.activeFocus)
            root.forceActiveFocus()
        root.selectFindMatch()
    }
    // The find bar: its matches tinted, its current match selected in the edited block.
    readonly property NoteFind find: editor ? editor.find : null
    findQuery: find ? find.appliedQuery : ""
    findMatchCase: find ? find.matchCase : false
    findMatchDiacritics: find ? find.matchDiacritics : false
    findWholeWord: find ? find.wholeWord : false
    findColor: editor ? editor.findHitColor : "transparent"
    function selectFindMatch(): void {
        if (root.editor && root.editor.findSelectionRow >= 0
                && root.selectInEdited(root.editor.findSelectionRow, root.editor.findSelectionFrom,
                                       root.editor.findSelectionTo))
            root.editor.clearFindSelection()
    }
    Connections {
        target: root.editor
        function onFindSelectionChanged() { root.selectFindMatch() }
        function onLinkMenuOpenRequested(requester: Item, link: string, newPane: bool) {
            if (requester !== root || !root.editor || !root.editor.controller)
                return
            if (root.menuItem >= 0) {
                queryAnswer.map = root.activateQueryLink(root.menuRow, root.menuItem, link, newPane)
                root.followQueryAnswer()
            } else if (newPane) {
                root.editor.controller.activateLink(root.menuRow, link, true)
            } else {
                root.activateEmbedded(root.menuRow, link, root.menuPath, root.menuLine, root.menuRaw)
            }
        }
    }
    // ---- Pictures, files, embedded blocks, queries (what EmbedView, TransclusionView and
    // QueryBlockView open)
    MapHolder { id: embedInfo }
    MapHolder { id: queryAnswer }
    MapHolder { id: locationAnswer }
    /// A click on a picture, a PDF or a file (EmbedView's clicked / drawingClicked / pdfClicked / webOpen).
    function openEmbed(row: int, embed: var): void {
        embedInfo.map = embed
        const web = embedInfo.map.web === true
        const drawing = embedInfo.map.drawing === true
        const pdf = embedInfo.map.pdf === true
        const path = "" + (embedInfo.map.path || "")
        const target = "" + (embedInfo.map.target || "")
        const page = embedInfo.map.page || 1
        if (!root.editor || !root.editor.controller)
            return
        if (web)
            root.editor.openWebPictureViewer(row, embedInfo.map)
        else if (drawing)
            root.editor.controller.openDrawing(path)
        else if (pdf)
            root.editor.controller.openPdf(row, path, page)
        else
            root.editor.controller.activateLink(row, "page:" + Js.encodeURIComponent(target), false)
    }
    onEmbedClicked: (row, embed) => root.openEmbed(row, embed)
    // A picture from the internet not shown yet: EmbedView's "Show" / "Try again", "Save to notebook".
    onWebPictureRequested: (row, url, save) => {
        if (!root.editor || !root.editor.controller)
            return
        if (save)
            root.editor.downloadWebPictures(url)
        else
            root.editor.controller.showWebPicture(url)
    }
    // A picture from the internet: its menu (WebPictureMenu) at the pointer.
    onEmbedMenuRequested: (row, embed, x, y) => {
        embedInfo.map = embed
        const target = "" + (embedInfo.map.target || "")
        const host = "" + (embedInfo.map.host || "")
        if (root.editor)
            root.editor.openWebPictureMenu(row, target, host, root, x, y)
    }
    // ---- Sounds and videos drawn by Atrament (MediaEmbedTile's card over MediaPlayback): its
    // "More" (MediaEmbedMenu), a video's "Full screen" (MediaFullscreen), "Open in another app".
    MapHolder { id: mediaInfo }
    property string mediaPath
    property string mediaTarget
    property int mediaRow: -1
    property real mediaStart: -1
    property real mediaEnd: -1
    /// The embed's fields into plain values (the menu's and the full screen's).
    function takeMedia(row: int, embed: var): void {
        mediaInfo.map = embed
        root.mediaRow = row
        root.mediaPath = "" + AppController.routeText(mediaInfo.map, "path")
        root.mediaTarget = "" + AppController.routeText(mediaInfo.map, "target")
        root.mediaStart = 0 + AppController.routeInt(mediaInfo.map, "start", -1)
        root.mediaEnd = 0 + AppController.routeInt(mediaInfo.map, "end", -1)
    }
    onMediaMenuRequested: (row, embed, x, y) => {
        root.takeMedia(row, embed)
        mediaMenuLoader.active = true
        const menu = mediaMenuLoader.item as MediaEmbedMenu
        if (menu)
            menu.popup(root, x, y)
    }
    onMediaFullscreenRequested: (row, embed) => {
        root.takeMedia(row, embed)
        mediaFullscreenLoader.active = true
    }
    onOpenElsewhereRequested: (path) => Workspace.openInOtherApp(path)
    // A cell of a database view's table drawn by Atrament clicked: the table is its QueryBlockView's
    // now, which edits the cell at once.
    onDatabaseCellRequested: (row, viewRow, column) => root.editViewCell(row, viewRow, column)
    function editViewCell(row: int, viewRow: int, column: int): void {
        const delegate = root.rowItem(row) as BlockDelegate
        if (viewRow >= 0 && delegate !== null && delegate.contentItem !== null)
            QmlCall.call2(delegate.contentItem, "editViewCell", viewRow, column)
    }
    Loader {
        id: mediaMenuLoader
        active: false
        sourceComponent: MediaEmbedMenu {
            path: root.mediaPath
            target: root.mediaTarget
            onTranscribeRequested: {
                if (root.editor)
                    root.editor.transcribeRecording(root.mediaRow, root.mediaPath, root.mediaTarget)
            }
            onCopyRequested: (text) => {
                if (root.editor)
                    root.editor.copyPlainText(text)
            }
        }
    }
    Loader {
        id: mediaFullscreenLoader
        active: false
        sourceComponent: MediaFullscreen {
            path: root.mediaPath
            source: Workspace.assetUrl(root.mediaPath)
            startMs: root.mediaStart
            endMs: root.mediaEnd
            host: root
            onClosed: mediaFullscreenLoader.active = false
        }
        onLoaded: (mediaFullscreenLoader.item as MediaFullscreen).open()
    }
    /// A link of an embedded block's text (TransclusionView's tap and activate()): a date chip's
    /// dialog; a 🔁 or priority chip edits the block with the embed; tasks and reminders belong to
    /// the source block (its place opens); any other link opens.
    function activateEmbedded(row: int, link: string, path: string, line: int, raw: string): void {
        if (!root.editor || !root.editor.controller)
            return
        if (root.editor.openTokenDialogIn(path, line, raw, link))
            return
        if (root.editor.editsOnClick(link)) {
            root.editor.startEditing(row, -1)
            return
        }
        if (Js.startsWith(link, "task:") || Js.startsWith(link, "reminder:")) {
            if (path !== "") {
                locationAnswer.map = root.editor.controller.openLocation(path, line, false)
                if (locationAnswer.map.action === "scrollTo")
                    root.editor.revealRow(locationAnswer.map.row)
            }
            return
        }
        root.editor.activateLink(row, link)
    }
    onEmbeddedLinkActivated: (row, link, path, line, raw) => root.activateEmbedded(row, link, path, line, raw)
    /// What a query's results answered (QueryBlockView.followAnswer).
    function followQueryAnswer(): void {
        if (!root.editor)
            return
        if (queryAnswer.map.action === "scrollTo")
            root.editor.revealRow(queryAnswer.map.row)
        else if (queryAnswer.map.action === "notFound")
            root.editor.noticeNotFound(queryAnswer.map)
    }
    // A link of a query result: a date chip's dialog on its token, else the results follow it.
    onQueryLinkActivated: (row, item, link, path, line, raw) => {
        if (!root.editor || root.editor.openTokenDialogIn(path, line, raw, link))
            return
        queryAnswer.map = root.activateQueryLink(row, item, link)
        root.followQueryAnswer()
    }
    onQueryAnswered: (row, answer) => {
        queryAnswer.map = answer
        root.followQueryAnswer()
    }
    onSuggestionKeyPressed: key => {
        if (root.editor)
            root.editor.suggestionKey(key)
    }
    // ---- The block selection (docs/ATRAMENT.md M2 steps 3 and 4): its keys are the page's (it keeps
    // the keyboard; the editor's own parts through BlockEditor.atramentSelectionCommand), the touch
    // selection mode's grips and its "One by one", the toolbar a drag scrolls above.
    selectionGrips: editor ? editor.selectionGrips : false
    selectionPicking: editor ? editor.pickMode : false
    // (While the toolbar of typing is docked the page ends above it already: BlockEditor's loader.)
    dragBottomInset: editor && editor.toolbarVisible && !(editor.typingToolbar && editor.dockHost === editor)
                     ? editor.toolbarHeight : 0
    onSelectionCommand: (command, row) => {
        if (!root.editor || !root.editor.controller)
            return
        // Enter on a selected table: its first cell edited (a table drawn here; else its delegate
        // takes the keys).
        if (command === "edit" && root.editor.controller.blocks.viewAt(row) === "table") {
            root.editor.selectionMode = false
            if (!root.editFirstTableCell(row)) {
                const item = root.rowItem(row) as BlockDelegate
                if (item)
                    item.focusContent()
            }
            root.acceptSelectionCommand()
            return
        }
        if (root.editor.atramentSelectionCommand(command, row))
            root.acceptSelectionCommand()
    }
    // The selection's keys win over application-wide shortcuts while the page has the keyboard.
    Keys.onShortcutOverride: (event) => {
        const key = event.key
        const modifiers = event.modifiers
        // A table cell edited here: Alt+arrows move its row or column (TableBlockView's field),
        // they are not the app's Back and Forward.
        if (root.editTableRow >= 0 && (modifiers & Qt.AltModifier) && !(modifiers & Qt.ControlModifier)
                && (key === Qt.Key_Left || key === Qt.Key_Right || key === Qt.Key_Up || key === Qt.Key_Down)) {
            event.accepted = true
            return
        }
        // (A table's cell selection: its Ctrl keys too.)
        if (!root.editor || !root.editor.controller || root.editor.controller.editingRow >= 0
                || (root.editor.controller.selectedRow < 0 && !root.cellsSelected) || !(modifiers & Qt.ControlModifier))
            return
        switch (key) {
        case Qt.Key_A: case Qt.Key_C: case Qt.Key_X: case Qt.Key_V: case Qt.Key_Z: case Qt.Key_Y:
        case Qt.Key_Return: case Qt.Key_Enter:
            event.accepted = true
        }
    }
    activeFocusOnTab: true
    Accessible.name: qsTr("Page")

    // ---- The rows Atrament does not draw yet, the header and the footer (QML items over the list)
    delegate: Component {
        BlockDelegate {
            editorItem: root.editor
        }
    }
    header: Column {
        width: root.width
        Loader {
            width: parent.width
            active: root.editor !== null && root.editor.header !== null
            sourceComponent: root.editor ? root.editor.header : null
        }
        // The first property of a page that shows none (BlockEditor.addProperty()): only the add row.
        Loader {
            objectName: "propertyDraft"
            x: root.editor ? root.editor.contentX : 0
            width: root.editor ? root.editor.contentWidth : 0
            active: root.editor !== null && root.editor.propertyDraft && root.editor.controller !== null
            visible: active
            sourceComponent: Rectangle {
                implicitHeight: draftPanel.implicitHeight + 2 * Theme.space1
                radius: Theme.radius
                color: Theme.bgSunken
                border.width: 1
                border.color: Theme.borderSubtle
                // (PropertiesPanel, loaded from its file: docs/PERFORMANCE.md "QML files loaded when
                // first used".)
                Loader {
                    id: draftPanel
                    x: Theme.space1
                    y: Theme.space1
                    width: parent.width - 2 * Theme.space1
                    Component.onCompleted: {
                        root.editor._popupValues = { editorItem: root.editor, controller: root.editor.controller,
                            draft: true }
                        draftPanel.setSource(root.editor._propertiesSource, root.editor._popupValues)
                    }
                }
            }
        }
        Loader {
            x: root.editor ? root.editor.contentX : 0
            width: root.editor ? root.editor.contentWidth : 0
            active: root.editor !== null && root.editor.controller !== null && root.editor.controller.zoomBlock >= 0
            // An inactive Loader keeps the implicit height of the item it had: hidden, the Column
            // leaves no room for it after zooming out.
            visible: active
            sourceComponent: ZoomBreadcrumb {
                controller: root.editor.controller
            }
        }
    }
    // The room under the last block: a tap there appends an empty block and edits it.
    footer: Item {
        width: root.width
        height: root.editor ? root.editor.bottomSpace : 0
        TapHandler {
            onTapped: {
                // (Reading mode: a tap under the blocks, often the end of a scroll, does nothing.)
                if (!root.editor || !root.editor.controller || root.editor.selectionMode || root.editor.readOnly)
                    return
                const row = root.editor.controller.appendEmptyBlock()
                root.editor.startEditing(row, -1)
            }
        }
        HoverHandler {
            cursorShape: root.editor && root.editor.readOnly ? Qt.ArrowCursor : Qt.IBeamCursor
        }
    }
}
