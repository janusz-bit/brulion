// A database view's new row drawn by Atrament (docs/ATRAMENT.md "Database views", "+"; DatabaseView's
// addRow field): "+" in the view's header — a calendar's day clicked beside its pills too — opens a
// field for the new row's title under the view, with the keys. Enter makes the row
// (ViewResultModel::addRow: a page in the view's folder with its tag, a board column's or a day's
// value, or a task) and closes the field; Escape, an empty title or the field left drop it. One
// field for the page, `m_viewAdding` the view it is under.
#include "mediarows_p.h"

#include "blocklistmodel.h"
#include "pagecontroller.h"

namespace brulion::editor::atr {

namespace at = brulion::atrament;
using namespace Qt::StringLiterals;

void PageView::startViewAdding(int row, int group, int day, at::Context<PageView> &cx)
{
    ViewResultModel *model = databaseModel(row);
    if (!model || !model->canAddRow())
        return;
    endViewCells(cx); // (another view's new row's field: its title made into its row)
    if (m_controller) {
        m_controller->setSelectedRow(-1);
        m_controller->stopEditing();
    }
    m_viewAdding = {m_model->uidAt(row), group, day};
    if (!m_viewAddInput) {
        at::TextInputOptions options;
        options.caretColor = m_editCaret;
        options.selectionColor = m_editSelection;
        m_viewAddInput = cx.newEntity<at::TextInput>(std::move(options));
        m_viewAddSubmitted = cx.subscribe<at::TextInput::Submitted>(
                *m_viewAddInput, [](PageView &v, const at::TextInput::Submitted &, at::Context<PageView> &c) {
                    v.finishViewAdding(true, c);
                });
    }
    const QString placeholder = model->type() == u"tasks" ? translated("DatabaseView", "New task")
                                                         : translated("DatabaseView", "Title of the new page");
    m_viewAddInput->update(cx.app(), [&](at::TextInput &t, at::Context<at::TextInput> &c) {
        t.setColors(m_editCaret, m_editSelection, c);
        t.setPlaceholder(u16View(placeholder), c);
        t.setLabel(u16View(placeholder), c);
        t.setText(u"", c);
        t.clearUndo();
    });
    for (const std::unique_ptr<at::Window> &w : cx.app().windows())
        if (w->drewEntity(cx.entityId()))
            m_viewAddInput->read(cx.app()).focusHandle().focus(*w);
    cx.notify();
}

// The field closed: its title made into a row when `commit` (an empty one makes none); a row that
// could not be made is told as an edit's error.
void PageView::finishViewAdding(bool commit, at::Context<PageView> &cx)
{
    if (!m_viewAdding.uid) // (its field made by startViewAdding)
        return;
    const ViewAdding adding = m_viewAdding;
    m_viewAdding = {};
    cx.notify();
    const QString title = closeInput(*m_viewAddInput, cx.app()).trimmed();
    const int row = m_model->rowOfUid(adding.uid);
    ViewResultModel *model = row >= 0 ? viewModel(adding.uid) : nullptr;
    if (!commit || title.isEmpty() || !model)
        return;
    if (!model->addRow(title, adding.group, adding.day).value(u"ok"_s).toBool() && onDatabaseEdited)
        onDatabaseEdited(row, {{u"ok"_s, false}, {u"error"_s, translated("DatabaseView", "The new row could not be made.")}});
}

// The field under the view `uid` while it takes a new row's title: Enter (the field's Submitted, a
// word being composed committed first) makes it, Escape drops it.
std::optional<at::AnyElement> PageView::viewAddField(quint64 uid)
{
    if (m_viewAdding.uid != uid || !m_viewAddInput)
        return std::nullopt;
    const at::EntityId selfId = m_selfId;
    return at::div()
            .id(u"newRow")
            .wFull()
            .maxW(360)
            .px(8)
            .py(4)
            .border(1)
            .borderColor(m_mediaLook.borderStrong)
            .rounded(m_mediaLook.radiusSm)
            .bg(m_tableLook.input)
            .captureKeyDown([selfId](const at::KeyDownEvent &e, at::Window &w, at::App &a) {
                if (e.keystroke.key != u"escape")
                    return;
                a.updateEntity<PageView>(selfId, [](PageView &v, at::Context<PageView> &c) { v.finishViewAdding(false, c); });
                w.stopPropagation();
            })
            .child(*m_viewAddInput);
}

// "+" of the view's header (not a board's: its columns have their own): a new task or page.
at::AnyElement PageView::databaseAddTool(std::size_t row, const ViewResultModel &model)
{
    const at::EntityId selfId = m_selfId;
    const QString label = model.type() == u"tasks" ? translated("DatabaseView", "New task")
                                                  : translated("DatabaseView", "New page");
    return databaseToolBox(u"plus"_s, label, u"addRow"_s).onClick([selfId, row](const at::ClickEvent &, at::Window &, at::App &a) {
        a.updateEntity<PageView>(selfId, [row](PageView &v, at::Context<PageView> &c) { v.startViewAdding(int(row), -1, -1, c); });
    });
}

} // namespace brulion::editor::atr
