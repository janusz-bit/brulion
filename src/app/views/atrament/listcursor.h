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
#include <string>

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
    // A cursor that follows its model for the view being made in `cx` (whose cursor it is: `member`).
    template<class View>
    ListCursor(atrament::Context<View> &cx, ListCursor View::*member, QAbstractItemModel *m, float estimate)
        : ListCursor(m, estimate)
    {
        follow(cx, member);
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

// A list view's root: the look's background, text colour and family, its focus, and the keys while
// it has it to `View::keyDown(e, cx)` (stopped there when it took them).
template<class View, class Look>
atrament::Div listRoot(atrament::ElementId id, const Look &look, const atrament::FocusHandle &focus,
                       atrament::Context<View> &cx)
{
    const atrament::EntityId entity = cx.entityId();
    const std::u16string family = look.uiFamily;
    return atrament::div()
            .id(id)
            .sizeFull()
            .flexCol()
            .bg(look.background)
            .textColor(look.text)
            .when(!family.empty(), [family](atrament::Div &&d) { return std::move(d).fontFamily(family); })
            .trackFocus(focus)
            .onKeyDown([entity](const atrament::KeyDownEvent &e, atrament::Window &w, atrament::App &a) {
                a.updateEntity<View>(entity, [&](View &v, atrament::Context<View> &c) {
                    if (v.keyDown(e, c))
                        w.stopPropagation();
                });
            });
}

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
