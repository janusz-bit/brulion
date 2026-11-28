pragma ComponentBehavior: Bound
import QtQuick
import Brulion

// BListScrollState — where a list is scrolled, { row (the first one in view), offset (px above
// its top) }, and back there once its rows are there: a kept view made again after ViewKeeper let
// it go (ShellRouteView: viewState() before, restoreViewState() after; docs/UI.md "Navigation").
//
//   ListView { id: list }
//   BListScrollState { id: scrollState; list: list }
//   function viewState(): var { return scrollState.state() }
//   function restoreViewState(state: var): void { scrollState.restore(state) }
QtObject {
    id: root

    property ListView list: null
    /// The row to scroll back to once the list has it (-1: none).
    property int _row: -1
    property real _offset: 0
    property MapHolder _given: MapHolder {}

    /// {} at the top, for an empty list or one whose row in view is not made.
    function state(): var {
        const l = root.list
        if (l === null || l.count === 0 || l.contentY <= l.originY + 1)
            return {}
        const row = l.indexAt(l.width / 2, l.contentY + 1)
        const item = row >= 0 ? l.itemAtIndex(row) : null
        if (item === null)
            return {}
        return { row: row, offset: Math.round(l.contentY - item.y) }
    }
    function restore(state: var): void {
        root._given.map = state
        root._row = root._given.map.row !== undefined ? root._given.map.row : -1
        root._offset = root._given.map.offset !== undefined ? root._given.map.offset : 0
        root.apply()
    }
    /// Scrolls there when the list has the row (its model may compute its rows later).
    function apply(): void {
        const l = root.list
        if (root._row < 0 || l === null || l.count <= root._row)
            return
        const row = root._row
        root._row = -1
        l.positionViewAtIndex(row, ListView.Beginning)
        const bottom = Math.max(l.originY, l.originY + l.contentHeight - l.height)
        l.contentY = Math.min(l.contentY + root._offset, bottom)
    }
    property Connections _rows: Connections {
        target: root.list
        function onCountChanged(): void { root.apply() }
    }
}
