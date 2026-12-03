#include "appentry.h"

#include "dates/languages.h"
#include "dates/names.h"

#include "appactivity.h"
#include "clipboard.h"
#include "displayratio.h"
#include "journallistmodel.h"
#include "journalview.h"
#include "lookmap.h"
#include "notebook/session.h"
#include "openurl.h"
#include "pagecontroller.h"
#include "picturecodec.h"
#include "util/pixels.h"
#include "workspace.h"

#include "scene/svgdocument.h"
#include "text/fonts.h"
#include "ui/atrament.h"

#include <QCoreApplication>
#include <QDate>
#include <QDir>
#include <QJsonDocument>
#include <QJsonObject>
#include <QPointer>
#include <QString>

#include <cmath>
#include <optional>

namespace brulion::app {

namespace at = brulion::atrament;
using namespace Qt::StringLiterals;
using editor::PageController;
using editor::atr::JournalView;

namespace {

// The app's clipboard (platform/clipboard.h) over Atrament's platform, which carries text: what was
// set here is given back as it was (its formats too) while the system still holds its text; else
// the system's text, read when asked.
class PlatformClipboard final : public brulion::platform::Clipboard {
public:
    explicit PlatformClipboard(at::Platform &platform) : m_platform(platform) { }

    const QMimeData *mimeData(Mode mode) const override
    {
        const int at = mode == Mode::Selection ? 1 : 0;
        const std::optional<std::u16string> text = at ? m_platform.readPrimarySelection() : m_platform.readClipboard();
        if (!text)
            return m_own[at] && m_own[at]->text().isEmpty() ? m_own[at].get() : nullptr;
        const QString now = QString::fromStdU16String(*text);
        if (m_own[at] && m_own[at]->text() == now)
            return m_own[at].get();
        m_read[at] = std::make_unique<QMimeData>();
        m_read[at]->setText(now);
        return m_read[at].get();
    }
    void setMimeData(QMimeData *data, Mode mode) override
    {
        const int at = mode == Mode::Selection ? 1 : 0;
        m_own[at].reset(data);
        const std::u16string text = data ? data->text().toStdU16String() : std::u16string();
        if (at)
            m_platform.writePrimarySelection(text);
        else
            m_platform.writeClipboard(text);
    }

private:
    at::Platform &m_platform;
    std::unique_ptr<QMimeData> m_own[2];
    mutable std::unique_ptr<QMimeData> m_read[2];
};

// The app's picture codec (platform/picturecodec.h) over Atrament's platform: its decoders (the
// system's libraries on Linux, WIC, ImageDecoder), an SVG's size by Atrament's reader, PNG written
// by miniz (util/pixels.h); no JPEG encoder yet (the AI's pictures go as PNG). It keeps the platform
// while a worker uses it.
class PlatformPictureCodec final : public brulion::platform::PictureCodec {
public:
    explicit PlatformPictureCodec(std::shared_ptr<at::Platform> platform) : m_platform(std::move(platform)) { }

