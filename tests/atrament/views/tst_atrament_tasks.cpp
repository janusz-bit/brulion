// The Tasks view's list drawn by Atrament (src/app/views/atrament/tasksview.h; docs/ATRAMENT.md "The
// views in Atrament (M3)", Tasks): a TaskListModel over an in-memory VaultIndex drawn headless on
// Atrament's test platform — its sections and tasks as rows (a header with its count, a task's box,
// its text with clickable links and tags, its chips), what a click asks of the view (the box:
// "toggle" with the task's file and line; the row: "open"; a header: "toggleSection"; a tag: "link"),
// the right-click menus, the keys (↑/↓ through the tasks, Space, Enter), the rows for screen readers,
// and the rows following the model when a filter changes; the new look (newLook*: chips on the text's
// line and never cut, the colours' jobs, a phone's swipe and its actions).
#include "modelrows.h"
#include "pageicons.h"
#include "planningtest.h"
#include "tasklistmodel.h"
#include "tasksview.h"
#include "text/fonts.h"
#include "ui/testplatform.h"

#include <QColor>
#include <QStringListModel>
#include <QTest>

#include <memory>

using namespace brulion;
using namespace brulion::planning;
using namespace brulion::views::atr;
using namespace Qt::StringLiterals;
namespace at = brulion::atrament;
using brulion::editor::atr::u16View;

namespace {

std::shared_ptr<at::FontCollection> loadFonts()
{
    static std::shared_ptr<at::FontCollection> fonts = [] {
        auto f = std::make_shared<at::FontCollection>();
        const std::string dir = BRULION_SOURCE_DIR "/assets/fonts/";
        for (const char *file : {"ui/BrulionInter-Regular.ttf", "ui/BrulionInter-Bold.ttf", "BrulionEmoji.ttf"})
            f->addFontFile(dir + file);
        f->setFallbackFamilies({u"Brulion Emoji", u"Brulion Inter"});
        return f;
    }();
    return fonts;
}

QString str(std::u16string_view s)
{
    return QString(reinterpret_cast<const QChar *>(s.data()), qsizetype(s.size()));
}

// Today 2026-11-28: one task overdue, one today, one later, one without a date, one done.
const test::Files Vault = {
        {u"Dziennik/2026-11-28.md"_s, u"- [ ] Zadzwonić do Łucji 📅 2026-11-28\n- [ ] Kupić płytki 📅 2026-11-20\n"
                                      "- [x] Wymienić żarówkę 📅 2026-11-25 🔺 ✅ 2026-11-27\n"_s},
        {u"Projekty.md"_s, u"# Projekty\n- [ ] Napisać raport 📅 2026-12-15 ⏫\n- [ ] Przejrzeć notatki #praca\n"
                           "- [ ] Remont łazienki\n  - [ ] Kupić fugę\n"_s},
};

struct Harness {
    std::unique_ptr<VaultIndex> index;
    TaskListModel model;
    std::shared_ptr<at::TestPlatform> platform = std::make_shared<at::TestPlatform>();
    at::App app{platform, loadFonts()};
    at::TestWindow &tw;
    at::Entity<TasksView> view;
    QStringList actions; // "action key=value …", in the order asked

    explicit Harness(const test::Files &files = Vault, at::Size size = {520, 800})
        : index(test::makeIndex(files)), tw(platform->newWindow(size, 1))
    {
        model.setToday(u"2026-11-28"_s);
        model.setLocale(u"pl"_s);
        model.setVaultIndexObject(index.get());
        view = app.newEntity<TasksView>(&model);
        view.update(app, [this](TasksView &v, at::Context<TasksView> &) {
            v.onAction = [this](const QString &action, const QVariantMap &args) {
                QStringList parts{action};
                for (auto it = args.cbegin(); it != args.cend(); ++it)
                    if (it.key() != u"x" && it.key() != u"y")
                        parts.append(it.key() + u'=' + it.value().toString());
                actions.append(parts.join(u' '));
            };
        });
        app.openWindow(tw, view);
        window().setAccessibilityEnabled(true);
        tw.settle();
    }
    const TasksView &tasks() { return view.read(app); }
    at::Window &window() { return *app.windows().front(); }
    int rowOf(const QString &textPart)
    {
        for (int r = 0; r < model.rowCount(); ++r)
            if (model.data(model.index(r), TaskListModel::TextRole).toString().contains(textPart)
                || model.data(model.index(r), TaskListModel::SectionLabelRole).toString() == textPart)
                return r;
        return -1;
    }
    at::Rect part(int row, TasksView::Part p)
    {
        const std::optional<at::Rect> b = tasks().partBounds(row, p);
        return b.value_or(at::Rect{});
    }
    const at::AccessibilityNode *node(at::Role role, std::u16string_view name)
    {
        for (const at::AccessibilityNode *n : window().accessibilityTree().nodes())
            if (n->role == role && n->name.find(name) != std::u16string_view::npos)
                return n;
        return nullptr;
    }
    QString dump() { return str(window().accessibilityTree().dump()); }
    // The smallest node of any role whose name holds `name` (a row's list item is named by all its
    // text: the chip's own node is inside it).
    const at::AccessibilityNode *named(const QString &name)
    {
        const at::AccessibilityNode *best = nullptr;
        for (const at::AccessibilityNode *n : window().accessibilityTree().nodes())
            if (str(n->name).contains(name)
                && (!best || n->bounds.width() * n->bounds.height() < best->bounds.width() * best->bounds.height()))
                best = n;
        return best;
    }
};

} // namespace

class TestAtramentTasks : public QObject {
    Q_OBJECT
private Q_SLOTS:
    // (The app's icons from the source tree: the check of a done task's box, the chevrons.)
    void initTestCase() { editor::atr::setPageIconFolder(QStringLiteral(BRULION_SOURCE_DIR "/assets/icons")); }
    void sectionsAndTasksDrawn();
    void clicksAskTheView();
    void menusAtTheirPoint();
    void keysMoveToggleAndOpen();
    void rowsFollowTheModel();
    void subtasksFold();
    void lookFromItsMap();
    void currentTaskAtTheEnd();
    void chipsOfEveryKind();
    void doneTasksAndLinkMenus();
    void keysTheListLeavesAlone();
    void modelRowsFollowTheirModel();
    void headersCurrentAndLook();
    void nearestTasks();
    void addDateChip();
    void dependencyChips();
    void cancelledTextStruckThrough();
    void ctrlClickOnATagOpensItsPage();
    void longPressOpensTheMenus();
    void newLookChipsOnTheTextsLine();
    void newLookWrapsWithoutCuttingAChip();
    void newLookColoursHaveOneJobEach();
    void newLookSwipeActions();
    void newLookFromItsMap();
    void newLookRowsAct();
    void newLookIconsAndTomorrow();
};

// Every row of the model drawn by Atrament: the sections' headers with their counts (Done folded,
// its tasks left out), each task's box (checked when done), its text and its chips — the due date's
// label (an overdue one says so), the priority, the page it is written in.
void TestAtramentTasks::sectionsAndTasksDrawn()
{
    Harness h;
    QVERIFY(h.model.rowCount() >= 8);
    QCOMPARE(h.tasks().drawnRows(), h.model.rowCount());
    const at::AccessibilityNode *overdue = h.node(at::Role::Heading, u"Przeterminowane");
    QVERIFY2(overdue || h.node(at::Role::Heading, u"Overdue"), qPrintable(h.dump()));
    const at::AccessibilityNode *box = h.node(at::Role::CheckBox, u"Kupić płytki");
    QVERIFY2(box, qPrintable(h.dump()));
    QVERIFY(box->states.checkable);
    QVERIFY(!box->states.checked);
    // The chips: the overdue date, the priority; the page of a task in a page (not of a day's).
    const QString dump = h.dump();
    const QString due = h.model.data(h.model.index(h.rowOf(u"Kupić"_s)), TaskListModel::DueLabelRole).toString();
    QVERIFY(!due.isEmpty());
    QVERIFY2(dump.contains(due), qPrintable(dump));
    QVERIFY2(dump.contains(u"Projekty"_s), qPrintable(dump));
    const QString priority = h.model.data(h.model.index(h.rowOf(u"raport"_s)), TaskListModel::PriorityNameRole).toString();
    QVERIFY(!priority.isEmpty());
    // Each task row below its header, in the model's order.
    float last = -1;
    for (int r = 0; r < h.model.rowCount(); ++r) {
        const at::Rect b = h.part(r, TasksView::Part::Row);
        QVERIFY2(b.height() > 0 && b.top() >= last, qPrintable(u"row %1 at %2"_s.arg(r).arg(b.top())));
        last = b.top();
    }
}

