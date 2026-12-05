pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Brulion

// PageView — route "page" ({path, line?, blockId?, heading?, source?, open?, search?}; search with a
// line: the words found marked, showSearchHit(); open "edit": the caret
// at the end, startWritingAtEnd(); "rename": the title being named, Enter goes on into the body): one
// note in the
// block editor (docs/UI.md "The block editor"), with
//   * the page header (qml/content/ContentPageHeader.qml): folder breadcrumb, the title edited in
//     place (renaming rewrites links and the tags that name the page everywhere — a confirmation
//     says how many when other notes link here or carry such a tag), a strip for the tag that
//     names the page (tag overview, its tasks, sub-tags), favourite star, page menu (Version history, Copy link, Export page…,
//     QR code… — QrCodeDialog through the editor, docs/UI.md "QR code" —,
//     Open in side panel, Markdown source, Move to trash), previous / next day for daily notes and the
//     page's properties (aliases, tags, frontmatter values) as chips;
//   * the blocks (route line / blockId / heading scroll there, select the block and flash it —
//     a heading by PageController.rowOfHeading, Obsidian heading paths too; a block or heading
//     that is not there is said, the page stays at its top; the zoom breadcrumb is the editor's),
//     fold state kept per device (Workspace.foldState);
//   * the references below the blocks (ContentBacklinks: linked references — links and tags
//     naming the page — grouped by page, unlinked mentions with "Link"), scrolling with the
//     page; a page opened from a #tag or a [[link]] before it exists lists them too;
//   * the side panel's context (ContentSidePanel: Links / Outline / Calendar);
//   * a picture attachment (assets/photo.png) as a picture (ContentPictureView: fitted into the
//     view, a click — or the size button — its own pixels, the notes that embed it below; the
//     bar's "Show as text" / "Show picture" and Ctrl+E switch to the file read as text and
//     back — read-only, for text-like assets: a picture's bytes never reach the editor, where a
//     typed character would have been saved over them; the side panel lists its references);
//   * a PDF (assets/lecture.pdf) in the PDF viewer (ContentPdfView, docs/UI.md "PDF viewer": its
//     pages, zoom, the page jump, search, "Open in another app", "Draw on this page";
//     route.pdfPage, route.from / fromLine — where it was opened from —, its own route.open values),
//     never loaded into the editor; a sound or a video (MP3, M4A, MP4…) in the player view
//     (ContentMediaView, docs/UI.md "Audio and video": route.mediaStart / mediaEnd from a link's
//     `#t=`); any other attachment that is no note (DOCX, ZIP…) read-only as text
//     (ContentPictureView's `textOnly`): no file's bytes reach the block editor.
// Kept from the first version (and checked by the shell's self-test, objectNames "pageController"
// and "pageEditor"): the route's path is applied one event-loop turn late and
// Workspace.pathRenamed goes to followRename(), so a rename never saves unsaved edits under the
// old name; a page that does not exist yet (a link to a missing page) opens with an empty block
// to type into (a day without a note: the journal template) — except for a page opened from a #tag
// on a touch screen (route.fromTag: the keyboard would cover the tagged blocks listed below; the
// header's "Start writing" or a tap under it starts it) — and the editor creates the file with its
// first change; settings (text width, "open pages as source", Ctrl+E); merged external changes are
// told with a toast.
// The note mode (docs/UI.md "Note modes"): the header's toggle, the page menu's "Switch to
// document / outline" and the palette's "Toggle note mode" (uiAction "toggleNoteMode")
// switch it (PageController.toggleMode writes the `brulion:` key); a change of the notebook's
// default modes re-resolves pages that have no key. "Add property" (the page menu, Ctrl+;, the
// palette's uiAction "addProperty") opens the properties panel's add row (BlockEditor.addProperty);
// whether the panel is open is a device setting (AppSettings.propertiesExpanded). The palette's "Copy link to page / …
// block reference / … link to block / … link to heading" (uiAction "copyLink:<kind>") copy
// through the editor (BlockEditor.copyCurrentLink); the documentation notebook writes no block ids
// (PageController.allowNewBlockIds).
// route.open (screenshots, smoke tests): "rename" (the title field), "export" (the export
// dialog), "menu" (the page menu), "unlinked" (the unlinked mentions, scrolled to), "links" |
// "outline" | "calendar" (the side panel on that tab). route.source opens in source mode.
// A picture takes "links" | "outline" | "calendar" and "text" (its text view).
// Ctrl+F, the page menu's "Find and replace…" and the palette's command open the find bar (FindBar,
// NoteFind; Ctrl+H with its replace row; route.open "find"; docs/UI.md "Find and replace"): in the
// main pane only, and a PDF has its own search. These keys — and Ctrl+E, Ctrl+; — are the
// commands' shortcuts as ShortcutMap has them (custom ones too).
// The word count (docs/UI.md "Statistics and focus mode"): the page's and the selection's words,
// characters and reading time in the corner (pageStatsFooter: wide windows, AppSettings.wordCountShown)
// and at the top of the page menu, counted after a pause (PageController.pageStats / selectionStats);
// typewriter scrolling (AppSettings.typewriterScrolling) keeps the caret's line in the middle.
//
// Contract with the shell (qml/shell/ShellRouteView.qml): `route`, `inSidePanel`, `paneActive`
// (false: the other pane of a split view — the window's shortcuts and the palette's actions are
// the focused pane's); offers `title` (daily notes by their date), `sidePanel`, `editing`,
// `toolbarDocked`, `endEditing()`, `canStepBack` / `stepBack()` (Back zooms out a zoomed block
// first), `sourceMode` and `viewState()` / `restoreViewState()` (where
// the blocks were scrolled: the tab keeps it while another tab is shown, docs/UI.md "Tabs, split
// view and windows"). `--editor-script <state>` drives the
// editor for screenshots through qml/dev/PageScript.qml.
FocusScope {
    id: root

    property var route: ({})
    /// Shown in the side panel: the window's Ctrl+E and "Markdown source" act on the main view.
    property bool inSidePanel: false
    /// In the focused pane of the window (false: the other pane of a split view; its shortcuts
    /// and the palette's actions are the focused pane's).
    property bool paneActive: true
    /// The window's shortcuts and the shell's actions are this view's.
    readonly property bool commandTarget: root.visible && !root.inSidePanel && root.paneActive

    /// Where the blocks are scrolled: { row (the first one in view), offset (px above it) } —
    /// {} for a picture, a PDF, source mode or a page not loaded.
    function viewState(): var {
        const list = editor.listView
        if (!page.loaded || page.path === "" || !editor.visible || page.sourceMode || !list)
            return {}
        const row = editor.rowAt(list.width / 2, list.contentY + 1)
        const item = row >= 0 ? root.editorItemAt(row) : null
        if (!item) {
            // (`if`, not `cond ? {…} : {}`: that compiles to undefined — docs/UI.md "Compiled QML".)
            if (list.contentY > list.originY + 1)
                return { top: list.contentY - list.originY }
            return {}
        }
        return { row: row, offset: Math.round(list.contentY - item.y) }
    }
    /// The editor list's item of `row` (null: not created).
    function editorItemAt(row: int): Item {
        return editor.listView.itemAtIndex(row)
    }
    /// Scroll back to what viewState() gave, once this route's page is loaded (instead of the
    /// route's own target: switching back to a tab does not flash its block again).
    MapHolder { id: stateInfo }
    function restoreViewState(state: var): void {
        stateInfo.map = state
        const hasRow = stateInfo.map.row !== undefined
        const hasTop = stateInfo.map.top !== undefined
        pending.active = hasRow || hasTop
        pending.hasRow = hasRow
        pending.row = hasRow ? stateInfo.map.row : -1
        pending.offset = stateInfo.map.offset !== undefined ? stateInfo.map.offset : 0
        pending.top = hasTop ? stateInfo.map.top : 0
        pending.path = root.routePath
        if (pending.active)
            root._revealed = root.revealKey(root.routePath)
        applyStateLater.restart()
    }
    // The view state to restore ({ row, offset } or { top }) once this path is loaded, and the one
    // being applied (two event-loop turns later).
    QtObject {
        id: pending
        property bool active: false
        property bool hasRow: false
        property int row: -1
        property int offset: 0
        property real top: 0
        property string path
    }
    QtObject {
        id: applying
        property bool hasRow: false
        property int row: -1
        property int offset: 0
        property real top: 0
    }
    function applyViewState(): void {
        if (!pending.active || !page.loaded || page.loading || page.path !== pending.path)
            return
        pending.active = false
        applying.hasRow = pending.hasRow
        applying.row = pending.row
        applying.offset = pending.offset
        applying.top = pending.top
        // After the editor's own scroll to the top once a page has loaded (BlockEditor).
        applyStateFirst.restart()
    }
    function scrollToAppliedState(): void {
        const list = editor.listView
        editor.markUserMoved()
        if (applying.hasRow && applying.row >= 0 && applying.row < list.count) {
            list.positionViewAtIndex(applying.row, ListView.Beginning)
            list.forceLayout()
            const item = root.editorItemAt(applying.row)
            if (item)
                list.contentY = Math.max(list.originY, item.y + applying.offset)
        } else if (!applying.hasRow) {
            list.contentY = list.originY + applying.top
        }
    }
    // Deferred calls (instead of Qt.callLater and the editor's later()).
    Later {
        id: applyStateLater
        onTriggered: root.applyViewState()
    }
    Later {
        id: applyStateFirst
        onTriggered: applyStateSecond.restart()
    }
    Later {
        id: applyStateSecond
        onTriggered: root.scrollToAppliedState()
    }
    Later {
        id: routeLater
        onTriggered: {
            root._routeQueued = false
            root.applyRoute()
        }
    }
    /// What route.open asks for, done one turn later (openRequested()).
    Later {
        id: openLater
        property string action
        onTriggered: {
            switch (action) {
            case "rename":
                if (root.pageHeader)
                    root.pageHeader.startTitleEdit()
                break
            case "find":
                root.openFind(false)
                break
            case "export":
                root.openExport(false)
                break
            default: // a side panel section: a panel made now unfolds it, one shown already too
                AppSettings.setValue("ui/sidePanel/tab", action)
                AppController.sidePanelVisible = true
                root.sidePanelRequested(action)
                break
            }
        }
    }
    /// The route's target ("" when it names none) for `path`: revealTarget() goes there once.
    function revealKey(path: string): string {
        return path + "\n" + AppController.routeText(route, "blockId") + "\n"
                + (Js.hasKey(route, "line") ? AppController.routeText(route, "line") : "-") + "\n"
                + AppController.routeText(route, "heading")
    }

    /// The page's day ("YYYY-MM-DD") when it is a daily note, else "".
    readonly property string journalDate: page.path !== "" ? Workspace.journalDate(page.path) : ""
    /// The page's week or month when it is a weekly or monthly note (Workspace.periodicNoteOf:
    /// { period, start, end, label, template, … }), else {}. (Read again as the names change:
    /// another file name format, the note or its template created or deleted.)
    readonly property var periodic: page.path !== "" && journalDate === "" && Workspace.namesRevision >= 0
                                    ? Workspace.periodicNoteOf(page.path) : ({})
    /// Top bar title: daily notes by their date, weekly and monthly notes by their period; other
    /// pages use the shell's default (file name).
    readonly property string title: journalDate !== "" ? DatesHelper.formatLong(journalDate) : AppController.routeText(periodic, "label")
    /// A block (or the source) is being edited, or a picture, a PDF or another file fills the view.
    readonly property bool editing: page.editingRow >= 0 || page.sourceMode || !root.noteRoute
    /// The editor's touch toolbar is docked at the bottom (on the keyboard, or on the phone's
    /// bottom navigation once the keyboard went).
    readonly property bool toolbarDocked: editor.toolbarVisible
    /// The shell's quick capture from the bottom navigation: the editing the docked toolbar is for
    /// ends first, as when the page is left.
    function endEditing(): void {
        editor.endTouchEditing()
    }
    /// Back's own step before the history (the shell's Back key): a block zoomed into zooms out
    /// one level (BlockEditor.stepBack()).
    readonly property bool canStepBack: editor.visible && editor.canStepBack
    function stepBack(): void {
        editor.stepBack()
    }
    /// The page is shown as Markdown source (the shell turns the palette's block commands off).
    readonly property bool sourceMode: page.sourceMode && root.noteRoute
    /// The note's mode, "document" | "outline" (the top bar's menu shows it); "" while loading and
    /// for a picture, a PDF or another file.
    readonly property string noteMode: !page.loaded || !root.noteRoute ? ""
                                       : page.documentMode ? "document" : "outline"
    readonly property Component sidePanel: inSidePanel ? null : sidePanelComponent
    /// The shell's status bar (wide windows): the word count — the selection's while there is
    /// one — and the edited block; "" while there is none (docs/UI.md "Status bar").
    readonly property string statusText: !root.statsFooterShown ? ""
                                         : root.selectionCounted
                                           ? qsTr("Selection: %1").arg(root.statsSummary(selectionStatsInfo, false))
                                           : root.statsSummary(pageStatsInfo, false)
    /// Vim's mode, the command typed or the command line while the editor has the keys (the
    /// status bar's left part; docs/UI.md "Vim mode").
    readonly property string statusVim: editor.vimSession.enabled && root.noteRoute
                                        && (editor.activeFocus || editor.vimSession.commandLine !== "")
                                        ? editor.vimSession.status : ""
    readonly property string statusPosition: page.loaded && !page.sourceMode && page.editingRow >= 0
                                             ? qsTr("Block %1 of %2").arg(page.editingRow + 1).arg(page.blocks.count) : ""
    /// The tab this page's context panel showed last in the side panel ("": never shown).
    property string sidePanelTab: ""
    /// route.open asked for a section of the side panel ("links", "outline", "calendar").
    signal sidePanelRequested(string section)
    /// The side panel shows this page's linked references and unlinked mentions (wide windows,
    /// the panel's rule in AppShell; no page pinned there; its Links tab): the section under
    /// the blocks is not drawn a second time. Closing the panel, pinning a page there or another
    /// tab brings it back at once.
    readonly property bool refsInSidePanel: !root.inSidePanel && !Theme.narrow && AppController.sidePanelVisible
                                            && !Js.hasKey(AppController.sidePanelRoute, "view")
                                            && root.sidePanelTab === "links"
    readonly property alias controller: page
    readonly property alias editor: editor

    readonly property string routePath: AppController.routeText(route, "path")
    /// A drawing of Obsidian's Excalidraw plugin (`Szkic.excalidraw.md`, a note whose frontmatter
    /// has `excalidraw-plugin`) or a `.excalidraw` scene: shown as its drawing, never in the block
    /// editor (its Markdown is the plugin's; "Edit drawing" opens the drawing editor).
    readonly property bool drawingPage: Js.test(root.routePath, "\\.(md|excalidraw)$", "i") && Workspace.isDrawing(root.routePath)
    /// A picture attachment opens as a picture (its bytes are not a note, the editor never loads
    /// them), a drawing page as its drawing; the file read as text, read-only, when asked for
    /// ("Show as text", Ctrl+E).
    readonly property bool pictureRoute: Workspace.isPicture(root.routePath) || root.drawingPage
    property bool pictureAsText: false
    /// A PDF opens in the PDF viewer (its bytes never reach the editor).
    readonly property bool pdfRoute: root.routePath !== "" && Workspace.isPdf(root.routePath)
    /// An Obsidian base (`.base`, docs/SYNTAX.md §10 "Obsidian Bases"): its views (ContentBaseView);
    /// "Show as text" (Ctrl+E) shows its YAML, read-only.
    readonly property bool baseRoute: root.routePath !== "" && Js.test(root.routePath, "\\.base$", "i")
    /// A sound or a video opens in the player view (ContentMediaView; its bytes never reach the
    /// editor).
    readonly property bool mediaRoute: root.routePath !== "" && Workspace.isMedia(root.routePath)
    /// An encrypted page (`.mdenc`, Obsidian's Meld Encrypt; docs/UI.md "Encrypted notes"): its lock
    /// (ContentEncryptedPage) until it is unlocked, then its Markdown in the block editor through
    /// encryptedHost — never its file's JSON.
    readonly property bool encryptedRoute: root.routePath !== "" && Workspace.encryption.isEncryptedPath(root.routePath)
    /// The encrypted page is unlocked (Workspace.encryption keeps its key; refreshEncrypted()).
    property bool encryptedUnlocked: false
    /// "Encrypt page" / "Decrypt permanently" runs: the editor is unloaded meanwhile.
    property bool converting: false
    /// Any other file that is no note (DOCX, ZIP…): read-only as text — a typed character
    /// would have been saved over its bytes.
    readonly property bool fileRoute: root.routePath !== "" && !root.pictureRoute && !root.pdfRoute && !root.mediaRoute
                                      && !root.encryptedRoute && (!root.baseRoute || root.pictureAsText)
                                      && !Js.test(root.routePath, "\\.(md|markdown)$", "i")
    /// A note (Markdown) in the block editor: not a picture, a PDF, a sound or video, a base or another
    /// file; an encrypted page once unlocked.
    readonly property bool noteRoute: !root.pictureRoute && !root.pdfRoute && !root.mediaRoute && !root.fileRoute
                                      && !root.baseRoute && (!root.encryptedRoute || root.encryptedUnlocked)
                                      && !root.converting
    /// The view swipes sideways from the left edge itself: a PDF zoomed past the view's width pans
    /// (the drawer's edge strip yields to it, ShellRouteView.viewEdgeSwipe).
    readonly property bool edgeSwipe: root.pdfRoute && pdfLoader.item !== null && pdfPanned.flag
    QmlValue {
        id: pdfPanned
        object: pdfLoader.item
        name: "pannedSideways"
    }
    property string _revealed: ""
    property string _opened: ""
    property bool _openedMissing: false
    /// Fold state is stored for this path once it was restored after loading.
    property string _foldsFor: ""
    /// The first block repeats the title as "# Title" (after the properties): no second title.
    property bool startsWithTitle: false
    /// The header in the editor (created by the editor's list; null until then).
    property ContentPageHeader pageHeader: null
    /// Space between the last block and the references (a tap there adds a block).
    readonly property int refsGap: Theme.space12

    focus: true

    MapHolder { id: firstBlock }
    function updateStartsWithTitle(): void {
        // The first block after the properties: { view, headingLevel, plainText, … }.
        let first = -1
        for (let i = 0; i < page.blocks.count && first < 0; ++i) {
            if (AppController.routeText(page.blocks.get(i), "view") !== "frontmatter")
                first = i
        }
        if (first < 0) {
            startsWithTitle = false
            return
        }
        firstBlock.map = page.blocks.get(first)
        const plain = "" + Js.trim("" + firstBlock.map.plainText)
        const title = "" + Js.trim(page.title)
        startsWithTitle = firstBlock.map.view === "heading" && firstBlock.map.headingLevel === 1
                          && ("" + TextHelper.fold(plain)) === ("" + TextHelper.fold(title))
    }

    // One event-loop turn late: on a rename the shell rewrites its routes before
    // Workspace.pathRenamed reaches followRename() below; setting the new path first would save
    // unsaved edits under the old name and bring that page back as a duplicate.
    // (Once per turn of the event loop; not after the view went away — the shell switching to
    // another view updates the route first.)
    onRouteChanged: {
        if (_routeQueued)
            return
        _routeQueued = true
        routeLater.restart()
    }
    property bool _routeQueued: false
    // A new path: a picture opens as a picture again (before applyRoute, called later).
    onRoutePathChanged: {
        root.pictureAsText = false
        root.refreshEncrypted()
    }
    function refreshEncrypted(): void {
        root.encryptedUnlocked = root.encryptedRoute && Workspace.encryption.isPageUnlocked(root.routePath)
    }
    // Unlocked or locked: the editor loads the page or lets it go (applyRoute: page.path ""), one
    // turn later — the bindings that read the new state (noteRoute) are evaluated by then.
    onEncryptedUnlockedChanged: routeLater.restart()
    onConvertingChanged: routeLater.restart()
    Connections {
        target: Workspace.encryption
        function onPageLocked(path: string, reason: string) {
            if (path !== root.routePath)
                return
            root.refreshEncrypted()
            if (reason !== "")
                AppController.toast(reason, "warning")
        }
        function onPageUnlocked(id: int, ok: bool, error: string) {
            if (ok)
                root.refreshEncrypted()
        }
    }
    // Reading or editing an unlocked page counts as its use (Workspace.encryption's lock time).
    Connections {
        target: page
        enabled: root.encryptedRoute && root.encryptedUnlocked
        function onEditingRowChanged() { Workspace.encryption.touch() }
        function onCursorPositionChanged() { Workspace.encryption.touch() }
        function onSelectionChanged() { Workspace.encryption.touch() }
    }

    /// "Encrypt page…" / "Change password…" (ContentEncryptionDialog), "Decrypt permanently…".
    property T.Popup encryptionDialog: null
    function openEncryptionDialog(kind: string): void {
        if (!page.exists || editor.readOnlyRefuses())
            return
        page.save()
        if (!encryptionDialog) {
            root._viewValues = {}
            encryptionDialog = root.makeDialog("../content/ContentEncryptionDialog.qml")
            QmlCall.connect(encryptionDialog, "starting", root, "encryptionStarting")
            QmlCall.connect(encryptionDialog, "failed", root, "encryptionEnded")
            QmlCall.connect(encryptionDialog, "done", root, "encryptionDone")
            QmlCall.connect(encryptionDialog, "closed", root, "encryptionEnded")
        }
        const path = page.path
        QmlCall.call2(encryptionDialog, "openFor", kind, path)
    }
    // The editor lets the page go while it is encrypted (written over, renamed).
    function encryptionStarting(mode: string): void {
        if (mode !== "encrypt")
            return
        // At once, before the file is written over: the editor must not take the encrypted
        // file in as an outside change of its page.
        root.converting = true
        root._revealed = ""
        root._foldsFor = ""
        page.path = ""
    }
    function encryptionEnded(): void { root.converting = false }
    function encryptionDone(path: string): void {
        // The new route first: the editor then loads the encrypted page, not the old name.
        if (path !== root.routePath)
            AppController.replaceRoute({ view: "page", path: path })
        root.converting = false
        AppController.toast(qsTr("“%1” is encrypted").arg(Workspace.encryption.pageName(path)), "success")
    }
    function decryptPermanently(): void {
        if (!root.encryptedRoute || !root.encryptedUnlocked || editor.readOnlyRefuses())
            return
        root.decryptConfirmNow().open()
    }
    property int decryptRequest: -1
    /// "Decrypt permanently?" (BConfirmDialog), made when first asked.
    property T.Popup decryptConfirm: null
    function decryptConfirmNow(): T.Popup {
        if (!decryptConfirm) {
            root._viewValues = {
                title: qsTr("Decrypt permanently?"),
                message: qsTr("The page becomes an ordinary Markdown page that everyone who can read the notebook can read — other devices, sync servers, backups."),
                confirmText: qsTr("Decrypt"),
                destructive: true
            }
            decryptConfirm = root.makeDialog("../components/BConfirmDialog.qml")
            QmlCall.connect(decryptConfirm, "accepted", root, "decryptAccepted")
        }
        QmlCall.set(decryptConfirm, "subject", Workspace.encryption.pageName(root.routePath))
        return decryptConfirm
    }
    function decryptAccepted(): void {
        page.save()
        root.decryptRequest = Workspace.encryption.decryptPage(root.routePath)
    }
    Connections {
        target: Workspace.encryption
        function onPageConverted(id: int, path: string, error: string) {
            if (id !== root.decryptRequest)
                return
            root.decryptRequest = -1
            if (path === "") {
                AppController.toast(error, "error")
                return
            }
            AppController.replaceRoute({ view: "page", path: path })
            AppController.toast(qsTr("“%1” is no longer encrypted").arg(Workspace.pageTitle(path)), "success")
        }
    }
    Component.onCompleted: {
        root.refreshEncrypted()
        root.applyRoute()
    }
    // The editor's delegates go first, while the editor still exists (they read its geometry).
    Component.onDestruction: {
        alive = false
        editor.controller = null
        // The dialogs of the look and of encryption live in the overlay: they go with the view.
        if (iconDialog)
            iconDialog.destroy()
        if (coverDialog)
            coverDialog.destroy()
        if (encryptionDialog)
            encryptionDialog.destroy()
        if (decryptConfirm)
            decryptConfirm.destroy()
        if (noteOptionsDialog)
            noteOptionsDialog.destroy()
        if (renameDialog)
            renameDialog.destroy()
        if (exportDialog)
            exportDialog.destroy()
        if (deleteDialog)
            deleteDialog.destroy()
    }
    /// False once the view is being destroyed: a route change queued just before (the shell
    /// switching to another view) does nothing then.
    property bool alive: true

    function applyRoute(): void {
        if (root.routePath === "")
            return
        // A picture's, a PDF's or another file's bytes are not a note: the editor stays unloaded
        // (page.path "" saves the previous page without loading anything); ContentPictureView /
        // ContentPdfView shows it.
        if (!root.noteRoute) {
            if (page.path !== "") {
                root._revealed = ""
                root._foldsFor = ""
                page.path = ""
            }
            root.openRequested()
            return
        }
        if (page.path !== root.routePath) {
            root._revealed = ""
            root._opened = ""
            root._foldsFor = ""
            page.path = root.routePath // saves the previous page, loads this one
            root.restoreFolds()
            root.updateStartsWithTitle()
            root._openedMissing = page.loaded && !page.exists
            // (Reading mode: the blocks, read-only.)
            page.sourceMode = !page.readOnly
                    && (AppSettings.editorSourceMode || AppController.routeText(root.route, "source") === "true")
            // A page that does not exist yet: something to type into. A day without a note starts
            // from the journal template, like in the journal stream — written only once changed; a
            // week or month without a note from its own template.
            // A page opened from a #tag on a touch screen waits for a tap ("Start writing", the
            // space under the header): the keyboard would cover the blocks with the tag it lists.
            const waits = Theme.touchUi && AppController.routeFlag(root.route, "fromTag") && root.journalDate === ""
            if (page.loaded && !page.exists && page.blocks.count === 0 && !waits && !page.readOnly)
                editor.startEditing(page.startNewPage(root.journalDate !== "" ? (Workspace.config.journalTemplate || "")
                                                                               : AppController.routeText(root.periodic, "template")), -1)
        }
        revealTarget()
        openRequested()
        applyViewState()
    }

    /// The picture's two views: the picture itself ⇄ the file read as text (read-only).
    function showPictureAsText(): void {
        if (root.pictureRoute)
            root.pictureAsText = true
    }
    function showPictureView(): void {
        root.pictureAsText = false
    }
    /// Ctrl+E, "Markdown source" and the bar's button on a picture: the other view.
    function togglePictureText(): void {
        if (root.pictureAsText)
            root.showPictureView()
        else
            root.showPictureAsText()
    }

    /// Ctrl+E, "Markdown source": a picture ⇄ its text (read-only), a base ⇄ its YAML; a PDF,
    /// another file: nothing.
    function toggleSource(): void {
        if (root.pictureRoute || root.baseRoute)
            root.pictureAsText = !root.pictureAsText
        else if (root.noteRoute)
            editor.toggleSourceMode()
    }

    /// The fold state being restored (Workspace.foldState()).
    property list<var> _folds
    function restoreFolds(): void {
        if (!page.loaded || root._foldsFor === page.path)
            return
        root._folds = Workspace.foldState(page.path)
        if (root._folds.length > 0)
            page.setFoldState(root._folds)
        root._foldsFor = page.path
    }

    /// Scroll to the block the route names (once per route).
    function revealTarget(): void {
        if (!page.loaded)
            return
        const key = root.revealKey(page.path)
        if (key === root._revealed)
            return
        root._revealed = key
        const blockId = "" + AppController.routeText(route, "blockId")
        const heading = "" + AppController.routeText(route, "heading")
        const line = Js.hasKey(route, "line") ? AppController.routeInt(route, "line", 0) : -1
        let row = -1
        if (blockId !== "")
            row = page.rowOfBlockId(blockId)
        else if (line >= 0)
            row = page.rowOfLine(line)
        else if (heading !== "")
            row = page.rowOfHeading(heading)
        const search = "" + AppController.routeText(route, "search")
        if (row >= 0 && search !== "" && root.noteRoute && !page.sourceMode) {
            // (One turn later: the page has just loaded, `findable` follows it after this.)
            searchHitLater.row = row
            searchHitLater.search = search
            searchHitLater.restart()
        } else if (row >= 0)
            editor.laterRevealRow(row)
        else if (blockId !== "" || heading !== "")
            editor.noticeMissing(blockId, blockId !== "" ? "" : heading, false)
    }

    /// A search result opened (route.search with its line): the words found marked from that block
    /// on — the find bar on them ("1 of 4", Enter to the next), the first one selected in its
    /// block —, not the whole block selected and flashed (docs/UX-BENCHMARK.md "Round 1" gap 12).
    Later {
        id: searchHitLater
        property int row: -1
        property string search
        onTriggered: if (root.findable) root.showSearchHit(searchHitLater.row, searchHitLater.search)
    }
    function showSearchHit(row: int, search: string): void {
        page.selectedRow = row
        root.openFind(false)
        // (A query just changed goes to the nearest match from where the bar was opened.)
        noteFind.query = ""
        noteFind.query = search
    }

    /// route.open: a dialog or section opened right away (screenshots, smoke tests).
    function openRequested(): void {
        const open = AppController.routeText(route, "open")
        if (open === "" || (root.noteRoute && !page.loaded))
            return
        const key = root.routePath + "\n" + open
        if (key === root._opened)
            return
        root._opened = key
        // A picture has no title, menu or editor: its text view, or the side panel's tabs (a PDF's own
        // values — search, jump, draw — are ContentPdfView's).
        if ((root.pictureRoute || root.fileRoute) && ["text", "links", "outline", "calendar"].indexOf(open) < 0)
            return
        if (root.pdfRoute && ["links", "outline", "calendar"].indexOf(open) < 0)
            return
        switch (open) {
        case "text":
            root.showPictureAsText()
            break
        case "rename":
        case "find":
        case "export":
        // The side panel's context on this tab (wide windows), one turn later: from this
        // view's Component.onCompleted (a picture opens at once) the shell still offers the
        // previous view's side panel, whose context went with that view ("Cannot create a
        // component in an invalid context").
        case "links":
        case "outline":
        case "calendar":
            openLater.action = open
            openLater.restart()
            break
        case "menu":
            menuTimer.restart()
            break
        case "edit":
            root.startWritingAtEnd()
            break
        case "unlinked":
            refsSection.unlinkedOpen = true
            scrollToEnd.restart()
            break
        }
    }

    /// route.open "edit" (a page just made — ShellNewPageDialog, the palette's New page —, today's
    /// journal by its shortcut): the caret ready at the end of the last block, an empty page given
    /// its first block — no click needed before typing (docs/REDESIGN.md flow 2, docs/UX-BENCHMARK.md
    /// "Round 1" gap 8). A day on a touch screen waits for a tap: the keyboard would cover it.
    function startWritingAtEnd(): void {
        if (!root.noteRoute || !page.loaded || page.readOnly || page.sourceMode || page.editingRow >= 0
                || (Theme.touchUi && root.journalDate !== ""))
            return
        // (+ 0: plain numbers for the call — qmlcachegen.)
        let row = page.lastVisibleRow() + 0
        if (row < 0)
            row = page.appendEmptyBlock() + 0
        editor.startEditing(row, -1)
    }

    // The title committed with Enter (or left with Down): the caret into the body once the rename
    // has moved the page.
    Later {
        id: bodyLater
        onTriggered: root.startWritingAtEnd()
    }

    MapHolder { id: renameImpact }
    function rename(newTitle: string): void {
        page.save()
        // { links, tags, … }
        renameImpact.map = Workspace.renameImpact(page.path, newTitle, false)
        const dialog = root.renameDialogNow()
        const path = page.path
        QmlCall.call4(dialog, "openFor", path, newTitle, renameImpact.map, false)
        const links = renameImpact.map.links !== undefined ? renameImpact.map.links : 0
        const tags = renameImpact.map.tags !== undefined ? renameImpact.map.tags : 0
        if (links + tags > 0)
            dialog.open()
        else
            QmlCall.call(dialog, "rename")
    }

    /// Switch between document and outline (the header's toggle, the menu, the palette).
    function toggleNoteMode(): void {
        if (!page.loaded || editor.readOnlyRefuses())
            return
        if (!page.toggleMode())
            AppController.toast(qsTr("The note mode could not be changed: the page's properties are not in a form Brulion can edit safely. Change them in the Markdown source (Ctrl+E)."), "error")
    }

    /// The page's tasks out of the task lists, or back (the page menu's "Ignore tasks on this
    /// page"): the property `zadania:: ignoruj` (`tasks:: ignore` with an English interface) set,
    /// or every spelling of it removed — PageController's property edits, one undo step each
    /// (docs/SYNTAX.md §5 "Ignoring a page's tasks").
    function toggleTasksIgnored(): void {
        if (!page.loaded || editor.readOnlyRefuses())
            return
        if (Workspace.tasksIgnored(page.path)) {
            page.removePageProperty("", "zadania")
            page.removePageProperty("", "tasks")
            if (!Workspace.tasksIgnored(page.path))
                AppController.toast(qsTr("This page's tasks are in Tasks and the calendar again."), "success")
            return
        }
        const polish = AppSettings.language === "pl"
        ignoreResult.map = page.setPageProperty("", polish ? "zadania" : "tasks", polish ? "ignoruj" : "ignore", "text")
        if (ignoreResult.map.ok === true)
            AppController.toast(qsTr("This page's tasks are left out of Tasks, the calendar and task queries."), "success")
        else
            AppController.toast(AppController.routeText(ignoreResult.map, "reason"), "error")
    }
    /// What setPageProperty() answered ({ ok, status, reason }).
    MapHolder { id: ignoreResult }

    // ---- The find bar -------------------------------------------------------------------------
    property bool findOpen: false
    /// A note is shown in the editor: there is something to find in.
    readonly property bool findable: root.noteRoute && page.loaded
    /// "Print…" (the menu, the palette, Ctrl+P): a note — a picture, a PDF or another file has
    /// its own app for that.
    readonly property bool printable: root.noteRoute
    onFindableChanged: if (!findable && findOpen) root.closeFind()
    function openFind(withReplace: bool): void {
        if (!root.findable)
            return
        if (!root.findOpen) {
            noteFind.setOriginHere(editor.sourcePosition())
            root.findOpen = true
        }
        // (The bar's Loader made it just now.)
        const bar = findBarLoader.item
        if (!bar)
            return
        if (withReplace)
            QmlCall.call(bar, "openReplace")
        else
            QmlCall.call(bar, "focusField")
    }
    function closeFind(): void {
        root.findOpen = false
        editor.findClosed()
    }

    NoteFind {
        id: noteFind
        objectName: "pageFind"
        controller: page
        active: root.findOpen
    }
    Loader {
        id: findBarLoader
        anchors.top: parent.top
        anchors.left: parent.left
        anchors.right: parent.right
        active: root.findOpen
        height: active && item !== null ? (item as Item).implicitHeight : 0
        onActiveChanged: {
            root._viewValues = { find: noteFind, editor: editor }
            root.loadInto(findBarLoader, "../editor/FindBar.qml")
            if (findBarLoader.item !== null)
                QmlCall.connect(findBarLoader.item, "closeRequested", root, "closeFind")
        }
    }
    // (The shortcuts of the views' commands can be changed: ShortcutMap.)
    Shortcut {
        sequence: ShortcutMap.sequences["page.find"] || ""
        enabled: root.commandTarget && root.findable
        onActivated: root.openFind(false)
    }
    Shortcut {
        sequence: ShortcutMap.sequences["page.replace"] || ""
        enabled: root.commandTarget && root.findable
        onActivated: root.openFind(true)
    }

    // ---- Statistics (docs/UI.md "Statistics and focus mode") -------------------------------------
    /// The page's counts ({ words, characters, charactersNoSpaces, readingMinutes, length }:
    /// PageController.pageStats), counted again a moment after the page changed — later on long
    /// pages, never on every keystroke —; {} for a picture, a PDF or another file.
    property var pageStats: ({})
    /// The selection's counts while text or blocks are selected, else {}.
    property var selectionStats: ({})
    readonly property bool statsAvailable: page.loaded && root.noteRoute
    /// The page's counts are there (the page menu lists them).
    readonly property bool statsListed: root.statsAvailable && Js.hasKey(root.pageStats, "words")
    /// Text or blocks are selected and counted.
    readonly property bool selectionCounted: Js.hasKey(root.selectionStats, "words")
    /// The counts in the view's corner (wide windows, the setting on; the page menu has them always).
    readonly property bool statsFooterShown: AppSettings.wordCountShown && !Theme.narrow && !root.inSidePanel
                                             && root.statsAvailable && root.visible
    // A page that loads makes the counts available and the footer shown at once: one count for
    // both, after this turn of the event loop, on a worker thread (PageController.countPageStats:
    // a 5000-block page took two full counts, 2 × 30 ms, before it showed, and one count — a
    // posted call still runs before the first frame — 330 M instructions; docs/PERFORMANCE.md "L7").
    onStatsAvailableChanged: countLater.restart()
    onStatsFooterShownChanged: if (statsFooterShown) countLater.restart()
    Later {
        id: countLater
        onTriggered: root.countInBackground()
    }
    /// The counts now (the page menu shows them as it opens).
    function countNow(): void {
        statsTimer.stop()
        root.pageStats = root.statsAvailable ? page.pageStats() : ({})
        root.countSelection()
    }
    /// The counts from a worker thread (pageStats follows: onPageStatsCounted below).
    function countInBackground(): void {
        statsTimer.stop()
        if (root.statsAvailable)
            page.countPageStats()
        else
            root.pageStats = ({})
        root.countSelection()
    }
    function scheduleCount(): void {
        if (!root.statsFooterShown)
            return // counted when the menu opens
        // About 5 ms per 100 000 characters: a long page waits longer after the last change.
        statsTimer.interval = Math.min(3000, 400 + Math.round(AppController.routeInt(root.pageStats, "length", 0) / 100))
        statsTimer.restart()
    }
    function countSelection(): void {
        selectionTimer.stop()
        const edit = editor.activeEditor
        // (The selected text is "" without a selection.)
        const text = edit ? "" + edit.selectedText : ""
        root.selectionStats = root.statsAvailable && (text !== "" || page.selectionCount > 0)
                              ? page.selectionStats(text) : ({})
    }
    /// "123 words · 820 characters · 1 min read" (`reading`: with the reading time and the
    /// characters without spaces).
    // The counts as typed maps (bound, never written by statsSummary(): it runs in bindings).
    MapHolder { id: pageStatsInfo; map: root.pageStats }
    MapHolder { id: selectionStatsInfo; map: root.selectionStats }
    function statsSummary(stats: MapHolder, details: bool): string {
        const s = stats.map
        if (s.words === undefined)
            return ""
        const words = s.words
        const characters = s.characters
        const noSpaces = s.charactersNoSpaces
        const minutes = s.readingMinutes
        return qsTr("%n word(s)", "", words) + " · " + qsTr("%n character(s)", "", characters)
                + (details ? " · " + qsTr("%n without spaces", "characters", noSpaces) : "")
                + (minutes > 0 ? " · " + qsTr("%n min read", "", minutes) : "")
    }
    Timer {
        id: statsTimer
        onTriggered: {
            if (root.statsAvailable)
                page.countPageStats()
            else
                root.pageStats = ({})
        }
    }
    Timer {
        id: selectionTimer
        interval: 150
        onTriggered: root.countSelection()
    }
    Connections {
        target: page.blocks
        function onModelReset() { root.scheduleCount() }
        function onRowsInserted() { root.scheduleCount() }
        function onRowsRemoved() { root.scheduleCount() }
        function onDataChanged() { root.scheduleCount() }
    }
    Connections {
        target: page
        function onSourceTextChanged() { root.scheduleCount() }
        function onSelectionChanged() { if (root.statsFooterShown) selectionTimer.restart() }
        function onPathChanged() { root.pageStats = ({}); root.selectionStats = ({}) }
        function onPageStatsCounted(stats: var) { if (root.statsAvailable) root.pageStats = stats }
        function onEditingRowChanged() { if (root.statsFooterShown) selectionTimer.restart() }
    }
    Connections {
        target: editor.activeEditor
        enabled: root.statsFooterShown
        ignoreUnknownSignals: true
        function onSelectionStartChanged() { selectionTimer.restart() }
        function onSelectionEndChanged() { selectionTimer.restart() }
    }

    function copyLink(): void {
        const link = tools.wikiLink(page.path)
        if (tools.copyText(link))
            AppController.toast(qsTr("Copied %1").arg(link), "success")
    }

    // Every page goes through it unchanged but an unlocked encrypted one, whose file it reads and
    // writes encrypted (encryptedpagehost.h). Never swapped for Workspace: a route from an
    // encrypted page to another one must not save the one through the other's host.
    EncryptedPageHost {
        id: encryptedHost
        inner: Workspace
        encryption: Workspace.encryption
    }

    PageController {
        id: page
        objectName: "pageController" // the shell's self-test finds the editor by it
        host: encryptedHost
        // Hidden (a view ShellRouteView keeps, a closed side panel): index changes wait until shown.
        active: root.visible
        // The documentation's pages stay as shipped (they are brought up to date on every open).
        allowNewBlockIds: !AppController.inDocsVault
        // Reading mode (docs/UI.md "Reading mode"): a device setting.
        readOnly: AppSettings.readingMode
        // A page opened before it existed (a link to a missing page) joins the recent pages
        // once its first content created it.
        onExistsChanged: {
            if (page.exists && root._openedMissing && root.journalDate === "")
                Workspace.notePageOpened(page.path)
            root._openedMissing = false
        }
        onExternallyChanged: (merged) => {
            if (merged)
                AppController.toast(qsTr("Merged changes made elsewhere into this page"), "info")
        }
        // Folds are device-local: remembered per page (they follow renames in the Workspace).
        onFoldStateChanged: {
            if (page.loaded && !page.loading && root._foldsFor === page.path)
                Workspace.setFoldState(page.path, page.foldState)
        }
        onLoadingChanged: {
            if (page.loaded && !page.loading) {
                root.restoreFolds()
                root.revealTarget()
                root.openRequested()
                root.applyViewState()
            }
        }
    }

    PageTools { id: tools; workspace: Workspace }

    // route.open "menu": once the header has its buttons.
    Timer {
        id: menuTimer
        interval: 300
        onTriggered: if (root.pageHeader && root.pageHeader.menuAnchor) root.pageHeader.menuRequested(root.pageHeader.menuAnchor)
    }

    // route.open "unlinked": once the editor settled (it scrolls to the top after loading).
    Timer {
        id: scrollToEnd
        interval: 400
        onTriggered: {
            editor.markUserMoved()
            refsSection.revealAll() // (the section's end stays where it is shown)
            editor.listView.forceLayout()
            editor.listView.positionViewAtEnd()
        }
    }

    Connections {
        target: page.blocks
        function onModelReset() { root.updateStartsWithTitle() }
        function onRowsInserted() { root.updateStartsWithTitle() }
        function onRowsRemoved() { root.updateStartsWithTitle() }
        function onDataChanged() { root.updateStartsWithTitle() }
    }

    Connections {
        target: Workspace
        // The notebook's default modes changed (settings, another device).
        function onConfigChanged() { page.refreshMode() }
        function onPathRenamed(oldPath: string, newPath: string) {
            if (page.path === oldPath) {
                page.followRename(oldPath, newPath)
                root._foldsFor = newPath
                // (The route follows with the new path: what it opened is not opened again — a
                // page named by typing its title would start naming it once more.)
                if (Js.startsWith(root._opened, oldPath + "\n"))
                    root._opened = newPath + Js.sliceFrom(root._opened, oldPath.length)
            } else if (Js.startsWith(page.path, oldPath + "/")) {
                const moved = newPath + Js.sliceFrom(page.path, oldPath.length)
                page.followRename(page.path, moved)
                root._foldsFor = moved
            }
        }
    }

    BlockEditor {
        id: editor
        objectName: "pageEditor"
        anchors.fill: parent
        anchors.topMargin: findBarLoader.height
        find: root.findOpen ? noteFind : null
        // A picture, a PDF or another file fills the view instead (its bytes are never loaded into
        // the editor).
        visible: root.noteRoute
        focus: !root.pdfRoute && !root.mediaRoute
        controller: page
        // The reading mode's toast: "Edit" leaves it.
        onReadOnlyLeaveRequested: AppSettings.readingMode = false
        // Problems the editor reports (a picture that could not be added) as the window's toast.
        onMessage: (text, kind, action) => {
            if (action) {
                root.messageAction = action
                root.messageToast = AppController.toastWithAction(text, kind, action.text)
            } else {
                AppController.toast(text, kind)
            }
        }
        // The note's own text width (`text-width`, docs/SYNTAX.md §4 "Note options"), else the
        // device's; 0 is the full width.
        maxTextWidth: page.textWidth >= 0 ? (page.textWidth > 0 ? page.textWidth : 100000)
                      : AppSettings.editorWidth > 0 ? AppSettings.editorWidth : 100000
        // The properties panel open or folded: a device setting (the panel's header switches it);
        // bound here for the rows made with the editor, then by the Binding below.
        propertiesExpanded: AppSettings.propertiesExpanded
        onPropertiesExpandedToggled: (expanded) => AppSettings.propertiesExpanded = expanded
        // The header below shows the tags and aliases as chips while the panel is folded.
        headerShowsListChips: true
        // The side panel is narrow: phone-like margins there.
        horizontalPadding: Theme.compact || root.inSidePanel ? Theme.space3 : Theme.space8
        // Typewriter scrolling: room under the last block to bring it to the middle.
        bottomSpace: (refsSection.visible ? root.refsGap + refsSection.height + Theme.space16 : Theme.space16 * 2)
                     + (typewriter ? height / 2 : 0)
        typewriter: AppSettings.typewriterScrolling && !root.inSidePanel
        // :q / ZZ of Vim's keys: back in the tab's history; at its start the tab closes when there
        // are others (a page's own window too), else home.
        onVimQuitRequested: (force) => {
            if (!AppController.back() && !(AppController.tabCount > 1 && AppController.closeTab()))
                AppController.goHome()
        }
        // The editor's own keys as the shortcuts are now (ShortcutMap).
        copyRefShortcut: ShortcutMap.sequences["block.copyRef"] || ""
        sourceModeShortcut: ShortcutMap.sequences["page.source"] || ""
        header: Component {
            ContentPageHeader {
                id: pageHeader
                width: editor.width
                controller: page
                editor: editor
                tools: tools
                journalDate: root.journalDate
                periodic: root.periodic
                startsWithTitle: root.startsWithTitle
                inSidePanel: root.inSidePanel
                cameFrom: AppController.routeText(root.route, "from")
                onRenameRequested: (newTitle) => root.rename(newTitle)
                onBodyRequested: bodyLater.restart()
                onModeToggleRequested: root.toggleNoteMode()
                onIconRequested: root.openIconDialog()
                onCoverRequested: root.openCoverDialog()
                onMenuRequested: (anchor) => pageMenu.popup(anchor, anchor.width - pageMenu.width, anchor.height)
                Component.onCompleted: root.pageHeader = pageHeader
                Component.onDestruction: if (root.pageHeader === pageHeader) root.pageHeader = null
            }
        }
    }

    Binding {
        target: editor
        property: "propertiesExpanded"
        value: AppSettings.propertiesExpanded
    }

    // An extension page's state (docs/UI.md "Extensions"): its code runs, waits for approval on
    // this device, failed on a line (the previous version may still run) or is off — with what to
    // do about it. Saving the page loads its code again, so this follows the editing. Made only
    // for extension pages (a Loader): other pages pay for one string.
    readonly property string extensionState: Workspace.extensions.revision >= 0 && root.noteRoute && root.routePath !== ""
                                             ? Workspace.extensions.pageState(root.routePath) : ""
    Loader {
        active: root.extensionState !== "" && !root.inSidePanel
        visible: !editor.toolbarVisible
        anchors.left: parent.left
        anchors.bottom: parent.bottom
        anchors.leftMargin: Theme.space4
        anchors.bottomMargin: Theme.space2
        z: 2
        sourceComponent: extensionStateComponent // (the Loader takes the item's size)
    }
    Component {
        id: extensionStateComponent
        Rectangle {
            id: extensionState
            objectName: "pageExtensionState"
            readonly property string state: root.extensionState
            readonly property string message: Workspace.extensions.revision >= 0 && state !== ""
                                              ? Workspace.extensions.pageMessage(root.routePath) : ""
            readonly property int errorLine: Workspace.extensions.revision >= 0 && state === "error"
                                             ? Workspace.extensions.pageErrorLine(root.routePath) : -1
            // What Luau's type checker says of the code (warnings: the code runs all the same).
            readonly property int typeCount: Workspace.extensions.revision >= 0 && state !== ""
                                             ? Workspace.extensions.pageTypeCount(root.routePath) : 0
            readonly property int typeLine: typeCount > 0 ? Workspace.extensions.pageTypeLine(root.routePath) : -1
            readonly property string typeMessage: typeCount > 0 ? Workspace.extensions.pageTypeMessage(root.routePath) : ""
            readonly property string label: {
                switch (state) {
                case "running": return typeCount > 0 ? qsTr("Extension: runs · %n type warning(s), %1", "", typeCount).arg(typeMessage)
                                                     : qsTr("Extension: runs")
                case "error": return errorLine >= 0 ? qsTr("Error on line %1: %2").arg(errorLine + 1).arg(message)
                                                    : qsTr("Error: %1").arg(message)
                case "approval": return qsTr("Extension: new or changed elsewhere — read it, then run it")
                case "off": return qsTr("Extension: off on this device")
                case "duplicate": return qsTr("Extension: another page has the same name")
                case "builtinOff": return qsTr("Extension: the built-in one it replaces is off")
                case "problem": return qsTr("Extension: no ```luau block yet")
                default: return ""
                }
            }
            width: Math.min(stateRow.implicitWidth + 2 * Theme.space2, root.width - 2 * Theme.space4)
            height: stateRow.implicitHeight + 2 * Theme.space1
            radius: Theme.radius
            // Opaque (the page's text scrolls under it), tinted by its state.
            color: Theme.bg
            border.color: state === "error" ? Theme.danger : state === "approval" ? Theme.warning : Theme.borderSubtle
            Accessible.role: Accessible.StatusBar
            Accessible.name: extensionState.label

            Rectangle {
                anchors.fill: parent
                anchors.margins: 1
                radius: Theme.radius
                color: extensionState.state === "error" ? Theme.dangerBg
                                                        : extensionState.state === "approval" ? Theme.warningBg : Theme.bgSunken
            }

            RowLayout {
                id: stateRow
                x: Theme.space2
                y: Theme.space1
                width: parent.width - 2 * Theme.space2
                spacing: Theme.space2
                BIcon {
                    name: extensionState.state === "error" ? "circle-alert"
                                                           : extensionState.state === "approval" ? "triangle-alert" : "puzzle"
                    size: Theme.iconSizeSm
                    color: extensionState.state === "error" ? Theme.dangerText : Theme.fgMuted
                }
                BText {
                    Layout.fillWidth: true
                    Layout.maximumWidth: 420
                    text: extensionState.label
                    variant: "small"
                    elide: Text.ElideRight
                }
                BButton {
                    objectName: "pageExtensionApprove"
                    visible: extensionState.state === "approval"
                    size: "small"
                    variant: "primary"
                    text: qsTr("Read and run")
                    onClicked: AppController.requestUiAction("approveExtension:" + root.routePath)
                }
                BIconButton {
                    objectName: "pageExtensionSettings"
                    visible: extensionState.state === "running" && Workspace.extensions.revision >= 0
                             && Workspace.extensions.settingsCount(Workspace.extensions.pageExtension(root.routePath)) > 0
                    label: qsTr("Settings of the extension")
                    iconName: "settings"
                    size: "small"
                    onClicked: AppController.requestUiAction("extensionSettings:" + Workspace.extensions.pageExtension(root.routePath))
                }
                BButton {
                    visible: extensionState.state === "error" && extensionState.errorLine >= 0
                    size: "small"
                    text: qsTr("Line %1").arg(extensionState.errorLine + 1)
                    onClicked: AppController.openPage(root.routePath, extensionState.errorLine)
                }
                BButton {
                    objectName: "pageExtensionTypeLine"
                    visible: extensionState.state === "running" && extensionState.typeLine >= 0
                    size: "small"
                    variant: "ghost"
                    text: qsTr("Line %1").arg(extensionState.typeLine + 1)
                    onClicked: AppController.openPage(root.routePath, extensionState.typeLine)
                }
                BButton {
                    visible: extensionState.state === "off"
                    size: "small"
                    text: qsTr("Switch on")
                    onClicked: Workspace.extensions.setPageOn(root.routePath, true)
                }
                BIconButton {
                    label: qsTr("Luau console")
                    iconName: "terminal"
                    size: "small"
                    onClicked: AppController.navigate({ view: "console" })
                }
            }
        }
    }

    // A theme page's state (docs/UI.md "Look & feel", ThemePages): in use or not — with "Use it" —,
    // no ```theme block yet, and the lines it ignored (a muted chip: the rest of the theme applies),
    // the first of them with its reason and a button to it. Follows the editing (a save reads the
    // page again). Made only for theme pages that are no extension page (their chip is above).
    readonly property bool isThemePage: ThemePages.revision >= 0 && root.noteRoute && root.routePath !== ""
                                        && root.extensionState === "" && ThemePages.isThemePage(root.routePath)
    Loader {
        active: root.isThemePage && !root.inSidePanel
        visible: !editor.toolbarVisible
        anchors.left: parent.left
        anchors.bottom: parent.bottom
        anchors.leftMargin: Theme.space4
        anchors.bottomMargin: Theme.space2
        z: 2
        sourceComponent: themeStateComponent
    }
    Component {
        id: themeStateComponent
        Rectangle {
            id: themeChip
            objectName: "pageThemeState"
            readonly property int revision: ThemePages.revision
            readonly property bool applied: revision >= 0 && ThemePages.pageApplied(root.routePath)
            readonly property int tokens: revision >= 0 ? ThemePages.pageTokens(root.routePath) : 0
            readonly property int blocks: revision >= 0 ? ThemePages.pageBlocks(root.routePath) : 0
            readonly property int issueCount: revision >= 0 ? ThemePages.pageIssueCount(root.routePath) : 0
            readonly property int issueLine: issueCount > 0 ? ThemePages.pageIssueLine(root.routePath) : -1
            readonly property string issueText: issueCount > 0 ? ThemePages.pageIssueText(root.routePath) : ""
            readonly property string label: {
                if (blocks === 0)
                    return qsTr("Theme: no ```theme block yet")
                const state = applied ? qsTr("Theme: in use") : qsTr("Theme: not in use")
                if (issueCount > 0)
                    return qsTr("%1 · %n line(s) ignored, %2", "", issueCount).arg(state).arg(issueText)
                return qsTr("%1 · %n token(s)", "", tokens).arg(state)
            }
            width: Math.min(themeRow.implicitWidth + 2 * Theme.space2, root.width - 2 * Theme.space4)
            height: themeRow.implicitHeight + 2 * Theme.space1
            radius: Theme.radius
            color: Theme.bg
            border.color: Theme.borderSubtle
            Accessible.role: Accessible.StatusBar
            Accessible.name: themeChip.label

            Rectangle {
                anchors.fill: parent
                anchors.margins: 1
                radius: Theme.radius
                color: Theme.bgSunken
            }
            RowLayout {
                id: themeRow
                x: Theme.space2
                y: Theme.space1
                width: parent.width - 2 * Theme.space2
                spacing: Theme.space2
                BIcon {
                    name: themeChip.issueCount > 0 ? "triangle-alert" : "palette"
                    size: Theme.iconSizeSm
                    color: Theme.fgMuted
                }
                BText {
                    objectName: "pageThemeLabel"
                    Layout.fillWidth: true
                    Layout.maximumWidth: 420
                    text: themeChip.label
                    variant: "small"
                    elide: Text.ElideRight
                }
                BButton {
                    objectName: "pageThemeUse"
                    visible: !themeChip.applied && themeChip.blocks > 0
                    size: "small"
                    variant: "primary"
                    text: qsTr("Use it")
                    onClicked: ThemePages.pick(root.routePath)
                }
                BButton {
                    objectName: "pageThemeLine"
                    visible: themeChip.issueLine >= 0
                    size: "small"
                    variant: "ghost"
                    text: qsTr("Line %1").arg(themeChip.issueLine + 1)
                    onClicked: AppController.openPage(root.routePath, themeChip.issueLine)
                }
                BIconButton {
                    label: qsTr("Themes in Settings")
                    iconName: "settings"
                    size: "small"
                    onClicked: AppController.navigate({ view: "settings", section: "appearance" })
                }
            }
        }
    }

    // Vim's mode in the corner where the shell's status bar does not show it (docs/UI.md "Vim mode").
    VimStatus {
        objectName: "pageVimStatus"
        session: editor.vimSession
        visible: root.statusVim !== "" && !(root.paneActive && AppController.statusBarShown)
        anchors.left: parent.left
        anchors.bottom: parent.bottom
        anchors.leftMargin: Theme.space4
        // (Above a touch toolbar docked on the view.)
        anchors.bottomMargin: Theme.space2 + (root.toolbarDocked ? editor.toolbarHeight : 0)
        z: 2
    }

    // The page's word count in the corner (the selection's while there is one); its details in a
    // tooltip. Not over a docked touch toolbar.
    Rectangle {
        id: statsFooter
        objectName: "pageStatsFooter"
        // (In the main window's focused pane the shell's status bar shows it instead.)
        visible: root.statsFooterShown && Js.hasKey(root.pageStats, "words") && !editor.toolbarVisible
                 && !(root.paneActive && AppController.statusBarShown)
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        anchors.rightMargin: Theme.space4
        anchors.bottomMargin: Theme.space2
        z: 2
        width: statsLabel.implicitWidth + 2 * Theme.space2
        height: statsLabel.implicitHeight + Theme.space1 * 2
        radius: Theme.radiusSm
        color: Theme.bg.alpha(0.85)
        readonly property bool selection: root.selectionCounted
        readonly property string text: selection ? qsTr("Selection: %1").arg(root.statsSummary(selectionStatsInfo, false))
                                                 : root.statsSummary(pageStatsInfo, false)
        Accessible.role: Accessible.StaticText
        Accessible.name: selection ? qsTr("Selection: %1").arg(root.statsSummary(selectionStatsInfo, true))
                                   : root.statsSummary(pageStatsInfo, true)
        BText {
            id: statsLabel
            anchors.centerIn: parent
            text: statsFooter.text
            font.pixelSize: Theme.textXs
            color: Theme.fgMuted
        }
        HoverHandler { id: statsHover }
        BToolTip {
            visible: statsHover.hovered
            text: statsFooter.Accessible.name
        }
    }

    // An encrypted page while locked: its lock (the editor behind it stays unloaded and hidden).
    Loader {
        id: encryptedPageLoader
        objectName: "encryptedPageLoader"
        anchors.fill: parent
        active: root.encryptedRoute && !root.encryptedUnlocked && !root.converting
        onActiveChanged: root.loadEncryptedPage()
        Component.onCompleted: root.loadEncryptedPage()
    }
    function loadEncryptedPage(): void {
        root._viewValues = { path: root.routePath }
        root.loadInto(encryptedPageLoader, "../content/ContentEncryptedPage.qml")
        if (encryptedPageLoader.item !== null)
            QmlCall.connect(encryptedPageLoader.item, "unlocked", root, "refreshEncrypted")
    }
    Binding { target: encryptedPageLoader.item; property: "path"; value: root.routePath; restoreMode: Binding.RestoreNone }

    // A picture attachment: the picture itself or its text, read-only (the editor behind it
    // stays unloaded — page.path "" — and hidden). Created for pictures only.
    Loader {
        id: pictureLoader
        anchors.fill: parent
        active: root.pictureRoute || root.fileRoute
        onActiveChanged: root.loadPictureView()
        Component.onCompleted: root.loadPictureView()
    }
    function loadPictureView(): void {
        // Another file than a picture: only its text, read-only.
        root._viewValues = { path: root.routePath, route: root.route, textOnly: root.fileRoute,
                             asText: root.pictureAsText || root.fileRoute, rendererPalette: editor.rendererPalette }
        root.loadInto(pictureLoader, "../content/ContentPictureView.qml")
        if (pictureLoader.item !== null)
            QmlCall.connect(pictureLoader.item, "textToggleRequested", root, "togglePictureText")
    }
    Binding { target: pictureLoader.item; property: "path"; value: root.routePath; restoreMode: Binding.RestoreNone }
    Binding { target: pictureLoader.item; property: "route"; value: root.route; restoreMode: Binding.RestoreNone }
    Binding { target: pictureLoader.item; property: "textOnly"; value: root.fileRoute; restoreMode: Binding.RestoreNone }
    Binding { target: pictureLoader.item; property: "asText"; value: root.pictureAsText || root.fileRoute; restoreMode: Binding.RestoreNone }
    Binding { target: pictureLoader.item; property: "rendererPalette"; value: editor.rendererPalette; restoreMode: Binding.RestoreNone }

    // A base: its views (the editor behind it stays unloaded and hidden). Created for bases only.
    Loader {
        id: baseLoader
        objectName: "baseLoader"
        anchors.fill: parent
        active: root.baseRoute && !root.pictureAsText
        onActiveChanged: root.loadBaseView()
        Component.onCompleted: root.loadBaseView()
    }
    readonly property string baseViewName: AppController.routeText(root.route, "view") !== "" ? AppController.routeText(root.route, "view")
                                                                                            : AppController.routeText(root.route, "heading")
    function loadBaseView(): void {
        root._viewValues = { path: root.routePath, controller: page, viewName: root.baseViewName }
        root.loadInto(baseLoader, "../content/ContentBaseView.qml")
    }
    Binding { target: baseLoader.item; property: "path"; value: root.routePath; restoreMode: Binding.RestoreNone }
    Binding { target: baseLoader.item; property: "viewName"; value: root.baseViewName; restoreMode: Binding.RestoreNone }

    // A sound or a video: the player view (the editor behind it stays unloaded and hidden).
    Loader {
        id: mediaLoader
        objectName: "mediaLoader"
        anchors.fill: parent
        active: root.mediaRoute
        focus: root.mediaRoute
        onActiveChanged: root.loadMediaView()
        Component.onCompleted: root.loadMediaView()
        // The player takes the keys (Space, ←, →…) when it opens in the main pane — as the PDF
        // viewer, after its creation (taken inside it, the focus of the views around it was left
        // to the item being made).
        onLoaded: if (!root.inSidePanel) mediaFocusLater.restart()
    }
    function loadMediaView(): void {
        root._viewValues = { path: root.routePath, route: root.route, rendererPalette: editor.rendererPalette }
        root.loadInto(mediaLoader, "../content/ContentMediaView.qml")
    }
    Binding { target: mediaLoader.item; property: "path"; value: root.routePath; restoreMode: Binding.RestoreNone }
    Binding { target: mediaLoader.item; property: "route"; value: root.route; restoreMode: Binding.RestoreNone }
    Binding { target: mediaLoader.item; property: "rendererPalette"; value: editor.rendererPalette; restoreMode: Binding.RestoreNone }
    Later {
        id: mediaFocusLater
        onTriggered: if (mediaLoader.item !== null) (mediaLoader.item as Item).forceActiveFocus()
    }

    // A PDF: the PDF viewer (the editor behind it stays unloaded and hidden). Created for PDFs only.
    Loader {
        id: pdfLoader
        objectName: "pdfLoader"
        anchors.fill: parent
        active: root.pdfRoute
        focus: root.pdfRoute
        onActiveChanged: root.loadPdfView()
        Component.onCompleted: root.loadPdfView()
        // The viewer takes the keys (PageDown, Ctrl+F, Esc…) when it opens in the main pane.
        onLoaded: if (!root.inSidePanel) pdfFocusLater.restart()
    }
    function loadPdfView(): void {
        root._viewValues = { path: root.routePath, route: root.route, inSidePanel: root.inSidePanel,
                             paneActive: root.paneActive, rendererPalette: editor.rendererPalette,
                             refsInSidePanel: root.refsInSidePanel }
        root.loadInto(pdfLoader, "../content/ContentPdfView.qml")
    }
    Binding { target: pdfLoader.item; property: "path"; value: root.routePath; restoreMode: Binding.RestoreNone }
    Binding { target: pdfLoader.item; property: "route"; value: root.route; restoreMode: Binding.RestoreNone }
    Binding { target: pdfLoader.item; property: "inSidePanel"; value: root.inSidePanel; restoreMode: Binding.RestoreNone }
    Binding { target: pdfLoader.item; property: "paneActive"; value: root.paneActive; restoreMode: Binding.RestoreNone }
    Binding { target: pdfLoader.item; property: "rendererPalette"; value: editor.rendererPalette; restoreMode: Binding.RestoreNone }
    Binding { target: pdfLoader.item; property: "refsInSidePanel"; value: root.refsInSidePanel; restoreMode: Binding.RestoreNone }
    Later {
        id: pdfFocusLater
        onTriggered: if (pdfLoader.item !== null) (pdfLoader.item as Item).forceActiveFocus()
    }
    /// The editor's last message with an action (a toast's button runs it: messageToast).
    property EditorToastAction messageAction: null
    property int messageToast: -1
    Connections {
        target: AppController
        function onToastActionTriggered(id: int) {
            if (id === root.messageToast && root.messageAction)
                root.messageAction.run()
        }
    }
    /// The editor list's footer (the references go right below it).
    readonly property Item editorFooter: editor.listView.footerItem

    // The references live in the editor's scrolling content, right under the blocks (in the
    // space the editor's footer keeps free: bottomSpace).
    ContentBacklinks {
        id: refsSection
        objectName: "pageReferences" // the shell's self-test reads linkedCount
        parent: editor.listView.contentItem
        // (Not drawn while the side panel shows the same references: refsInSidePanel. The model
        // stays alive. Not under a PageItem's rows yet — BRULION_PAGE_ITEM=1, docs/UI.md "One item
        // per page": the list it is placed in has no rows then.)
        visible: page.loaded && !page.sourceMode && page.zoomBlock < 0 && page.path !== "" && !root.refsInSidePanel
                 && !editor.usesPageItem
        x: editor.contentX + (root.inSidePanel || Theme.compact || editor.documentMode ? 0 : editor.arrowColumn)
        y: (root.editorFooter ? root.editorFooter.y : 0) + root.refsGap
        width: editor.contentWidth - (root.inSidePanel || Theme.compact || editor.documentMode ? 0 : editor.arrowColumn)
        path: page.path
        rendererPalette: editor.rendererPalette
        compact: Theme.compact || root.inSidePanel
        showUnlinked: !root.inSidePanel
        // Only references the reader can reach are made: a long page's sit far below its first
        // screen (docs/PERFORMANCE.md "L7").
        visibleBottom: editor.listView.contentY + editor.listView.height - y
        lookahead: editor.listView.height

        Rectangle {
            // A rule between the page and its references.
            y: -Theme.space4
            width: parent.width
            height: 1
            color: Theme.borderSubtle
        }
        MouseArea {
            // Taps between the references must not reach the editor's "add a block" area.
            anchors.fill: parent
            z: -1
        }
    }

    BMenu {
        id: pageMenu
        sheet: true
        onAboutToShow: root.countNow()

        // The page's counts (and the selection's), for reading only.
        BMenuItem {
            objectName: "pageMenuStats"
            visible: root.statsListed
            height: visible ? implicitHeight : 0
            enabled: false
            text: root.statsSummary(pageStatsInfo, true)
            iconName: "type"
        }
        BMenuSeparator {
            visible: root.statsListed
            height: visible ? implicitHeight : 0
        }

        BMenuItem {
            objectName: "pageMenuComments"
            text: qsTr("Comments")
            iconName: "message-square"
            visible: !root.encryptedRoute
            height: visible ? implicitHeight : 0
            enabled: page.exists
            onTriggered: root.openComments()
        }
        BMenuItem {
            text: qsTr("Version history")
            iconName: "history"
            // (An encrypted page's versions are its encrypted files.)
            visible: !root.encryptedRoute
            height: visible ? implicitHeight : 0
            enabled: page.exists
            onTriggered: AppController.navigate({ view: "history", path: page.path })
        }
        BMenuItem {
            text: qsTr("Copy link %1").arg(tools.wikiLink(page.path))
            iconName: "link"
            onTriggered: root.copyLink()
        }
        BMenuItem {
            objectName: "pageMenuExport"
            // An encrypted page is never exported decrypted (decrypt it permanently first).
            visible: !root.encryptedRoute
            height: visible ? implicitHeight : 0
            text: qsTr("Export page…")
            iconName: "share"
            enabled: page.exists
            onTriggered: root.openExport(false)
        }
        BMenuItem {
            // The page on the web (docs/UI.md "Publishing"): added to a publishing target.
            objectName: "pageMenuPublish"
            visible: root.noteRoute
            height: visible ? implicitHeight : 0
            text: qsTr("Publish…")
            iconName: "globe"
            enabled: page.exists
            onTriggered: AppController.navigate({ view: "importExport", tab: "publish", add: "page", path: page.path })
        }
        BMenuItem {
            objectName: "pageMenuPrint"
            visible: root.printable && !root.encryptedRoute
            height: visible ? implicitHeight : 0
            text: qsTr("Print…")
            iconName: "printer"
            shortcut: root.inSidePanel ? "" : ShortcutMap.sequences["page.print"] || ""
            enabled: page.exists
            onTriggered: root.openExport(true)
        }
        BMenuItem {
            // The note as QR codes another phone's camera reads (docs/UI.md "QR code").
            objectName: "pageMenuQrCode"
            visible: root.noteRoute && !root.encryptedRoute
            height: visible ? implicitHeight : 0
            text: qsTr("QR code…")
            iconName: "qr-code"
            enabled: page.loaded
            onTriggered: root.showQrCode()
        }
        BMenuItem {
            visible: root.journalDate === "" && page.exists
            height: visible ? implicitHeight : 0
            text: qsTr("Rename…")
            iconName: "pencil"
            shortcut: root.inSidePanel ? "" : ShortcutMap.sequences["page.rename"] || ""
            onTriggered: if (root.pageHeader) root.pageHeader.startTitleEdit()
        }
        BMenuItem {
            objectName: "pageMenuMove"
            visible: root.journalDate === "" && page.exists
            height: visible ? implicitHeight : 0
            text: qsTr("Move to…")
            iconName: "folder-input"
            onTriggered: AppController.requestItemAction("move", page.path)
        }
        BMenuItem {
            objectName: "pageMenuFind"
            visible: !root.inSidePanel
            height: visible ? implicitHeight : 0
            text: page.readOnly ? qsTr("Find…") : qsTr("Find and replace…")
            iconName: "search"
            shortcut: ShortcutMap.sequences["page.find"] || ""
            enabled: root.findable
            onTriggered: root.openFind(false)
        }
        BMenuItem {
            visible: !Theme.narrow && !root.inSidePanel
            height: visible ? implicitHeight : 0
            text: qsTr("Open in side panel")
            iconName: "panel-right"
            onTriggered: AppController.openPage(page.path, -1, true)
        }
        // A page named by a tag in use: Tasks with this tag (Tag overview is the header's "#").
        BMenuItem {
            objectName: "pageMenuTagTasks"
            visible: root.pageHeader !== null && root.pageHeader.tagInUse
            height: visible ? implicitHeight : 0
            text: qsTr("Tasks with this tag")
            iconName: "list-todo"
            onTriggered: AppController.navigate({ view: "tasks", query: root.pageHeader.tagQuery(root.pageHeader.tagKey) })
        }
        // Reading mode (docs/UI.md "Reading mode"; also the top bar's eye, the palette, the keys).
        BMenuItem {
            objectName: "pageMenuReadingMode"
            text: AppSettings.readingMode ? qsTr("Leave reading mode") : qsTr("Reading mode")
            iconName: AppSettings.readingMode ? "pencil" : "eye"
            shortcut: root.inSidePanel ? "" : ShortcutMap.sequences["view.reading"] || ""
            onTriggered: AppSettings.readingMode = !AppSettings.readingMode
        }
        // The note mode (also the header's toggle on a wide header, More, the palette).
        BMenuItem {
            objectName: "pageMenuNoteMode"
            text: page.documentMode ? qsTr("Switch to outline") : qsTr("Switch to document")
            iconName: page.documentMode ? "list" : "file-text"
            enabled: page.loaded
            unavailable: page.readOnly ? editor.readOnlyReason : ""
            onTriggered: root.toggleNoteMode()
        }
        // The page's look (docs/UI.md "Page icon and cover").
        BMenuItem {
            objectName: "pageMenuIcon"
            text: AppController.routeFlag(page.look.icon, "kind") ? qsTr("Change icon…") : qsTr("Add icon…")
            iconName: "sparkles"
            enabled: page.loaded && !root.pictureRoute
            unavailable: page.readOnly ? editor.readOnlyReason : ""
            onTriggered: root.openIconDialog()
        }
        BMenuItem {
            objectName: "pageMenuCover"
            text: AppController.routeFlag(page.look.cover, "kind") ? qsTr("Change cover…") : qsTr("Add cover…")
            iconName: "image"
            enabled: page.loaded && !root.pictureRoute
            unavailable: page.readOnly ? editor.readOnlyReason : ""
            onTriggered: root.openCoverDialog()
        }
        // The note's own options (docs/UI.md "Note options"; also the top bar's More).
        BMenuItem {
            objectName: "pageMenuNoteOptions"
            text: qsTr("Note options…")
            iconName: "sliders-horizontal"
            enabled: page.loaded && !root.pictureRoute
            unavailable: page.readOnly ? editor.readOnlyReason : ""
            onTriggered: root.openNoteOptionsDialog()
        }
        BMenuItem {
            objectName: "pageMenuAddProperty"
            text: qsTr("Add property")
            iconName: "plus"
            shortcut: root.inSidePanel ? "" : ShortcutMap.sequences["page.addProperty"] || ""
            enabled: page.loaded && !page.sourceMode && !root.pictureRoute
            unavailable: page.readOnly ? editor.readOnlyReason : ""
            onTriggered: editor.addProperty()
        }
        BMenuItem {
            text: page.sourceMode ? qsTr("Edit as blocks") : qsTr("Markdown source")
            iconName: "code"
            shortcut: root.inSidePanel ? "" : ShortcutMap.sequences["page.source"] || ""
            unavailable: page.readOnly ? editor.readOnlyReason : ""
            onTriggered: editor.toggleSourceMode()
        }
        // The extensions' items (brulion.app.contribute("pageMenu", …): their commands get ctx.page).
        BMenuSeparator {
            id: pageMenuExtensionsAt
            visible: pageMenuExtensions.count > 0
            height: visible ? implicitHeight : 0
        }
        ShellContributionItems {
            id: pageMenuExtensions
            menu: pageMenu
            after: pageMenuExtensionsAt
            slot: "pageMenu"
            onPicked: (extension, id) => AppScripting.activate("pageMenu", extension, id, page.path, -1)
        }
        BMenuSeparator {}
        // Encryption (docs/UI.md "Encrypted notes"): a Markdown page encrypted, an encrypted one
        // under a new password, decrypted for good or locked now.
        BMenuItem {
            objectName: "pageMenuEncrypt"
            visible: root.noteRoute && !root.encryptedRoute && page.exists && root.journalDate === ""
            height: visible ? implicitHeight : 0
            text: qsTr("Encrypt page…")
            iconName: "lock"
            unavailable: page.readOnly ? editor.readOnlyReason : ""
            onTriggered: root.openEncryptionDialog("encrypt")
        }
        BMenuItem {
            objectName: "pageMenuChangePassword"
            visible: root.encryptedRoute && root.encryptedUnlocked
            height: visible ? implicitHeight : 0
            text: qsTr("Change password…")
            iconName: "key-round"
            unavailable: page.readOnly ? editor.readOnlyReason : ""
            onTriggered: root.openEncryptionDialog("password")
        }
        BMenuItem {
            objectName: "pageMenuDecrypt"
            visible: root.encryptedRoute && root.encryptedUnlocked
            height: visible ? implicitHeight : 0
            text: qsTr("Decrypt permanently…")
            iconName: "lock-open"
            unavailable: page.readOnly ? editor.readOnlyReason : ""
            onTriggered: root.decryptPermanently()
        }
        BMenuItem {
            objectName: "pageMenuLock"
            visible: root.encryptedRoute && root.encryptedUnlocked
            height: visible ? implicitHeight : 0
            text: qsTr("Lock page")
            iconName: "lock"
            onTriggered: Workspace.encryption.lockPage(root.routePath)
        }
        BMenuSeparator {}
        BMenuItem {
            text: qsTr("Move to trash")
            iconName: "trash-2"
            danger: true
            enabled: page.exists
            onTriggered: root.openDeleteDialog()
        }
    }

    // Made when first opened.
    property T.Popup iconDialog: null
    property T.Popup coverDialog: null
    property T.Popup noteOptionsDialog: null
    function openIconDialog(): void {
        if (!page.loaded || editor.readOnlyRefuses())
            return
        if (!iconDialog) {
            root._viewValues = { objectName: "pageIconDialog", controller: page, editor: editor }
            iconDialog = root.makeDialog("../content/ContentPageIconDialog.qml")
        }
        iconDialog.open()
    }
    function openNoteOptionsDialog(): void {
        if (!page.loaded || editor.readOnlyRefuses())
            return
        if (!noteOptionsDialog) {
            root._viewValues = { objectName: "noteOptionsDialog", controller: page, editor: editor }
            noteOptionsDialog = root.makeDialog("../content/ContentNoteOptionsDialog.qml")
        }
        noteOptionsDialog.open()
    }
    function openCoverDialog(): void {
        if (!page.loaded || editor.readOnlyRefuses())
            return
        if (!coverDialog) {
            root._viewValues = { objectName: "pageCoverDialog", controller: page, editor: editor }
            coverDialog = root.makeDialog("../content/ContentPageCoverDialog.qml")
        }
        coverDialog.open()
    }
    /// The page's rename, export and delete dialogs, made when first asked.
    property T.Popup renameDialog: null
    function renameDialogNow(): T.Popup {
        if (!renameDialog) {
            root._viewValues = { objectName: "pageRenameDialog" }
            renameDialog = root.makeDialog("../content/ContentRenameDialog.qml")
        }
        return renameDialog
    }
    property T.Popup exportDialog: null
    /// "Export…" / "Print…" of the page (`print`).
    function openExport(print: bool): void {
        if (!exportDialog) {
            root._viewValues = { tools: tools }
            exportDialog = root.makeDialog("../content/ContentExportDialog.qml")
        }
        const path = page.path
        QmlCall.call2(exportDialog, "openFor", path, print)
    }
    property T.Popup deleteDialog: null
    function openDeleteDialog(): void {
        if (!deleteDialog) {
            root._viewValues = {
                title: qsTr("Move to trash?"),
                message: qsTr("It will be moved to the trash. You can restore it from there."),
                confirmText: qsTr("Move to trash"),
                destructive: true
            }
            deleteDialog = root.makeDialog("../components/BConfirmDialog.qml")
            QmlCall.connect(deleteDialog, "accepted", root, "deleteAccepted")
        }
        QmlCall.set(deleteDialog, "subject", root.journalDate !== "" ? DatesHelper.formatLong(root.journalDate) : page.title)
        QmlCall.set(deleteDialog, "subjectIcon", root.journalDate !== "" ? "calendar-days" : "file-text")
        deleteDialog.open()
    }
    function deleteAccepted(): void {
        page.save()
        const trashPath = Workspace.deletePage(page.path)
        if (trashPath !== "") {
            // Restored by the controller: the toast outlives this view (the page closes when deleted).
            AppController.toastRestorePage(qsTr("Moved to trash"), qsTr("Undo"), trashPath)
        }
    }

    Component {
        id: sidePanelComponent
        // (ContentSidePanel, loaded from its file when the panel is shown: docs/PERFORMANCE.md "QML
        // files loaded when first used".)
        Loader {
            id: contextPanel
            Component.onCompleted: {
                root._panelValues = { path: root.noteRoute ? page.path : root.routePath, attachment: !root.noteRoute,
                                      controller: page, editor: editor,
                                      linksFirst: AppController.routeText(root.route, "from") !== "" }
                contextPanel.setSource(root._panelSource, root._panelValues)
            }
            // A picture's references (the index knows the notes that embed it; nothing loads it).
            Binding { target: contextPanel.item; property: "path"; value: root.noteRoute ? page.path : root.routePath; restoreMode: Binding.RestoreNone }
            Binding { target: contextPanel.item; property: "attachment"; value: !root.noteRoute; restoreMode: Binding.RestoreNone }
            Binding { target: contextPanel.item; property: "editor"; value: editor; restoreMode: Binding.RestoreNone }
            Connections {
                target: root
                function onSidePanelRequested(section: string) {
                    AppSettings.setValue("ui/sidePanel/tab", "")
                    QmlCall.call1(contextPanel.item, "reveal", section)
                }
            }
            // Its tab, for refsInSidePanel (made again with the remembered tab each time the side
            // panel shows it).
            QmlValue {
                id: panelTab
                object: contextPanel.item
                name: "currentTab"
                // (Not when the panel goes: the tab it had stays, as before.)
                onValueChanged: if (panelTab.object !== null) root.sidePanelTab = panelTab.text
            }
        }
    }

    // Dev: `--editor-script <state>` puts this editor into a state for screenshots of the real
    // app (qml/dev/PageScript.qml, tests/app/shell/screenshots.sh "page-*" shots).
    // Loaded from its file, never named here (a file named is loaded with this one, in every run),
    // only in builds with the developer QML (BRULION_DEV_QML).
    Loader {
        id: pageScript
        active: DevTools.editorScript !== "" && !DevTools.editor && !root.inSidePanel
        Component.onCompleted: {
            if (!pageScript.active)
                return
            root._scriptValues = { editor: editor, controller: page }
            pageScript.setSource(root._scriptSource, root._scriptValues)
        }
    }
    readonly property url _scriptSource: Qt.resolvedUrl("../dev/PageScript.qml")
    // ---- What this view loads from files when first used ---------------------------------------
    // The viewers of other files, the find bar and the dialogs are not named here (docs/PERFORMANCE.md
    // "QML files loaded when first used": a QML file named in another one is loaded with it): each
    // is made from its file (loadInto(), makeDialog()) with its first values in `_viewValues`, its
    // members then reached by name (QmlCall) and followed by Bindings.
    property var _viewValues: ({})
    property url _viewSource
    /// `loader` gets `file` (relative to this one) with `_viewValues`, unless it is inactive or
    /// has its item.
    function loadInto(loader: Loader, file: string): void {
        if (!loader.active || loader.item !== null)
            return
        root._viewSource = Qt.resolvedUrl(file)
        loader.setSource(root._viewSource, root._viewValues)
    }
    /// A dialog of `file` in the overlay with `_viewValues` (it goes with the view).
    function makeDialog(file: string): T.Popup {
        const component = Qt.createComponent(Qt.resolvedUrl(file))
        return component.createObject(T.Overlay.overlay, root._viewValues) as T.Popup
    }
    readonly property url _panelSource: Qt.resolvedUrl("../content/ContentSidePanel.qml")
    property var _panelValues: ({})
    property var _scriptValues: ({})

    // Command palette / page menu: "Markdown source".
    Connections {
        target: AppController
        function onUiActionRequested(action: string) {
            if (!root.commandTarget)
                return
            if (action === "toggleSourceMode")
                root.toggleSource()
            else if (action === "toggleNoteMode")
                root.toggleNoteMode()
            else if (action === "findInNote" || action === "replaceInNote")
                root.openFind(action === "replaceInNote")
            else if (Js.startsWith(action, "copyLink:") && root.noteRoute)
                editor.copyCurrentLink(Js.sliceFrom(action, 9))
            else if (Js.startsWith(action, "extension:") && editor.visible)
                editor.runExtensionCommand(Js.sliceFrom(action, 10))
            else if (action === "offerSelection" && editor.visible)
                Workspace.extensions.offerSelection(root.routePath, editor.selectionForExtensions())
            else if (Js.startsWith(action, "writing:") && root.noteRoute)
                editor.startWriting(Js.sliceFrom(action, 8), "")
            else if (action === "saveWebPictures" && editor.visible)
                editor.downloadWebPictures("")
            else if (action === "recordVoiceNote" && editor.visible)
                editor.recordVoiceNote(editor.controller ? editor.controller.editingRow : -1,
                                       editor.activeEditor ? editor.activeEditor.cursorPosition : -1)
            else if (action === "addProperty" && editor.visible)
                editor.addProperty()
            else if (action === "toggleTasksIgnored" && editor.visible)
                root.toggleTasksIgnored()
            else if (action === "noteOptions" && editor.visible && root.noteRoute)
                root.openNoteOptionsDialog()
            else if (action === "taskClock" && editor.visible)
                editor.toggleCurrentTaskClock()
            else if (action === "taskDependency" && editor.visible)
                editor.openCurrentDependencyPicker()
            else if ((action === "exportPage" || action === "printPage") && page.exists && root.noteRoute && !root.encryptedRoute)
                root.openExport(action === "printPage")
            else if (action === "qrCode" && root.noteRoute && page.loaded && !root.encryptedRoute)
                root.showQrCode()
            else if (action === "encryptSelection" && editor.visible)
                editor.encryptAtCursor()
            else if (action === "encryptPage" && root.noteRoute && !root.encryptedRoute)
                root.openEncryptionDialog("encrypt")
            else if (action === "changePagePassword" && root.encryptedRoute && root.encryptedUnlocked)
                root.openEncryptionDialog("password")
            else if (action === "decryptPage" && root.encryptedRoute && root.encryptedUnlocked)
                root.decryptPermanently()
        }
    }
    /// "QR code…" (the page menu, the top bar's More, the palette): the note as it is now, under
    /// the title its view shows (a daily note by its day, a weekly one by its week).
    function showQrCode(): void {
        editor.showPageQrCode(root.title)
    }

    // "Add property" (docs/UI.md "Page properties"): the panel's add row.
    Shortcut {
        sequence: ShortcutMap.sequences["page.addProperty"] || ""
        enabled: root.commandTarget && editor.visible && page.loaded && !page.sourceMode
        onActivated: editor.addProperty()
    }

    Shortcut {
        sequence: ShortcutMap.sequences["page.source"] || ""
        enabled: root.commandTarget // one per window (two would be ambiguous)
        onActivated: root.toggleSource()
    }

    // A page's comments (CommentsDialog: loaded from its file the first time it opens).
    Loader { id: commentsLoader }
    function openComments(): void {
        if (commentsLoader.item === null)
            commentsLoader.source = Qt.resolvedUrl("CommentsDialog.qml")
        const dialog = commentsLoader.item as CommentsDialog
        if (dialog)
            dialog.openFor(page.path)
    }
}
