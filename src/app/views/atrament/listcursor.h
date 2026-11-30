// The current row of a view's list — All pages, Tags (docs/ATRAMENT.md "Views of the notebook") —
// over its model's rows: one rule for the lists that hand the keyboard back to a filter above them.
#pragma once

#include "modelrows.h"

#include <QAbstractItemModel>
#include <QPointer>
#include <QString>
#include <QVariantMap>

#include <algorithm>
#include <optional>

namespace brulion::views::atr {

// ↓ (`step` 1) or ↑ (−1) from `current` (−1: none) in a list of `count` rows: the row to make
// current (the ends stay), the current one when there are no rows; nullopt for ↑ on the first —
// the keyboard goes back to the filter.
inline std::optional<int> steppedRow(int current, int step, int count)
{
    if (step < 0 && current <= 0)
        return std::nullopt;
    return count > 0 ? std::clamp(current + step, 0, count - 1) : current;
}

// A view's model, its rows as the list's heights and its current row (kept on the list when rows go).
struct ListCursor {
    ListCursor(QAbstractItemModel *m, float estimate)
        : model(m)
        , rows(estimate)
    {
    }
    // The model followed for the view in `cx` (whose cursor is `member`): each change draws it again.
    template<class View>
    void follow(atrament::Context<View> &cx, ListCursor View::*member)
    {
        rows.followFor(model, cx, [member](View &v) { (v.*member).keepOnTheList(); });
    }
    int count() const { return model ? model->rowCount() : 0; }
    void keepOnTheList() { current = std::min(current, count() - 1); }
    std::optional<int> stepped(int step) const { return steppedRow(current, step, count()); }
    // `row` current, shown by the next frame.
    void reveal(int row)
    {
        current = row;
        rows.reveal(row);
    }

    QPointer<QAbstractItemModel> model;
    ModelRows rows;
    int current = -1;
};

// ↓ / ↑ in the list of `view` (its `cursor`): the next / previous row current and shown (the view's
// revealRow), ↑ on the first asking the view's host for "up" (onAction: the keyboard to the filter).
template<class View>
void stepList(View &view, const ListCursor &cursor, int step, atrament::Context<View> &cx)
{
    const std::optional<int> row = cursor.stepped(step);
    if (!row) {
        if (view.onAction)
            view.onAction(QStringLiteral("up"), {});
    } else if (*row >= 0) {
        view.revealRow(*row, cx);
    }
}

} // namespace brulion::views::atr
