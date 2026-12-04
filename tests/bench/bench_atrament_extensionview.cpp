// An extension's view drawn by Atrament (docs/ATRAMENT.md "Extension views (stream 8)", step 7):
// what a long view costs, on Atrament's test platform at 1280 × 800 as bench_atrament_views
// measures the app's views. The view is a gym's Today grown to 300 exercises — a card each: its
// check, name and sets, its weight and reps steppers, its set buttons (900 lines) — in an extension
// page of a notebook, rendered by the shell's ExtensionViewModel (both drawers' model).
//
//   * render — the model drawing the view again: the Luau render, the typed tree, the roles
//     (what either drawer waits for after an action): median, p95, max.
//   * firstFrame / scroll — the view's first frame, then the wheel through it in steps of 120 px
//     (the scene; again with the CPU renderer): median, p95, max.
//   * tap — a check ticked: the action, the view drawn again in place and its frame.
//   * memory — the heap the view's lines take (malloc's arena in use: the model's lines, then the
//     Atrament view and its first frame), per line.
//
// Release builds only (scripts/bench.sh); the numbers go to stdout as `[bench] …` lines.
#include "extensionpageview.h"
#include "extensionviewmodel.h"
#include "workspaceextensions.h"

#include "index/vaultindex.h"
#include "pageicons.h"
#include "text/fonts.h"
#include "ui/testplatform.h"
#include "util/paths.h"
#include "vault/vault.h"

#include <QDateTime>
#include <QDir>
#include <QElapsedTimer>
#include <QTemporaryDir>
#include <QTest>

#include <algorithm>
#include <malloc.h>
#include <memory>
#include <vector>

using namespace brulion;
using namespace brulion::shell;
using brulion::extensionviews::atr::ExtensionPageLook;
using brulion::extensionviews::atr::ExtensionPageView;
using namespace Qt::StringLiterals;
namespace at = brulion::atrament;

namespace {

constexpr at::Size WindowSize{1280, 800};
constexpr int Exercises = 300;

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

// The heap in use (glibc's arena and its mmapped blocks).
double heapBytes()
{
    const struct mallinfo2 m = mallinfo2();
    return double(m.uordblks + m.hblkhd);
}

// A gym's Today grown long: 300 exercises, a card each — its check, name and sets, its steppers,
// its set buttons —; a check's action ticks it.
const QString kPage = u"Rozszerzenia/Trening.md"_s;
QString source()
{
    return u"---\ntags: [extension]\n---\n```luau\n"
           "local done = {}\n"
           "brulion.view(\"today\", function(params)\n"
           "    local lines = { brulion.ui.header(\"Siłownia\", { text = \"Treningi w dzienniku\", button = "
           "brulion.ui.run(\"Zacznij\", \"start\") }) }\n"
           "    for i = 1, %1 do\n"
           "        table.insert(lines, brulion.ui.card({\n"
           "            brulion.ui.row({ brulion.ui.check(done[i] == true, \"tick\", { i = i }), brulion.ui.link(`Ćwiczenie {i}`, "
           "`Przysiad {i}`),\n"
           "                       brulion.ui.text(\"82,5 kg 5×5\", true) }),\n"
           "            brulion.ui.row({ brulion.ui.stepper({ value = 82.5, step = 2.5, unit = \"kg\", action = \"weight\", args = "
           "{ i = i } }),\n"
           "                       brulion.ui.stepper({ value = 5, step = 1, action = \"reps\", args = { i = i } }) }),\n"
           "            brulion.ui.row({ brulion.ui.button(\"+ seria\", \"tick\", { i = i }), brulion.ui.button(\"− seria\", \"tick\", { "
           "i = i }) }),\n"
           "        }))\n"
           "    end\n"
           "    return brulion.ui.column(lines)\n"
           "end, {\n"
           "    tick = function(a) done[a.i] = not done[a.i] end,\n"
           "    weight = function(a) end,\n"
           "    reps = function(a) end,\n"
           "})\n"
           "brulion.command(\"start\", function() end)\n"
           "```\n"_s.arg(Exercises);
}

// The notebook, its index and the extensions with the page approved and running.
struct Notebook {
    QTemporaryDir tmp;
    std::unique_ptr<Vault> vault;
    std::unique_ptr<VaultIndex> index;
    std::unique_ptr<WorkspaceExtensions> ext;

