pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// ChatAtramentList — the AI chat's messages drawn by Atrament (`--atrament-chat`; docs/ATRAMENT.md
// "The views in Atrament (M3)", step 11): the rows of ChatView's ChatMessageModel as an Atrament
// list (views/atrament/chattranscript.h). ChatView loads it by file name where Atrament is built
// and shows it in its ListView's place, the list's footer (the turn's changes, the live answer, the
// cards: ChatView's chatFooter, still QML) made here and placed under the messages by AtramentView. A
// link clicked, a message's menu (ChatMessageMenu, at the pointer), Show / Fold on a flagged answer
// and a sub-conversation's header go to ChatView's atramentAction().
AtramentView {
    id: list

    /// ChatView (an Item: its function is called by name).
    property Item chatView
    /// The conversation's page (another one is shown from its end).
    property string conversation
    /// The words of the "not sent" rule (the QML's plural, who answers).
    property string notSent
    /// A search's match: the message at this line of the page framed a moment (−1: none).
    property int foundLine: -1

    /// ChatView's footer (the turn's changes, the answer being written, the cards): made here,
    /// placed under the messages by AtramentView (its `footer`: the view keeps room for it).
    property Component footerComponent
    Loader {
        id: footerLoader
        sourceComponent: list.footerComponent
        onLoaded: list.footer = footerLoader.item as Item
    }

    clip: true // (the footer scrolled out of the view)
    view: "chat"
    viewLook: ({
        background: Theme.bg,
        text: Theme.fg,
        muted: Theme.fgMuted,
        faint: Theme.fgFaint,
        link: Theme.accentText,
        accent: Theme.accent,
        mine: Theme.accentBg,
        theirs: Theme.bgElevated,
        borderSubtle: Theme.borderSubtle,
        border: Theme.border,
        sunken: Theme.bgSunken,
        hover: Theme.bgHover,
        textSize: Theme.textBase,
        lineHeight: Theme.lineHeightPx(Theme.textBase, 1.45),
        smallSize: Theme.textXs,
        codeSize: Theme.textSm,
        radius: Theme.radiusXl,
        smallRadius: Theme.radiusSm,
        space1: Theme.space1,
        space2: Theme.space2,
        space3: Theme.space3,
        sideMargin: Theme.narrow ? Theme.space3 : Theme.space5,
        iconSize: Theme.iconSizeSm,
        uiFamily: Theme.fontUi,
        editorFamily: Theme.fontEditor,
        monoFamily: Theme.fontMono,
        touch: Theme.touchUi,
        notSent: list.notSent,
        conversation: list.conversation,
        foundLine: list.foundLine
    })
    Accessible.role: Accessible.List
    onViewAction: (action, args) => list.act(action, args)

    // A message's menu is opened here (at the pointer); the rest is ChatView's.
    function act(action: string, args: var): void {
        if (action !== "menu") {
            QmlCall.call2(list.chatView, "atramentAction", action, args)
            return
        }
        // (The map through a MapHolder, every value read before any call.)
        actionInfo.map = args
        const row = 0 + AppController.routeInt(actionInfo.map, "row", -1)
        const number = 0 + AppController.routeInt(actionInfo.map, "number", 0)
        const line = 0 + AppController.routeInt(actionInfo.map, "line", -1)
        const mine = AppController.routeInt(actionInfo.map, "mine", 0) !== 0
        const flag = "" + AppController.routeText(actionInfo.map, "flag")
        const selected = "" + AppController.routeText(actionInfo.map, "selected")
        const x = 0 + AppController.routeInt(actionInfo.map, "x", 0)
        const y = 0 + AppController.routeInt(actionInfo.map, "y", 0)
        list.menuRow = row
        list.menuNumber = number
        list.menuLine = line
        messageMenu.mine = mine
        messageMenu.flag = flag
        messageMenu.selectedText = selected
        messageMenu.popup(list, x, y)
    }
    MapHolder { id: actionInfo }
    /// The message the menu was opened on: its row, its number and its line in the page.
    property int menuRow: -1
    property int menuNumber: 0
    property int menuLine: -1
    /// (The self-test's: the menu open.)
    readonly property BMenu menu: messageMenu
    ChatMessageMenu {
        id: messageMenu
        // (Copy with a part of the message selected: that part.)
        onChosen: (what) => {
            if (what === "copy" && messageMenu.selectedText !== "")
                QmlCall.call1(list.chatView, "copyText", messageMenu.selectedText)
            else
                QmlCall.call4(list.chatView, "atramentMenuChosen", what, list.menuRow, list.menuNumber, list.menuLine)
        }
    }
}
