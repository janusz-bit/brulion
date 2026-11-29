// The views drawn by Atrament against M3 (docs/ATRAMENT.md "The views in Atrament (M3)": the gate
// "No QML in the default journey" — and what each view costs a frame): on Atrament's test platform
// at 1280 × 800, as bench_atrament_page measures the block editor.
//
//   * tasksScroll — the Tasks view over 1 000 open tasks in 40 pages (TaskListModel over an
//     in-memory VaultIndex): its first frame, then the wheel through it in steps of 120 px — per
//     step the dispatch and the frame (the scene; again with the CPU renderer): median, p95, max.
//   * searchScroll — the Search view's results, 1 000 of them with matched words: the same.
//   * monthKeys — the month's grid, five entries a day: → moving the selected day, a frame each.
//
// Release builds only (scripts/bench.sh); the numbers go to stdout as `[bench] …` lines.
#include "calendarmodel.h"
#include "monthview.h"
#include "pageicons.h"
#include "planningtest.h"
#include "searchmodel.h"
#include "searchview.h"
#include "tasklistmodel.h"
#include "tasksview.h"
#include "text/fonts.h"
#include "ui/testplatform.h"

#include <QDate>
#include <QElapsedTimer>
#include <QLocale>
#include <QStandardItemModel>
#include <QTest>

#include <algorithm>
#include <memory>
#include <vector>

using namespace brulion;
using namespace brulion::planning;
using namespace brulion::views::atr;
using brulion::content::SearchResultModel;
using namespace Qt::StringLiterals;
namespace at = brulion::atrament;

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

struct Percentiles {
    double median = 0;
    double p95 = 0;
    double max = 0;
};

Percentiles percentiles(std::vector<double> v)
{
    if (v.empty())
        return {};
    std::sort(v.begin(), v.end());
    auto at = [&](double q) { return v[std::min(v.size() - 1, std::size_t(q * double(v.size() - 1) + 0.5))]; };
    return {at(0.5), at(0.95), v.back()};
}

// Times `step` `count` times (ms each).
template<class Step>
std::vector<double> timed(int count, Step step)
{
    std::vector<double> ms;
    for (int k = 0; k < count; ++k) {
        QElapsedTimer t;
        t.start();
        step();
        ms.push_back(double(t.nsecsElapsed()) / 1e6);
    }
    return ms;
}

void report(const char *what, const std::vector<double> &ms)
{
    const Percentiles p = percentiles(ms);
    std::printf("[bench] %s (%zu): median %.2f ms, p95 %.2f ms, max %.2f ms\n", what, ms.size(), p.median, p.p95,
                p.max);
}

// 1 000 open tasks in 40 pages: a quarter with a due date, some with priorities, tags and links.
test::Files taskVault()
{
    test::Files files;
    for (int p = 0; p < 40; ++p) {
        QStringList lines{u"# Projekt %1"_s.arg(p)};
        for (int k = 0; k < 25; ++k) {
            QString line = u"- [ ] Zadanie %1 w [[Projekt %2]] #praca%3 do zrobienia, opisane dłużej"_s.arg(p * 25 + k)
                                   .arg(p)
                                   .arg(k % 4);
            if (k % 4 == 0)
                line += u" 📅 2026-12-%1"_s.arg(1 + k % 28, 2, 10, u'0');
            if (k % 7 == 0)
                line += u" ⏫"_s;
            lines << line;
        }
        files.append({u"Projekty/Projekt %1.md"_s.arg(p), lines.join(u'\n') + u'\n'});
    }
    return files;
}

QStandardItem *searchResult(int k)
{
    auto *item = new QStandardItem;
    const QString title = u"Notatka %1 o remoncie"_s.arg(k);
    const QString excerpt = u"kafelki do łazienki i remont kuchni, fachowiec %1 przyjdzie we wtorek"_s.arg(k);
    item->setData(title, SearchResultModel::TitleRole);
    item->setData(excerpt, SearchResultModel::ExcerptRole);
    // (The matched characters' offsets: "remoncie", "remont".)
    QVariantList inTitle, inExcerpt;
    for (int i = 14; i < 22; ++i)
        inTitle.append(i);
    for (int i = 22; i < 28; ++i)
        inExcerpt.append(i);
    item->setData(inTitle, SearchResultModel::TitleMatchesRole);
    item->setData(inExcerpt, SearchResultModel::ExcerptMatchesRole);
    item->setData(u"note"_s, SearchResultModel::KindRole);
    item->setData(u"Projekty"_s, SearchResultModel::FolderRole);
    return item;
}

