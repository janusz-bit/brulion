#include "appentry.h"

#include "journallistmodel.h"
#include "journalview.h"
#include "notebook/session.h"
#include "pagecontroller.h"
#include "workspace.h"

#include "text/fonts.h"
#include "ui/atrament.h"

#include <QDir>
#include <QString>

namespace brulion::app {

namespace at = brulion::atrament;
using editor::PageController;
using editor::atr::JournalView;

struct AppEntry::State {
    std::unique_ptr<shell::Workspace> workspace;
    std::unique_ptr<content::JournalListModel> days;
    at::Entity<JournalView> journal;
};

AppEntry::AppEntry() = default;
AppEntry::AppEntry(AppEntry &&) noexcept = default;
AppEntry &AppEntry::operator=(AppEntry &&) noexcept = default;
AppEntry::~AppEntry()
{
    // (The root view's days hold controllers over the Workspace: the App goes first.)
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

// The journal's days as ContentJournalDay sets them up: a controller per day over the Workspace.
void hookJournal(JournalView &journal, shell::Workspace *workspace, const QString &locale)
{
    journal.makeController = [workspace, locale](const JournalView::DayInfo &info) {
        auto c = std::make_unique<PageController>();
        c->setHost(workspace);
        if (!locale.isEmpty())
            c->setLocale(locale);
        c->setPath(info.path);
        return c;
    };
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
    entry.app = std::make_unique<at::App>(std::move(platform), fontsOf(entry.start));
    auto state = std::make_unique<AppEntry::State>();
    state->workspace = std::move(workspace);
    state->days = std::make_unique<content::JournalListModel>();
    state->days->setWorkspace(state->workspace.get());
    state->journal = entry.app->newEntity<JournalView>(state->days.get());
    state->journal.update(*entry.app, [&](JournalView &j, at::Context<JournalView> &) {
        hookJournal(j, state->workspace.get(), qs(entry.start.locale));
    });
    entry.state = std::move(state);
    return entry;
}

OpenedApp openApp(AppEntry &entry, at::PlatformWindow &window)
{
    if (!entry.app || !entry.state)
        return {};
    at::Window &opened = entry.app->openWindow(window, entry.state->journal);
    // (Nothing of its own to keep yet: the journal opens at today.)
    return {&opened, [] { return std::string(); }};
}

} // namespace brulion::app