// The box: "toggle" with the task's file, line, text and status; the row: "open" at its line; a
// section's header: "toggleSection"; a #tag: "link" with its URL and the task's file.
void TestAtramentTasks::clicksAskTheView()
{
    Harness h;
    const int task = h.rowOf(u"Kupić płytki"_s);
    QVERIFY(task >= 0);
    h.tw.simulateClick(h.part(task, TasksView::Part::Box).center());
    QCOMPARE(h.actions.size(), 1);
    const QString text = h.model.data(h.model.index(task), TaskListModel::TextRole).toString();
    QCOMPARE(h.actions.last(), u"toggle line=1 path=Dziennik/2026-11-28.md status=todo text="_s + text);
    const at::Rect row = h.part(task, TasksView::Part::Row);
    h.tw.simulateClick({row.right() - 4, row.top() + 4});
    QCOMPARE(h.actions.last(), u"open line=1 path=Dziennik/2026-11-28.md"_s);
    const int header = h.rowOf(h.model.data(h.model.index(0), TaskListModel::SectionLabelRole).toString());
    QCOMPARE(header, 0);
    h.tw.simulateClick(h.part(0, TasksView::Part::Row).center());
    QVERIFY2(h.actions.last().startsWith(u"toggleSection section="_s), qPrintable(h.actions.last()));
    const at::AccessibilityNode *tag = h.node(at::Role::Link, u"praca");
    QVERIFY2(tag, qPrintable(h.dump()));
    h.tw.simulateClick(tag->bounds.center());
    QCOMPARE(h.actions.last(), u"link path=Projekty.md url=tag:praca"_s);
}

// A right-click on the box: its status menu; on the row: the task's menu; each at the click's point.
void TestAtramentTasks::menusAtTheirPoint()
{
    Harness h;
    QVariantMap last;
    h.view.update(h.app, [&](TasksView &v, at::Context<TasksView> &) {
        v.onAction = [&](const QString &action, const QVariantMap &args) {
            last = args;
            last.insert(u"action"_s, action);
        };
    });
    const int task = h.rowOf(u"raport"_s);
    const at::Point onBox = h.part(task, TasksView::Part::Box).center();
    h.tw.simulateClick(onBox, at::MouseButton::Right);
    QCOMPARE(last.value(u"action"_s).toString(), u"statusMenu"_s);
    QCOMPARE(last.value(u"path"_s).toString(), u"Projekty.md"_s);
    QCOMPARE(last.value(u"line"_s).toInt(), 1);
    QCOMPARE(last.value(u"x"_s).toReal(), qreal(onBox.x));
    QCOMPARE(last.value(u"y"_s).toReal(), qreal(onBox.y));
    const at::Rect row = h.part(task, TasksView::Part::Row);
    h.tw.simulateClick({row.right() - 4, row.top() + 4}, at::MouseButton::Right);
    QCOMPARE(last.value(u"action"_s).toString(), u"menu"_s);
    QCOMPARE(last.value(u"key"_s).toString(), u"Projekty.md:1"_s);
    // A right-click on a chip: its token's menu, with the token's value.
    const at::Rect chip = h.part(task, TasksView::Part::Chip); // (the due date's, the first)
    QVERIFY(chip.width() > 0);
    h.tw.simulateClick(chip.center(), at::MouseButton::Right);
    QCOMPARE(last.value(u"action"_s).toString(), u"tokenMenu"_s);
    QCOMPARE(last.value(u"kind"_s).toString(), u"due"_s);
    QCOMPARE(last.value(u"value"_s).toString(), h.model.data(h.model.index(task), TaskListModel::DueRole).toString());
    QCOMPARE(last.value(u"path"_s).toString(), u"Projekty.md"_s);
    const QString priority = h.model.data(h.model.index(task), TaskListModel::PriorityNameRole).toString();
    QVERIFY(!priority.isEmpty());
}

// ↓ / ↑ move through the tasks (headers skipped), the current one marked for screen readers; Space
// toggles it, Enter opens it.
void TestAtramentTasks::keysMoveToggleAndOpen()
{
    Harness h;
    h.tw.simulateClick(h.part(h.rowOf(u"Kupić"_s), TasksView::Part::Text).center());
    h.actions.clear();
    QCOMPARE(h.tasks().currentRow(), h.rowOf(u"Kupić"_s));
    h.tw.simulateKeystrokes(u"down");
    h.tw.settle();
    QCOMPARE(h.tasks().currentRow(), h.rowOf(u"Zadzwonić"_s)); // past Today's header
    h.tw.simulateKeystrokes(u"space");
    QVERIFY2(h.actions.size() == 1 && h.actions.last().startsWith(u"toggle "_s) && h.actions.last().contains(u"Zadzwonić"_s),
             qPrintable(h.actions.join(u" | "_s)));
    h.tw.simulateKeystrokes(u"enter");
    QCOMPARE(h.actions.last(), u"open line=0 path=Dziennik/2026-11-28.md"_s);
    h.tw.simulateKeystrokes(u"up");
    h.tw.settle();
    QCOMPARE(h.tasks().currentRow(), h.rowOf(u"Kupić"_s));
    h.tw.simulateKeystrokes(u"up"); // the first task: it stays
    QCOMPARE(h.tasks().currentRow(), h.rowOf(u"Kupić"_s));
    const at::AccessibilityNode *box = h.node(at::Role::CheckBox, u"Kupić płytki");
    QVERIFY(box);
    // The current task gone from the list (a filter, ticked off into Done): the task at its place.
    h.model.setTagFilter(u"praca"_s);
    h.tw.settle();
    QCOMPARE(h.tasks().currentRow(), h.rowOf(u"Przejrzeć notatki"_s));
    h.model.setTagFilter(u"nic-takiego"_s);
    h.tw.settle();
    QCOMPARE(h.tasks().currentRow(), -1);
}

// A filter set on the model: the rows that went are gone from the view, the rows left drawn.
void TestAtramentTasks::rowsFollowTheModel()
{
    Harness h;
    const int before = h.model.rowCount();
    h.model.setTagFilter(u"praca"_s);
    h.tw.settle();
    QVERIFY(h.model.rowCount() < before);
    QCOMPARE(h.tasks().drawnRows(), h.model.rowCount());
    QVERIFY(h.node(at::Role::CheckBox, u"Przejrzeć notatki"));
    QVERIFY(!h.node(at::Role::CheckBox, u"Kupić płytki"));
    h.model.setTagFilter(QString());
    h.tw.settle();
    QCOMPARE(h.tasks().drawnRows(), before);
    QVERIFY(h.node(at::Role::CheckBox, u"Kupić płytki"));
}

// A task with subtasks listed under it: its subtask indented, its chip ("1 subtask") folds them.
void TestAtramentTasks::subtasksFold()
{
    Harness h;
    const int parent = h.rowOf(u"Remont"_s);
    const int child = h.rowOf(u"Kupić fugę"_s);
    QVERIFY(parent >= 0 && child == parent + 1);
    QVERIFY(h.part(child, TasksView::Part::Box).left() > h.part(parent, TasksView::Part::Box).left() + 10);
    const QString chip = h.model.data(h.model.index(parent), TaskListModel::ProgressRole).toString();
    const at::AccessibilityNode *fold = h.node(at::Role::Button, chip.isEmpty() ? u"subtask" : u16View(chip));
    QVERIFY2(fold, qPrintable(h.dump()));
    h.tw.simulateClick(fold->bounds.center());
    QCOMPARE(h.actions.last(), u"fold key=Projekty.md:3"_s);
    // A flat list (no subtasks under it): its progress is no button.
    h.model.setNestSubtasks(false);
    h.tw.settle();
    QVERIFY(h.model.data(h.model.index(h.rowOf(u"Remont"_s)), TaskListModel::SubtaskCountRole).toInt() == 0);
    QVERIFY2(!h.node(at::Role::Button, chip.isEmpty() ? u"subtask" : u16View(chip)), qPrintable(h.dump()));
}

