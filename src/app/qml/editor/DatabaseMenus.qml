pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import Brulion

// DatabaseMenus — a database view's menus (docs/UI.md "Database views"), shared by DatabaseView and
// by the views Atrament draws on a page (EditorAtramentPage, AtramentView.databaseMenuRequested): a
// base's views, the columns (add one — suggested or typed —, hide one, the sort removed), a column's
// header (sort, move, hide), a task's status or priority. `results` is the view's model; what the
// menus change goes to it, except a status or a priority chosen: told by `choiceChosen`, so its
// owner writes it and reports the answer as its other edits.
Item {
    id: root

    property ViewResultModel results
    property string language: "query"
    /// A task's status or priority chosen for the cell (`value` as ViewResultModel.editCell takes it).
    signal choiceChosen(int row, int column, string value)
    /// The status or priority menu closed (chosen or not).
    signal choiceClosed()
    /// The status or priority menu (the self-tests).
    final readonly property BMenu choice: choiceMenu

    // Each opens at (x, y) of `parent`, or at the pointer when `parent` is null.
    function openViews(parent: Item, x: real, y: real): void {
        root.place(viewsMenu, parent, x, y)
    }
    function openColumns(parent: Item, x: real, y: real): void {
        root.place(columnsMenu, parent, x, y)
    }
    function openHeader(column: int, parent: Item, x: real, y: real): void {
        headerMenu.column = column
        root.place(headerMenu, parent, x, y)
    }
    function openChoice(row: int, column: int, status: bool, parent: Item, x: real, y: real): void {
        choiceMenu.row = row
        choiceMenu.column = column
        choiceMenu.status = status
        root.place(choiceMenu, parent, x, y)
    }
    function place(menu: BMenu, parent: Item, x: real, y: real): void {
        if (parent === null)
            menu.popup()
        else
            menu.popup(parent, x, y)
    }

    readonly property list<string> noSuggestions: []
    function suggestions(): list<string> {
        if (root.results === null || root.results.revision < 0)
            return root.noSuggestions
        return root.results.columnSuggestions()
    }

    BMenu {
        id: viewsMenu
        objectName: "viewViewsMenu"
        Instantiator {
            model: root.results !== null ? root.results.viewEntries : root.noSuggestions
            delegate: BMenuItem {
                required property string name
                required property int view
                text: name
                checkable: true
                checked: root.results !== null && view === root.results.viewIndex
                onTriggered: root.results.viewIndex = view
            }
            onObjectAdded: (index, object) => viewsMenu.insertItem(index, object as Item)
            onObjectRemoved: (index, object) => viewsMenu.removeItem(object as Item)
        }
    }

    BMenu {
        id: columnsMenu
        objectName: "viewColumnsMenuPopup"
        BMenu {
            id: addColumnMenu
            title: qsTr("Add column")
            iconName: "plus"
            Instantiator {
                model: root.suggestions()
                delegate: BMenuItem {
                    required property string modelData
                    text: modelData
                    onTriggered: root.results.addColumn(modelData)
                }
                onObjectAdded: (index, object) => addColumnMenu.insertItem(index, object as Item)
                onObjectRemoved: (index, object) => addColumnMenu.removeItem(object as Item)
            }
            BMenuSeparator {}
            BMenuItem {
                text: qsTr("Other…")
                onTriggered: columnField.open()
            }
        }
        BMenu {
            id: hideColumnMenu
            title: qsTr("Hide column")
            iconName: "eye-off"
            Instantiator {
                model: root.results !== null ? root.results.columnModel : null
                delegate: BMenuItem {
                    required property string label
                    required property int number
                    text: label
                    onTriggered: root.results.hideColumn(number)
                }
                onObjectAdded: (index, object) => hideColumnMenu.insertItem(index, object as Item)
                onObjectRemoved: (index, object) => hideColumnMenu.removeItem(object as Item)
            }
        }
        BMenuItem {
            text: qsTr("Remove the sort")
            iconName: "arrow-down"
            onTriggered: root.results.sortBy(-1, false)
        }
    }

    /// The menu of a column's header: sort, move, hide.
    BMenu {
        id: headerMenu
        objectName: "viewHeaderMenu"
        property int column: -1
        BMenuItem { text: qsTr("Sort ascending"); iconName: "arrow-up"; onTriggered: root.results.sortBy(headerMenu.column, false) }
        BMenuItem { text: qsTr("Sort descending"); iconName: "arrow-down"; onTriggered: root.results.sortBy(headerMenu.column, true) }
        BMenuSeparator {}
        BMenuItem { text: qsTr("Move left"); iconName: "chevron-left"; onTriggered: root.results.moveColumn(headerMenu.column, headerMenu.column - 1) }
        BMenuItem { text: qsTr("Move right"); iconName: "chevron-right"; onTriggered: root.results.moveColumn(headerMenu.column, headerMenu.column + 1) }
        BMenuSeparator {}
        BMenuItem { text: qsTr("Hide column"); iconName: "eye-off"; onTriggered: root.results.hideColumn(headerMenu.column) }
    }

    /// A task's status or priority.
    BMenu {
        id: choiceMenu
        objectName: "viewChoiceMenu"
        property int row: -1
        property int column: -1
        property bool status: true
        onClosed: root.choiceClosed()
        function choose(value: string): void {
            root.choiceChosen(choiceMenu.row, choiceMenu.column, value)
        }
        BMenuItem { visible: choiceMenu.status; text: qsTr("To do"); onTriggered: choiceMenu.choose("todo") }
        BMenuItem { visible: choiceMenu.status; text: qsTr("In progress"); onTriggered: choiceMenu.choose("doing") }
        BMenuItem { visible: choiceMenu.status; text: qsTr("Done"); onTriggered: choiceMenu.choose("done") }
        BMenuItem { visible: choiceMenu.status; text: qsTr("Deferred"); onTriggered: choiceMenu.choose("deferred") }
        BMenuItem { visible: choiceMenu.status; text: qsTr("Cancelled"); onTriggered: choiceMenu.choose("cancelled") }
        BMenuItem { visible: !choiceMenu.status; text: qsTr("Highest"); onTriggered: choiceMenu.choose("highest") }
        BMenuItem { visible: !choiceMenu.status; text: qsTr("High"); onTriggered: choiceMenu.choose("high") }
        BMenuItem { visible: !choiceMenu.status; text: qsTr("Medium"); onTriggered: choiceMenu.choose("medium") }
        BMenuItem { visible: !choiceMenu.status; text: qsTr("Normal"); onTriggered: choiceMenu.choose("") }
        BMenuItem { visible: !choiceMenu.status; text: qsTr("Low"); onTriggered: choiceMenu.choose("low") }
        BMenuItem { visible: !choiceMenu.status; text: qsTr("Lowest"); onTriggered: choiceMenu.choose("lowest") }
    }

    /// A column's name typed ("koszt", "Brutto = koszt * 1.23").
    BDialog {
        id: columnField
        title: qsTr("Add column")
        acceptText: qsTr("Add")
        acceptEnabled: Js.trim(columnName.text) !== ""
        initialFocusItem: columnName
        onAccepted: root.results.addColumn(columnName.text)
        onOpened: columnName.text = ""
        BTextField {
            id: columnName
            objectName: "viewColumnName"
            Layout.fillWidth: true
            placeholderText: root.language === "base" ? qsTr("A property, e.g. status or formula.total") : qsTr("A property, or Label = expression")
            accessibleName: placeholderText
            onAccepted: columnField.accept()
        }
    }
}
