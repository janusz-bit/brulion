pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Brulion

// CommentsDialog — a page's comments in a shared notebook (Workspace.comments; docs/UI.md
// "Comments"): its threads, oldest first — who, when, the text, a block's mark, resolved ones
// muted —, Answer, Resolve / Reopen, Delete for one's own, and a field for a new comment or the
// answer. Opened from the page's menu (PageView: "Comments"); loaded from its file the first time
// it opens (docs/PERFORMANCE.md "QML files loaded when first used").
BDialog {
    id: dialog

    /// The page commented on.
    property string path
    property list<var> threads: []
    /// The thread answered ("" a new comment).
    property string replyTo
    property string replyAuthor

    function reload(): void {
        dialog.threads = Workspace.comments.threads(dialog.path)
    }
    function openFor(page: string): void {
        dialog.path = page
        dialog.replyTo = ""
        dialog.replyAuthor = ""
        commentField.text = ""
        dialog.reload()
        dialog.open()
    }
    function send(): void {
        if (Workspace.comments.add(dialog.path, commentField.text, "", dialog.replyTo)) {
            commentField.text = ""
            dialog.replyTo = ""
            dialog.replyAuthor = ""
            dialog.reload()
        }
    }

    parent: T.Overlay.overlay
    title: qsTr("Comments")
    iconName: "message-square"
    showFooter: false
    preferredWidth: Theme.dialogWidthSm
    initialFocusItem: commentField

    Connections {
        target: Workspace.comments
        function onChanged(): void {
            if (dialog.visible)
                dialog.reload()
        }
    }

    /// One comment: who and when, its text, its actions.
    component CommentRow: ColumnLayout {
        id: row
        required property var comment
        property bool isFirst: false
        readonly property bool resolved: AppController.routeFlag(row.comment, "resolved")
        Layout.fillWidth: true
        spacing: Theme.space1
        RowLayout {
            Layout.fillWidth: true
            spacing: Theme.space2
            BText {
                text: AppController.routeText(row.comment, "author")
                variant: "label"
            }
            BText {
                Layout.fillWidth: true
                text: AppController.routeText(row.comment, "when")
                      + (AppController.routeText(row.comment, "block") !== "" ? " · " + qsTr("on a block") : "")
                      + (row.isFirst && row.resolved ? " · " + qsTr("resolved") : "")
                variant: "small"
                color: Theme.fgMuted
                elide: Text.ElideRight
            }
        }
        BText {
            Layout.fillWidth: true
            text: AppController.routeText(row.comment, "text")
            textFormat: Text.PlainText
            wrapMode: Text.Wrap
            color: row.isFirst && row.resolved ? Theme.fgMuted : Theme.fg
        }
        Flow {
            Layout.fillWidth: true
            spacing: Theme.space1
            BButton {
                visible: row.isFirst
                text: qsTr("Answer")
                size: "small"
                variant: "ghost"
                onClicked: {
                    dialog.replyTo = AppController.routeText(row.comment, "id")
                    dialog.replyAuthor = AppController.routeText(row.comment, "author")
                    commentField.forceActiveFocus()
                }
            }
            BButton {
                visible: row.isFirst
                text: row.resolved ? qsTr("Reopen") : qsTr("Resolve")
                size: "small"
                variant: "ghost"
                onClicked: {
                    Workspace.comments.setResolved(AppController.routeText(row.comment, "id"), !row.resolved)
                    dialog.reload()
                }
            }
            BButton {
                visible: AppController.routeFlag(row.comment, "mine")
                text: qsTr("Delete")
                size: "small"
                variant: "ghost"
                onClicked: {
                    Workspace.comments.remove(AppController.routeText(row.comment, "id"))
                    dialog.reload()
                }
            }
        }
    }

    BText {
        Layout.fillWidth: true
        visible: dialog.threads.length === 0
        text: qsTr("No comments yet. Everyone who syncs this notebook sees them.")
        variant: "muted"
        wrapMode: Text.Wrap
    }
    Repeater {
        model: dialog.threads
        delegate: ColumnLayout {
            id: thread
            required property var modelData
            Layout.fillWidth: true
            spacing: Theme.space2
            CommentRow {
                comment: thread.modelData
                isFirst: true
            }
            Repeater {
                model: AppController.routeList(thread.modelData, "replies")
                delegate: CommentRow {
                    required property var modelData
                    Layout.leftMargin: Theme.space5
                    comment: modelData
                }
            }
            Rectangle {
                Layout.fillWidth: true
                implicitHeight: 1
                color: Theme.border
            }
        }
    }

    RowLayout {
        Layout.fillWidth: true
        visible: dialog.replyTo !== ""
        spacing: Theme.space2
        BText {
            Layout.fillWidth: true
            text: qsTr("Answering %1").arg(dialog.replyAuthor)
            variant: "small"
            color: Theme.fgMuted
        }
        BButton {
            text: qsTr("New comment instead")
            size: "small"
            variant: "ghost"
            onClicked: {
                dialog.replyTo = ""
                dialog.replyAuthor = ""
            }
        }
    }
    BTextArea {
        id: commentField
        objectName: "commentField"
        Layout.fillWidth: true
        Layout.preferredHeight: 80
        accessibleName: qsTr("Comment")
        placeholderText: qsTr("Write a comment…")
    }
    RowLayout {
        Layout.fillWidth: true
        spacing: Theme.space2
        BTextField {
            id: authorField
            objectName: "commentAuthor"
            Layout.fillWidth: true
            accessibleName: qsTr("Your name in comments")
            placeholderText: qsTr("Your name in comments")
            text: Workspace.comments.author
            onEditingFinished: {
                if (Js.trim(authorField.text) !== "")
                    Workspace.comments.author = authorField.text
            }
        }
        BButton {
            objectName: "commentSend"
            text: dialog.replyTo !== "" ? qsTr("Answer") : qsTr("Comment")
            variant: "primary"
            enabled: Js.trim(commentField.typedText) !== ""
            onClicked: dialog.send()
        }
    }
}