// AtramentView.viewLook as TasksLook: colours (a QColor or a name), sizes, the UI font, the text's
// palette; what the map lacks keeps its default; a part by its name.
void TestAtramentTasks::lookFromItsMap()
{
    const TasksLook defaults;
    const TasksLook look = TasksLook::fromMap({{u"background"_s, QColor(u"#102030"_s)},
                                               {u"danger"_s, u"#ff0000"_s},
                                               {u"text"_s, QColor(Qt::black)},
                                               {u"textSize"_s, 18},
                                               {u"indent"_s, 30.5},
                                               {u"uiFamily"_s, u"Brulion Inter"_s}});
    QCOMPARE(look.background, at::rgb(0x102030));
    QCOMPARE(look.danger, at::rgb(0xff0000));
    QCOMPARE(look.text.text, at::rgb(0x000000));
    QCOMPARE(look.textSize, 18.0f);
    QCOMPARE(look.indent, 30.5f);
    QCOMPARE(look.lineHeight, defaults.lineHeight);
    QCOMPARE(look.accent, defaults.accent);
    QCOMPARE(look.text.link, defaults.text.link);
    QVERIFY(look.uiFamily == u"Brulion Inter");
    QCOMPARE(TasksView::partNamed(u"box"_s), TasksView::Part::Box);
    QCOMPARE(TasksView::partNamed(u"chip"_s), TasksView::Part::Chip);
    QCOMPARE(TasksView::partNamed(u"text"_s), TasksView::Part::Text);
    QCOMPARE(TasksView::partNamed(u"anything"_s), TasksView::Part::Row);
}

// The current task the last one and the rows after the remaining tasks gone: the task before it.
void TestAtramentTasks::currentTaskAtTheEnd()
{
    Harness h;
    h.tw.simulateClick(h.part(h.rowOf(u"Kupić fugę"_s), TasksView::Part::Text).center());
    QCOMPARE(h.tasks().currentRow(), h.rowOf(u"Kupić fugę"_s));
    h.model.setTagFilter(u"praca"_s);
    h.tw.settle();
    QCOMPARE(h.tasks().currentRow(), h.rowOf(u"Przejrzeć notatki"_s));
    h.tw.simulateKeystrokes(u"down"); // the last: it stays
    QCOMPARE(h.tasks().currentRow(), h.rowOf(u"Przejrzeć notatki"_s));
}

// Every chip TasksRow has, in its colours: an overdue date and "Waits for" in the danger colours,
// the scheduled and start dates, the recurrence, the priority not; where a daily note's task is
// written ("Journal · …"); a plain task none but where it is.
void TestAtramentTasks::chipsOfEveryKind()
{
    Harness h({{u"journals/2026-11-28.md"_s, u"- [ ] Zapłacić rachunek 📅 2026-11-20 ⏳ 2026-11-29 🛫 2026-11-25 🔁 every week "
                                              "⏫ ⛔ zam1 ⏰ 2026-11-29 09:00\n- [ ] Zamówić węgiel 🆔 zam1\n- [ ] Zwykłe zadanie\n"
                                              "- DOING Napisać raport\n  :LOGBOOK:\n"
                                              "  CLOCK: [2026-11-28 Sat 08:00:00]--[2026-11-28 Sat 09:05:00] =>  01:05:00\n"
                                              "  :END:\n"_s}});
    const int bill = h.rowOf(u"Zapłacić"_s);
    QVERIFY(bill >= 0);
    const QString dump = h.dump();
    const auto data = [&](int role) { return h.model.data(h.model.index(bill), role).toString(); };
    const QString time = h.model.data(h.model.index(h.rowOf(u"Napisać raport"_s)), TaskListModel::TimeLabelRole).toString();
    for (const QString &label : {data(TaskListModel::ScheduledLabelRole), data(TaskListModel::RecurrenceLabelRole),
                                 data(TaskListModel::StartLabelRole), data(TaskListModel::ReminderLabelRole), time}) {
        QVERIFY(!label.isEmpty());
        QVERIFY2(dump.contains(label), qPrintable(label + u" in "_s + dump));
    }
    QVERIFY2(dump.contains(u"Waits for: Zamówić węgiel"_s), qPrintable(dump));
    QVERIFY2(dump.contains(u"Journal · "_s), qPrintable(dump));
    // The danger colours: the overdue date and the wait, nothing else.
    int danger = 0;
    for (const at::Primitive &p : h.tw.lastScene()->primitives())
        if (const auto *q = std::get_if<at::Quad>(&p); q && q->background.color == h.tasks().look().dangerChip)
            ++danger;
    QCOMPARE(danger, 2);
    // A plain task: no chip of subtasks, no progress.
    QVERIFY2(!dump.contains(u"subtask"_s), qPrintable(dump));
    QCOMPARE(h.tasks().rowData(-1).key, QString());
    QVERIFY(!h.tasks().partBounds(999, TasksView::Part::Row));
}

// A done task (Done unfolded): its box checked (a check drawn in it); a right-click on a #tag: the
// link's menu with the task's file; the UI font from the look.
void TestAtramentTasks::doneTasksAndLinkMenus()
{
    Harness h;
    QVariantMap last;
    h.view.update(h.app, [&](TasksView &v, at::Context<TasksView> &cx) {
        TasksLook look = v.look();
        look.uiFamily = u"Brulion Inter";
        v.setLook(look, cx);
        v.onAction = [&](const QString &action, const QVariantMap &args) {
            last = args;
            last.insert(u"action"_s, action);
        };
    });
    h.model.toggleSection(u"done"_s);
    h.tw.settle();
    const at::AccessibilityNode *done = h.node(at::Role::CheckBox, u"Wymienić żarówkę");
    QVERIFY2(done, qPrintable(h.dump()));
    QVERIFY(done->states.checked);
    // Its past due date and its highest priority are no danger: it is done (only Kupić's is).
    int danger = 0;
    for (const at::Primitive &p : h.tw.lastScene()->primitives())
        if (const auto *q = std::get_if<at::Quad>(&p); q && q->background.color == h.tasks().look().dangerChip)
            ++danger;
    QCOMPARE(danger, 1);
    const at::AccessibilityNode *tag = h.node(at::Role::Link, u"praca");
    QVERIFY(tag);
    h.tw.simulateClick(tag->bounds.center(), at::MouseButton::Right);
    QCOMPARE(last.value(u"action"_s).toString(), u"linkMenu"_s);
    QCOMPARE(last.value(u"url"_s).toString(), u"tag:praca"_s);
    QCOMPARE(last.value(u"path"_s).toString(), u"Projekty.md"_s);
}

// Keys with a modifier are not the list's; Space and Enter with no current task do nothing.
void TestAtramentTasks::keysTheListLeavesAlone()
{
    Harness h;
    h.view.update(h.app, [&](TasksView &v, at::Context<TasksView> &) { h.window().focus(v.focusHandle()); });
    h.tw.simulateKeystrokes(u"space enter");
    QVERIFY(h.actions.isEmpty());
    h.tw.simulateKeystrokes(u"ctrl-down");
    QCOMPARE(h.tasks().currentRow(), -1);
    h.tw.simulateKeystrokes(u"down");
    QVERIFY(h.tasks().currentRow() > 0);
}

