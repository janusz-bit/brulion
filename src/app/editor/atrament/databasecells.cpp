// A database view's table edited by Atrament (docs/ATRAMENT.md "Database views", step (e)): the
// steps of databasecells.h, and PageView's cursor over a view's cells with its cell's edit — a
// one-line field over the cell, written through ViewResultModel::editCell, the model held while it
// is open so its rows stay where the field is.
#include "databasecells.h"

#include "mediarows_p.h"

#include "blocklistmodel.h"
#include "pagecontroller.h"

#include "io/tablecells.h"

using namespace Qt::StringLiterals;

namespace brulion::editor::atr {

namespace {

// The row at the end of the table on the side of `step`, from `row`.
int lastRowFrom(const ViewGrid &grid, int row, int step)
{
    for (int next = grid.neighbour(row, step); next >= 0; next = grid.neighbour(row, step))
        row = next;
    return row;
}

// Cell (row, column); nullopt when the row is −1 (past the table's first or last).
std::optional<ViewCell> cellAt(int row, int column)
{
    return row >= 0 ? std::optional<ViewCell>(ViewCell{row, column}) : std::nullopt;
}

// A way to step: `rows` in the column (the table's order), else `columns` along the row — on into
// the next or previous row when it `wraps` (Tab).
struct Way {
    int rows = 0;
    int columns = 0;
    bool wraps = false;
    bool valid() const { return rows != 0 || columns != 0; }
};

// One step of `way` from `at`; nullopt past the table's edge.
std::optional<ViewCell> stepFrom(const ViewGrid &grid, ViewCell at, Way way)
{
    if (way.rows != 0)
        return cellAt(grid.neighbour(at.row, way.rows), at.column);
    const int column = at.column + way.columns;
    if (column >= 0 && column < grid.columns)
        return ViewCell{at.row, column};
    if (!way.wraps)
        return std::nullopt;
    return cellAt(grid.neighbour(at.row, way.columns), way.columns > 0 ? 0 : grid.columns - 1);
}

Way wayOf(QStringView dir)
{
    static const struct {
        QStringView dir;
        Way way;
    } ways[] = {{u"next", {0, 1, true}}, {u"previous", {0, -1, true}},
                {u"right", {0, 1}},      {u"left", {0, -1}},
                {u"down", {1, 0}},       {u"up", {-1, 0}}};
    for (const auto &w : ways)
        if (dir == w.dir)
            return w.way;
    return {};
}

} // namespace

std::optional<ViewCell> fieldBeside(const ViewGrid &grid, ViewCell from, QStringView dir)
{
    const Way way = wayOf(dir);
    if (!way.valid())
        return std::nullopt;
    for (std::optional<ViewCell> at = stepFrom(grid, from, way); at; at = stepFrom(grid, *at, way))
        if (grid.opensField(at->row, at->column))
            return at;
    return std::nullopt;
}

std::optional<ViewCell> cellBeside(const ViewGrid &grid, ViewCell from, QStringView key)
{
    static const struct {
        QStringView key;
        QStringView dir;
    } arrows[] = {{u"right", u"right"}, {u"left", u"left"}, {u"down", u"down"},
                  {u"up", u"up"},       {u"tab", u"next"},  {u"shift-tab", u"previous"}};
    for (const auto &a : arrows)
        if (key == a.key)
            return stepFrom(grid, from, wayOf(a.dir)).value_or(from);
    if (key == u"home")
        return ViewCell{from.row, 0};
    if (key == u"end")
        return ViewCell{from.row, grid.columns - 1};
    if (key == u"ctrl-home")
        return ViewCell{lastRowFrom(grid, from.row, -1), 0};
    if (key == u"ctrl-end")
        return ViewCell{lastRowFrom(grid, from.row, 1), grid.columns - 1};
    return std::nullopt;
}

// ---- the view's cursor and edit -------------------------------------------------------------

namespace {

namespace at = brulion::atrament;

QString qstr(std::u16string_view s)
{
    return QString(reinterpret_cast<const QChar *>(s.data()), qsizetype(s.size()));
}

// Editing the cell opens a text field (DatabaseView.opensField).
bool opensField(const ViewResultModel &model, int row, int column)
{
    if (!model.cellEditable(row, column))
        return false;
    const QString type = model.columnType(column);
    return type != u"checkbox" && type != u"status" && type != u"priority";
}

bool isMenuType(const QString &type)
{
    return type == u"status" || type == u"priority";
}

bool within(int v, int a, int b)
{
    return v >= std::min(a, b) && v <= std::max(a, b);
}

bool noCommand(const at::Modifiers &m)
{
    return !m.control && !m.alt && !m.platform;
}

// Ctrl (⌘ on a Mac) with `letter` alone.
bool command(const at::Keystroke &k, std::u16string_view letter)
{
    return (k.modifiers.control || k.modifiers.platform) && !k.modifiers.alt && !k.modifiers.shift && k.key == letter;
}

// A key with Shift that stretches the rectangle: the arrows, Home and End.
bool stretches(const at::Keystroke &k)
{
    static const std::u16string_view keys[] = {u"left", u"right", u"up", u"down", u"home", u"end"};
    return k.modifiers.shift && noCommand(k.modifiers)
           && std::find(std::begin(keys), std::end(keys), k.key) != std::end(keys);
}

// A typed character (not a control character), without Ctrl, Alt or the platform key.
bool types(const at::Keystroke &k)
{
    return !k.keyChar.empty() && k.keyChar.front() >= 0x20 && k.keyChar.front() != 0x7f && noCommand(k.modifiers);
}

// The cursor's commands (no field open).
enum class CursorKey { None, End, Activate, All, Copy };

CursorKey cursorKeyOf(const at::Keystroke &k, bool checkbox)
{
    const std::u16string name = k.toString();
    if (name == u"escape")
        return CursorKey::End;
    if (name == u"enter" || name == u"f2" || (name == u"space" && checkbox))
        return CursorKey::Activate;
    if (command(k, u"a"))
        return CursorKey::All;
    return command(k, u"c") ? CursorKey::Copy : CursorKey::None;
}

// What a key does in the field: "enter", "escape" or the way the edit moves (fieldBeside's: Tab
// "next", Shift+Tab "previous", the arrows; ← / → only with the caret at the text's start / end);
// empty: the field's own key.
QStringView fieldKeyWay(const at::Keystroke &k, at::InputHandler::Selection selection, int length)
{
    enum Edge { Any, Start, End };
    static const struct {
        std::u16string_view key;
        QStringView way;
        Edge edge;
    } keys[] = {{u"enter", u"enter", Any},        {u"escape", u"escape", Any}, {u"tab", u"next", Any},
                {u"shift-tab", u"previous", Any}, {u"down", u"down", Any},     {u"up", u"up", Any},
                {u"left", u"left", Start},        {u"right", u"right", End}};
    if (!noCommand(k.modifiers))
        return {};
    const std::u16string name = k.toString();
    const bool caret = selection.anchor == selection.focus;
    for (const auto &e : keys)
        if (name == e.key)
            return e.edge == Any || (caret && selection.focus == (e.edge == Start ? 0 : length)) ? e.way
                                                                                                 : QStringView();
    return {};
}

} // namespace

PageView::ViewState PageView::viewState() const
{
    const ViewCellState &s = m_viewCellState;
    const ViewDragState &d = m_viewDrag;
    ViewState state;
    // (A block gone, or none: uid 0, row −1.)
    if (const int row = rowOfView(s.uid); row >= 0)
        state.cells = {row, s.anchor.row, s.anchor.column, s.cursor.row, s.cursor.column, s.editing};
    if (const int row = rowOfView(d.uid); row >= 0)
        state.drag = {row, d.viewRow, d.from, d.moving ? d.target : -1, d.moving};
    return state;
}

quint64 PageView::openViewUid() const
{
    return m_viewCellState.editing ? m_viewCellState.uid : 0;
}

ViewResultModel *PageView::viewModel(quint64 uid) const
{
    return m_media ? modelOf(m_media->views, uid) : nullptr;
}

quint64 PageView::viewKeyOf(quint64 block, int embed)
{
    // (An embed's key mixed from the block's and its index: never the block's own, never 0.)
    return embed < 0 ? block : (block ^ (0x9E3779B97F4A7C15ull * quint64(embed + 1))) | (quint64(1) << 63);
}

bool PageView::drawsView(quint64 key) const
{
    const int row = rowOfView(key);
    if (row < 0)
        return false;
    const auto it = m_media->views.find(key);
    // (A block's view: drawsDatabase; an embedded one: its row drawn, the view not the QML one's.)
    if (it == m_media->views.end() || it->second.embed < 0)
        return drawsDatabase(row);
    return drawsRow(row) && !it->second.qml;
}

int PageView::rowOfView(quint64 key) const
{
    if (!m_model)
        return -1;
    const auto it = m_media ? m_media->views.find(key) : decltype(m_media->views)::iterator{};
    return m_model->rowOfUid(m_media && it != m_media->views.end() && it->second.block ? it->second.block : key);
}

ViewGrid PageView::viewGrid(ViewResultModel *model) const
{
    ViewGrid grid;
    grid.columns = model->columnModel()->rowCount();
    grid.neighbour = [model](int row, int step) { return model->neighbourRow(row, step); };
    grid.opensField = [model](int row, int column) { return opensField(*model, row, column); };
    return grid;
}

PageView::ViewCellMark PageView::viewCellMark(quint64 uid, ViewCell cell) const
{
    const ViewCellState &s = m_viewCellState;
    if (s.uid != uid)
        return {};
    ViewCellMark mark;
    mark.picked = within(cell.row, s.anchor.row, s.cursor.row) && within(cell.column, s.anchor.column, s.cursor.column);
    mark.tinted = mark.picked && s.anchor != s.cursor;
    mark.cursor = s.cursor == cell;
    mark.edited = mark.cursor && s.editing && m_viewInput;
    return mark;
}

void PageView::viewCellClicked(quint64 uid, ViewCell cell, const at::ClickEvent &click,
                               at::Context<PageView> &cx)
{
    // Shift+click: the rectangle's end (its anchor the cursor's).
    if (click.down.modifiers.shift && m_viewCellState.uid == uid) {
        finishViewEdit(true, cx);
        m_viewCellState.cursor = cell;
        cx.notify();
    } else if (ViewResultModel *model = viewModel(uid)) { // (drawn: its model there)
        activateViewCell(uid, *model, cell, nullptr, cx);
    }
}

// A click, Enter or a typed character (`typed`) on a cell: its field edited, a checkbox toggled, a
// status's or priority's menu asked for under the cell (the cursor on it); a cell that cannot be
// edited only gets the cursor.
void PageView::activateViewCell(quint64 uid, ViewResultModel &model, ViewCell cell, const QString *typed,
                                at::Context<PageView> &cx)
{
    finishViewEdit(true, cx); // (another cell's edit written first)
    const QString type = model.columnType(cell.column);
    const bool editable = model.cellEditable(cell.row, cell.column);
    takeViewCursor(uid, cell, cx);
    if (editable && isMenuType(type)) {
        const std::optional<at::Rect> b = viewCellBounds(uid, cell.row, cell.column);
        askDatabaseMenu(uid, u"choice"_s,
                        {{u"row"_s, cell.row}, {u"column"_s, cell.column}, {u"status"_s, type == u"status"}},
                        b ? at::Point{b->left(), b->bottom()} : at::Point{});
        return;
    }
    if (!editable)
        return;
    if (type != u"checkbox") {
        startViewEdit(model, typed, cx);
        return;
    }
    const bool checked = model.cellValue(cell.row, cell.column) == QVariant(true);
    tellDatabaseEdited(model.editCell(cell.row, cell.column, !checked));
}

// The cursor on `cell` of the view in block `uid`: no block or Markdown table cell edited or
// selected meanwhile.
void PageView::takeViewCursor(quint64 uid, ViewCell cell, at::Context<PageView> &cx)
{
    finishViewAdding(true, cx);
    if (m_cellUid)
        stopEditingCell(cx);
    clearCellSelection(cx);
    if (m_controller) {
        m_controller->setSelectedRow(-1);
        m_controller->stopEditing();
    }
    m_viewCellState = {uid, cell, cell, false};
    cx.notify();
}

void PageView::startViewEdit(ViewResultModel &model, const QString *typed, at::Context<PageView> &cx)
{
    ViewCellState &s = m_viewCellState;
    if (!m_viewInput) {
        at::TextInputOptions options;
        options.caretColor = m_editCaret;
        options.selectionColor = m_editSelection;
        m_viewInput = cx.newEntity<at::TextInput>(std::move(options));
        // (An input method's Enter while a word is composed: the field's own Submitted.)
        m_viewSubmitted = cx.subscribe<at::TextInput::Submitted>(
                *m_viewInput, [](PageView &v, const at::TextInput::Submitted &, at::Context<PageView> &c) {
                    v.finishViewEdit(true, c);
                });
    }
    s.anchor = s.cursor;
    s.editing = true;
    // (Its rows stay while the field is open: the edit goes to the row it was opened on.)
    model.hold(m_viewHolder.get());
    const std::u16string text(u16View(typed ? *typed : model.cellEditText(s.cursor.row, s.cursor.column)));
    const QString label = model.columnLabel(s.cursor.column);
    m_viewInput->update(cx.app(), [&](at::TextInput &t, at::Context<at::TextInput> &c) {
        t.setColors(m_editCaret, m_editSelection, c);
        t.setLabel(u16View(label), c);
        t.setText(text, c);
        // Typed: the caret after the character; else all of it selected (DatabaseView's field).
        t.setSelection(typed ? int(text.size()) : 0, int(text.size()), c);
        t.clearUndo();
    });
    for (const std::unique_ptr<at::Window> &w : cx.app().windows())
        if (w->drewEntity(cx.entityId()))
            m_viewInput->read(cx.app()).focusHandle().focus(*w);
    cx.notify();
    if (onEditingStarted)
        onEditingStarted();
}

// A field's text (a word being composed committed), its keyboard gone: a cell's or a new row's.
QString PageView::closeInput(at::Entity<at::TextInput> &input, at::App &app)
{
    if (input.read(app).markedRange())
        input.update(app, [](at::TextInput &t, at::Context<at::TextInput> &c) { t.unmark(c); });
    const QString text = qstr(input.read(app).text());
    for (const std::unique_ptr<at::Window> &w : app.windows())
        if (input.read(app).focusHandle().isFocused(*w))
            w->blur();
    return text;
}

// The edit ends: its text written when `commit` and changed, the field's keyboard gone, the model
// released (and run again when an edit asked for it).
void PageView::finishViewEdit(bool commit, at::Context<PageView> &cx)
{
    ViewCellState &s = m_viewCellState;
    if (!s.editing || !m_viewInput)
        return;
    s.editing = false;
    const QString text = closeInput(*m_viewInput, cx.app());
    cx.notify();
    // (Kept while the field is open: keepModel.)
    ViewResultModel &model = *viewModel(s.uid);
    if (commit && text != model.cellEditText(s.cursor.row, s.cursor.column))
        tellDatabaseEdited(model.editCell(s.cursor.row, s.cursor.column, text));
    model.release(m_viewHolder.get());
}

void PageView::tellDatabaseEdited(const QVariantMap &answer)
{
    tellViewEdited(m_viewCellState.uid, answer);
}

// An edit of the view `key` told to the host for its block's row (an embedded base's: its embed's
// index in the answer, `embed`, so the toast's Undo acts on that view's model).
void PageView::tellViewEdited(quint64 key, QVariantMap answer)
{
    if (const int embed = embedOfView(key); embed >= 0)
        answer.insert(u"embed"_s, embed);
    if (onDatabaseEdited)
        onDatabaseEdited(rowOfView(key), answer);
}

int PageView::embedOfView(quint64 key) const
{
    const auto it = m_media ? m_media->views.find(key) : decltype(m_media->views)::iterator{};
    return m_media && it != m_media->views.end() ? it->second.embed : -1;
}

// Tab, the arrows in the field: its text written, the next cell that opens a field edited; Tab
// with none left ends the edit as Enter does, an arrow stays in the field.
void PageView::moveViewEdit(QStringView dir, at::Context<PageView> &cx)
{
    ViewCellState &s = m_viewCellState;
    ViewResultModel &model = *viewModel(s.uid); // (kept while the field is open)
    const std::optional<ViewCell> to = fieldBeside(viewGrid(&model), s.cursor, dir);
    if (!to) {
        if (dir == u"next" || dir == u"previous")
            finishViewEdit(true, cx);
        return;
    }
    finishViewEdit(true, cx);
    s.cursor = *to;
    startViewEdit(model, nullptr, cx);
}

void PageView::endViewCells(at::Context<PageView> &cx)
{
    finishViewAdding(true, cx); // (a new row's field left: its title made into the row)
    if (!m_viewCellState.uid)
        return;
    finishViewEdit(true, cx);
    m_viewCellState = {};
    cx.notify();
}

// Ctrl+C: the rectangle's cells (their plain text) as TSV, told as a Markdown table's copy is.
void PageView::copyViewCells(ViewResultModel *model)
{
    const ViewCellState &s = m_viewCellState;
    QList<QStringList> records;
    for (int r = std::min(s.anchor.row, s.cursor.row); r <= std::max(s.anchor.row, s.cursor.row); ++r) {
        QStringList fields;
        for (int c = std::min(s.anchor.column, s.cursor.column); c <= std::max(s.anchor.column, s.cursor.column); ++c)
            fields.append(model->cellText(r, c));
        records.append(fields);
    }
    tellCopied(m_controller->copyText(io::recordsToTsv(records)), int(records.size() * records.first().size()), false);
}

// The view's results run again (fewer rows, a column hidden): the cursor kept on its row and
// column, clamped; none left: it ends.
void PageView::clampViewCells(quint64 uid, ViewResultModel *model)
{
    ViewCellState &s = m_viewCellState;
    if (s.uid != uid || s.editing)
        return;
    const int rows = model->rowCount();
    const int columns = model->columnModel()->rowCount();
    if (rows <= 0 || columns <= 0) {
        s = {};
        return;
    }
    for (ViewCell *c : {&s.anchor, &s.cursor})
        *c = {std::clamp(c->row, 0, rows - 1), std::clamp(c->column, 0, columns - 1)};
}

// The model of the view the cursor is on, while Atrament draws it (else the cursor ends: its row
// gone, or the QML view's).
ViewResultModel *PageView::cursorModel()
{
    ViewResultModel *model = drawsView(m_viewCellState.uid) ? viewModel(m_viewCellState.uid) : nullptr;
    if (!model)
        m_viewCellState = {};
    return model;
}

// The cursor's keys (no field open): the page's key layer asks them before a Markdown table's.
bool PageView::viewCellKey(const at::Keystroke &k, at::Context<PageView> &cx)
{
    if (!m_viewCellState.uid || m_viewCellState.editing)
        return false;
    ViewResultModel *model = cursorModel();
    return model && (cursorCommand(k, model, cx) || cursorMove(k, model, cx) || cursorTyped(k, model, cx));
}

bool PageView::cursorCommand(const at::Keystroke &k, ViewResultModel *model, at::Context<PageView> &cx)
{
    ViewCellState &s = m_viewCellState;
    switch (cursorKeyOf(k, model->columnType(s.cursor.column) == u"checkbox")) {
    case CursorKey::End: endViewCells(cx); return true;
    case CursorKey::Activate: activateViewCell(s.uid, *model, s.cursor, nullptr, cx); return true;
    case CursorKey::All:
        s.anchor = {0, 0};
        s.cursor = {model->rowCount() - 1, model->columnModel()->rowCount() - 1};
        cx.notify();
        return true;
    case CursorKey::Copy: copyViewCells(model); return true;
    case CursorKey::None: break;
    }
    return false;
}

// The arrows, Tab, Home / End: the cursor moved (with Shift, the rectangle's end).
bool PageView::cursorMove(const at::Keystroke &k, ViewResultModel *model, at::Context<PageView> &cx)
{
    ViewCellState &s = m_viewCellState;
    const bool stretch = stretches(k);
    const std::u16string name = stretch ? k.key : k.toString();
    const std::optional<ViewCell> to = cellBeside(viewGrid(model), s.cursor, QStringView(name));
    if (!to)
        return false;
    s.cursor = *to;
    if (!stretch)
        s.anchor = *to;
    cx.notify();
    return true;
}

// A character typed: the cell edited from it (nothing where no field opens: not into the page).
bool PageView::cursorTyped(const at::Keystroke &k, ViewResultModel *model, at::Context<PageView> &cx)
{
    if (!types(k))
        return false;
    const ViewCellState &s = m_viewCellState;
    if (opensField(*model, s.cursor.row, s.cursor.column)) {
        const QString typed = qstr(k.keyChar);
        activateViewCell(s.uid, *model, s.cursor, &typed, cx);
    }
    return true;
}

// The field's keys (captured before the field's own): Enter writes, Esc leaves it unwritten, Tab
// and the arrows move the edit (fieldKeyWay); a word being composed keeps them.
bool PageView::viewFieldKey(const at::Keystroke &k, at::Context<PageView> &cx)
{
    if (!m_viewCellState.editing || !m_viewInput)
        return false;
    const at::TextInput &input = m_viewInput->read(cx.app());
    if (input.markedRange())
        return false;
    const QStringView way = fieldKeyWay(k, input.selection(), int(input.text().size()));
    if (way.isEmpty())
        return false;
    if (way == u"enter" || way == u"escape")
        finishViewEdit(way == u"enter", cx);
    else
        moveViewEdit(way, cx);
    return true;
}

} // namespace brulion::editor::atr
