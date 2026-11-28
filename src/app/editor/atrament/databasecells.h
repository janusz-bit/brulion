#pragma once
// A database view's table as its cursor and its edit walk it (docs/ATRAMENT.md "Database views",
// step (e); the view's part: databasecells.cpp): pure steps over the view's grid, tested without a
// view.
#include <QStringView>

#include <functional>
#include <optional>

namespace brulion::editor::atr {

// A cell of the view: its row (the view's, ViewResultModel's) and column.
struct ViewCell {
    int row = -1;
    int column = -1;
    bool operator==(const ViewCell &) const = default;
};

// The view's table: its columns, the row after (`step` 1) or before (−1) a row in the table's order
// (−1: none; ViewResultModel::neighbourRow) and whether a cell opens a text field
// (DatabaseView.opensField: editable, not a checkbox, a task's status or priority).
struct ViewGrid {
    int columns = 0;
    std::function<int(int row, int step)> neighbour;
    std::function<bool(int row, int column)> opensField;
};

// The cell an edit moves to from `from` (DatabaseView.fieldBeside): `dir` "next" / "previous"
// (Tab: along the row, then the next row), "down" / "up" (the same column), "right" / "left" (the
// same row) — the nearest cell that opens a field; nullopt: none.
std::optional<ViewCell> fieldBeside(const ViewGrid &grid, ViewCell from, QStringView dir);

// The cell the cursor moves to from `from` with keystroke `key` (Keystroke::toString: "right",
// "shift-tab", "ctrl-home"…): any cell, the arrows stopping at the table's edges, Tab / Shift+Tab
// along the rows, Home / End the row's first and last, Ctrl+Home / Ctrl+End the table's; nullopt:
// not a key of the cursor.
std::optional<ViewCell> cellBeside(const ViewGrid &grid, ViewCell from, QStringView key);

} // namespace brulion::editor::atr