// ModelRows over a plain list model: a row per row, rows inserted, removed and moved in place,
// the model reset; a row's data changed makes its height an estimate again; each change told
// (rows gone: true); a row revealed only when it exists.
void TestAtramentTasks::modelRowsFollowTheirModel()
{
    QStringListModel model({u"a"_s, u"b"_s, u"c"_s});
    ModelRows rows(20);
    QList<bool> told;
    rows.follow(&model, [&](bool went) { told.append(went); });
    QCOMPARE(rows.heights().count(), std::size_t(3));
    rows.heights().setMeasured(1, 33);
    model.insertRows(1, 2);
    QCOMPARE(rows.heights().count(), std::size_t(5));
    QCOMPARE(rows.heights().heightOf(3), 33.0f); // "b" moved down with its height
    QCOMPARE(told, QList<bool>{false});
    model.removeRows(0, 1);
    QCOMPARE(rows.heights().count(), std::size_t(4));
    QCOMPARE(rows.heights().heightOf(2), 33.0f);
    QCOMPARE(told.last(), true);
    QVERIFY(model.moveRows({}, 2, 1, {}, 0)); // "b" to the top
    QCOMPARE(rows.heights().count(), std::size_t(4));
    QCOMPARE(rows.heights().heightOf(0), 33.0f);
    QCOMPARE(told.last(), true);
    QVERIFY(model.moveRows({}, 0, 1, {}, 3)); // and down again, before the last
    QCOMPARE(rows.heights().heightOf(2), 33.0f);
    QVERIFY(model.moveRows({}, 2, 1, {}, 0));
    // Two rows moved keep their heights, in their order.
    rows.heights().setMeasured(1, 44);
    QVERIFY(model.moveRows({}, 0, 2, {}, 4)); // rows 0, 1 behind the last two
    QCOMPARE(rows.heights().heightOf(2), 33.0f);
    QCOMPARE(rows.heights().heightOf(3), 44.0f);
    QVERIFY(model.moveRows({}, 2, 2, {}, 0));
    // The list's anchor follows its row: rows in front of it inserted and removed.
    rows.list().scrollToAnchor(2, 5);
    model.insertRows(0, 3);
    QCOMPARE(rows.list().anchorRow(), std::size_t(5));
    model.removeRows(0, 2);
    QCOMPARE(rows.list().anchorRow(), std::size_t(3));
    QVERIFY(model.moveRows({}, 0, 1, {}, 5)); // a row from in front of it to behind it
    QCOMPARE(rows.list().anchorRow(), std::size_t(2));
    model.removeRows(0, 1);
    model.insertRows(0, 1);
    rows.heights().setMeasured(0, 41);
    model.setData(model.index(0), u"B"_s);
    QVERIFY(!rows.heights().isMeasured(0));
    QCOMPARE(told.last(), false);
    model.setStringList({u"x"_s});
    QCOMPARE(rows.heights().count(), std::size_t(1));
    QCOMPARE(told.last(), true);
    QVERIFY(rows.reveal(0));
    QVERIFY(!rows.reveal(1));
    QVERIFY(!rows.reveal(-1));
    ModelRows none(20);
    none.follow(nullptr, [&](bool) { told.append(false); });
    QCOMPARE(none.heights().count(), std::size_t(0));
}

// A header says whether its section is folded; only the current task has the current row's colour;
// a bigger text size from the look measures the rows again (they grow).
void TestAtramentTasks::headersCurrentAndLook()
{
    Harness h;
    QVERIFY(h.node(at::Role::Heading, u"Overdue")->states.expanded);
    QCOMPARE(h.node(at::Role::Heading, u"Overdue")->level, 2);
    QVERIFY(!h.node(at::Role::Heading, u"Done")->states.expanded);
    auto currentQuads = [&] {
        int n = 0;
        for (const at::Primitive &p : h.tw.lastScene()->primitives())
            if (const auto *q = std::get_if<at::Quad>(&p); q && q->background.color == h.tasks().look().current)
                ++n;
        return n;
    };
    QCOMPARE(currentQuads(), 0);
    h.view.update(h.app, [&](TasksView &v, at::Context<TasksView> &cx) { v.moveCurrent(1, cx); });
    h.tw.settle();
    QCOMPARE(currentQuads(), 1);
    const int task = h.rowOf(u"raport"_s);
    const float before = h.part(task, TasksView::Part::Row).height();
    h.view.update(h.app, [](TasksView &v, at::Context<TasksView> &cx) {
        TasksLook look = v.look();
        look.textSize = 28;
        look.lineHeight = 40;
        v.setLook(look, cx);
    });
    h.tw.settle();
    QVERIFY2(h.part(task, TasksView::Part::Row).height() > before + 10,
             qPrintable(u"%1 → %2"_s.arg(before).arg(h.part(task, TasksView::Part::Row).height())));
}

// The task at a row or the first after it, else the last before it: from a header, from the last
// row (Done's header), from nowhere.
void TestAtramentTasks::nearestTasks()
{
    Harness h;
    const int last = h.model.rowCount() - 1;
    QCOMPARE(h.model.data(h.model.index(last), TaskListModel::RowTypeRole).toString(), u"header"_s);
    QCOMPARE(h.tasks().nearestTask(0), 1);
    QCOMPARE(h.tasks().nearestTask(last), h.rowOf(u"Kupić fugę"_s));
    QCOMPARE(h.tasks().nearestTask(last + 5), h.rowOf(u"Kupić fugę"_s));
    QCOMPARE(h.tasks().nearestTask(-1), -1);
}

// An open task with no due nor scheduled date has an "Add date" chip (TasksRow's): its click asks for
// the quick date menu (QuickDateMenu, through PlanningTokenMenu.openAddDate) under the chip; a dated
// or a closed task has none.
void TestAtramentTasks::addDateChip()
{
    Harness h;
    QVariantMap last;
    h.view.update(h.app, [&](TasksView &v, at::Context<TasksView> &) {
        v.onAction = [&](const QString &action, const QVariantMap &args) {
            last = args;
            last.insert(u"action"_s, action);
        };
    });
    const int notes = h.rowOf(u"Przejrzeć notatki"_s);
    QVERIFY(notes >= 0);
    const at::Rect chip = h.part(notes, TasksView::Part::AddDate);
    QVERIFY2(chip.width() > 0, "the chip drawn");
    QCOMPARE(TasksView::partNamed(u"addDate"_s), TasksView::Part::AddDate);
    // (A button for screen readers.)
    const at::AccessibilityNode *button = h.node(at::Role::Button, u"Add date");
    QVERIFY2(button, qPrintable(h.dump()));
    h.tw.simulateClick(chip.center());
    QCOMPARE(last.value(u"action"_s).toString(), u"dateMenu"_s);
    QCOMPARE(last.value(u"path"_s).toString(), u"Projekty.md"_s);
    QCOMPARE(last.value(u"line"_s).toInt(), 2);
    QVERIFY(last.value(u"text"_s).toString().contains(u"Przejrzeć notatki"_s));
    QCOMPARE(last.value(u"x"_s).toReal(), qreal(chip.left()));
    QCOMPARE(last.value(u"y"_s).toReal(), qreal(chip.bottom()));
    // None on a task with a date, nor on a done one; one on each open task without a date (notatki,
    // the renovation and its grout).
    QCOMPARE(h.part(h.rowOf(u"raport"_s), TasksView::Part::AddDate).width(), 0.0f);
    QCOMPARE(h.part(h.rowOf(u"żarówkę"_s), TasksView::Part::AddDate).width(), 0.0f);
    int buttons = 0;
    for (const at::AccessibilityNode *n : h.window().accessibilityTree().nodes())
        buttons += n->role == at::Role::Button && n->name == u"Add date";
    QCOMPARE(buttons, 3);
}

// A task others wait for: "Blocks n tasks" (while open); a task whose dependency is not there or
// goes round: "Missing dependency" / "Dependency cycle" (TasksRow's chips).
void TestAtramentTasks::dependencyChips()
{
    Harness h(
            {{u"Plan.md"_s, u"- [ ] Zamówić płytki 🆔 plytki\n- [ ] Położyć płytki ⛔ plytki\n"
                            "- [ ] Pomalować ściany ⛔ farba\n- [ ] Raz 🆔 raz ⛔ dwa\n- [ ] Dwa 🆔 dwa ⛔ raz\n"_s}});
    const QString dump = h.dump();
    const at::AccessibilityNode *blocks = h.named(u"Blocks 1 task(s)"_s);
    QVERIFY2(blocks && h.part(h.rowOf(u"Zamówić"_s), TasksView::Part::Row).contains(blocks->bounds.center()),
             qPrintable(dump));
    const at::AccessibilityNode *missing = h.named(u"Missing dependency"_s);
    QVERIFY2(missing && h.part(h.rowOf(u"Pomalować"_s), TasksView::Part::Row).contains(missing->bounds.center()),
             qPrintable(dump));
    QVERIFY2(dump.contains(u"Dependency cycle"_s), qPrintable(dump));
    QCOMPARE(dump.count(u"Missing dependency"_s), 1);
    QCOMPARE(dump.count(u"Blocks "_s), 3); // (the tasks others wait for: Zamówić, and Raz and Dwa each other)
    // (A neutral chip, not a warning's red.)
    for (const at::Primitive &p : h.tw.lastScene()->primitives())
        if (const auto *q = std::get_if<at::Quad>(&p); q && q->bounds.contains(missing->bounds.center()))
            QVERIFY(!(q->background.color == h.tasks().look().dangerChip));
}

