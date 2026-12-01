// JournalView (journalview.h): the journal stream as one Atrament list — the days' sections, the
// days made near the view and released far from it, the active day, ↑/↓ across days, scrolling to
// a day or a date and back to a view state.
#include "journalview.h"

#include "blocklistmodel.h"
#include "editorhost.h"
#include "pagecontroller.h"
#include "pageicons.h"
#include "streamfind.h"
#include "streamselection.h"

#include <QDate>

#include <algorithm>
#include <cmath>

namespace brulion::editor::atr {

namespace at = brulion::atrament;

namespace {

// How far above the view's top the block of a place may be (the air below a short day's last block,
// between two blocks): less than a screen, so a place is never kept by a block far out of view.
constexpr float kBlockReach = 400;
// The frames a restore may take to land on its block (one or two do): a place the list cannot show
// (past its end) is given up instead of asking for frame after frame.
constexpr int kLandingFrames = 8;
// The same place: px into the same block, within a pixel (positions are rounded to whole px).
constexpr float kSamePlace = 1;

// An unmade day with a note: its heading and a few blocks; one without: its heading and prompt.
constexpr float kDayEstimate = 160;
constexpr float kEmptyDayEstimate = 110;

std::u16string key(const QString &date)
{
    return std::u16string(u16View(date));
}

} // namespace

struct JournalView::Day {
    std::unique_ptr<PageController> controller;
    at::Entity<PageView> page;
    std::vector<QMetaObject::Connection> connections;
    ~Day()
    {
        for (const QMetaObject::Connection &c : connections)
            QObject::disconnect(c);
        // The page first (it lets go of the controller's model), then the controller (it saves).
        page = {};
        controller.reset();
    }
};

JournalView::JournalView(at::Context<JournalView> &cx, QAbstractItemModel *days, PageMetrics metrics,
                         PagePalette palette)
    : m_days(days)
    , m_metrics(metrics)
    , m_palette(std::move(palette))
    , m_documentGutter(metrics.gutter)
{
    m_app = &cx.app();
    m_selfId = cx.entityId();
    if (days) {
        const QHash<int, QByteArray> names = days->roleNames();
        for (auto it = names.cbegin(); it != names.cend(); ++it) {
            if (it.value() == "date")
                m_dateRole = it.key();
            else if (it.value() == "path")
                m_pathRole = it.key();
            else if (it.value() == "exists")
                m_existsRole = it.key();
            else if (it.value() == "isToday")
                m_todayRole = it.key();
        }
        at::App *app = m_app;
        const at::EntityId self = m_selfId;
        auto update = [app, self](auto f) {
            app->updateEntity<JournalView>(self, [&f](JournalView &v, at::Context<JournalView> &c) {
                f(v);
                c.notify();
            });
        };
        m_connections.push_back(QObject::connect(
                days, &QAbstractItemModel::rowsInserted, days, [update](const QModelIndex &parent, int first, int last) {
                    if (!parent.isValid())
                        update([first, last](JournalView &v) { v.daysInserted(first, last); });
                }));
        m_connections.push_back(QObject::connect(
                days, &QAbstractItemModel::rowsRemoved, days, [update](const QModelIndex &parent, int first, int last) {
                    if (!parent.isValid())
                        update([first, last](JournalView &v) { v.daysRemoved(first, last); });
                }));
        // Moves, resets and new layouts: the days are found again by their dates.
        m_connections.push_back(QObject::connect(days, &QAbstractItemModel::rowsMoved, days,
                                                 [update] { update([](JournalView &v) { v.rebuildDays(); }); }));
        m_connections.push_back(QObject::connect(days, &QAbstractItemModel::modelReset, days,
                                                 [update] { update([](JournalView &v) { v.rebuildDays(); }); }));
        m_connections.push_back(QObject::connect(days, &QAbstractItemModel::layoutChanged, days,
                                                 [update] { update([](JournalView &v) { v.rebuildDays(); }); }));
        m_connections.push_back(QObject::connect(
                days, &QAbstractItemModel::dataChanged, days,
                [update](const QModelIndex &first, const QModelIndex &last) {
                    update([f = first.row(), l = last.row()](JournalView &v) { v.daysChanged(f, l); });
                }));
    }
    rebuildDays();
}

JournalView::~JournalView()
{
    for (const QMetaObject::Connection &c : m_connections)
        QObject::disconnect(c);
    for (const QMetaObject::Connection &c : m_streamConnections)
        QObject::disconnect(c);
    for (int d = 0; d < dayCount(); ++d)
        releaseDay(d);
}

// --- The days -----------------------------------------------------------------------------------

JournalView::DayInfo JournalView::readDay(int row) const
{
    DayInfo info;
    if (!m_days)
        return info;
    const QModelIndex i = m_days->index(row, 0);
    info.date = i.data(m_dateRole).toString();
    info.path = i.data(m_pathRole).toString();
    info.exists = i.data(m_existsRole).toBool();
    info.isToday = i.data(m_todayRole).toBool();
    return info;
}

float JournalView::estimateFor(const DayInfo &info) const
{
    return info.exists ? kDayEstimate : kEmptyDayEstimate;
}

void JournalView::rebuildDays()
{
    // The view stays on its day (the rows around may come and go).
    const std::shared_ptr<at::ListHandle::State> st = m_handle.shared();
    QString anchorDate;
    if (st->anchorRow < m_slots.size())
        anchorDate = m_slots[st->anchorRow].info.date;
    const float anchorInto = st->anchorInto;
    const bool atTop = st->atTop;

    std::unordered_map<std::u16string, Slot> old;
    for (Slot &s : m_slots)
        old.emplace(key(s.info.date), std::move(s));
    m_slots.clear();
    const int n = m_days ? m_days->rowCount() : 0;
    m_slots.reserve(std::size_t(n));
    for (int r = 0; r < n; ++r) {
        const DayInfo info = readDay(r);
        Slot s;
        if (auto it = old.find(key(info.date)); it != old.end()) {
            s = std::move(it->second);
            old.erase(it);
        }
        const bool moved = s.day && s.day->controller && s.info.path != info.path;
        s.info = info;
        if (moved)
            s.day->controller->setPath(info.path);
        m_slots.push_back(std::move(s));
    }
    // Days no longer listed go.
    for (auto &[date, slot] : old) {
        if (slot.day) {
            if (onDayReleased)
                onDayReleased(-1, slot.day->controller.get());
            if (m_stream && slot.day->controller)
                m_stream->detach(slot.day->controller.get());
            if (m_find && slot.day->controller)
                m_find->detach(slot.day->controller.get());
        }
    }
    old.clear();
    m_heights.reset(std::size_t(n), kDayEstimate);
    for (int r = 0; r < n; ++r) {
        const auto known = m_known.find(key(m_slots[std::size_t(r)].info.date));
        if (known != m_known.end())
            m_heights.setHeight(std::size_t(r), known->second, true);
        else
            m_heights.setHeight(std::size_t(r), estimateFor(m_slots[std::size_t(r)].info), false);
    }
    if (!atTop && !anchorDate.isEmpty()) {
        const int row = exactRowOfDate(anchorDate);
        if (row >= 0)
            m_handle.scrollToAnchor(std::size_t(row), anchorInto);
    }
    // The active day by its page (its row may have moved; a day no longer listed is none).
    const int before = m_active;
    m_active = m_activeDayPage ? dayOfPage(m_activeDayPage) : -1;
    if (m_active < 0)
        m_activeDayPage = 0;
    if (before >= 0 && m_active < 0 && onActiveDayChanged)
        onActiveDayChanged(-1);
}

void JournalView::daysInserted(int first, int last)
{
    const int n = last - first + 1;
    if (n <= 0)
        return;
    std::vector<Slot> inserted(static_cast<std::size_t>(n));
    for (int i = 0; i < n; ++i)
        inserted[std::size_t(i)].info = readDay(first + i);
    m_slots.insert(m_slots.begin() + first, std::make_move_iterator(inserted.begin()),
                   std::make_move_iterator(inserted.end()));
    m_heights.insert(std::size_t(first), std::size_t(n), kDayEstimate);
    for (int r = first; r <= last; ++r) {
        const auto known = m_known.find(key(m_slots[std::size_t(r)].info.date));
        if (known != m_known.end())
            m_heights.setHeight(std::size_t(r), known->second, true);
        else
            m_heights.setHeight(std::size_t(r), estimateFor(m_slots[std::size_t(r)].info), false);
    }
    m_handle.rowsInserted(std::size_t(first), std::size_t(n));
    if (m_active >= first)
        m_active += n;
}

void JournalView::daysRemoved(int first, int last)
{
    const int n = last - first + 1;
    if (n <= 0 || first < 0 || last >= dayCount())
        return;
    for (int d = first; d <= last; ++d)
        releaseDay(d);
    m_slots.erase(m_slots.begin() + first, m_slots.begin() + last + 1);
    m_heights.remove(std::size_t(first), std::size_t(n));
    m_handle.rowsRemoved(std::size_t(first), std::size_t(n));
    if (m_active > last) {
        m_active -= n;
    } else if (m_active >= first) {
        m_active = -1;
        m_activeDayPage = 0;
        if (onActiveDayChanged)
            onActiveDayChanged(-1);
    }
}

void JournalView::daysChanged(int first, int last)
{
    for (int r = std::max(0, first); r <= last && r < dayCount(); ++r) {
        Slot &s = m_slots[std::size_t(r)];
        const DayInfo info = readDay(r);
        const bool moved = s.day && s.day->controller && s.info.path != info.path;
        s.info = info;
        if (moved)
            s.day->controller->setPath(info.path);
    }
}

JournalView::DayInfo JournalView::dayInfo(int day) const
{
    return day >= 0 && day < dayCount() ? m_slots[std::size_t(day)].info : DayInfo{};
}

PageController *JournalView::controller(int day) const
{
    if (day < 0 || day >= dayCount() || !m_slots[std::size_t(day)].day)
        return nullptr;
    return m_slots[std::size_t(day)].day->controller.get();
}

const at::Entity<PageView> *JournalView::page(int day) const
{
    if (day < 0 || day >= dayCount() || !m_slots[std::size_t(day)].day)
        return nullptr;
    return &m_slots[std::size_t(day)].day->page;
}

int JournalView::dayOfController(const PageController *controller) const
{
    if (!controller)
        return -1;
    for (std::size_t r = 0; r < m_slots.size(); ++r)
        if (m_slots[r].day && m_slots[r].day->controller.get() == controller)
            return int(r);
    return -1;
}

int JournalView::dayOfPage(at::EntityId page) const
{
    for (std::size_t r = 0; r < m_slots.size(); ++r)
        if (m_slots[r].day && m_slots[r].day->page.id() == page)
            return int(r);
    return -1;
}

std::vector<int> JournalView::madeDays() const
{
    std::vector<int> days;
    for (std::size_t r = 0; r < m_slots.size(); ++r)
        if (m_slots[r].day)
            days.push_back(int(r));
    return days;
}

PageMetrics JournalView::dayMetrics(int day) const
{
    PageMetrics m = m_metrics;
    m.measure = 0; // (the stream's column, fitted to its width: fitColumn)
    const PageController *c = controller(day);
    m.documentMode = c && c->documentMode();
    if (m.documentMode)
        m.gutter = m_documentGutter;
    return m;
}

namespace {

// `f(journal, cx)` in an update of the stream `self`: what it gives (`fallback` when the stream went).
template<class R, class F>
R inJournal(at::App *app, at::EntityId self, R fallback, F &&f)
{
    R r = fallback;
    app->updateEntity<JournalView>(self, [&](JournalView &j, at::Context<JournalView> &c) { r = f(j, c); });
    return r;
}

// What a selection key extends the stream's selection by: the step, and whether only a selection
// over several days is extended (Shift+↑/↓ inside a day) or one may begin (past the day's edge).
struct Extension {
    int step = 0;
    bool spanOnly = false;
};
std::optional<Extension> extensionOf(PageView::SelectionCommand c)
{
    using Command = PageView::SelectionCommand;
    switch (c) {
    case Command::ExtendUp:
        return Extension{-1, true};
    case Command::ExtendDown:
        return Extension{1, true};
    case Command::ExtendPastTop:
        return Extension{-1, false};
    case Command::ExtendPastBottom:
        return Extension{1, false};
    default:
        return std::nullopt;
    }
}

// A selection key past a day's edge, the stream's way (StreamSelection), when the host took none.
bool streamSelectionCommand(StreamSelection *stream, PageController *day, PageView::SelectionCommand c)
{
    const std::optional<Extension> e = extensionOf(c);
    if (!stream || !day || !e || (e->spanOnly && !stream->active()))
        return false;
    // (Inside a span the key is taken whether its end moved or not.)
    return stream->extendBy(day, e->step) || e->spanOnly;
}

} // namespace

bool JournalView::makeDay(int day, at::Context<JournalView> &cx)
{
    if (day < 0 || day >= dayCount())
        return false;
    if (m_slots[std::size_t(day)].day)
        return true;
    PageController *ctl = newDay(day, cx);
    if (!ctl)
        return false;
    // (The slot's day is read again below: setUpPage may change the model's rows.)
    const at::Entity<PageView> page = m_slots[std::size_t(day)].day->page;
    if (setUpPage)
        setUpPage(day, page, ctl);
    // (Linie's lines are coral in today.)
    page.update(cx.app(), [today = m_slots[std::size_t(day)].info.isToday](PageView &v, at::Context<PageView> &pc) {
        v.setJournalToday(today, pc);
    });
    embedDay(day, page, ctl);
    connectDay(*m_slots[std::size_t(day)].day, ctl);
    attachDay(ctl);
    // Today is the day written in until another one is.
    if (m_active < 0 && m_slots[std::size_t(day)].info.isToday)
        activateDay(day, cx);
    // (It may already be editing: a day made by a find's match.)
    dayActivity(ctl, cx);
    cx.notify();
    return true;
}

void JournalView::attachDay(PageController *ctl)
{
    // The stream's selection and find over the days.
    if (m_stream)
        m_stream->attach(ctl);
    if (m_find)
        m_find->attach(ctl);
}

PageController *JournalView::newDay(int day, at::Context<JournalView> &cx)
{
    std::unique_ptr<PageController> made = makeController ? makeController(m_slots[std::size_t(day)].info) : nullptr;
    if (!made)
        return nullptr;
    auto d = std::make_unique<Day>();
    d->controller = std::move(made);
    PageController *ctl = d->controller.get();
    d->page = cx.newEntity<PageView>(ctl->blocks(), dayMetrics(day), m_palette);
    d->page.update(cx.app(), [ctl](PageView &v, at::Context<PageView> &pc) { v.setController(ctl, pc); });
    m_slots[std::size_t(day)].day = std::move(d);
    return ctl;
}

PageView::PageEmbedding JournalView::embeddingOf(PageController *controller) const
{
    // It scrolls the stream, ↑/↓ past its edges go on to the days around, its drags go on in the
    // stream (the selection into the other days, blocks moved into another day).
    at::App *app = m_app;
    const at::EntityId self = m_selfId;
    QPointer<PageController> guard = controller;
    PageView::PageEmbedding e;
    e.scrollBy = [app, self](float dy) {
        return inJournal(app, self, false, [dy](JournalView &j, at::Context<JournalView> &c) {
            const bool moved = j.m_handle.scrollBy(dy);
            if (moved)
                c.notify();
            return moved;
        });
    };
    e.scrolledSinceFrame = [app, self] {
        const JournalView *j = app->tryGet<JournalView>(self);
        return j ? j->scrolledSinceFrame() : 0.0f;
    };
    e.pastEdge = [app, self, guard](bool up, float x) {
        return inJournal(app, self, false,
                         [&](JournalView &j, at::Context<JournalView> &c) { return j.pastEdge(guard.data(), up, x, c); });
    };
    e.viewport = [app, self] {
        const JournalView *j = app->tryGet<JournalView>(self);
        return j ? j->viewport() : std::nullopt;
    };
    e.selectTo = [app, self, guard](int fixedRow, at::Point p) {
        return inJournal(app, self, false, [&](JournalView &j, at::Context<JournalView> &) {
            return j.selectAcross(guard.data(), fixedRow, p).has_value();
        });
    };
    e.dragBlocksTo = [app, self, guard](at::Point p, float textX) {
        return inJournal(app, self, false, [&](JournalView &j, at::Context<JournalView> &c) {
            c.notify();
            return j.dragBlocksTo(guard.data(), p, textX);
        });
    };
    e.endBlockDrag = [app, self, guard](bool drop) {
        inJournal(app, self, false, [&](JournalView &j, at::Context<JournalView> &c) {
            j.endBlockDrag(guard.data(), drop);
            c.notify();
            return true;
        });
    };
    return e;
}

void JournalView::embedDay(int day, const at::Entity<PageView> &page, PageController *ctl)
{
    // The stream's own parts of the page: the embedding, the tap strip under its blocks, the find
    // bar's matches, its keys past its edges and right after a move across days.
    const bool keys = m_activeDayPage == page.id();
    page.update(*m_app, [&](PageView &v, at::Context<PageView> &pc) {
        v.setEmbedding(embeddingOf(ctl), pc);
        v.setStyle(dayMetrics(day), m_palette);
        v.setKeysActive(keys, pc);
        wrapDayKeys(v, ctl);
        v.setFooterHeight(m_look.space3);
        v.setFooterTapHeight(m_look.touch ? m_look.touchTarget : m_look.space3);
        if (!m_findState.query.isEmpty())
            v.setFind(m_findState.query, m_findState.matchCase, m_findState.matchDiacritics, m_findState.wholeWord,
                      m_findState.color, pc);
    });
}

void JournalView::wrapDayKeys(PageView &v, PageController *ctl)
{
    at::App *app = m_app;
    const at::EntityId self = m_selfId;
    QPointer<PageController> guard = ctl;
    // The selection's keys past the day's edges go on into the days around (StreamSelection),
    // when the host does not take them its way (BlockEditor.atramentSelectionCommand).
    std::function<bool(PageView::SelectionCommand, int)> hostCommand = v.onSelectionCommand;
    v.onSelectionCommand = [hostCommand, app, self, guard](PageView::SelectionCommand c, int row) {
        if (hostCommand && hostCommand(c, row))
            return true;
        const JournalView *j = app->tryGet<JournalView>(self);
        return streamSelectionCommand(j ? j->m_stream.data() : nullptr, guard.data(), c);
    };
    // Ctrl+Z / Ctrl+Y right after a move across days: both of its days.
    std::function<void(bool)> hostUndo = v.onUndo;
    v.onUndo = [hostUndo, app, self, guard](bool redo) {
        const bool paired = inJournal(app, self, false, [&](JournalView &j, at::Context<JournalView> &) {
            return j.undoMoveAcross(guard.data(), redo);
        });
        if (!paired)
            dayUndo(guard.data(), redo, hostUndo);
    };
    // Shift+↑/↓ past the edited block's text at the day's edge: into the day around.
    if (!v.onExtendSelection)
        v.onExtendSelection = [app, self, guard](int row, int step) {
            const JournalView *j = app->tryGet<JournalView>(self);
            extendFromDay(j ? j->m_stream.data() : nullptr, guard.data(), row, step);
        };
}

void JournalView::dayUndo(PageController *day, bool redo, const std::function<void(bool)> &hostUndo)
{
    if (!day)
        return;
    if (hostUndo)
        hostUndo(redo);
    else if (redo)
        day->redo();
    else
        day->undo();
}

void JournalView::extendFromDay(StreamSelection *stream, PageController *day, int row, int step)
{
    if (!day || day->extendSelection(step))
        return;
    if (stream && stream->extendBy(day, step))
        return;
    day->selectRange(row, row);
}

void JournalView::connectDay(Day &made, PageController *ctl)
{
    // The day becomes the one written in when it starts editing, selects blocks or zooms
    // (ContentJournalDay's rules); a zoom shows the day's top; Ctrl+E opens it as a page in source
    // mode; its note mode its geometry; loaded, emptied, filled: the prompt comes or goes.
    at::App *app = m_app;
    const at::EntityId self = m_selfId;
    QPointer<PageController> guard = ctl;
    auto call = [app, self, guard](void (JournalView::*f)(PageController *, at::Context<JournalView> &)) {
        return [app, self, guard, f] {
            inJournal(app, self, false, [&](JournalView &j, at::Context<JournalView> &c) {
                (j.*f)(guard.data(), c);
                return true;
            });
        };
    };
    made.connections.push_back(QObject::connect(ctl, &PageController::editingRowChanged, ctl, call(&JournalView::dayActivity)));
    made.connections.push_back(QObject::connect(ctl, &PageController::selectionChanged, ctl, call(&JournalView::dayActivity)));
    made.connections.push_back(QObject::connect(ctl, &PageController::zoomChanged, ctl, call(&JournalView::dayActivity)));
    made.connections.push_back(QObject::connect(ctl, &PageController::zoomChanged, ctl, call(&JournalView::dayZoomed)));
    made.connections.push_back(QObject::connect(ctl, &PageController::sourceModeChanged, ctl, call(&JournalView::daySourceMode)));
    made.connections.push_back(QObject::connect(ctl, &PageController::modeChanged, ctl, call(&JournalView::dayModeChanged)));
    made.connections.push_back(QObject::connect(ctl, &PageController::loadingChanged, ctl, call(&JournalView::dayChanged)));
    made.connections.push_back(
            QObject::connect(ctl->blocks(), &BlockListModel::visibleCountChanged, ctl, call(&JournalView::dayChanged)));
}

void JournalView::dayZoomed(PageController *ctl, at::Context<JournalView> &cx)
{
    // Zoomed into a block: the day's top with its breadcrumb and the block in view (the day got
    // shorter: what was in view may be past its end).
    revealZoom(dayOfController(ctl));
    cx.notify();
}

void JournalView::daySourceMode(PageController *ctl, at::Context<JournalView> &)
{
    if (!ctl || !ctl->sourceMode())
        return;
    ctl->setSourceMode(false);
    const int d = dayOfController(ctl);
    if (d >= 0 && onOpenAsPage)
        onOpenAsPage(m_slots[std::size_t(d)].info.date, true);
}

void JournalView::dayModeChanged(PageController *ctl, at::Context<JournalView> &cx)
{
    const int d = dayOfController(ctl);
    if (const at::Entity<PageView> *p = page(d))
        p->update(cx.app(), [&](PageView &v, at::Context<PageView> &pc) {
            v.setStyle(dayMetrics(d), m_palette);
            pc.notify();
        });
    cx.notify();
}

void JournalView::dayChanged(PageController *, at::Context<JournalView> &cx)
{
    cx.notify();
}

bool JournalView::keeps(int day) const
{
    const PageController *c = controller(day);
    if (!c)
        return false;
    // (A day's part of a selection over several days is the stream selection's — by its path and
    // rows: given back when the day is made again —, not a reason to keep it, the day written in's
    // either: with every day of the span far away no tools of it show, a tap edits and ends it.)
    const bool span = spansDays();
    if (c->editingRow() >= 0 || c->zoomBlock() >= 0 || (!span && (day == m_active || c->selectionCount() > 0)))
        return true;
    // A table's cell edited, a drag of its blocks.
    const at::Entity<PageView> *p = page(day);
    return p && p->read(*m_app).busy();
}

void JournalView::releaseDay(int day)
{
    if (day < 0 || day >= dayCount() || !m_slots[std::size_t(day)].day)
        return;
    std::unique_ptr<Day> d = std::move(m_slots[std::size_t(day)].day);
    if (onDayReleased)
        onDayReleased(day, d->controller.get());
    if (m_stream && d->controller)
        m_stream->detach(d->controller.get());
    if (m_find && d->controller)
        m_find->detach(d->controller.get());
    if (m_activeDayPage == d->page.id()) {
        m_activeDayPage = 0;
        m_active = -1;
    }
    d.reset();
}

float JournalView::viewHeight(at::Window &window) const
{
    const std::shared_ptr<at::ListHandle::State> st = m_handle.shared();
    return st->scroll.viewport.height > 0 ? st->scroll.viewport.height : window.viewportSize().height;
}

float JournalView::nextViewTop(float vh) const
{
    // The rows' coordinates of what the next frame shows: a row asked for, the bottom, the top, a
    // scroll since the last frame, else the anchor.
    const std::size_t n = m_heights.count();
    const std::shared_ptr<at::ListHandle::State> st = m_handle.shared();
    if (n == 0)
        return 0;
    if (st->scrollTo)
        return m_heights.offsetOf(std::min(*st->scrollTo, n - 1));
    if (st->atEnd)
        return std::max(0.0f, m_heights.total() + st->trailing - vh);
    if (std::abs(st->scroll.offset.y - st->lastY) > 0.01f)
        return st->scroll.offset.y - st->leading;
    if (!st->atTop)
        return m_heights.offsetOf(std::min(st->anchorRow, n - 1)) + st->anchorInto;
    return 0;
}

void JournalView::makeDaysNear(at::Window &window, at::Context<JournalView> &cx)
{
    const std::size_t n = m_heights.count();
    if (!makeController || n == 0)
        return;
    const std::shared_ptr<at::ListHandle::State> st = m_handle.shared();
    const float vh = viewHeight(window);
    const float top = nextViewTop(vh);
    // A screen above and below what shows.
    const float from = std::max(0.0f, top - vh);
    const float to = top + 2 * vh;
    for (std::size_t r = m_heights.rowAt(from); r < n && m_heights.offsetOf(r) < to; ++r)
        makeDay(int(r), cx);
    if (st->scrollTo)
        makeDay(int(std::min(*st->scrollTo, n - 1)), cx);
}

void JournalView::tellDaysTheirView(at::Window &window)
{
    // (A long day lays out only its rows near it: pageview.h setEmbeddedView. The page's place in
    // its section — under the line and the heading — is in the screen of margin it adds.)
    const float vh = viewHeight(window);
    const float top = nextViewTop(vh);
    for (int d : madeDays()) {
        if (PageView *v = m_app->tryGet<PageView>(m_slots[std::size_t(d)].day->page.id())) {
            const float from = top - m_heights.offsetOf(std::size_t(d));
            v->setEmbeddedView(from, from + vh);
        }
    }
}

void JournalView::keepAnchorOnBlock(at::Window &window)
{
    // The view's top inside a day's blocks: kept on the block there in the next frame, so the day's
    // blocks above it laid out anew (estimated, then measured) move nothing on screen.
    const std::shared_ptr<at::ListHandle::State> st = m_handle.shared();
    const std::optional<std::pair<quint64, at::RowPart>> block = recordTopBlock(window);
    // A restore waiting for its day anchors on its own block instead; at the list's end the list
    // keeps the end.
    if (anchorPendingBlock(window) || !block || st->atEnd)
        return;
    const std::size_t day = st->anchorRow;
    const at::EntityId pageId = m_slots[day].day->page.id();
    at::App *app = m_app;
    const quint64 uid = block->first;
    m_handle.anchorOnPart(
            day,
            [app, pageId, uid](at::Window &w) -> std::optional<at::RowPart> {
                const PageView *page = app->tryGet<PageView>(pageId);
                return page ? page->embeddedPartOfBlock(uid, w) : std::nullopt;
            },
            st->anchorInto - block->second.top);
}

void JournalView::forgetOldParts()
{
    // The places of days not drawn for a while are forgotten.
    std::erase_if(m_parts, [frame = m_frame](const auto &drawn) { return drawn.second.frame + 2 < frame; });
}

std::pair<float, float> JournalView::keptSpan() const
{
    // Within two screens of the view (made within one: a little hysteresis), in the rows' coordinates.
    const std::shared_ptr<at::ListHandle::State> st = m_handle.shared();
    const float vh = std::max(1.0f, st->scroll.viewport.height);
    const float top = std::max(0.0f, st->lastY - st->leading);
    return {top - 2 * vh, top + 3 * vh};
}

void JournalView::releaseFarDays()
{
    m_releaseScheduled = false;
    forgetOldParts();
    const std::size_t n = m_heights.count();
    const auto [from, to] = keptSpan();
    const int active = m_active;
    for (std::size_t r = 0; r < n; ++r) {
        const float a = m_heights.offsetOf(r);
        const float b = a + m_heights.heightOf(r);
        if (m_slots[r].day && (b < from || a > to) && !keeps(int(r)))
            releaseDay(int(r));
    }
    // (The day written in went: none is now.)
    if (active >= 0 && m_active < 0 && onActiveDayChanged)
        onActiveDayChanged(-1);
}

void JournalView::dayActivity(PageController *ctl, at::Context<JournalView> &cx)
{
    const int day = dayOfController(ctl);
    if (day < 0 || m_applyingActive)
        return;
    const bool own = ownActivity(*ctl);
    if ((own || ctl->zoomBlock() >= 0) && day != m_active)
        activateDay(day, cx);
    // Its own selection or editing: the other days' selections end (one day's at a time, unless a
    // selection over several days spans them).
    if (own && !spansDays())
        clearOtherSelections(day);
}

bool JournalView::ownActivity(const PageController &ctl) const
{
    // Editing, or blocks selected — not the stream selection's part it is being given.
    return ctl.editingRow() >= 0 || (ctl.selectionCount() > 0 && !(m_stream && m_stream->applying()));
}

bool JournalView::spansDays() const
{
    return spanActive ? spanActive() : (m_stream && m_stream->active());
}

void JournalView::clearOtherSelections(int day)
{
    m_applyingActive = true;
    for (int d : madeDays()) {
        PageController *c = controller(d);
        if (d != day && c && c->selectionCount() > 0)
            c->setSelectedRow(-1);
    }
    m_applyingActive = false;
}

void JournalView::activateDay(int day, at::Context<JournalView> &cx)
{
    if (day >= dayCount())
        return;
    if (day >= 0 && !makeDay(day, cx))
        return;
    if (day == m_active)
        return;
    const int old = m_active;
    m_active = day;
    m_activeDayPage = day >= 0 ? m_slots[std::size_t(day)].day->page.id() : 0;
    if (page(old))
        leaveDay(*m_slots[std::size_t(old)].day, cx);
    if (const at::Entity<PageView> *now = page(day))
        now->update(cx.app(), [](PageView &v, at::Context<PageView> &pc) { v.setKeysActive(true, pc); });
    cx.notify();
    if (onActiveDayChanged)
        onActiveDayChanged(m_active);
}

void JournalView::leaveDay(Day &d, at::Context<JournalView> &cx)
{
    // The day written in before stops editing — unless a selection over several days spans them
    // (each keeps its part). Its selection stays until the new day selects or edits on its own
    // (dayActivity): a Shift+click or a tap in the selection mode there extends it
    // (StreamSelection.extendTo), and the click makes its day this one first.
    const bool span = spansDays();
    m_applyingActive = true;
    if (!span && d.controller) {
        // A word an input method is still composing there is the day's text first (it would go
        // with the field: the controller never saw it).
        d.page.update(cx.app(), [](PageView &v, at::Context<PageView> &pc) { v.commitComposition(pc); });
        d.controller->stopEditing();
    }
    d.page.update(cx.app(), [span](PageView &v, at::Context<PageView> &pc) {
        if (!span)
            v.stopEditingCell(pc);
        v.setKeysActive(false, pc);
    });
    m_applyingActive = false;
}

QString JournalView::todayDate() const
{
    for (const Slot &s : m_slots)
        if (s.info.isToday)
            return s.info.date;
    return {};
}

bool JournalView::dayEmpty(int day) const
{
    if (const PageController *c = controller(day))
        return c->loaded() && c->blocks()->visibleCount() == 0 && c->editingRow() < 0;
    return !dayInfo(day).exists;
}

bool JournalView::beginDay(int day, at::Context<JournalView> &cx)
{
    if (!makeDay(day, cx))
        return false;
    PageController *c = controller(day);
    if (!c || !c->loaded() || c->readOnly())
        return false;
    activateDay(day, cx);
    if (c->blocks()->visibleCount() > 0) {
        c->startEditing(c->lastVisibleRow(), -1);
        return true;
    }
    const int row = c->startNewPage(c->exists() ? QString() : m_template);
    if (row >= 0)
        c->startEditing(row, -1);
    return row >= 0;
}

bool JournalView::pastEdge(PageController *from, bool up, float x, at::Context<JournalView> &cx)
{
    const int day = dayOfController(from);
    if (day < 0)
        return false;
    at::App &app = *m_app;
    JournalView &j = *this;
    {
        for (int d = day + (up ? -1 : 1); d >= 0 && d < j.dayCount(); d += up ? -1 : 1) {
            if (!j.makeDay(d, cx))
                continue;
            PageController *c = j.controller(d);
            if (!c || !c->loaded() || c->blocks()->visibleCount() == 0)
                continue; // a day with nothing to edit is passed
            BlockListModel *blocks = c->blocks();
            int row = up ? c->lastVisibleRow() : c->nextVisibleRow(-1);
            // (Not into the page's properties: the first block that is none.)
            while (!up && row >= 0 && blocks->index(row, 0).data(BlockListModel::ViewRole).toString() == u"frontmatter")
                row = c->nextVisibleRow(row);
            if (row < 0 || blocks->index(row, 0).data(BlockListModel::ViewRole).toString() == u"frontmatter")
                continue;
            int cursor = -1;
            if (const at::Entity<PageView> *p = j.page(d)) {
                const PageView &v = p->read(app);
                if (v.editsRow(row))
                    cursor = v.editCursorOnLine(row, x, up);
            }
            if (cursor < 0)
                cursor = up ? -1 : 0;
            // (Its editing makes it the active day: the day left stops editing.)
            c->startEditing(row, cursor);
            return true;
        }
    }
    return false;
}

void JournalView::setLook(const Look &look, at::Context<JournalView> &cx)
{
    m_look = look;
    for (int d : madeDays())
        m_slots[std::size_t(d)].day->page.update(cx.app(), [&](PageView &v, at::Context<PageView> &pc) {
            v.setFooterHeight(m_look.space3);
            v.setFooterTapHeight(m_look.touch ? m_look.touchTarget : m_look.space3);
            pc.notify();
        });
    m_heights.markAllEstimated();
    cx.notify();
}

void JournalView::fitColumn(float width, at::Context<JournalView> &cx)
{
    const TextColumn column = textColumn(width, m_metrics);
    if (column == TextColumn{m_metrics.contentX, m_metrics.contentWidth})
        return;
    m_metrics.contentX = column.x;
    m_metrics.contentWidth = column.width;
    for (int d : madeDays())
        m_slots[std::size_t(d)].day->page.update(cx.app(), [&](PageView &v, at::Context<PageView> &pc) {
            v.setStyle(dayMetrics(d), m_palette);
            pc.notify();
        });
    m_heights.markAllEstimated();
}

void JournalView::setPageStyle(const PageMetrics &metrics, const PagePalette &palette, float documentGutter,
                               at::Context<JournalView> &cx)
{
    m_metrics = metrics;
    m_palette = palette;
    m_documentGutter = documentGutter;
    for (int d : madeDays())
        m_slots[std::size_t(d)].day->page.update(cx.app(), [&](PageView &v, at::Context<PageView> &pc) {
            v.setStyle(dayMetrics(d), m_palette);
            pc.notify();
        });
    m_heights.markAllEstimated();
    cx.notify();
}

void JournalView::setMarginLook(const PageView::MarginLook &look, at::Context<JournalView> &cx)
{
    m_marginLook = look;
    cx.notify();
}

void JournalView::setStreamSelection(StreamSelection *selection)
{
    if (selection == m_stream)
        return;
    for (const QMetaObject::Connection &c : m_streamConnections)
        QObject::disconnect(c);
    m_streamConnections.clear();
    for (int d : madeDays())
        if (m_stream)
            m_stream->detach(controller(d));
    m_stream = selection;
    for (int d : madeDays())
        if (m_stream)
            m_stream->attach(controller(d));
    if (!selection)
        return;
    at::App *app = m_app;
    const at::EntityId self = m_selfId;
    // The end of a selection over several days moved into a day: it is the active one, the keys
    // are its; `reveal`: shown.
    m_streamConnections.push_back(QObject::connect(
            selection, &StreamSelection::focusMoved, selection,
            [app, self](PageController *page, int row, bool reveal) {
                app->updateEntity<JournalView>(self, [&](JournalView &j, at::Context<JournalView> &cx) {
                    const int d = j.dayOfController(page);
                    if (d < 0)
                        return;
                    j.activateDay(d, cx);
                    if (reveal)
                        if (const at::Entity<PageView> *p = j.page(d))
                            p->update(cx.app(), [row](PageView &v, at::Context<PageView> &pc) { v.revealRow(row, pc); });
                });
            }));
    // Its end in a day scrolled far away: the stream goes there.
    m_streamConnections.push_back(
            QObject::connect(selection, &StreamSelection::revealRequested, selection, [app, self](const QString &path) {
                app->updateEntity<JournalView>(self, [&](JournalView &j, at::Context<JournalView> &cx) {
                    for (int d = 0; d < j.dayCount(); ++d) {
                        if (j.m_slots[std::size_t(d)].info.path == path) {
                            j.scrollToDay(d, at::ListPosition::Nearest, cx);
                            return;
                        }
                    }
                });
            }));
}

void JournalView::setStreamFind(StreamFind *find)
{
    if (find == m_find)
        return;
    for (int d : madeDays())
        if (m_find)
            m_find->detach(controller(d));
    m_find = find;
    for (int d : madeDays())
        if (m_find)
            m_find->attach(controller(d));
}

void JournalView::setFind(const QString &query, bool matchCase, bool matchDiacritics, bool wholeWord, at::Color color,
                          at::Context<JournalView> &cx)
{
    m_findState = {query, matchCase, matchDiacritics, wholeWord, color};
    for (int d : madeDays())
        m_slots[std::size_t(d)].day->page.update(cx.app(), [&](PageView &v, at::Context<PageView> &pc) {
            v.setFind(query, matchCase, matchDiacritics, wholeWord, color, pc);
        });
    cx.notify();
}

// --- Scrolling ----------------------------------------------------------------------------------

void JournalView::scrollToDay(int day, at::ListPosition position, at::Context<JournalView> &cx)
{
    if (day < 0 || day >= dayCount())
        return;
    makeDay(day, cx);
    m_handle.scrollToRow(std::size_t(day), position);
    cx.notify();
}

int JournalView::exactRowOfDate(const QString &date) const
{
    for (std::size_t r = 0; r < m_slots.size(); ++r)
        if (m_slots[r].info.date == date)
            return int(r);
    return -1;
}

int JournalView::rowOfDate(const QString &date) const
{
    // Newest first: the first day not after `date` (dates after the first listed: the first).
    if (m_slots.empty())
        return -1;
    for (std::size_t r = 0; r < m_slots.size(); ++r)
        if (m_slots[r].info.date <= date)
            return int(r);
    return int(m_slots.size()) - 1;
}

bool JournalView::scrollToDate(const QString &date, at::Context<JournalView> &cx)
{
    m_pendingPlace.reset(); // (another day asked for)
    const int row = rowOfDate(date);
    if (row < 0)
        return false;
    scrollToDay(row, at::ListPosition::Start, cx);
    return true;
}

JournalView::ViewState JournalView::viewState() const
{
    const std::shared_ptr<at::ListHandle::State> st = m_handle.shared();
    if (st->atTop || st->anchorRow >= m_slots.size())
        return {};
    ViewState state{m_slots[st->anchorRow].info.date, std::round(st->anchorInto)};
    // (The block found at this very place: a frame since that laid nothing out keeps it, a view
    // moved since does not.)
    if (m_topBlock.date == state.date && m_topBlock.offset == state.offset) {
        state.block = m_topBlock.block;
        state.intoBlock = m_topBlock.intoBlock;
    }
    return state;
}

void JournalView::restoreViewState(const ViewState &state, at::Context<JournalView> &cx)
{
    if (state.date.isEmpty()) {
        m_handle.scrollToTop();
        cx.notify();
        return;
    }
    const int row = rowOfDate(state.date);
    m_pendingPlace.reset();
    if (row < 0)
        return;
    makeDay(row, cx);
    const bool exact = m_slots[std::size_t(row)].info.date == state.date;
    m_handle.scrollToAnchor(std::size_t(row), exact ? state.offset : 0);
    if (exact && (state.block >= 0 || state.offset > 0)) {
        m_pendingPlace = state; // (its block, or its px, once the day is there: anchorPendingBlock)
        m_pendingFrames = 0;
    }
    cx.notify();
}

void JournalView::holdPendingPlace()
{
    if (!m_pendingPlace)
        return;
    // The user scrolled since the last frame (a wheel, a finger, a key): theirs wins.
    if (std::abs(m_handle.scrolledSinceFrame()) > 0.5f) {
        m_pendingPlace.reset();
        return;
    }
    // Left for the day below (its estimates short for a moment): the day's place again, its block
    // after the frame.
    // (Within the day as it is measured now: the row laid out, so its block can be found in it;
    // a jump drops a part's anchor, so none while the view is on the day.)
    const int row = exactRowOfDate(m_pendingPlace->date);
    if (row >= 0 && m_handle.anchorRow() != std::size_t(row))
        m_handle.scrollToAnchor(std::size_t(row),
                                std::min(m_pendingPlace->offset, std::max(0.0f, m_heights.heightOf(std::size_t(row)) - 1)));
}

std::optional<std::pair<quint64, at::RowPart>> JournalView::recordTopBlock(at::Window &window)
{
    // The block at the view's top, for viewState: its index in the day (it outlives the process) —
    // at the list's end too (a short notebook scrolled down), not at its very top.
    // (A frame that does not lay the day out — the window hidden on its way to the background,
    // where Android saves the state — keeps the block found before: viewState uses it only for the
    // same day.)
    const std::shared_ptr<at::ListHandle::State> st = m_handle.shared();
    const std::size_t day = st->anchorRow;
    if (st->atTop) {
        m_topBlock = {};
        return std::nullopt;
    }
    if (day >= m_slots.size() || !m_slots[day].day)
        return std::nullopt;
    const PageView *v = m_app->tryGet<PageView>(m_slots[day].day->page.id());
    // The block at the view's top, else the nearest above it (the top in the air between two
    // blocks, or below a short day's last one): the place is then px past that block's top.
    const std::optional<std::pair<quint64, at::RowPart>> block =
            v ? v->embeddedRowAtOrAbove(st->anchorInto, kBlockReach, window) : std::nullopt;
    const PageController *c = controller(int(day));
    if (block && c && c->blocks())
        m_topBlock = {m_slots[day].info.date, std::round(st->anchorInto), c->blocks()->rowOfUid(block->first),
                      std::round(st->anchorInto - block->second.top)};
    return block;
}

bool JournalView::dayReadable(int row) const
{
    // Its note read: a day listed with a note waits for it to be readable; one without is empty.
    const PageController *c = controller(row);
    const Slot &slot = m_slots[std::size_t(row)];
    return c && c->loaded() && !c->loading() && (c->exists() || !slot.info.exists) && slot.day;
}

bool JournalView::anchorPendingBlock(at::Window &window)
{
    if (!m_pendingPlace)
        return false;
    const int row = exactRowOfDate(m_pendingPlace->date);
    // (Not listed yet, or its note not readable yet: the offset's place meanwhile.)
    if (row < 0 || !dayReadable(row))
        return true;
    if (m_pendingPlace->block < 0) {
        landOnOffset(row, window);
        return true;
    }
    return landOnBlock(row, window);
}

void JournalView::landOnOffset(int row, at::Window &window)
{
    // No block kept: the day's px, given again now that the day is read (and measured from the next
    // frame).
    m_handle.scrollToAnchor(std::size_t(row), m_pendingPlace->offset);
    m_pendingPlace.reset();
    window.refresh();
}

bool JournalView::reachedPendingBlock() const
{
    // The same block at the top, the same px into it — the block alone is not the place.
    return m_topBlock.date == m_pendingPlace->date && m_topBlock.block == m_pendingPlace->block
            && std::abs(m_topBlock.intoBlock - m_pendingPlace->intoBlock) < kSamePlace;
}

bool JournalView::landOnBlock(int row, at::Window &window)
{
    const BlockListModel *blocks = controller(row)->blocks();
    // No such block now (the offset's place it is), or landing past its frames (a place the list
    // cannot show — past its end — is given up, never a frame after frame), or there.
    if (!blocks || m_pendingPlace->block >= blocks->rowCount() || ++m_pendingFrames > kLandingFrames
        || reachedPendingBlock()) {
        m_pendingPlace.reset();
        return false;
    }
    const quint64 uid = blocks->uidAt(m_pendingPlace->block);
    const at::EntityId pageId = m_slots[std::size_t(row)].day->page.id();
    at::App *app = m_app;
    m_handle.anchorOnPart(
            std::size_t(row),
            [app, pageId, uid](at::Window &w) -> std::optional<at::RowPart> {
                const PageView *p = app->tryGet<PageView>(pageId);
                return p ? p->embeddedPartOfBlock(uid, w) : std::nullopt;
            },
            m_pendingPlace->intoBlock);
    // (The next frame lays the block out there and says so: a frame only while the day is readable
    // and the block not reached — no frames for a day still waiting.)
    window.refresh();
    return true;
}

void JournalView::takeReveals()
{
    // (Read straight from the pages: no update inside the frame.)
    for (std::size_t r = 0; r < m_slots.size(); ++r) {
        if (!m_slots[r].day)
            continue;
        const at::EntityId pageId = m_slots[r].day->page.id();
        PageView *v = m_app->tryGet<PageView>(pageId);
        if (!v)
            continue;
        const std::optional<PageView::Reveal> reveal = v->takeReveal();
        if (!reveal)
            continue;
        at::App *app = m_app;
        const int row = reveal->row;
        m_handle.scrollToRowPart(
                r,
                [app, pageId, row](at::Window &window) -> std::optional<at::RowPart> {
                    const PageView *page = app->tryGet<PageView>(pageId);
                    if (!page)
                        return std::nullopt;
                    return page->embeddedPart(row, window);
                },
                reveal->position, m_revealMargin, m_revealMargin);
    }
}

void JournalView::revealZoom(int day)
{
    const PageController *c = controller(day);
    const at::Entity<PageView> *p = page(day);
    if (!c || !p || c->zoomBlock() < 0)
        return;
    at::App *app = m_app;
    const at::EntityId pageId = p->id();
    const int row = c->zoomBlock();
    // From the day's heading to the zoomed block's end.
    m_handle.scrollToRowPart(
            std::size_t(day),
            [app, pageId, row](at::Window &window) -> std::optional<at::RowPart> {
                const PageView *v = app->tryGet<PageView>(pageId);
                const std::optional<at::RowPart> part = v ? v->embeddedPart(row, window) : std::nullopt;
                if (!part)
                    return std::nullopt;
                return at::RowPart{0, part->top + part->height};
            },
            at::ListPosition::Nearest, m_revealMargin, m_revealMargin);
}

// --- The header and the footer of the stream ----------------------------------------------------

bool JournalView::setHeaderHeight(float height)
{
    height = std::max(0.0f, height);
    if (std::abs(height - m_headerHeight) <= 0.01f)
        return false;
    m_headerHeight = height;
    return true;
}

bool JournalView::setFooterHeight(float height)
{
    height = std::max(0.0f, height);
    if (std::abs(height - m_footerHeight) <= 0.01f)
        return false;
    m_footerHeight = height;
    return true;
}

void JournalView::edgePainted(const ForeignFrame &f)
{
    m_edgeFrames.push_back(f);
    // (The list's view, kept for the next frame's layout.)
    if (f.kind == ForeignFrame::Kind::Header)
        m_viewport = f.mask;
}

// --- The last frame -----------------------------------------------------------------------------

std::optional<at::Rect> JournalView::dayBounds(int day) const
{
    if (day < 0 || day >= dayCount())
        return std::nullopt;
    const auto it = m_parts.find(key(m_slots[std::size_t(day)].info.date));
    if (it == m_parts.end() || it->second.frame != m_frame)
        return std::nullopt;
    return it->second.section;
}

std::optional<at::Rect> JournalView::rowBounds(int day, int row) const
{
    const at::Entity<PageView> *p = page(day);
    if (!p || !dayBounds(day))
        return std::nullopt;
    return p->read(*m_app).rowBounds(row);
}

int JournalView::dayAtY(float y) const
{
    for (std::size_t r = 0; r < m_slots.size(); ++r) {
        const auto it = m_parts.find(key(m_slots[r].info.date));
        if (it == m_parts.end() || it->second.frame != m_frame)
            continue;
        if (y >= it->second.section.top() && y < it->second.section.bottom())
            return int(r);
    }
    return -1;
}

std::optional<at::Point> JournalView::datePoint(int day) const
{
    if (!dayBounds(day))
        return std::nullopt;
    const at::Rect r = m_parts.at(key(m_slots[std::size_t(day)].info.date)).date;
    if (r.width() <= 0)
        return std::nullopt;
    return at::Point{r.left() + std::min(20.0f, r.width() / 2), r.top() + r.height() / 2};
}

std::optional<at::Point> JournalView::openAsPagePoint(int day) const
{
    if (!dayBounds(day))
        return std::nullopt;
    const at::Rect r = m_parts.at(key(m_slots[std::size_t(day)].info.date)).open;
    if (r.width() <= 0)
        return std::nullopt;
    return at::Point{r.left() + r.width() / 2, r.top() + r.height() / 2};
}

std::optional<at::Point> JournalView::promptPoint(int day) const
{
    if (!dayBounds(day))
        return std::nullopt;
    const at::Rect r = m_parts.at(key(m_slots[std::size_t(day)].info.date)).prompt;
    if (r.width() <= 0)
        return std::nullopt;
    return at::Point{r.left() + r.width() / 2, r.top() + r.height() / 2};
}

// --- Drawing ------------------------------------------------------------------------------------

at::AnyElement JournalView::render(at::Window &window, at::Context<JournalView> &cx)
{
    m_app = &cx.app();
    m_selfId = cx.entityId();
    m_frame = window.frameCount();
    fitColumn(window.viewportSize().width, cx);
    holdPendingPlace();
    m_edgeFrames.clear();
    // The days this frame shows (and a screen around) exist before the list lays them out; what
    // their pages asked to show is the list's to scroll to in this frame.
    makeDaysNear(window, cx);
    takeReveals();
    tellDaysTheirView(window);
    JournalView *self = this;
    const at::EntityId id = m_selfId;
    at::Div stream = at::div().sizeFull().bg(m_look.background).flexCol();
    // The new look's margin rule: one line through every day, under them (an outline day's place).
    if (m_marginLook.shown) {
        const float x = m_marginLook.ruleX(m_metrics.contentX, m_metrics.gutter);
        std::move(stream).child(at::div()
                                        .absolute()
                                        .left(x - m_marginLook.ruleWidth / 2)
                                        .top(0)
                                        .bottom(0)
                                        .w(m_marginLook.ruleWidth)
                                        .bg(m_marginLook.rule)
                                        .ariaHidden());
    }
    return std::move(stream)
            // A mouse's release anywhere: the days' pressed blocks are let go (a drag that left its
            // day ends here).
            .onMouseUp(at::MouseButton::Left,
                       [id](const at::MouseUpEvent &, at::Window &, at::App &a) {
                           a.updateEntity<JournalView>(id, [&](JournalView &j, at::Context<JournalView> &c) {
                               for (int d : j.madeDays())
                                   j.m_slots[std::size_t(d)].day->page.update(
                                           c.app(), [](PageView &v, at::Context<PageView> &pc) { v.pointerReleased(pc); });
                           });
                       })
            // A mouse's press on a block dragged into another day: the blocks between are selected
            // across the days (StreamSelection).
            .onMouseMove([id](const at::MouseMoveEvent &e, at::Window &, at::App &a) {
                if (e.pointer != at::PointerKind::Mouse || e.pressedButton != at::MouseButton::Left)
                    return;
                a.updateEntity<JournalView>(id, [&](JournalView &j, at::Context<JournalView> &) {
                    j.dragAcross(e.position);
                });
            })
            .child(at::list(u"journal", m_heights,
                            [self](std::size_t row, at::Window &, at::App &) -> at::AnyElement {
                                return self->renderDay(row);
                            })
                           .trackScroll(m_handle)
                           .header([self](at::Window &, at::App &) {
                               return edgeBox(ForeignFrame::Kind::Header, self->m_headerHeight,
                                              [self](const ForeignFrame &f) { self->edgePainted(f); });
                           })
                           .footer([self](at::Window &, at::App &) {
                               return edgeBox(ForeignFrame::Kind::Footer, self->m_footerHeight,
                                              [self](const ForeignFrame &f) { self->edgePainted(f); });
                           })
                           .ariaLabel(u"Journals")
                           .flex1()
                           // (The docked touch toolbar covers the bottom: the rows end above it.)
                           .pb(m_bottomInset)
                           .textSize(m_metrics.fontSize)
                           .lineHeight(m_metrics.lineHeight)
                           .textColor(m_palette.text)
                           .fontFamily(m_palette.bodyFamily))
            // A drag of a day's blocks: its moves and its release (the day may be scrolled away).
            .child(at::canvas([id](at::Rect, at::Window &window, at::App &) {
                       window.onMouseEvent([id](const at::PlatformInput &input, at::DispatchPhase phase,
                                                at::Window &w, at::App &app) {
                           if (phase != at::DispatchPhase::Capture)
                               return;
                           bool stop = false;
                           app.updateEntity<JournalView>(id, [&](JournalView &j, at::Context<JournalView> &) {
                               stop = j.followDrag(input);
                           });
                           if (stop)
                               w.stopPropagation();
                       });
                   })
                           .absolute()
                           .size(0))
            // After the frame: the days far from the view go; the view kept on the block at its top.
            .child(at::canvas([self](at::Rect, at::Window &window, at::App &app) {
                       self->keepAnchorOnBlock(window);
                       if (self->m_releaseScheduled)
                           return;
                       self->m_releaseScheduled = true;
                       const at::EntityId journal = self->m_selfId;
                       app.defer([journal](at::App &a) {
                           a.updateEntity<JournalView>(journal, [](JournalView &j, at::Context<JournalView> &) {
                               j.releaseFarDays();
                           });
                       });
                   })
                           .absolute()
                           .size(0));
}

at::AnyElement JournalView::renderDay(std::size_t row)
{
    if (row >= m_slots.size())
        return at::div().h(1);
    const DayInfo &info = m_slots[row].info;
    const PageMetrics &m = m_metrics;
    const Look &l = m_look;
    const QString longDate = formatDate ? formatDate(info.date) : info.date;
    JournalView *self = this;
    const std::u16string dateKey = key(info.date);
    at::Div section = at::div()
                              .id(at::ElementId(std::u16string_view(dateKey)))
                              .flexCol()
                              .pb(l.space2)
                              .role(at::Role::Group)
                              .ariaLabel(u16View(longDate));
    // Where the frame drew the day (its height known by its date from now on).
    std::move(section).child(at::canvas([self, dateKey](at::Rect bounds, at::Window &, at::App &) {
                                           // (Painted before the heading and the prompt: their
                                           // places are this frame's from here on.)
                                           Parts &p = self->m_parts[dateKey];
                                           p = Parts{};
                                           p.section = bounds;
                                           p.frame = self->m_frame;
                                           self->m_known[dateKey] = bounds.height();
                                       })
                                               .absolute()
                                               .inset(0));
    if (row > 0) {
        // The line between days (ContentJournalDay's separator: the text column's width).
        const float x = m.contentX + m.gutter;
        const float w = std::max(0.0f, (m.contentWidth > 0 ? m.contentWidth : 600.0f) - m.gutter);
        std::move(section).child(at::div().mt(l.gap).mb(l.gap).ml(x).w(w).h(1).bg(l.separator).ariaHidden());
    }
    std::move(section).child(heading(int(row), info));
    if (dayEmpty(int(row)))
        return std::move(section).child(prompt(int(row), info));
    if (const at::Entity<PageView> *p = page(int(row)))
        return std::move(section).child(*p);
    // Not made yet (a jump far away): the room it had, until the next frame makes it.
    const auto known = m_known.find(dateKey);
    const float rest = known != m_known.end() ? std::max(0.0f, known->second - 60) : kDayEstimate - 60;
    return std::move(section).child(at::div().h(rest));
}

at::AnyElement JournalView::heading(int day, const DayInfo &info)
{
    const PageMetrics &m = m_metrics;
    const Look &l = m_look;
    JournalView *self = this;
    const at::EntityId id = m_selfId;
    const QString longDate = formatDate ? formatDate(info.date) : info.date;
    const qsizetype comma = longDate.indexOf(QStringLiteral(", "));
    const QString weekday = comma > 0 ? longDate.left(comma) : QString();
    const QString rest = comma > 0 ? longDate.mid(comma + 2) : longDate;
    const QString today = todayDate();
    const QString yesterday =
            !today.isEmpty()
                            && QDate::fromString(info.date, Qt::ISODate).addDays(1) == QDate::fromString(today, Qt::ISODate)
                    ? l.yesterdayWord
                    : QString();
    const QString relative = info.isToday ? l.todayWord : yesterday;
    const float size = l.compact ? l.compactDateSize : (info.isToday ? l.todaySize : l.dateSize);
    const std::u16string dateKey = key(info.date);
    const QString date = info.date;
    auto openPage = [id, date](const at::ClickEvent &, at::Window &, at::App &a) {
        a.updateEntity<JournalView>(id, [&](JournalView &j, at::Context<JournalView> &) {
            if (j.onOpenAsPage)
                j.onOpenAsPage(date, false);
        });
    };
    // The date: a heading, underlined under the mouse; a click opens the day as a page.
    at::Div dateColumn = at::div().flex1().minW(0).flexCol();
    if (l.compact)
        std::move(dateColumn).child(
                at::div()
                        .textSize(l.captionSize)
                        .lineHeight(l.captionSize * 1.4f)
                        .fontSemibold()
                        .textColor(info.isToday ? l.accentText : l.muted)
                        .ariaHidden()
                        .child(at::text(u16View((relative.isEmpty() ? QString() : relative + QStringLiteral(" · "))
                                                + weekday.toUpper()))));
    at::Div dateText = at::div()
                               .id(u"date")
                               .textSize(size)
                               .lineHeight(std::round(size * l.lineHeightTight))
                               .fontSemibold()
                               .textColor(l.text)
                               .cursorPointer()
                               .role(at::Role::Heading)
                               .ariaLevel(1)
                               .ariaLabel(u16View(longDate))
                               .hover([](at::Style &s) { s.text.underline = at::UnderlineStyle{}; })
                               .onClick(openPage)
                               .child(at::text(u16View(l.compact ? rest : longDate)))
                               .child(at::canvas([self, dateKey](at::Rect b, at::Window &, at::App &) {
                                          self->m_parts[dateKey].date = b;
                                      })
                                              .absolute()
                                              .inset(0));
    if (!l.dateFamily.empty())
        std::move(dateText).fontFamily(l.dateFamily);
    std::move(dateColumn).child(std::move(dateText));
    at::Div row = at::div()
                          .flexRow()
                          .itemsCenter()
                          .gap(l.space2)
                          .ml(m.contentX + m.gutter)
                          .when(m.contentWidth > 0, [&](at::Div &&d) {
                              return std::move(d).maxW(std::max(0.0f, m.contentWidth - m.gutter));
                          })
                          .child(std::move(dateColumn));
    if (!l.compact && !relative.isEmpty()) {
        // The badge: today's in the accent, yesterday's neutral.
        std::move(row).child(at::div()
                                           .px(6)
                                           .py(1)
                                           .rounded(6)
                                           .bg(info.isToday ? l.accent : l.neutralBadge)
                                           .textColor(info.isToday ? l.onAccent : l.muted)
                                           .textSize(l.badgeSize)
                                           .lineHeight(l.badgeSize * 1.4f)
                                           .fontSemibold()
                                           .ariaHidden()
                                           .child(at::text(u16View(relative))));
    }
    // "Open as page" (a ghost button; on phones its icon only).
    at::Div open = at::div()
                           .id(u"open")
                           .flexRow()
                           .itemsCenter()
                           .gap(6)
                           .px(l.compact ? 6 : 8)
                           .h(l.compact ? l.touchTarget * 0.75f : 28)
                           .rounded(6)
                           .cursorPointer()
                           .textColor(l.muted)
                           .textSize(l.buttonSize)
                           .role(at::Role::Button)
                           .ariaLabel(u16View(l.openAsPage))
                           .hover([c = l.hover](at::Style &s) { s.background = at::Background::solid(c); })
                           .onClick(openPage);
    const std::shared_ptr<const at::VectorIcon> icon = pageIcon(QStringLiteral("external-link"));
    const at::Color ink = l.muted;
    const float iconSize = l.iconSize;
    std::move(open).child(at::canvas([icon, ink](at::Rect b, at::Window &w, at::App &) {
                              if (icon)
                                  w.paintIcon(*icon, b, ink);
                          })
                                         .size(iconSize)
                                         .flexShrink0());
    if (!l.compact)
        std::move(open).child(at::text(u16View(l.openAsPage)));
    std::move(open).child(at::canvas([self, dateKey](at::Rect b, at::Window &, at::App &) {
                                     self->m_parts[dateKey].open = b;
                                 })
                                         .absolute()
                                         .inset(0));
    (void)day;
    return std::move(row).child(std::move(open));
}

at::AnyElement JournalView::prompt(int day, const DayInfo &info)
{
    const PageMetrics &m = m_metrics;
    const Look &l = m_look;
    JournalView *self = this;
    const at::EntityId id = m_selfId;
    const std::u16string dateKey = key(info.date);
    const PageController *c = controller(day);
    const bool readOnly = l.readOnly || (c && c->readOnly());
    const QString text = readOnly ? (info.isToday ? l.readOnlyToday : l.readOnlyDay)
                                  : info.isToday ? (l.touch ? l.promptTodayTap : l.promptTodayClick)
                                                 : (l.touch ? l.promptDayTap : l.promptDayClick);
    const float x = m.contentX + m.gutter - l.space2;
    const float w = std::max(0.0f, (m.contentWidth > 0 ? m.contentWidth : 600.0f) - m.gutter + 2 * l.space2);
    const std::shared_ptr<const at::VectorIcon> icon = pageIcon(QStringLiteral("square-pen"));
    const at::Color ink = l.muted;
    const float iconSize = l.iconSize;
    const QString date = info.date;
    return at::div()
            .mt(l.space2)
            .ml(x)
            .maxW(w)
            .minH(l.touchTarget)
            .px(l.space3)
            .py(l.space2)
            .flexRow()
            .itemsCenter()
            .gap(l.space2)
            .rounded(l.radius)
            .border(1)
            .borderColor(l.separator)
            .id(u"prompt")
            .role(at::Role::Button)
            .ariaLabel(u16View(text))
            .when(!readOnly, [](at::Div &&d) { return std::move(d).cursorText(); })
            .hover([c = l.hover](at::Style &s) { s.background = at::Background::solid(c); })
            .onClick([id, date](const at::ClickEvent &, at::Window &, at::App &a) {
                a.updateEntity<JournalView>(id, [&](JournalView &j, at::Context<JournalView> &cx) {
                    const int d = j.exactRowOfDate(date);
                    if (d < 0)
                        return;
                    if (j.onBeginRequested && j.onBeginRequested(d))
                        return;
                    j.beginDay(d, cx);
                });
            })
            .child(at::canvas([icon, ink](at::Rect b, at::Window &win, at::App &) {
                       if (icon)
                           win.paintIcon(*icon, b, ink);
                   })
                           .size(iconSize)
                           .flexShrink0())
            .child(at::div().flex1().minW(0).textColor(l.muted).child(at::text(u16View(text))))
            .child(at::canvas([self, dateKey](at::Rect b, at::Window &, at::App &) {
                       self->m_parts[dateKey].prompt = b;
                   })
                           .absolute()
                           .inset(0));
}

} // namespace brulion::editor::atr
