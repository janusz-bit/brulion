// The gallery in an APK with no Qt (docs/ATRAMENT.md "M4, step 2"): what its AtramentView shows —
// the gallery's views (src/atrament/gallery) with their fonts from the APK's assets.
#include "android/androidassets.h"
#include "android/androidprogram.h"
#include "gallery.h"

#include <string>

namespace brulion::atrament::droid {

namespace {

// The gallery's App and root; its state: the section shown, as its number.
class GalleryProgram final : public AndroidProgram {
public:
    GalleryProgram(std::shared_ptr<Platform> platform, PlatformWindow &window, const AndroidStart &start)
    {
        auto fonts = std::make_shared<FontCollection>();
        addFontsFromAssets(*fonts, start.assets, "fonts/ui");
        addFontsFromAssets(*fonts, start.assets, "fonts");
        fonts->setFallbackFamilies({u"Brulion Emoji", u"Brulion Math", u"Brulion Inter"});
        m_app = std::make_unique<App>(std::move(platform), std::move(fonts));
        m_root = m_app->newEntity<gallery::Gallery>();
        const std::string &saved = start.savedState;
        if (!saved.empty() && saved.front() >= '0' && saved.front() <= '3') {
            const int section = saved.front() - '0';
            m_root.update(*m_app, [section](gallery::Gallery &g, Context<gallery::Gallery> &) { g.section = section; });
        }
        m_window = &m_app->openWindow(window, m_root);
    }
    Window *window() const override { return m_window; }
    std::string saveState() const override { return std::to_string(m_root.read(*m_app).section); }

private:
    std::unique_ptr<App> m_app;
    Entity<gallery::Gallery> m_root;
    Window *m_window = nullptr;
};

} // namespace

std::unique_ptr<AndroidProgram> openAndroidProgram(std::shared_ptr<Platform> platform, PlatformWindow &window,
                                                   const AndroidStart &start)
{
    return std::make_unique<GalleryProgram>(std::move(platform), window, start);
}

} // namespace brulion::atrament::droid