// A cancelled task's text struck through (TasksRow's font.strikeout), an open one's not.
void TestAtramentTasks::cancelledTextStruckThrough()
{
    Harness h({{u"Plan.md"_s, u"- [-] Odwołana dostawa\n- [ ] Otwarte zadanie\n"_s}});
    h.model.toggleSection(u"done"_s);
    h.tw.settle();
    // (A line across the text: a quad a pixel or two high in the text's bounds.)
    const auto struck = [&h](int row) {
        const at::Rect text = h.part(row, TasksView::Part::Text);
        int lines = 0;
        for (const at::Primitive &p : h.tw.lastScene()->primitives())
            if (const auto *q = std::get_if<at::Quad>(&p);
                q && q->bounds.height() <= 2.5f && q->bounds.width() > 20 && text.contains(q->bounds.center()))
                ++lines;
        return lines;
    };
    const int cancelled = h.rowOf(u"Odwołana"_s), open = h.rowOf(u"Otwarte"_s);
    QVERIFY(cancelled >= 0 && open >= 0);
    QVERIFY2(struck(cancelled) >= 1, "the cancelled task's line");
    QCOMPARE(struck(open), 0);
}

// Ctrl+click on a #tag of a task's text: the tag's page (TasksRow's tagPageRequested); a plain
// click filters by it (the link).
void TestAtramentTasks::ctrlClickOnATagOpensItsPage()
{
    Harness h;
    const at::AccessibilityNode *tag = h.node(at::Role::Link, u"praca");
    QVERIFY(tag);
    at::Modifiers ctrl;
    ctrl.control = true;
    h.tw.simulateClick(tag->bounds.center(), at::MouseButton::Left, ctrl);
    QCOMPARE(h.actions.value(0), u"tagPage tag=praca"_s);
    h.tw.simulateClick(tag->bounds.center());
    QVERIFY2(h.actions.value(1).startsWith(u"link "_s), qPrintable(h.actions.join(u" | "_s)));
}

// A finger's long press: on a row its menu, on a date chip its token's menu (TasksRow's
// onPressAndHold), as a right-click does.
void TestAtramentTasks::longPressOpensTheMenus()
{
    Harness h;
    QVariantMap last;
    h.view.update(h.app, [&](TasksView &v, at::Context<TasksView> &) {
        v.onAction = [&](const QString &action, const QVariantMap &args) {
            last = args;
            last.insert(u"action"_s, action);
        };
    });
    const int task = h.rowOf(u"raport"_s);
    const at::Rect row = h.part(task, TasksView::Part::Row);
    const at::Point on{row.right() - 6, row.top() + 6};
    h.tw.simulateTouchDown(on);
    h.tw.advance(std::chrono::milliseconds(700));
    h.tw.simulateTouchUp(on);
    QCOMPARE(last.value(u"action"_s).toString(), u"menu"_s);
    QCOMPARE(last.value(u"key"_s).toString(), u"Projekty.md:1"_s);
    QCOMPARE(last.value(u"x"_s).toReal(), qreal(on.x));
    last.clear();
    const at::Point chip = h.part(task, TasksView::Part::Chip).center();
    h.tw.simulateTouchDown(chip);
    h.tw.advance(std::chrono::milliseconds(700));
    h.tw.simulateTouchUp(chip);
    QCOMPARE(last.value(u"action"_s).toString(), u"tokenMenu"_s);
    QCOMPARE(last.value(u"kind"_s).toString(), u"due"_s);
}

namespace {

// The new look's tasks (today 2026-11-28): overdue, a reminder for tomorrow, a high priority, a long
// one with many chips, a dateless one, a scheduled one with a time on a day of the journal.
const test::Files NewLookVault = {
        {u"Plan.md"_s, u"- [ ] Zamówić płytki 📅 2026-11-20\n- [ ] Zadzwonić do hydraulika ⏰ 2026-11-29 09:00\n"
                       "- [ ] Napisać raport 📅 2026-12-15 ⏫\n"
                       "- [ ] Bardzo długie zadanie o remoncie łazienki, kuchni i przedpokoju przed świętami "
                       "📅 2026-12-16 🔁 every week ⏰ 2026-12-16 10:00\n- [ ] Przejrzeć notatki #praca\n"_s},
        {u"journals/2026-11-28.md"_s, u"- [ ] Odebrać paczkę ⏳ 2026-11-30 10:30\n"_s},
};

// A new look with its colours set apart (each role its own), on touch or not.
TasksLook newLookOf(bool touch)
{
    TasksLook l;
    l.newLook = true;
    l.touch = touch;
    l.uiFamily = u"Brulion Inter";
    l.danger = at::rgb(0xd0103a);
    l.dangerChip = at::rgba(0xd0103a29);
    l.reminder = at::rgb(0xb07800);
    l.reminderChip = at::rgba(0xf2b33d21);
    l.ink = at::rgb(0x101012);
    l.chip = at::rgb(0xe3e7ec);
    l.chipText = at::rgb(0x5f6673);
    l.header = at::rgb(0x404650);
    l.faint = at::rgb(0x7a7f8a);
    l.dangerFill = at::rgb(0xc01f43);
    l.onDanger = at::rgb(0xfffffe);
    return l;
}

void useLook(Harness &h, const TasksLook &look)
{
    h.view.update(h.app, [&look](TasksView &v, at::Context<TasksView> &cx) { v.setLook(look, cx); });
    h.tw.settle();
}

// The text drawn in `color` inside `area` (its glyphs: sprites of that colour).
int glyphsIn(Harness &h, at::Rect area, at::Color color)
{
    int n = 0;
    for (const at::Primitive &p : h.tw.lastScene()->primitives())
        if (const auto *s = std::get_if<at::MonochromeSprite>(&p); s && s->color == color && area.contains(s->bounds.center()))
            ++n;
    return n;
}

// The quads filled with `color` inside `area`.
std::vector<at::Rect> quadsIn(Harness &h, at::Rect area, at::Color color)
{
    std::vector<at::Rect> out;
    for (const at::Primitive &p : h.tw.lastScene()->primitives())
        if (const auto *q = std::get_if<at::Quad>(&p); q && q->background.color == color && area.contains(q->bounds.center()))
            out.push_back(q->bounds);
    return out;
}

// The leftmost x of what `is` picks inside `area` (sprites and paths by their bounds).
template<class Pick>
float firstX(Harness &h, at::Rect area, Pick is)
{
    float x = 1e9f;
    for (const at::Primitive &p : h.tw.lastScene()->primitives()) {
        if (!is(p))
            continue;
        const at::Rect b = std::visit([](const auto &v) { return v.bounds; }, p);
        if (area.contains(b.center()))
            x = std::min(x, b.left());
    }
    return x;
}

// The chips of a row: its quads in the chips' colours, chip-sized.
std::vector<at::Rect> chipsOfRow(Harness &h, int row)
{
    const TasksLook &l = h.tasks().look();
    const at::Rect r = h.part(row, TasksView::Part::Row);
    std::vector<at::Rect> out;
    for (const at::Color c : {l.chip, l.dangerChip, l.reminderChip})
        for (const at::Rect &q : quadsIn(h, r, c))
            if (q.height() < 30 && q.width() > 10)
                out.push_back(q);
    return out;
}

} // namespace

