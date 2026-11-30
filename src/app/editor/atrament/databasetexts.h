#pragma once
// What a database view drawn by Atrament says around its layout (docs/ATRAMENT.md "Database views",
// "The block around the view"; databaserows.cpp draws it): pure functions over what its model
// knows, as DatabaseView.qml and QueryBlockView.qml say it, tested without a view.
#include <QString>
#include <QStringList>

namespace brulion::editor::atr {

// What decides a view's notice (ViewResultModel's state).
struct ViewFacts {
    bool ready = false;   // run once
    bool ok = false;      // without an error
    QString error;        // the error, when not ok
    QStringList problems; // a base's problems
    QString notice;       // how it is shown differently ("a map shown as a table")
    bool empty = false;   // no row shown
    bool complete = true; // the notebook indexed
};

// The notice under the view's header (DatabaseView's): the error (in the danger colour), a base's
// problems with the notice, the notice, nothing matching or the notebook still indexed; empty
// while it has not run and when its rows show.
struct DatabaseNotice {
    QString text;
    bool error = false;
};
DatabaseNotice databaseNotice(const ViewFacts &facts);

// How many rows the view's header says (DatabaseView.countText): "3 rows", "2 tasks", "3 of 40
// rows" when limited (not a calendar's: its month shows what it has); empty when not ok.
struct ViewCount {
    bool ok = false;
    int shown = 0;
    int total = 0;
    bool tasks = false;
    bool calendar = false;
};
QString databaseCount(const ViewCount &count);

// The view's header's title: a base's view by its name (`names`, `index` its own), else the
// layout's kind ("Table", "Board", "Gallery", "Calendar", "List").
QString databaseTitle(const QStringList &names, int index, const QString &kind);
QString databaseKindLabel(const QString &kind);
// The layout's icon (DatabaseView.kindIcon): "table", "kanban", "layout-grid", "calendar", "list".
QString databaseKindIcon(const QString &kind);

// The block's header (QueryBlockView's): "Base", "Dataview" or "Query" for the view's language.
QString queryBlockLabel(const QString &language);

} // namespace brulion::editor::atr
