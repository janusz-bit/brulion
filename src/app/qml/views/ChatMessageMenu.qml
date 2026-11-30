pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// ChatMessageMenu — a chat message's menu (a right click on its bubble, a long press on a touch
// screen): Quote, Edit from here and Fork from here, Copy (its selection when a part is selected),
// Select text (a finger's), Copy prompt link, Copy source (a drawing's), Show in the page, Report
// response…, the mark's removal. What is chosen is told by its name (`chosen`): ChatView's
// messageChosen() does it — the QML list's message and the list drawn by Atrament
// (ChatAtramentList) open the same menu.
BMenu {
    id: menu

    /// The message is the user's (Edit from here, Copy prompt link) — else the AI's (Report).
    property bool mine: false
    /// Its mark: "reported", "hidden" or "".
    property string flag
    /// Its text selected now ("": none: Copy copies all of it).
    property string selectedText
    /// A finger can select its text (Select text shown).
    property bool canSelect: false
    /// The source of the drawing the menu was opened on ("": none, Copy source hidden).
    property string source

    /// "quote", "edit", "fork", "copy", "select", "promptLink", "source", "page", "report", "unflag".
    signal chosen(what: string)

    BMenuItem {
        objectName: "chatMessageQuote"
        text: qsTr("Quote")
        iconName: "quote"
        onTriggered: menu.chosen("quote")
    }
    BMenuItem {
        objectName: "chatMessageEdit"
        visible: menu.mine
        height: visible ? implicitHeight : 0
        text: qsTr("Edit from here")
        hint: qsTr("this and what follows come out")
        iconName: "pencil"
        onTriggered: menu.chosen("edit")
    }
    BMenuItem {
        objectName: "chatMessageFork"
        text: qsTr("Fork from here")
        hint: qsTr("a new conversation")
        iconName: "git-branch"
        onTriggered: menu.chosen("fork")
    }
    BMenuItem {
        objectName: "chatMessageCopy"
        // (Its selected text, when a part of it is selected.)
        text: menu.selectedText !== "" ? qsTr("Copy selection") : qsTr("Copy")
        iconName: "copy"
        onTriggered: menu.chosen("copy")
    }
    // A touch screen: a finger selects the text (the mouse always can).
    BMenuItem {
        objectName: "chatMessageSelect"
        visible: menu.canSelect
        height: visible ? implicitHeight : 0
        text: qsTr("Select text")
        iconName: "text-select"
        onTriggered: menu.chosen("select")
    }
    // A link that opens a new conversation with this message in its field (brulion://chat; never
    // sent by itself).
    BMenuItem {
        objectName: "chatCopyPromptLink"
        visible: menu.mine
        height: visible ? implicitHeight : 0
        text: qsTr("Copy prompt link")
        iconName: "link"
        onTriggered: menu.chosen("promptLink")
    }
    BMenuItem {
        objectName: "chatMessageCopySource"
        visible: menu.source !== ""
        text: qsTr("Copy source")
        iconName: "code"
        onTriggered: menu.chosen("source")
    }
    BMenuItem {
        text: qsTr("Show in the page")
        iconName: "file-text"
        onTriggered: menu.chosen("page")
    }
    // An AI's answer the user finds offensive, harmful or wrong.
    BMenuItem {
        objectName: "chatMessageReport"
        visible: !menu.mine && menu.flag !== "reported"
        height: visible ? implicitHeight : 0
        text: qsTr("Report response…")
        iconName: "flag"
        onTriggered: menu.chosen("report")
    }
    BMenuItem {
        objectName: "chatMessageUnflag"
        visible: menu.flag !== ""
        height: visible ? implicitHeight : 0
        text: menu.flag === "reported" ? qsTr("Remove the “Reported” mark") : qsTr("Unhide response")
        iconName: "eye"
        onTriggered: menu.chosen("unflag")
    }
}
