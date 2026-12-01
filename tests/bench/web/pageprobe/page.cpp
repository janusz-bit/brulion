// brulion-page-probe: the app's page in the browser without Qt Quick (docs/ATRAMENT.md "M5 in the
// browser", step 2) — the core as a notebook's opening reaches it (reachTheCore(), the core
// probe's), then the editor's rich Polish sample page (FakeEditorHost) through PageController and
// drawn by Atrament's PageView on Atrament's web platform into the page's canvas, editable. What
// the linker keeps is what the app's page reaches: QtCore, QtNetwork, QtGui (until M5's first cut),
// the core, the editor's model, Atrament with HarfBuzz — measured by scripts/web-core-probe.sh
// --page. Qt's image plugins (Svg, JPEG…) are not linked: pictures are the browser's decoders'
// (Platform::decodeImageAsync), an SVG Atrament's (svgpicture.h), as M5 will have them.
//
// Drawn by the GPU (WebGPU, WebGL2 where it is not) unless the page says ?renderer=cpu
// (scripts/web-core-probe.sh builds it with BRULION_ATRAMENT_WEBGPU_WEB).
//
// The first frame's fonts are preloaded at /fonts (CMakeLists.txt: Inter Regular and Bold, Brulion
// Emoji, Brulion Math); the others are fetched from the site's fonts/ as the page runs and added
// together with App::addFonts once all have come (the page draws again with them, once).
#include "blocklistmodel.h"
#include "editorhost.h"
#include "fakeeditorhost.h"
#include "pagecontroller.h"
#include "pageview.h"
#include "picturecache.h"
#include "reach.h"
#include "text/fonts.h"
#include "text/textsystem.h"
#include "web/webplatform.h"

#include <QGuiApplication>

#include <emscripten.h>

#include <cstdio>
#include <cstdlib>
#include <filesystem>
#include <memory>
#include <string>
#include <string_view>
#include <vector>

using namespace brulion::editor;
using namespace brulion::editor::atr;
namespace at = brulion::atrament;

namespace {

std::shared_ptr<at::FontCollection> fonts()
{
    auto f = std::make_shared<at::FontCollection>();
    for (const char *dir : {"/fonts/ui", "/fonts"})
        for (const auto &entry : std::filesystem::directory_iterator(dir))
            if (entry.path().extension() == ".ttf" || entry.path().extension() == ".otf")
                f->addFontFile(entry.path().string());
    f->setFallbackFamilies({u"Brulion Emoji", u"Brulion Math", u"Brulion Inter"});
    return f;
}

// Everything the page shows: alive after main() returns (the browser's loop keeps running).
struct Page {
    FakeEditorHost host;
    PageController controller;
    std::shared_ptr<at::web::WebPlatform> platform = std::make_shared<at::web::WebPlatform>();
    at::App app{platform, fonts()};
    at::Entity<PageView> view;
    std::unique_ptr<at::PlatformWindow> window;
    // The later fonts as they come, and how many are still on their way.
    std::vector<at::FontSource> laterFonts;
    int fontsAwaited = 0;
};

Page *page = nullptr;

void laterFontDone()
{
    if (--page->fontsAwaited > 0)
        return;
    const std::size_t before = page->app.textSystem().fonts().faceCount();
    page->app.addFonts(std::move(page->laterFonts));
    const int added = int(page->app.textSystem().fonts().faceCount() - before);
    std::printf("later fonts: %d faces\n", added);
    EM_ASM({ window.brulionLaterFonts = $0; }, added);
}

// The fonts the first frame does without (BRULION_LATER_FONTS: their paths under the site's fonts/).
void fetchLaterFonts()
{
    std::vector<std::string> names;
    for (std::string_view rest = BRULION_LATER_FONTS; !rest.empty();) {
        const std::size_t comma = rest.find(',');
        names.emplace_back(rest.substr(0, comma));
        rest = comma == std::string_view::npos ? std::string_view() : rest.substr(comma + 1);
    }
    page->fontsAwaited = int(names.size());
    for (const std::string &name : names)
        emscripten_async_wget_data(("fonts/" + name).c_str(), nullptr,
                                   [](void *, void *data, int size) {
                                       const auto *bytes = static_cast<const std::uint8_t *>(data);
                                       page->laterFonts.emplace_back(
                                               std::make_shared<const std::vector<std::uint8_t>>(bytes, bytes + size));
                                       laterFontDone();
                                   },
                                   [](void *) {
                                       std::printf("a later font did not come\n");
                                       laterFontDone();
                                   });
}

// The page's ?renderer=cpu|gpu|webgl2 as BRULION_ATRAMENT_RENDERER, which the GPU presenter reads
// (gpu/gpupresenter.h: WebGPU, else WebGL2, else the CPU renderer).
void rendererFromThePage()
{
    static const char *const renderers[] = {"cpu", "gpu", "webgl2"};
    const int chosen = EM_ASM_INT(
            { return ([ 'cpu', 'gpu', 'webgl2' ]).indexOf(new URLSearchParams(location.search).get('renderer')); });
    if (chosen >= 0)
        setenv("BRULION_ATRAMENT_RENDERER", renderers[chosen], 1);
}

} // namespace

int main(int argc, char **argv)
{
    rendererFromThePage();
    static auto *qt = new QGuiApplication(argc, argv);
    (void)qt;
    if (reachTheCore() != 0)
        return 1;
    page = new Page;
    // The pictures by the browser's decoders (and SVG by Atrament): no Qt image plugin is linked.
    PictureCache::shared()->setPlatform(page->platform);
    page->host.populateSample();
    page->controller.setHost(&page->host);
    page->controller.setPath(page->host.samplePath());
    page->controller.load();
    page->view = page->app.newEntity<PageView>(page->controller.blocks());
    page->view.update(page->app, [](PageView &v, at::Context<PageView> &cx) {
        v.setController(&page->controller, cx);
        // What the app's AtramentView turns on (atramentview.cpp, EditorAtramentPage.qml), each look
        // its default (the app's colours come from QML's theme). Sounds wait for the browser's
        // players (no MediaSource here).
        v.setDrawsCode(true, {}, cx);
        v.setDrawsCalc(true, {}, cx);
        v.setDrawsDiagrams(true, cx);
        v.setDrawsMath(true, cx);
        v.setDrawsTables(true, {}, cx);
        v.setDrawsMedia(PageView::Pictures | PageView::Files | PageView::Transclusions | PageView::Queries
                                | PageView::Databases,
                        {}, cx);
    });
    page->window = page->platform->openWindow({u"Brulion — strona", {}});
    page->platform->bridgeAccessibility(page->app.openWindow(*page->window, page->view));
    std::printf("page %s: %d rows\n", qPrintable(page->controller.path()), int(page->controller.blocks()->rowCount()));
    // The rows a QML delegate would draw (none in the app's default path): their views.
    std::string foreign;
    int count = 0;
    BlockListModel &model = *page->controller.blocks();
    for (int row = 0; row < model.rowCount(); ++row)
        if (!page->view.read(page->app).drawsRow(row)) {
            ++count;
            foreign += ' ' + model.index(row, 0).data(BlockListModel::ViewRole).toString().toStdString();
        }
    std::printf("foreign rows: %d%s\n", count, foreign.c_str());
    fetchLaterFonts();
    return 0;
}
