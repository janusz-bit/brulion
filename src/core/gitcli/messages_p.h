#pragma once
// Internal to gitcli: the messages for the user, translated by the app's translator (context
// "GitMessages"), and helpers the client's files share.

#include <QCoreApplication>
#include <QDateTime>
#include <QFile>
#include <QFileInfo>
#include <QString>

namespace brulion::gitcli::detail {

/// `GitMessages::tr("…")` — English source text.
class GitMessages {
    Q_DECLARE_TR_FUNCTIONS(GitMessages)
};

/// The first 7 digits of a commit's id.
inline QString shortOid(const QString &oid)
{
    return oid.left(7);
}

/// `folder` + "/" + `path` (a '/'-separated path inside the work tree).
inline QString inTree(const QString &folder, const QString &path)
{
    if (folder.endsWith(u'/'))
        return folder + path;
    return folder + u'/' + path;
}

/// `from` copied to `to` with `from`'s modification time (false: no copy). A copy of an index must
/// keep it: git trusts an entry's file times only when the entry is older than its index — a file
/// rewritten to the same size within the second the index was written ("racily clean") is looked
/// at again in the original, and not in a copy a second newer.
inline bool copyWithItsTime(const QString &from, const QString &to)
{
    if (!QFile::copy(from, to))
        return false;
    QFile copy(to);
    const QDateTime modified = QFileInfo(from).lastModified();
    return copy.open(QIODevice::ReadWrite) && copy.setFileTime(modified, QFileDevice::FileModificationTime);
}

} // namespace brulion::gitcli::detail
