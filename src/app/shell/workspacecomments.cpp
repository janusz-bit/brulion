#include "workspacecomments.h"

#include "comments/comments.h"
#include "dates/dates.h"
#include "util/paths.h"
#include "vault/vault.h"
#include "vault/vaultconfig.h"

using namespace Qt::StringLiterals;

namespace brulion::shell {

namespace {

const QString kAuthorKey = u"comments/author"_s;

} // namespace

WorkspaceComments::WorkspaceComments(QObject *parent) : QObject(parent) { }

WorkspaceComments::~WorkspaceComments() = default;

void WorkspaceComments::attach(Vault *vault)
{
    detach();
    m_vault = vault;
    if (!vault)
        return;
    m_store = std::make_unique<comments::CommentStore>(vault);
    m_connection = connect(vault, &Vault::changed, this, &WorkspaceComments::onVaultChanged);
}

void WorkspaceComments::detach()
{
    disconnect(m_connection);
    m_store.reset();
    m_vault.clear();
}

void WorkspaceComments::setSettingsAccess(std::function<QVariant(const QString &, const QVariant &)> get,
                                          std::function<void(const QString &, const QVariant &)> set)
{
    m_get = std::move(get);
    m_set = std::move(set);
    Q_EMIT authorChanged();
}

QString WorkspaceComments::author() const
{
    const QString saved = m_get ? m_get(kAuthorKey, QString()).toString().trimmed() : QString();
    if (!saved.isEmpty())
        return saved;
    // (The system's user name until one is typed.)
    const QString user = qEnvironmentVariable("USER", qEnvironmentVariable("USERNAME")).trimmed();
    return user.isEmpty() ? u"Brulion"_s : user;
}

void WorkspaceComments::setAuthor(const QString &author)
{
    if (m_set)
        m_set(kAuthorKey, author.trimmed());
    Q_EMIT authorChanged();
}

void WorkspaceComments::onVaultChanged(const QList<VaultChange> &changes)
{
    bool ours = false;
    for (const VaultChange &c : changes)
        ours = followPage(c) || isCommentPath(c.path) || isCommentPath(c.oldPath) || ours;
    if (ours)
        Q_EMIT changed();
}

bool WorkspaceComments::followPage(const VaultChange &c)
{
    // A page renamed or moved: its comments go with it.
    const bool page = c.type == ChangeType::Renamed && paths::isMarkdown(c.path) && !isCommentPath(c.path);
    return m_store && page && m_store->followRename(c.oldPath, c.path) > 0;
}

QVariantMap WorkspaceComments::rowOf(const comments::Comment &c) const
{
    const QDateTime now = m_clock ? m_clock() : QDateTime::currentDateTime();
    const QString when = c.created.isValid()
                                 ? dates::formatHuman(DateSpec{c.created.date(), QTime(c.created.time().hour(),
                                                                                       c.created.time().minute())},
                                                      dates::uiLocaleOr(m_language), now.date())
                                 : QString();
    QString text = c.text;
    while (text.endsWith(u'\n'))
        text.chop(1);
    return {{u"id"_s, c.id},
            {u"author"_s, c.author},
            {u"when"_s, when},
            {u"text"_s, text},
            {u"block"_s, c.block},
            {u"resolved"_s, c.resolved},
            {u"mine"_s, c.author == author()}};
}

QVariantList WorkspaceComments::threads(const QString &path) const
{
    QVariantList out;
    if (!m_store)
        return out;
    for (const comments::Thread &t : m_store->threads(paths::normalize(path))) {
        QVariantMap row = rowOf(t.first);
        QVariantList replies;
        for (const comments::Comment &r : t.replies)
            replies.append(rowOf(r));
        row.insert(u"replies"_s, replies);
        out.append(row);
    }
    return out;
}

int WorkspaceComments::count(const QString &path) const
{
    return m_store ? m_store->count(paths::normalize(path)) : 0;
}

int WorkspaceComments::openCount(const QString &path) const
{
    return m_store ? m_store->openThreads(paths::normalize(path)) : 0;
}

bool WorkspaceComments::add(const QString &path, const QString &text, const QString &block, const QString &replyTo)
{
    if (!m_store)
        return false;
    const QDateTime now = m_clock ? m_clock() : QDateTime::currentDateTime();
    return m_store->add(paths::normalize(path), block, author(), text, replyTo, now).has_value();
}

bool WorkspaceComments::setResolved(const QString &id, bool resolved)
{
    return m_store && m_store->setResolved(id, resolved);
}

bool WorkspaceComments::remove(const QString &id)
{
    if (!m_store)
        return false;
    const QList<comments::Comment> all = m_store->all();
    const auto it = std::ranges::find(all, id, &comments::Comment::id);
    return it != all.cend() && it->author == author() && m_store->remove(id);
}

} // namespace brulion::shell
#include "moc_workspacecomments.cpp"