// The new look on a wide view: each task's chips on its text's line after it, where it is written at
// the row's end (right-aligned, the page's name); a header's count and the days it covers.
void TestAtramentTasks::newLookChipsOnTheTextsLine()
{
    Harness h(NewLookVault, {1000, 900});
    useLook(h, newLookOf(false));
    const int task = h.rowOf(u"raport"_s);
    const at::Rect text = h.part(task, TasksView::Part::Text);
    const at::Rect chip = h.part(task, TasksView::Part::Chip);
    QVERIFY(text.width() > 0 && chip.width() > 0);
    QVERIFY2(chip.left() >= text.right() && chip.top() < text.bottom() && chip.bottom() > text.top(),
             qPrintable(u"text %1–%2, chip %3 at %4"_s.arg(text.left()).arg(text.right()).arg(chip.left()).arg(chip.top())));
    QVERIFY2(text.height() < h.tasks().look().lineHeight * 1.5f, "one line");
    // Where it is written: at the row's end, right-aligned in its column.
    const at::Rect row = h.part(task, TasksView::Part::Row);
    const at::Rect where = h.part(task, TasksView::Part::Where);
    QVERIFY(where.width() > 0);
    QVERIFY2(std::abs(where.right() - (row.right() - h.tasks().look().sideMargin)) < 1.5f,
             qPrintable(u"%1 vs %2"_s.arg(where.right()).arg(row.right())));
    QVERIFY2(h.dump().contains(u"Plan"_s), qPrintable(h.dump()));
    // The box drawn 17 px; Tomorrow's header with the day it covers (meta).
    QCOMPARE(h.part(task, TasksView::Part::Box).width(), 17.0f - 2 * 1.5f); // (inside its frame)
    const int tomorrow = h.rowOf(u"Tomorrow"_s);
    const QString range = h.tasks().rowData(tomorrow).sectionRange;
    QVERIFY(!range.isEmpty());
    QVERIFY2(h.dump().contains(range), qPrintable(range + u" in "_s + h.dump()));
    QVERIFY(glyphsIn(h, h.part(tomorrow, TasksView::Part::Row), h.tasks().look().faint) > 4);
    // The text in the look's own family.
    TasksLook serif = newLookOf(false);
    serif.textFamily = u"Brulion Emoji";
    useLook(h, serif);
    QVERIFY(h.tasks().look().textFamily == u"Brulion Emoji");
}

// A long task on a narrow view: its text wraps, its chips go to the next line whole — none cut or
// squeezed (each as wide as on a wide view, inside the row) —, where it is written after them.
void TestAtramentTasks::newLookWrapsWithoutCuttingAChip()
{
    const auto widths = [](Harness &h, int row) {
        std::vector<float> w;
        for (const at::Rect &c : chipsOfRow(h, row))
            w.push_back(std::round(c.width()));
        std::sort(w.begin(), w.end());
        return w;
    };
    Harness wide(NewLookVault, {1400, 900});
    useLook(wide, newLookOf(false));
    const int longTask = wide.rowOf(u"Bardzo długie"_s);
    const std::vector<float> wideChips = widths(wide, longTask);
    QCOMPARE(wideChips.size(), std::size_t(3)); // the due date, the recurrence, the reminder

    Harness narrow(NewLookVault, {380, 900});
    useLook(narrow, newLookOf(true));
    const at::Rect text = narrow.part(longTask, TasksView::Part::Text);
    const at::Rect row = narrow.part(longTask, TasksView::Part::Row);
    QVERIFY2(text.height() > narrow.tasks().look().lineHeight * 1.5f, "the text wraps");
    QCOMPARE(widths(narrow, longTask), wideChips);
    for (const at::Rect &c : chipsOfRow(narrow, longTask)) {
        QVERIFY2(c.top() >= text.bottom() - 1, "a chip under the text, not beside a cut word");
        QVERIFY2(c.left() >= row.left() && c.right() <= row.right() + 0.5f, "a chip inside the row");
    }
    // Where it is written follows the chips (narrow: not at the row's end).
    const at::Rect where = narrow.part(longTask, TasksView::Part::Where);
    QVERIFY(where.width() > 0 && where.top() >= text.bottom() - 1);
    // A short task's chip stays on its text's line, there too.
    const int task = narrow.rowOf(u"raport"_s);
    const at::Rect shortText = narrow.part(task, TasksView::Part::Text);
    QVERIFY(narrow.part(task, TasksView::Part::Chip).top() < shortText.bottom());
}

// The colours' jobs: Overdue's header and its due chip crimson (the box's frame too), a reminder's
// chip amber, the priority's chip in ink — never crimson.
void TestAtramentTasks::newLookColoursHaveOneJobEach()
{
    Harness h(NewLookVault, {1000, 900});
    const TasksLook look = newLookOf(false);
    useLook(h, look);
    QCOMPARE(h.rowOf(u"Overdue"_s), 0); // first
    const at::Rect header = h.part(0, TasksView::Part::Row);
    QVERIFY(glyphsIn(h, header, look.danger) >= 8); // "Overdue", its count
    QCOMPARE(glyphsIn(h, header, look.header), 0);
    const at::Rect later = h.part(h.rowOf(u"Later"_s), TasksView::Part::Row);
    QVERIFY(glyphsIn(h, later, look.header) >= 4);
    QCOMPARE(glyphsIn(h, later, look.danger), 0);

    const int overdue = h.rowOf(u"Zamówić płytki"_s);
    const at::Rect overdueRow = h.part(overdue, TasksView::Part::Row);
    QCOMPARE(quadsIn(h, overdueRow, look.dangerChip).size(), std::size_t(1));
    QVERIFY(glyphsIn(h, overdueRow, look.danger) > 5);
    bool crimsonBox = false;
    for (const at::Primitive &p : h.tw.lastScene()->primitives())
        if (const auto *q = std::get_if<at::Quad>(&p);
            q && q->borderColor == look.danger && h.part(overdue, TasksView::Part::Box).contains(q->bounds.center()))
            crimsonBox = true;
    QVERIFY(crimsonBox);

    const int reminder = h.rowOf(u"hydraulika"_s);
    const std::vector<at::Rect> amber = quadsIn(h, h.part(reminder, TasksView::Part::Row), look.reminderChip);
    QCOMPARE(amber.size(), std::size_t(1));
    QVERIFY(glyphsIn(h, amber.front(), look.reminder) > 3);

    const int priority = h.rowOf(u"raport"_s);
    const at::Rect priorityRow = h.part(priority, TasksView::Part::Row);
    QVERIFY(quadsIn(h, priorityRow, look.dangerChip).empty());
    QCOMPARE(glyphsIn(h, priorityRow, look.danger), 0);
    QVERIFY2(glyphsIn(h, priorityRow, look.ink) >= 4, "High in ink");
    // (Its words in ink inside its own chip; the due date's beside it in the chips' text colour.)
    std::vector<at::Rect> neutral = quadsIn(h, priorityRow, look.chip);
    std::sort(neutral.begin(), neutral.end(), [](const at::Rect &a, const at::Rect &b) { return a.left() < b.left(); });
    QCOMPARE(neutral.size(), std::size_t(2));
    QVERIFY(glyphsIn(h, neutral[1], look.ink) >= 4);
    QCOMPARE(glyphsIn(h, neutral[0], look.ink), 0);
    QVERIFY(glyphsIn(h, neutral[0], look.chipText) >= 4);
    QVERIFY(h.dump().contains(u"High"_s));
    // A scheduled task's chip neutral; where a day's task is written: the journal's.
    const int scheduled = h.rowOf(u"paczkę"_s);
    QVERIFY(!quadsIn(h, h.part(scheduled, TasksView::Part::Row), look.chip).empty());
    QVERIFY(h.dump().contains(u"Journal · "_s));
}

