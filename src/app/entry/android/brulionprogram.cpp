// Brulion on Android without Qt Quick (docs/ATRAMENT.md "The app's entry", M4's gate): the program
// an AtramentView shows (android/androidprogram.h) — the app's entry (appentry.h) over the view's
// platform. The app's C++ is QtCore's: Qt's application is the process's, its dispatcher riding a
// Looper of the main thread's (qtloop/qtdispatcher.h) that lives as long as the process — a view's
// platform only as long as its view. Qt's loop never runs: Java's looper does.
#include "android/androidassets.h"
#include "android/androidlooper.h"
#include "android/androidprogram.h"
#include "appentry.h"
#include "qtloop/qtdispatcher.h"

#include <QCoreApplication>
#include <QLocale>
#include <QTranslator>

#include <android/log.h>

namespace brulion::atrament::droid {

namespace {

// Qt's application, once per process (never freed: the process ends with it).
void ensureQt()
{
    if (QCoreApplication::instance())
        return;
    static Looper *looper = new Looper;
    QCoreApplication::setEventDispatcher(new qtloop::QtDispatcher(*looper));
    static int argc = 1;
    static char name[] = "brulion";
    static char *argv[] = {name, nullptr};
    new QCoreApplication(argc, argv);
}

// The app's words in the view's language (Locale.getDefault: the system's or the app's own, Android
// 13's per-app language), from its translations (":/i18n/brulion_<lang>.qm"); loaded again when a
// view starts in another.
void useLanguage(const std::string &tag)
{
    static QTranslator *translator = nullptr;
    static std::string loaded;
    if (translator && loaded == tag)
        return;
    if (translator)
        QCoreApplication::removeTranslator(translator);
    else
        translator = new QTranslator; // (the process's)
    loaded = tag;
    if (translator->load(QLocale(QString::fromStdString(tag)),
                         QStringLiteral("brulion"), QStringLiteral("_"), QStringLiteral(":/i18n")))
        QCoreApplication::installTranslator(translator);
}

// The notebook (for now the app's own folder: the system's picker comes with the shell), the
// device's state and settings under the app's private files; the fonts from the APK's assets.
app::AppStart startOf(const AndroidStart &s)
{
    app::AppStart start;
    start.notebook = s.filesDir + "/notebook";
    start.dataDir = s.filesDir + "/data";
    start.configDir = s.filesDir + "/config";
    start.locale = s.locale;
    start.touch = true; // (a phone: its words tap)
    start.savedState = s.savedState;
    start.loadFonts = [assets = s.assets](FontCollection &fonts) {
        addFontsFromAssets(fonts, assets, "fonts/ui");
        addFontsFromAssets(fonts, assets, "fonts");
    };
    return start;
}

class BrulionProgram final : public AndroidProgram {
public:
    BrulionProgram(std::shared_ptr<Platform> platform, PlatformWindow &window, const AndroidStart &start)
        : m_entry(app::makeApp(std::move(platform), startOf(start)))
    {
        if (!m_entry.error.empty()) {
            __android_log_print(ANDROID_LOG_ERROR, "Brulion", "the notebook did not open: %s", m_entry.error.c_str());
            return;
        }
        m_opened = app::openApp(m_entry, window);
        __android_log_print(ANDROID_LOG_INFO, "Brulion", "started: %s (saved state: %s)",
                            m_entry.start.notebook.c_str(),
                            start.savedState.empty() ? "none" : start.savedState.c_str());
    }
    Window *window() const override { return m_opened.window; }
    std::string saveState() const override
    {
        std::string state = m_opened.saveState ? m_opened.saveState() : std::string();
        __android_log_print(ANDROID_LOG_INFO, "Brulion", "state saved: %s", state.c_str());
        return state;
    }

private:
    app::AppEntry m_entry;
    app::OpenedApp m_opened;
};

} // namespace

std::unique_ptr<AndroidProgram> openAndroidProgram(std::shared_ptr<Platform> platform, PlatformWindow &window,
                                                   const AndroidStart &start)
{
    ensureQt();
    useLanguage(start.locale);
    return std::make_unique<BrulionProgram>(std::move(platform), window, start);
}

} // namespace brulion::atrament::droid