// October 2026's grid, five entries every day.
void fillMonth(QStandardItemModel &model, const QDate &selected)
{
    model.clear();
    const QDate first(2026, 9, 28);
    for (int k = 0; k < 42; ++k) {
        const QDate d = first.addDays(k);
        auto *item = new QStandardItem;
        item->setData(d.toString(Qt::ISODate), CalendarModel::DateRole);
        item->setData(QLocale(QLocale::Polish).toString(d, u"dddd, d MMMM"_s), CalendarModel::LongLabelRole);
        item->setData(d.day(), CalendarModel::DayRole);
        item->setData(d.dayOfWeek(), CalendarModel::DayOfWeekRole);
        item->setData(d.weekNumber(), CalendarModel::WeekNumberRole);
        item->setData(d.month() == 10, CalendarModel::InMonthRole);
        item->setData(d == QDate(2026, 10, 14), CalendarModel::IsTodayRole);
        item->setData(d == selected, CalendarModel::IsSelectedRole);
        QVariantList items;
        for (int n = 0; n < 5; ++n)
            items.append(QVariantMap{{u"title"_s, u"Wpis %1 dnia %2"_s.arg(n).arg(d.day())},
                                     {u"variant"_s, n % 2 ? u"due"_s : u"reminder"_s},
                                     {u"time"_s, n % 2 ? QString() : u"%1:00"_s.arg(8 + n)}});
        item->setData(items, CalendarModel::OrderedItemsRole);
        item->setData(int(items.size()), CalendarModel::ItemCountRole);
        item->setData(QStringList{u"due"_s, u"reminder"_s}, CalendarModel::OpenKindsRole);
        model.appendRow(item);
    }
}

constexpr at::Size WindowSize{1280, 800};

} // namespace

class BenchAtramentViews : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void initTestCase() { editor::atr::setPageIconFolder(QStringLiteral(BRULION_SOURCE_DIR "/assets/icons")); }
    void tasksScroll();
    void searchScroll();
    void monthKeys();
};

void BenchAtramentViews::tasksScroll()
{
    for (const bool raster : {false, true}) {
        const std::unique_ptr<VaultIndex> index = test::makeIndex(taskVault());
        TaskListModel model;
        model.setToday(u"2026-11-28"_s);
        model.setLocale(u"pl"_s);
        model.setVaultIndexObject(index.get());
        auto platform = std::make_shared<at::TestPlatform>();
        at::App app{platform, loadFonts()};
        at::TestWindow &tw = platform->newWindow(WindowSize, 1);
        tw.setRasterize(raster);
        at::Entity<TasksView> view = app.newEntity<TasksView>(&model);
        QElapsedTimer first;
        first.start();
        app.openWindow(tw, view);
        tw.settle();
        std::printf("[bench] tasks %s: %d rows, the first frame %.2f ms\n", raster ? "rasterized" : "scene",
                    model.rowCount(), double(first.nsecsElapsed()) / 1e6);
        report(raster ? "tasks: a scroll step with the CPU renderer" : "tasks: a scroll step (the scene)",
               timed(300, [&tw] { tw.simulateScroll({640, 400}, {0, 120}); }));
    }
}

void BenchAtramentViews::searchScroll()
{
    for (const bool raster : {false, true}) {
        QStandardItemModel model;
        for (int k = 0; k < 1000; ++k)
            model.appendRow(searchResult(k));
        auto platform = std::make_shared<at::TestPlatform>();
        at::App app{platform, loadFonts()};
        at::TestWindow &tw = platform->newWindow(WindowSize, 1);
        tw.setRasterize(raster);
        at::Entity<SearchResultsView> view = app.newEntity<SearchResultsView>(&model);
        QElapsedTimer first;
        first.start();
        app.openWindow(tw, view);
        tw.settle();
        std::printf("[bench] search %s: the first frame %.2f ms\n", raster ? "rasterized" : "scene",
                    double(first.nsecsElapsed()) / 1e6);
        report(raster ? "search: a scroll step with the CPU renderer" : "search: a scroll step (the scene)",
               timed(300, [&tw] { tw.simulateScroll({640, 400}, {0, 120}); }));
    }
}

void BenchAtramentViews::monthKeys()
{
    for (const bool raster : {false, true}) {
        QStandardItemModel model;
        QDate selected(2026, 10, 1);
        fillMonth(model, selected);
        auto platform = std::make_shared<at::TestPlatform>();
        at::App app{platform, loadFonts()};
        at::TestWindow &tw = platform->newWindow(WindowSize, 1);
        tw.setRasterize(raster);
        at::Entity<MonthView> view = app.newEntity<MonthView>(&model);
        // (The host's answer to →: the next day selected, the model's rows changed.)
        view.update(app, [&](MonthView &v, at::Context<MonthView> &) {
            v.onAction = [&](const QString &action, const QVariantMap &) {
                if (action != u"move")
                    return;
                selected = selected.addDays(1);
                if (selected.month() != 10)
                    selected = QDate(2026, 10, 1);
                for (int r = 0; r < model.rowCount(); ++r)
                    model.item(r)->setData(model.item(r)->data(CalendarModel::DateRole).toString()
                                                   == selected.toString(Qt::ISODate),
                                           CalendarModel::IsSelectedRole);
            };
        });
        QElapsedTimer first;
        first.start();
        app.openWindow(tw, view);
        tw.settle();
        std::printf("[bench] month %s: the first frame %.2f ms\n", raster ? "rasterized" : "scene",
                    double(first.nsecsElapsed()) / 1e6);
        tw.simulateClick({640, 400}); // (the grid takes the keys)
        report(raster ? "month: → and its frame with the CPU renderer" : "month: → and its frame (the scene)",
               timed(200, [&tw] { tw.simulateKeystrokes(u"right"); }));
    }
}

QTEST_GUILESS_MAIN(BenchAtramentViews)
#include "bench_atrament_views.moc"
