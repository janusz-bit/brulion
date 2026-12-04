pragma ComponentBehavior: Bound
import QtQuick
import Brulion

// ExtensionRouteView — route "extension" ({extension, name, title?, …params}, docs/UI.md
// "Extensions"): one view of an extension written in the notebook (brulion.view with a label: the
// palette offers it), drawn by ShellExtensionView like the gym's; the route's other keys are the
// view's params. Its title is the view's label (also kept in the route for tabs and the history).
//
// A built-in view the extension replaced (brulion.app.replaceView: the route's `replaces`) offers the
// built-in one in its header ("Built-in view": the same route with `builtin`). A view that begins
// with its own header (brulion.ui.header on its page: the gym's, the flashcards') shows no title here.
//
// Contract with the shell (qml/shell/ShellRouteView.qml): `route`, optional `title`.
FocusScope {
    id: root

    property var route: ({})
    readonly property string extensionId: AppController.routeText(root.route, "extension")
    readonly property string viewName: AppController.routeText(root.route, "name")
    /// The built-in view this one replaces ("" none).
    readonly property string replaces: AppController.routeText(root.route, "replaces")
    readonly property string title: Workspace.extensions.revision >= 0
                                    ? Workspace.extensions.viewTitle(root.extensionId, root.viewName) : ""
    readonly property int maximumWidth: 720

    onRouteChanged: lines.setRouteParams(root.route)
    Component.onCompleted: {
        lines.setRouteParams(root.route)
        list.forceActiveFocus()
    }
    focus: true

    ExtensionView {
        id: lines
        place: "page"
        objectName: "extensionRouteModel"
        extensions: Workspace.extensions
        extension: root.extensionId
        view: root.viewName
        // A link's page (an exercise's): opened, or made when it does not exist yet.
        onPageRequested: (page, line) => AppController.openNamedPage(page, line)
        onJournalRequested: (date) => AppController.openJournal(date)
        onViewRequested: (view, params) => AppController.navigate(lines.routeFor(view, params))
    }

    Rectangle {
        anchors.fill: parent
        color: Theme.bg
    }

    ShellExtensionView {
        id: list
        objectName: "extensionRouteLines"
        anchors.fill: parent
        focus: true
        lines: lines
        maximumWidth: root.maximumWidth
        Accessible.name: root.title

        header: Item {
            width: list.width
            // (Nothing in it — a view with its own header —: the gym's page's room above it.)
            height: headerColumn.height > 0 ? headerColumn.y + headerColumn.height + Theme.space3 : Theme.space3

            Column {
                id: headerColumn
                x: list.inset
                y: Theme.narrow ? Theme.space3 : Theme.space5
                width: list.lineWidth
                spacing: Theme.space2

                BText {
                    visible: !lines.hasHeader
                    width: parent.width
                    text: root.title
                    variant: "heading"
                    font.weight: Font.DemiBold
                    elide: Text.ElideRight
                }
                BText {
                    visible: !lines.hasHeader
                    width: parent.width
                    variant: "muted"
                    elide: Text.ElideRight
                    text: Workspace.extensions.revision >= 0 ? qsTr("Extension: %1").arg(Workspace.extensions.title(root.extensionId)) : ""
                }
                BButton {
                    objectName: "extensionRouteBuiltin"
                    visible: root.replaces !== ""
                    size: "small"
                    iconName: "undo-2"
                    text: qsTr("Built-in view")
                    onClicked: AppController.navigate({ view: root.replaces, builtin: true })
                }
                BText {
                    visible: lines.error !== ""
                    width: parent.width
                    text: qsTr("The view could not be drawn: %1").arg(lines.error)
                    color: Theme.danger
                    wrapMode: Text.Wrap
                }
            }
        }
    }

    BEmptyState {
        anchors.centerIn: parent
        width: Math.min(parent.width - 2 * Theme.space6, 440)
        // (The model's count: the lines drawn by Atrament are no delegates of the list.)
        visible: Workspace.extensions.revision >= 0 && lines.count === 0 && lines.error === ""
        iconName: "puzzle"
        title: qsTr("Nothing to show")
        description: qsTr("This view of the extension is not loaded: its page may wait for approval or have an error (Settings → Extensions).")
    }
}
