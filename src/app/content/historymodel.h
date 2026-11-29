// HistoryModel — the device-local versions of one page for HistoryView (vault/history.h through
// the Workspace), newest first. Each version is the text a change replaced; `reason` says what
// replaced it (your edit, another program, sync, an import, the command line — brulion-cli, e.g.
// an AI agent —, Brulion itself).
//
//   HistoryModel { workspace: Workspace; path: route.path }
//
// Roles: id, time ("YYYY-MM-DDTHH:mm:ss"), when ("today 09:12"), clock ("09:12"), day (section
// label: "Today", "Yesterday", "Fri, Oct 17", "Oct 17, 2025"), size (bytes), sizeLabel ("1.2 kB"),
// reason ("user" | "external" | "sync" | "import" | "system" | "cli" | other), reasonLabel
// (translated), reasonIcon (Lucide name), newest (the first row).
// currentText / exists: the page as it is now (a deleted page has versions but no file).
// A notebook kept in a plain Nextcloud folder (Workspace.sync) adds the earlier versions the server
// keeps (reason "server", reasonLabel "On the server, by <who>", icon cloud; their text fetched
// when asked for, as GitHub's).
// A notebook linked to a GitHub repository (Workspace.github) adds the page's versions there: the
// commits of the linked branch that changed it (reason "github", reasonLabel "On GitHub: <its
// message>", sizeLabel its author and short id), in time order among this device's; their text is
// fetched when first asked for (textAt() gives "" until then; textSerial changes when one came).
#pragma once

#include "workspacemodel.h"

#include <QDateTime>
#include <QHash>
#include <QSet>

namespace brulion::content {

class HistoryModel : public WorkspaceListModel {
    Q_OBJECT
    Q_PROPERTY(QString path READ path WRITE setPath NOTIFY pathChanged FINAL)
    /// "pl" (default) | "en": labels of times and sizes.
    Q_PROPERTY(QString locale READ locale WRITE setLocale NOTIFY localeChanged FINAL)
    /// "YYYY-MM-DD" for "today"/"yesterday"; "" = the workspace clock.
    Q_PROPERTY(QString today READ today WRITE setToday NOTIFY todayChanged FINAL)
    Q_PROPERTY(QString currentText READ currentText NOTIFY currentChanged FINAL)
    Q_PROPERTY(bool exists READ exists NOTIFY currentChanged FINAL)
    /// Changes when a GitHub version's text came (textAt() of it is no longer "").
    Q_PROPERTY(int textSerial READ textSerial NOTIFY textsChanged FINAL)

public:
    enum Role {
        IdRole = Qt::UserRole + 1,
        TimeRole,
        WhenRole,
        ClockRole,
        DayRole,
        SizeRole,
        SizeLabelRole,
        ReasonRole,
        ReasonLabelRole,
        ReasonIconRole,
        NewestRole,
    };
    Q_ENUM(Role)

    explicit HistoryModel(QObject *parent = nullptr);

    QString path() const { return m_path; }
    void setPath(const QString &path);
    QString locale() const { return m_locale; }
    void setLocale(const QString &locale);
    QString today() const { return m_today; }
    void setToday(const QString &today);
    QString currentText() const { return m_current; }
    bool exists() const { return m_exists; }
    int textSerial() const { return m_textSerial; }
    /// How many versions of the page on GitHub are asked for at most.
    static constexpr int MaxGitHubVersions = 30;

    QVariant data(const QModelIndex &index, int role) const override;
    QHash<int, QByteArray> roleNames() const override;

    Q_INVOKABLE QVariantMap get(int row) const;
    /// Text of the version in `row` ("" for a bad row; a GitHub version's not fetched yet: "", and
    /// fetched — textSerial).
    Q_INVOKABLE QString textAt(int row) const;
    /// Write the version in `row` back to the page (the current text is kept as a version first).
    Q_INVOKABLE bool restore(int row);
    /// Row of version `id`, -1 when it is not (or no longer) listed.
    Q_INVOKABLE int rowOf(const QString &id) const;

    /// Translated label of a reason ("user" -> "Replaced by your edit").
    static QString reasonLabel(const QString &reason);
    static QString reasonIcon(const QString &reason);

Q_SIGNALS:
    void pathChanged();
    void localeChanged();
    void todayChanged();
    void currentChanged();
    void textsChanged();

protected:
    void refresh() override;
    int rows() const override { return int(m_rows.size()); }

private:
    struct Version {
        QString id;
        QDateTime time;
        qint64 size = 0;
        QString reason;
        /// A version elsewhere: its id there (a GitHub commit, a Nextcloud version), the commit's
        /// message (first line) and who wrote it.
        QString remote;
        QString message;
        QString author;

        friend bool operator==(const Version &, const Version &) = default;
    };
    /// A row's label: a remote version's (GitHub's commit message, the server's author), else its reason's.
    static QString labelOf(const Version &v);
    /// The page's versions on GitHub and on the Nextcloud server asked for again (a new page,
    /// or none asked for yet).
    void fetchRemote();
    void fetchGitHub(int ask);
    void fetchServer(int ask);
    void fetchText(const Version &version);
    /// Asks the version's place for its text (`take` later); false when it is not reachable.
    bool fetchFrom(shell::Workspace *ws, const Version &version,
                   const std::function<void(bool, const QByteArray &)> &take) const;
    QList<Version> m_rows;
    QList<Version> m_github;         ///< the page's versions on GitHub (m_remotePath's)
    QList<Version> m_server;         ///< … on the Nextcloud server
    QString m_remotePath;            ///< the page they were asked for ("" none)
    int m_remoteAsk = 0;             ///< the newest request (an older answer is dropped)
    QHash<QString, QString> m_texts; ///< a remote version's id → its text of the page
    QSet<QString> m_fetching;
    int m_textSerial = 0;
    QString m_path;
    QString m_locale = QStringLiteral("pl");
    QString m_today;
    QString m_current;
    bool m_exists = false;
};

} // namespace brulion::content
