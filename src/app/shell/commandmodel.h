// CommandModel — the commands of the command palette (Ctrl+K, QML singleton `CommandModel`):
// navigation, journals, new page, quick capture, the page's source and note mode, copying links to
// the page, the current block and its heading, theme,
// language, sync, panels, settings, about. `commands` is the array BCommandPalette takes ({ id, title, subtitle, icon,
// shortcut, enabled }; the shortcut is the one ShortcutMap gives — custom or default —, and the
// commands with their default shortcuts are ShortcutMap's actions); QML runs the chosen one with run(id). Commands that
// only move around or change state run here; those that open shell popups (new page, quick switcher, capture, about,
// theme toggle — the effective theme is known to QML only) come back as AppController::uiActionRequested(action).
//
// Titles are translated (tr); `commands` is re-read after a language switch.
#pragma once

#include "shortcutmap.h"

#include <QObject>
#include <QVariantList>

namespace brulion::shell {

class AppController;

class CommandModel : public QObject {
    Q_OBJECT
    Q_PROPERTY(QVariantList commands READ commands NOTIFY commandsChanged FINAL)

public:
    explicit CommandModel(AppController *app);
    ~CommandModel() override;

    QVariantList commands() const;
    /// Run the command `id`; false when unknown or disabled.
    Q_INVOKABLE bool run(const QString &id);
    /// Where "code.newThread" starts a thread now: the project shown (a thread's too), else the last
    /// one used, else the first; Notes (CodeProjects::NotesId) for a conversation about the notebook
    /// shown in Agenci; "" none. `route` is the current route (only a binding's dependency: Agenci's
    /// "New thread in <project>" follows it).
    Q_INVOKABLE QString newThreadProject(const QVariantMap &route) const;
    /// The palette's rows for a command typed with its argument (docs/UI.md "Command palette"):
    /// "new page Ideas" — the command's name in English, Polish, German or the interface's
    /// language, case and diacritics ignored, then a space (or ": ") and the name — gives the row
    /// { id: "page.new", title "New page “Ideas”", subtitle, icon, argument: "Ideas" }, which the
    /// palette lists first and preselects: Enter makes the page and opens it, the caret in its
    /// body. [] for anything else (and while the command is off).
    Q_INVOKABLE QVariantList argumentRows(const QString &query) const;
    /// What the palette lists before anything is typed (BPalette.startGroups, docs/UI.md "Command
    /// palette"): [{ title, ids }] — "Recent" (`recent`: the commands run from it last,
    /// AppSettings.recentCommands), then "Go to", "Create" and "Appearance" with a few likely
    /// commands each (a disabled one is not listed: the palette's items have only the enabled).
    Q_INVOKABLE QVariantList startGroups(const QStringList &recent) const;
    /// Ids of all commands (tests).
    QStringList ids() const;
    /// The actions ShortcutMap offers: the palette, then every command with its default shortcut —
    /// the extensions' commands too ("ext.<extension>.<name>", the shortcut a command suggests,
    /// brulion.command's meta.key, only while no command of the app has it).
    QList<ShortcutMap::Action> shortcutActions() const;

Q_SIGNALS:
    void commandsChanged();

protected:
    bool eventFilter(QObject *watched, QEvent *event) override;

private:
    /// ShortcutMap's actions again when they changed (an extension loaded or went).
    void refreshShortcutActions();

    AppController *m_app;
};

} // namespace brulion::shell