    bool open()
    {
        const QString dir = tmp.filePath(u"n"_s);
        QDir().mkpath(dir);
        vault = std::make_unique<Vault>(dir, dir + u"-state"_s);
        if (!vault->open())
            return false;
        index = std::make_unique<VaultIndex>(vault->config());
        ext = std::make_unique<WorkspaceExtensions>([] { return QDateTime(QDate(2026, 11, 30), QTime(10, 0)); });
        QObject::connect(vault.get(), &Vault::changed, ext.get(), [this](const QList<VaultChange> &changes) {
            QStringList changed;
            for (const VaultChange &c : changes) {
                bool ok = false;
                const QString content = vault->readText(c.path, &ok);
                if (ok && paths::isMarkdown(c.path))
                    index->update(c.path, content);
                changed << c.path;
            }
            ext->notesChanged(changed);
        });
        ext->attach(vault.get(), index.get());
        ext->indexReady();
        if (!vault->writeText(kPage, source(), ChangeSource::User))
            return false;
        QElapsedTimer waited;
        waited.start();
        while (ext->pageState(kPage).isEmpty() && waited.elapsed() < 10000)
            QTest::qWait(10);
        ext->approve(kPage);
        return ext->pageState(kPage) == u"running";
    }
};

} // namespace

class BenchAtramentExtensionView : public QObject {
    Q_OBJECT

private Q_SLOTS:
    void initTestCase() { editor::atr::setPageIconFolder(QStringLiteral(BRULION_SOURCE_DIR "/assets/icons")); }
    void longView();
};

void BenchAtramentExtensionView::longView()
{
    Notebook notebook;
    QVERIFY(notebook.open());
    const double heapBefore = heapBytes();
    ExtensionViewModel model;
    model.setExtensions(notebook.ext.get());
    model.setExtension(u"trening"_s);
    model.setView(u"today"_s);
    model.setPlace(u"page"_s);
    model.refresh();
    QVERIFY2(model.error().isEmpty(), qPrintable(model.error()));
    const int lines = model.rowCount();
    const double heapModel = heapBytes();
    std::printf("[bench] the view: %d lines (%d exercises)\n", lines, Exercises);
    report("render: the model drawing the view again (Luau, the typed tree, the roles)",
           timed(30, [&model] { model.refresh(); }));

    for (const bool raster : {false, true}) {
        auto platform = std::make_shared<at::TestPlatform>();
        at::App app{platform, loadFonts()};
        at::TestWindow &tw = platform->newWindow(WindowSize, 1);
        tw.setRasterize(raster);
        const double heapView = heapBytes();
        at::Entity<ExtensionPageView> view = app.newEntity<ExtensionPageView>(&model);
        QElapsedTimer first;
        first.start();
        app.openWindow(tw, view);
        tw.settle();
        const double ms = double(first.nsecsElapsed()) / 1e6;
        std::printf("[bench] %s: the first frame %.2f ms, %d lines drawn of %d\n", raster ? "rasterized" : "scene", ms,
                    view.read(app).drawnRows(), lines);
        if (!raster)
            std::printf("[bench] memory: the model's lines %.0f B a line, the view and its first frame %.0f B a "
                        "line (%.1f MB, %.1f MB)\n",
                        (heapModel - heapBefore) / lines, (heapBytes() - heapView) / lines,
                        (heapModel - heapBefore) / 1e6, (heapBytes() - heapView) / 1e6);
        report(raster ? "a scroll step with the CPU renderer" : "a scroll step (the scene)",
               timed(300, [&tw] { tw.simulateScroll({640, 400}, {0, 120}); }));
        // Back to the top: a check ticked — its action, the view drawn again in place, the frame.
        tw.simulateScroll({640, 400}, {0, -1e7f});
        tw.settle();
        const std::optional<at::Rect> box = view.read(app).partBounds(1, 0); // (the first card's check)
        QVERIFY(box.has_value());
        report(raster ? "a check ticked: its action and frame, CPU renderer" : "a check ticked: its action and frame",
               timed(40, [&] {
                   tw.simulateClick(box->center());
                   QCoreApplication::processEvents(); // (the model's call after the event)
                   tw.settle();
               }));
    }
}

QTEST_MAIN(BenchAtramentExtensionView)
#include "bench_atrament_extensionview.moc"