// On a phone: a swipe left reveals "Tomorrow" and "Delete" (crimson only for Delete): each asks the
// view with the task (Tomorrow with the date to move and its time), the row goes back; a short swipe
// goes back by itself; a tap closes revealed actions (no "open"); a mouse never swipes; the box's
// target 44 px. The old look on touch has none of it.
void TestAtramentTasks::newLookSwipeActions()
{
    Harness h(NewLookVault, {412, 900});
    const TasksLook look = newLookOf(true);
    useLook(h, look);
    const int task = h.rowOf(u"raport"_s);
    QCOMPARE(h.part(task, TasksView::Part::Box).width(), 44.0f);
    const auto swipeRow = [&](int row, float by) {
        const at::Rect r = h.part(row, TasksView::Part::Row);
        const at::Point from{by > 0 ? r.right() - 40 : r.left() + 40, r.center().y};
        h.tw.simulateTouchDrag(from, {from.x - by, from.y}, std::chrono::milliseconds(200));
        h.tw.settle();
    };
    swipeRow(task, 160);
    QCOMPARE(h.tasks().swipedRow(), task);
    QVERIFY2(h.actions.isEmpty(), qPrintable(h.actions.join(u" | "_s)));
    const at::Rect tomorrow = h.part(task, TasksView::Part::Tomorrow);
    const at::Rect del = h.part(task, TasksView::Part::Delete);
    QVERIFY(tomorrow.width() > 0 && del.width() > 0 && tomorrow.right() < del.left());
    QVERIFY(del.right() <= h.part(task, TasksView::Part::Row).right());
    QCOMPARE(quadsIn(h, del, look.dangerFill).size(), std::size_t(1));
    QVERIFY(quadsIn(h, tomorrow, look.dangerFill).empty());
    QVERIFY(glyphsIn(h, tomorrow, look.ink) > 0);
    QVERIFY(glyphsIn(h, del, look.onDanger) > 0);
    QVERIFY(h.node(at::Role::Button, u"Tomorrow"));
    QVERIFY(h.node(at::Role::Button, u"Delete"));
    // The row's content moved aside (its box left of where it was).
    QVERIFY(h.part(task, TasksView::Part::Box).left() < 0);
    h.tw.simulateTap(tomorrow.center());
    h.tw.settle();
    QCOMPARE(h.actions.value(0), u"tomorrow field=due line=2 path=Plan.md status=todo text=Napisać raport time="_s);
    QCOMPARE(h.tasks().swipedRow(), -1);
    QCOMPARE(h.part(task, TasksView::Part::Tomorrow).width(), 0.0f);

    swipeRow(task, 160);
    h.tw.simulateTap(h.part(task, TasksView::Part::Delete).center());
    h.tw.settle();
    QCOMPARE(h.actions.value(1), u"delete line=2 path=Plan.md status=todo text=Napisać raport"_s);

    // A short swipe goes back (under half the actions' room), a longer one stays; the row follows
    // the finger while it moves.
    swipeRow(task, 40);
    QCOMPARE(h.tasks().swipedRow(), -1);
    swipeRow(task, 60);
    QCOMPARE(h.tasks().swipedRow(), -1);
    swipeRow(task, 90);
    QCOMPARE(h.tasks().swipedRow(), task);
    swipeRow(task, -120);
    QCOMPARE(h.tasks().swipedRow(), -1);
    {
        const float boxAt = h.part(task, TasksView::Part::Box).left();
        const at::Rect r = h.part(task, TasksView::Part::Row);
        const at::Point from{r.right() - 40, r.center().y};
        h.tw.simulateTouchDrag(from, {from.x - 80, from.y}, std::chrono::milliseconds(200), 8, false);
        h.tw.settle();
        QVERIFY2(h.part(task, TasksView::Part::Box).left() < boxAt - 70, "the row follows the finger");
        h.tw.simulateTouchUp({from.x - 80, from.y});
        h.tw.settle();
    }
    QCOMPARE(h.tasks().swipedRow(), task);
    h.tw.simulateTap({h.part(task, TasksView::Part::Row).left() + 100, h.part(task, TasksView::Part::Row).center().y});
    h.tw.settle();
    QCOMPARE(h.tasks().swipedRow(), -1);
    // A header on touch: level with the box in its target, its chevron after its words.
    {
        const at::Rect header = h.part(h.rowOf(u"Later"_s), TasksView::Part::Row);
        const float words = firstX(h, header, [&](const at::Primitive &p) {
            const auto *g = std::get_if<at::MonochromeSprite>(&p);
            return g && g->color == look.header;
        });
        const float chevron = firstX(h, header, [](const at::Primitive &p) { return std::holds_alternative<at::PathPrimitive>(p); });
        QVERIFY2(std::abs(words - h.part(task, TasksView::Part::Box).center().x + look.boxSize / 2) < 3,
                 qPrintable(u"%1 vs the box at %2"_s.arg(words).arg(h.part(task, TasksView::Part::Box).center().x)));
        QVERIFY(chevron > words);
    }
    // A tap on a row with its actions open closes them, opens nothing.
    swipeRow(task, 160);
    QCOMPARE(h.tasks().swipedRow(), task);
    h.tw.simulateTap({h.part(task, TasksView::Part::Row).left() + 100, h.part(task, TasksView::Part::Row).center().y});
    h.tw.settle();
    QCOMPARE(h.tasks().swipedRow(), -1);
    // A swipe back to the right closes them too.
    swipeRow(task, 160);
    swipeRow(task, -120);
    QCOMPARE(h.tasks().swipedRow(), -1);
    QCOMPARE(h.actions.size(), 2);

    // A scheduled task moves its scheduled date, its time kept.
    const int scheduled = h.rowOf(u"paczkę"_s);
    swipeRow(scheduled, 160);
    h.tw.simulateTap(h.part(scheduled, TasksView::Part::Tomorrow).center());
    h.tw.settle();
    QVERIFY2(h.actions.value(2).startsWith(u"tomorrow field=scheduled line=0 path=journals/2026-11-28.md"_s)
                     && h.actions.value(2).endsWith(u"time= 10:30"_s),
             qPrintable(h.actions.value(2)));

    // A mouse dragged across: no swipe; the box tapped: toggled.
    const at::Rect row = h.part(task, TasksView::Part::Row);
    h.tw.simulateMouseDown({row.right() - 40, row.center().y});
    h.tw.simulateMouseMove({row.right() - 200, row.center().y}, at::MouseButton::Left);
    h.tw.simulateMouseUp({row.right() - 200, row.center().y});
    h.tw.settle();
    QCOMPARE(h.tasks().swipedRow(), -1);
    h.actions.clear();
    h.tw.simulateTap(h.part(task, TasksView::Part::Box).center());
    QVERIFY2(h.actions.value(0).startsWith(u"toggle "_s), qPrintable(h.actions.join(u" | "_s)));

    // The old look on touch: no swipe.
    TasksLook old = look;
    old.newLook = false;
    useLook(h, old);
    swipeRow(task, 160);
    QCOMPARE(h.tasks().swipedRow(), -1);
    QCOMPARE(h.part(task, TasksView::Part::Tomorrow).width(), 0.0f);
    QCOMPARE(TasksView::partNamed(u"tomorrow"_s), TasksView::Part::Tomorrow);
    QCOMPARE(TasksView::partNamed(u"delete"_s), TasksView::Part::Delete);
    QCOMPARE(TasksView::partNamed(u"where"_s), TasksView::Part::Where);
}