    util::Pixels decode(QByteArrayView bytes, const QByteArray &, int maxSide) override
    {
        std::optional<at::DecodedImage> d = m_platform->decodeImage(
                {reinterpret_cast<const std::uint8_t *>(bytes.data()), std::size_t(bytes.size())},
                std::max(0, maxSide));
        if (!d)
            return {};
        util::Pixels p;
        p.width = d->width;
        p.height = d->height;
        p.rgba = std::move(d->pixels);
        return p.isNull() ? util::Pixels{} : p;
    }
    util::Pixels decodeAt(QByteArrayView bytes, const QByteArray &format, QSize shown) override
    {
        if (!shown.isValid() || shown.isEmpty())
            return {};
        // (The platform's decoders never enlarge: a smaller picture scaled up to the size asked.)
        const util::Pixels p = decode(bytes, format, std::max(shown.width(), shown.height()));
        return p.isNull() ? p : util::scaled(p, shown.width(), shown.height());
    }
    QSize size(QIODevice *device, const QByteArray &format) override
    {
        if (!device || format.toLower() != "svg")
            return {};
        const qint64 start = device->pos();
        const QByteArray text = device->read(qint64(at::SvgDocument::kMaxSvgBytes));
        if (!device->isSequential())
            device->seek(start);
        const std::shared_ptr<const at::SvgDocument> svg =
                at::SvgDocument::parse({text.constData(), std::size_t(text.size())});
        if (!svg)
            return {};
        return {int(std::ceil(svg->size().width)), int(std::ceil(svg->size().height))};
    }
    bool canDecode(const QByteArray &format) override
    {
        const QByteArray f = format.toLower();
        return m_platform->decodesImageFormat({f.constData(), std::size_t(f.size())});
    }
    QByteArray encode(const util::Pixels &pixels, const QByteArray &format, int) override
    {
        if (format.toLower() != "png")
            return {};
        const std::vector<std::uint8_t> png = util::encodedPng(pixels);
        return QByteArray(reinterpret_cast<const char *>(png.data()), qsizetype(png.size()));
    }

private:
    std::shared_ptr<at::Platform> m_platform;
};

} // namespace

struct AppEntry::State {
    std::unique_ptr<PlatformClipboard> clipboard; // (the app's, installed while the entry lives)
    std::unique_ptr<shell::Workspace> workspace;
    std::unique_ptr<content::JournalListModel> days;
    at::Entity<JournalView> journal;
};

AppEntry::AppEntry() = default;
AppEntry::AppEntry(AppEntry &&) noexcept = default;

AppEntry &AppEntry::operator=(AppEntry &&other) noexcept
{
    if (this != &other) {
        release();
        start = std::move(other.start);
        app = std::move(other.app);
        error = std::move(other.error);
        state = std::move(other.state);
    }
    return *this;
}

AppEntry::~AppEntry()
{
    release();
}

void AppEntry::release()
{
    // The order: the root's handle while its App lives (a handle tells its App when it goes), then
    // the App with its views — the days' controllers over the Workspace —, then the Workspace.
    if (state) {
        state->journal = {};
        brulion::platform::setDisplayRatioSource({}); // (its window goes with the App)
        brulion::platform::setUrlOpener({});          // (the App's platform opens)
        brulion::platform::setPictureCodec(nullptr);  // (a worker that has it keeps it)
        if (brulion::platform::clipboard() == state->clipboard.get())
            brulion::platform::setClipboard(nullptr); // (over the App's platform)
    }
    app.reset();
    state.reset();
}

namespace {

QString qs(const std::string &s)
{
    return QString::fromStdString(s);
}

std::shared_ptr<at::FontCollection> fontsOf(const AppStart &start)
{
    auto fonts = std::make_shared<at::FontCollection>();
    if (start.loadFonts)
        start.loadFonts(*fonts);
    // (The app's choice, not the platform's: a script's letters, emoji, maths after the UI's.)
    fonts->setFallbackFamilies({u"Brulion Emoji", u"Brulion Math", u"Brulion Inter"});
    return fonts;
}

// The journal's words as ContentJournalDay's (the app's translation: its context), for the device:
// a touch-first one taps, a desktop clicks.
JournalView::Look journalLook(bool touch)
{
    const auto tr = [](const char *text) { return QCoreApplication::translate("ContentJournalDay", text); };
    JournalView::Look look;
    look.touch = touch;
    look.todayWord = tr("Today");
    look.yesterdayWord = tr("Yesterday");
    look.openAsPage = tr("Open as page");
    look.promptTodayTap = tr("What's on today? Tap to start writing.");
    look.promptTodayClick = tr("What's on today? Click to start writing.");
    look.promptDayTap = tr("Nothing written on this day. Tap to start writing.");
    look.promptDayClick = tr("Nothing written on this day. Click to start writing.");
    look.readOnlyToday = tr("Nothing written today yet.");
    look.readOnlyDay = tr("Nothing written on this day.");
    return look;
}

// The days' text column as the Qt app's BlockEditor has it (textColumn: centred at Theme.measure,
// Theme.space8 from the edges, space3 on a compact width), the touch UI's rows on touch.
editor::atr::PageMetrics journalMetrics(bool touch)
{
    const views::atr::ThemeTokens tokens;
    editor::atr::PageMetrics m;
    m.measure = 680; // (Theme.measure: not among the tokens yet)
    m.padding = tokens.space8;
    m.compactPadding = tokens.space3;
    m.compactBelow = 600; // (Theme.compactBreakpoint: the same)
    m.touch = touch;
    return m;
}

// The journal's days as ContentJournalDay sets them up: a controller per day over the Workspace,
// the long date in the app's language.
void hookJournal(JournalView &journal, shell::Workspace *workspace, const QString &locale)
{
    journal.formatDate = [locale](const QString &date) {
        return dates::longDate(QDate::fromString(date, Qt::ISODate), dates::uiLocaleOr(locale));
    };
    journal.makeController = [workspace, locale](const JournalView::DayInfo &info) {
        auto c = std::make_unique<PageController>();
        c->setHost(workspace);
        if (!locale.isEmpty())
            c->setLocale(locale);
        c->setPath(info.path);
        return c;
    };
}

// The app's state as text (OpenedApp::saveState): the journal's place, {"view": "journal", "date",
// "offset"} — the day at the view's top (empty: the stream's start) and how far into it.
std::string stateText(const JournalView::ViewState &place)
{
    QJsonObject o{{u"view"_s, u"journal"_s}, {u"date"_s, place.date}, {u"offset"_s, double(place.offset)}};
    if (place.block >= 0) {
        o.insert(u"block"_s, place.block);
        o.insert(u"into"_s, double(place.intoBlock));
    }
    return QJsonDocument(o).toJson(QJsonDocument::Compact).toStdString();
}

// A saved state the app can use (nullopt: broken, another view's, no day named).
std::optional<JournalView::ViewState> placeOf(const std::string &saved)
{
    const QJsonObject o = QJsonDocument::fromJson(QByteArray::fromStdString(saved)).object();
    if (o.value(u"view"_s).toString() != u"journal"_s || o.value(u"date"_s).toString().isEmpty())
        return std::nullopt;
    // (A state from before blocks were kept: the offset alone.)
    return JournalView::ViewState{o.value(u"date"_s).toString(), float(o.value(u"offset"_s).toDouble()),
                                  o.contains(u"block"_s) ? o.value(u"block"_s).toInt() : -1,
                                  float(o.value(u"into"_s).toDouble())};
}

} // namespace

AppEntry makeApp(std::shared_ptr<at::Platform> platform, AppStart start)
{
    AppEntry entry;
    entry.start = std::move(start);
    const QString notebook = QDir::cleanPath(qs(entry.start.notebook));
    auto workspace = std::make_unique<shell::Workspace>();
    QString error;
    if (!workspace->open(notebook, notebook::deviceStatePath(qs(entry.start.dataDir), notebook), &error)) {
        entry.error = error.isEmpty() ? "the notebook did not open" : error.toStdString();
        return entry;
    }
    // The app's pictures decoded by the platform (platform/picturecodec.h), while the entry lives.
    brulion::platform::setPictureCodec(std::make_shared<PlatformPictureCodec>(platform));
    entry.app = std::make_unique<at::App>(std::move(platform), fontsOf(entry.start));
    auto state = std::make_unique<AppEntry::State>();
    // The app's clipboard (platform/clipboard.h): the platform's, while the entry lives.
    state->clipboard = std::make_unique<PlatformClipboard>(entry.app->platform());
    brulion::platform::setClipboard(state->clipboard.get());
    // The app's way to the browser and the file manager (platform/openurl.h): the platform's
    // (xdg-open, ShellExecute, Android's ACTION_VIEW), while the entry lives.
    brulion::platform::setUrlOpener([app = entry.app.get()](const QUrl &url) {
        return app->openUrl(url.toString(QUrl::FullyEncoded).toStdString());
    });
    state->workspace = std::move(workspace);
    state->days = std::make_unique<content::JournalListModel>();
    state->days->setWorkspace(state->workspace.get());
    state->journal = entry.app->newEntity<JournalView>(state->days.get());
    state->journal.update(*entry.app, [&](JournalView &j, at::Context<JournalView> &cx) {
        hookJournal(j, state->workspace.get(), qs(entry.start.locale));
        j.setLook(journalLook(entry.start.touch), cx);
        j.setPageStyle(journalMetrics(entry.start.touch), editor::atr::PagePalette{}, editor::atr::PageMetrics{}.gutter, cx);
    });
    entry.state = std::move(state);
    return entry;
}

namespace {

// Restores `place` now if its day is listed, else at the first listing of the days' model that has
// it — unless the view left the stream's start meanwhile (the user scrolled: theirs wins).
void restoreWhenListed(AppEntry &entry, const JournalView::ViewState &place)
{
    // (The root by its id, not a handle: a handle kept here would outlive the App — the days' model
    // and its connection go after it.)
    at::App *app = entry.app.get();
    const at::EntityId journal = entry.state->journal.id();
    // (true: nothing more to do — restored, or the user moved first.)
    const auto restore = [app, journal, place] {
        bool done = false;
        app->updateEntity<JournalView>(journal, [&](JournalView &j, at::Context<JournalView> &cx) {
            if (!j.viewState().date.isEmpty()) {
                done = true;
            } else if (j.exactRowOfDate(place.date) >= 0) {
                j.restoreViewState(place, cx);
                done = true;
            }
        });
        return done;
    };
    if (restore())
        return;
    auto *days = entry.state->days.get();
    auto connection = std::make_shared<QMetaObject::Connection>();
    // (Queued: after the view took the listing's rows in — its own handlers may come after this one.)
    *connection = QObject::connect(
            days, &content::JournalListModel::countChanged, days,
            [restore, connection] {
                if (restore())
                    QObject::disconnect(*connection);
            },
            Qt::QueuedConnection);
}

} // namespace

OpenedApp openApp(AppEntry &entry, at::PlatformWindow &window)
{
    if (!entry.app || !entry.state)
        return {};
    at::Window &opened = entry.app->openWindow(window, entry.state->journal);
    // The app's state follows its window (platform/appactivity.h: the page saved as the app leaves
    // the front, sync and the devices woken as it comes back, notifications held while it is seen).
    brulion::platform::AppActivity::instance().setActive(opened.isActive());
    opened.onActiveChanged([](bool active) { brulion::platform::AppActivity::instance().setActive(active); });
    // The display's scale for the C++ that sizes pictures (platform/displayratio.h): the window's,
    // read when asked (it moves between screens); dropped in release() before the App and its window.
    brulion::platform::setDisplayRatioSource([&opened] { return qreal(opened.scaleFactor()); });
    // The place saved before the process ended: restored once its day is listed (the Workspace
    // lists the notebook after it opened).
    if (const std::optional<JournalView::ViewState> place = placeOf(entry.start.savedState))
        restoreWhenListed(entry, *place);
    // (Valid while the entry lives; the root by its id, as above.)
    at::App *app = entry.app.get();
    const at::EntityId journal = entry.state->journal.id();
    return {&opened, [app, journal] {
                const JournalView *j = app->tryGet<JournalView>(journal);
                return j ? stateText(j->viewState()) : std::string();
            }};
}

} // namespace brulion::app
