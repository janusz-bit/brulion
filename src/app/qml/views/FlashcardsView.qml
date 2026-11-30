pragma ComponentBehavior: Bound
import QtQuick
import Brulion

// FlashcardsView — route "flashcards" ({tab?, deck?, group?, ahead?, more?}, docs/UI.md
// "Flashcards"): the built-in flashcards extension (src/core/extensions/builtin/fiszki.luau,
// docs/SYNTAX.md "Flashcards") through its views, drawn by ShellExtensionView: "Decks" — what is
// to study now, every deck by tag, page or folder with its counts —, "Review" — a session of the
// deck: the question, Space shows the answer, 1–4 grade it (Again, Hard, Good, Easy with the next
// interval), U undoes the last grade —, "Statistics" — the counts, the grades per day, the
// retention, the forecast. Every grade is written next to its card in its note by the extension.
// "Notes" — opened from the decks' "Notes to review" — reviews the notes tagged #review as a whole
// (the plugin's note reviews: a note, Hard · Good · Easy with the days they schedule, Skip, Undo;
// its state in the note's frontmatter).
//
// Route parameters: tab ("decks" | "review" | "stats" | "notes"), deck ("" every card, "tag:flashcards/…",
// "page:Name", "folder:Path"), group ("tag" | "page" | "folder": the decks' list), ahead (days of
// reviews studied ahead), more (new cards beyond today's limit).
//
// Contract with the shell (qml/shell/ShellRouteView.qml): `route`, optional `title`.
FocusScope {
    id: root

    property var route: ({})
    readonly property string title: qsTr("Flashcards")
    readonly property int maximumWidth: 760
    readonly property WorkspaceExtensions extensions: Workspace.extensions
    property string tab: "decks"
    property string deck: ""
    property string group: "tag"

    function applyRoute(): void {
        const tab = AppController.routeText(root.route, "tab")
        root.tab = tab === "review" || tab === "stats" || tab === "notes" ? tab : "decks"
        root.deck = AppController.routeText(root.route, "deck")
        const group = AppController.routeText(root.route, "group")
        root.group = group === "page" || group === "folder" ? group : "tag"
        cards.setParam("deck", root.deck)
        cards.setParam("group", root.group)
        cards.setParam("ahead", AppController.routeText(root.route, "ahead"))
        cards.setParam("more", AppController.routeText(root.route, "more"))
    }
    function show(tab: string, deck: string): void {
        AppController.navigate({ view: "flashcards", tab: tab, deck: deck, group: root.group })
    }
    /// The deck's name as the header shows it: "#flashcards/geografia", a page's name, a folder's.

    // (Another tab or deck: the keys — Space, 1–4, U — go to the view's buttons again, also after
    // a tap on the header's tabs took the focus.)
    onRouteChanged: {
        applyRoute()
        lines.forceActiveFocus()
    }
    Component.onCompleted: {
        applyRoute()
        lines.forceActiveFocus()
    }
    focus: true

    Keys.onPressed: (event) => {
        if (event.modifiers !== Qt.NoModifier || !AppSettings.flashcardsEnabled)
            return
        if (event.key === Qt.Key_Escape && root.tab !== "decks") {
            root.show("decks", "")
            event.accepted = true
        }
    }

    ExtensionView {

        place: "page"
        id: cards
        objectName: "flashcardsModel"
        extensions: root.extensions
        extension: "fiszki"
        view: root.tab
        // A card's page ("Edit"), opened at the card's line.
        onPageRequested: (page, line) => AppController.openNamedPage(page, line)
        onJournalRequested: (date) => AppController.openJournal(date)
        // The views' own buttons and menus: another tab, a deck, studying ahead.
        // (Their params carry the decks' grouping on.)
        onViewRequested: (view, params) => AppController.navigate(cards.tabRoute("flashcards", view, params))
    }

    Rectangle {
        anchors.fill: parent
        color: Theme.bg
    }

    ShellExtensionView {
        id: lines
        objectName: "flashcardsList"
        anchors.fill: parent
        visible: AppSettings.flashcardsEnabled
        focus: true
        lines: cards
        maximumWidth: root.maximumWidth
        Accessible.name: root.tab === "review" ? qsTr("Review") : root.tab === "stats" ? qsTr("Statistics") : root.tab === "notes" ? qsTr("Notes to review") : qsTr("Decks")

        // (Its header, its tabs, the decks' grouping and the deck a review is about are the
        // flashcards' views' own: b.ui.header, b.ui.tabs, drawn on their page — place "page".)
        header: Item {
            width: lines.width
            height: errorText.visible ? errorText.y + errorText.height + Theme.space3 : Theme.space3
            BText {
                id: errorText
                x: lines.inset
                y: Theme.narrow ? Theme.space3 : Theme.space5
                width: lines.lineWidth
                visible: cards.error !== ""
                text: qsTr("The view could not be drawn: %1").arg(cards.error)
                color: Theme.danger
                wrapMode: Text.Wrap
            }
        }
    }

    BEmptyState {
        objectName: "flashcardsOff"
        anchors.centerIn: parent
        width: Math.min(parent.width - 2 * Theme.space6, 440)
        visible: !AppSettings.flashcardsEnabled
        iconName: "layers"
        title: qsTr("Flashcards are off")
        description: qsTr("Cards written in your notes (“Question::Answer” in a note tagged #flashcards, Logseq's #card blocks), repeated with FSRS. Switch them on in Settings → Extensions.")
        actionText: qsTr("Switch on")
        onActionTriggered: AppSettings.flashcardsEnabled = true
    }
}
