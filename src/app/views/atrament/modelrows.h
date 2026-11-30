// ModelRows — a list model's rows as a measured list's heights (docs/ATRAMENT.md "The views in
// Atrament (M3)"): a view drawn by Atrament keeps one per list. It follows the model's signals —
// rows inserted, removed or moved (the list's anchor following its row), the model reset, a row's
// data changed (its height an estimate again, measured in the next frame that shows it) — and
// tells `changed` after each (the view draws again; `rowsWent`: rows went, a current row may be
// gone).
#pragma once

#include "ui/atrament.h"
#include "ui/measuredlist.h"

#include <QAbstractItemModel>
#include <QByteArray>
#include <QHash>
#include <QMetaObject>
#include <QPointer>

#include <functional>
#include <string_view>
#include <vector>

namespace brulion::views::atr {

// The first row of `model` whose `role` is `value` (−1: none, no model).
inline int rowWhere(const QAbstractItemModel *model, int role, const QVariant &value)
{
    const int count = model ? model->rowCount() : 0;
    for (int r = 0; r < count; ++r)
        if (model->index(r, 0).data(role) == value)
            return r;
    return -1;
}

// A model's roles by their names (a view that reads any model with them: the role's number by name).
inline QHash<QByteArray, int> rolesByName(const QAbstractItemModel *model)
{
    QHash<QByteArray, int> roles;
    const QHash<int, QByteArray> names = model ? model->roleNames() : QHash<int, QByteArray>();
    for (auto it = names.cbegin(); it != names.cend(); ++it)
        roles.insert(it.value(), it.key());
    return roles;
}

class ModelRows {
public:
    explicit ModelRows(float estimate)
        : m_estimate(estimate)
    {
    }
    ~ModelRows();
    ModelRows(const ModelRows &) = delete;
    ModelRows &operator=(const ModelRows &) = delete;

    void follow(QAbstractItemModel *model, std::function<void(bool rowsWent)> changed);
    // follow() for the view entity `cx` is: each change draws it again, `rowsWent(view)` first when
    // rows went (a current row may be gone).
    template<class View, class F>
    void followFor(QAbstractItemModel *model, atrament::Context<View> &cx, F rowsWent)
    {
        atrament::App *app = &cx.app();
        const atrament::EntityId id = cx.entityId();
        follow(model, [app, id, rowsWent](bool went) {
            app->updateEntity<View>(id, [&](View &v, atrament::Context<View> &c) {
                if (went)
                    rowsWent(v);
                c.notify();
            });
        });
    }
    atrament::RowHeights &heights() { return m_heights; }
    const atrament::RowHeights &heights() const { return m_heights; }
    atrament::ListHandle &list() { return m_list; }
    // The next frame shows `row` at `position` (reveal: the least scroll that does); false: no such row.
    bool show(int row, atrament::ListPosition position);
    bool reveal(int row) { return show(row, atrament::ListPosition::Nearest); }
    // Every height an estimate again (another look).
    void remeasure() { m_heights.markAllEstimated(); }
    // A view's new look: its rows measured again, the view drawn again.
    template<class Look, class Cx>
    void restyle(Look &field, Look look, Cx &cx)
    {
        field = std::move(look);
        remeasure();
        cx.notify();
    }

private:
    void shifted(int first, int last, bool in);
    void moved(int first, int last, int destination);
    void reset();
    void dataChanged(int first, int last);

    QPointer<QAbstractItemModel> m_model;
    float m_estimate;
    atrament::RowHeights m_heights;
    atrament::ListHandle m_list;
    std::function<void(bool)> m_changed;
    std::vector<QMetaObject::Connection> m_connections;
};

// A view's root over its rows' list (the tasks', the agenda's): its focus and keys — V::keyDown(e,
// window, cx), a key it handles goes no further —, the list of `rows` by their heights and scroll,
// each row V::renderRow's, the list named `label` for screen readers. (V befriends the function.)
template<class V>
atrament::Div keyedList(V *view, atrament::EntityId id, const atrament::FocusHandle &focus, ModelRows &rows,
                        std::u16string_view name, std::u16string_view label)
{
    return atrament::div()
            .id(name)
            .sizeFull()
            .flexCol()
            .trackFocus(focus)
            .onKeyDown([id](const atrament::KeyDownEvent &e, atrament::Window &w, atrament::App &a) {
                a.updateEntity<V>(id, [&](V &v, atrament::Context<V> &c) {
                    if (v.keyDown(e, w, c))
                        w.stopPropagation();
                });
            })
            .child(atrament::list(name, rows.heights(),
                                  [view](std::size_t row, atrament::Window &, atrament::App &) -> atrament::AnyElement {
                                      return view->renderRow(row);
                                  })
                           .trackScroll(rows.list())
                           .ariaLabel(label)
                           .flex1());
}

} // namespace brulion::views::atr
