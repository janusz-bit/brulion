// brulion-page-probe: the app's page in the browser without Qt Quick (docs/ATRAMENT.md "M5 in the
// browser", step 2) — the core as a notebook's opening reaches it (reachTheCore(), the core
// probe's), then the editor's rich Polish sample page (FakeEditorHost) through PageController and
// drawn by Atrament's PageView on Atrament's web platform into the page's canvas, editable. What
// the linker keeps is what the app's page reaches: QtCore, QtNetwork, QtGui (until M5's first cut),
// the core, the editor's model, Atrament with HarfBuzz — measured by scripts/web-core-probe.sh
// --page. Qt's image plugins (Svg, JPEG…) are not linked: pictures are the browser's decoders'
// (Platform::decodeImageAsync), an SVG Atrament's (svgpicture.h), as M5 will have them.
//
// The fonts are the source tree's assets/fonts, preloaded at /fonts.
#include "editorhost.h"
#include "fakeeditorhost.h"
#include "pagecontroller.h"
#include "pageview.h"
#include "picturecache.h"
#include "reach.h"
#include "text/fonts.h"
#include "web/webplatform.h"

#include <QGuiApplication>

#include <cstdio>
#include <filesystem>
#include <memory>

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
};

} // namespace

int main(int argc, char **argv)
{
    static auto *qt = new QGuiApplication(argc, argv);
    (void)qt;
    if (reachTheCore() != 0)
        return 1;
    static Page *page = new Page;
    // The pictures by the browser's decoders (and SVG by Atrament): no Qt image plugin is linked.
    PictureCache::shared()->setPlatform(page->platform);
    page->host.populateSample();
    page->controller.setHost(&page->host);
    page->controller.setPath(page->host.samplePath());
    page->controller.load();
    page->view = page->app.newEntity<PageView>(page->controller.blocks());
    page->view.update(page->app, [](PageView &v, at::Context<PageView> &cx) { v.setController(&page->controller, cx); });
    page->window = page->platform->openWindow({u"Brulion — strona", {}});
    page->platform->bridgeAccessibility(page->app.openWindow(*page->window, page->view));
    std::printf("page %s: %d rows\n", qPrintable(page->controller.path()), int(page->controller.blocks()->rowCount()));
    return 0;
}