// The new look on a wide view: what its rows ask (a header folds, a row opens, its menus, the box's
// status menu), the current row and the hovered one (Layer 3 and hover, rounded; nothing moved
// aside), a subtask indented, "Add date", the chevron before a header's words, the box and where it
// is written level with the text's first line; 600 px is not narrow.
void TestAtramentTasks::newLookRowsAct()
{
    Harness h(Vault, {1000, 900});
    const TasksLook look = newLookOf(false);
    useLook(h, look);
    QVariantMap last;
    h.view.update(h.app, [&](TasksView &v, at::Context<TasksView> &) {
        v.onAction = [&](const QString &action, const QVariantMap &args) {
            last = args;
            last.insert(u"action"_s, action);
        };
    });
    h.tw.simulateClick(h.part(0, TasksView::Part::Row).center());
    QCOMPARE(last.value(u"action"_s).toString(), u"toggleSection"_s);
    const int task = h.rowOf(u"raport"_s);
    const at::Rect row = h.part(task, TasksView::Part::Row);
    h.tw.simulateClick({row.center().x, row.top() + 4});
    QCOMPARE(last.value(u"action"_s).toString(), u"open"_s);
    QCOMPARE(last.value(u"line"_s).toInt(), 1);
    QCOMPARE(h.tasks().currentRow(), task);
    h.tw.simulateClick({row.center().x, row.top() + 4}, at::MouseButton::Right);
    QCOMPARE(last.value(u"action"_s).toString(), u"menu"_s);
    h.tw.simulateClick(h.part(task, TasksView::Part::Box).center(), at::MouseButton::Right);
    QCOMPARE(last.value(u"action"_s).toString(), u"statusMenu"_s);
    last.clear();
    h.tw.simulateTouchDown({row.center().x, row.top() + 4});
    h.tw.advance(std::chrono::milliseconds(700));
    h.tw.simulateTouchUp({row.center().x, row.top() + 4});
    QCOMPARE(last.value(u"action"_s).toString(), u"menu"_s);
    h.tw.settle();

    // The current row: its colour, rounded as a row; no row moved aside; hover on another row only.
    bool currentDrawn = false;
    for (const at::Primitive &p : h.tw.lastScene()->primitives())
        if (const auto *q = std::get_if<at::Quad>(&p); q && q->background.color == look.current) {
            currentDrawn = true;
            QCOMPARE(q->cornerRadii.topLeft, look.rowRadius);
        }
    QVERIFY(currentDrawn);
    QVERIFY(quadsIn(h, at::Rect{{0, 0}, {1000, 900}}, look.swiped).empty());
    QVERIFY(quadsIn(h, row, look.hover).empty());
    h.tw.simulateMouseMove({row.center().x, row.top() + 4});
    h.tw.settle();
    QVERIFY2(quadsIn(h, row, look.hover).empty(), "the current row keeps its colour under the pointer");
    const at::Rect other = h.part(h.rowOf(u"Przejrzeć notatki"_s), TasksView::Part::Row);
    h.tw.simulateMouseMove({other.center().x, other.top() + 4});
    h.tw.settle();
    QCOMPARE(quadsIn(h, other, look.hover).size(), std::size_t(1));

    // A subtask indented, without where it is written (its task's, above it); "Add date" on a
    // dateless task only.
    QVERIFY(h.part(h.rowOf(u"Kupić fugę"_s), TasksView::Part::Box).left()
            > h.part(h.rowOf(u"Remont"_s), TasksView::Part::Box).left() + 10);
    QCOMPARE(h.part(h.rowOf(u"Kupić fugę"_s), TasksView::Part::Where).width(), 0.0f);
    QVERIFY(h.part(h.rowOf(u"Remont"_s), TasksView::Part::Where).width() > 0);
    // A header says whether its section is folded; a chip shows its icon.
    QVERIFY(h.node(at::Role::Heading, u"Overdue")->states.expanded);
    QVERIFY(!h.node(at::Role::Heading, u"Done")->states.expanded);
    const at::Rect due = h.part(task, TasksView::Part::Chip);
    QVERIFY(firstX(h, due, [](const at::Primitive &p) { return std::holds_alternative<at::PathPrimitive>(p); }) < due.left() + 10);
    QVERIFY(h.part(h.rowOf(u"Przejrzeć notatki"_s), TasksView::Part::AddDate).width() > 0);
    QCOMPARE(h.part(task, TasksView::Part::AddDate).width(), 0.0f);
    // The chevron before a header's words on a desktop.
    const at::Rect header = h.part(h.rowOf(u"Later"_s), TasksView::Part::Row);
    const float words = firstX(h, header, [&](const at::Primitive &p) {
        const auto *g = std::get_if<at::MonochromeSprite>(&p);
        return g && g->color == look.header;
    });
    QVERIFY(firstX(h, header, [](const at::Primitive &p) { return std::holds_alternative<at::PathPrimitive>(p); }) < words);
    // The box and where it is written level with the text's first line.
    const float line = h.part(task, TasksView::Part::Text).top() + look.lineHeight / 2;
    QVERIFY(std::abs(h.part(task, TasksView::Part::Box).center().y - line) < 1.5f);
    QVERIFY(std::abs(h.part(task, TasksView::Part::Where).center().y - line) < 1.5f);

    // 600 px (the look's narrowWidth) is not narrow: where it is written stays at the row's end.
    Harness edge(Vault, {600, 900});
    useLook(edge, look);
    const int t = edge.rowOf(u"raport"_s);
    QVERIFY(std::abs(edge.part(t, TasksView::Part::Where).right()
                     - (edge.part(t, TasksView::Part::Row).right() - look.sideMargin)) < 1.5f);
}

// A chip's icon by its token; what "Tomorrow" moves: the due date (with its time), else the
// scheduled one, else a due date.
void TestAtramentTasks::newLookIconsAndTomorrow()
{
    TasksView::RowData d;
    QCOMPARE(TasksView::chipIcon(u"due"_s, d), u"calendar"_s);
    QCOMPARE(TasksView::chipIcon(u"scheduled"_s, d), u"hourglass"_s);
    QCOMPARE(TasksView::chipIcon(u"start"_s, d), u"calendar-clock"_s);
    QCOMPARE(TasksView::chipIcon(u"recurrence"_s, d), u"repeat"_s);
    QCOMPARE(TasksView::chipIcon(u"reminder"_s, d), u"alarm-clock"_s);
    QCOMPARE(TasksView::chipIcon(u"fold"_s, d), QString());
    QCOMPARE(TasksView::chipIcon(QString(), d), QString());
    for (const auto &[name, icon] : {std::pair{u"highest"_s, u"arrow-up"_s},
                                     {u"high"_s, u"arrow-up"_s},
                                     {u"medium"_s, u"arrow-up"_s},
                                     {u"low"_s, u"arrow-down"_s},
                                     {u"lowest"_s, u"arrow-down"_s}}) {
        d.priorityName = name;
        QCOMPARE(TasksView::chipIcon(u"priority"_s, d), icon);
    }
    d.reminderAlarm = true;
    QCOMPARE(TasksView::chipIcon(u"reminder"_s, d), u"bell"_s);

    const auto tomorrow = [](const QString &due, const QString &scheduled) {
        TasksView::RowData r;
        r.due = due;
        r.scheduled = scheduled;
        const QVariantMap a = TasksView::tomorrowArgs(r);
        return a.value(u"field"_s).toString() + u'|' + a.value(u"time"_s).toString();
    };
    QCOMPARE(tomorrow(u"2026-11-29"_s, QString()), u"due|"_s);
    QCOMPARE(tomorrow(u"2026-11-29 09:00"_s, QString()), u"due| 09:00"_s);
    QCOMPARE(tomorrow(QString(), u"2026-11-30 10:30"_s), u"scheduled| 10:30"_s);
    QCOMPARE(tomorrow(u"2026-11-29"_s, u"2026-11-30 10:30"_s), u"due|"_s);
    QCOMPARE(tomorrow(QString(), QString()), u"due|"_s);
}

// The new look's fields from viewLook (switches, colours, sizes, families); a map without them keeps
// it off.
void TestAtramentTasks::newLookFromItsMap()
{
    QVERIFY(!TasksLook::fromMap({}).newLook);
    const TasksLook look = TasksLook::fromMap({{u"newLook"_s, true},
                                               {u"touch"_s, true},
                                               {u"reminder"_s, u"#f2b33d"_s},
                                               {u"dangerFill"_s, QColor(u"#ff5d7a"_s)},
                                               {u"chipSize"_s, 13},
                                               {u"boxTarget"_s, 48},
                                               {u"textFamily"_s, u"Brulion Literata"_s},
                                               {u"metaFamily"_s, u"Brulion JetBrains Mono"_s}});
    QVERIFY(look.newLook && look.touch);
    QCOMPARE(look.reminder, at::rgb(0xf2b33d));
    QCOMPARE(look.dangerFill, at::rgb(0xff5d7a));
    QCOMPARE(look.chipSize, 13.0f);
    QCOMPARE(look.boxTarget, 48.0f);
    QVERIFY(look.textFamily == u"Brulion Literata");
    QVERIFY(look.metaFamily == u"Brulion JetBrains Mono");
    QCOMPARE(look.ink, TasksLook{}.ink);
}

QTEST_GUILESS_MAIN(TestAtramentTasks)
#include "tst_atrament_tasks.moc"
