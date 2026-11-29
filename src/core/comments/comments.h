// A shared notebook's comments (docs/SYNTAX.md "Comments"): a remark on a page or one of its blocks
// that is not part of the note's text, one file each (.brulion/comments/<id>.md: Markdown with a
// frontmatter), so two people commenting at once never write one file.
//
//   parseComment(id, text) / serializeComment(comment, previous)   one file (unknown keys kept)
//   newCommentId(when, author, random)                              "20261129-101200-ania-k3f9"
//   threadsOf(comments)                                             first comment + its answers
//   CommentStore(vault): all(), threads(note), count(note), openThreads(note), add(…),
//                        setResolved(id, on), remove(id), followRename(from, to)
#pragma once

#include "types.h"

#include <QDateTime>
#include <QList>
#include <QString>
#include <QStringView>

#include <optional>

namespace brulion {
class Vault;
}

namespace brulion::comments {

struct Comment {
    QString id;     ///< the file's base name
    VaultPath note; ///< the commented page
    QString block;  ///< its block's id (no "^"); "" the page
    QString author;
    QDateTime created; ///< local time, no zone
    QString replyTo;   ///< the id answered ("" a thread's first)
    bool resolved = false;
    QString text; ///< Markdown

    friend bool operator==(const Comment &, const Comment &) = default;
};

/// A thread: its first comment (which carries `resolved`) and its answers, oldest first.
struct Thread {
    Comment first;
    QList<Comment> replies;
};

/// The comment in a file's `text`; std::nullopt without a frontmatter, a `note`, or with a note
/// that is no path of the notebook.
std::optional<Comment> parseComment(const QString &id, QStringView text);
/// The file of `comment`; the keys of `previous` (the file as it was) Brulion does not know stay.
QString serializeComment(const Comment &comment, QStringView previous = {});
/// "yyyyMMdd-HHmmss-<author as a name: a–z, 0–9, '-', at most 32; "anon" none>-<4 letters of random>".
QString newCommentId(const QDateTime &when, const QString &author, quint32 random);
/// .brulion/comments/<id>.md
VaultPath commentFile(const QString &id);
/// Threads of `comments` in the order their first comments were written; an answer to an answer
/// joins the thread; an answer to a comment that is gone starts one of its own.
QList<Thread> threadsOf(QList<Comment> comments);

/// The comments of a vault. Reads the folder each time (comments are few and small); writes
/// through the vault (its history, its watchers, the sync).
class CommentStore {
public:
    explicit CommentStore(Vault *vault);

    QList<Comment> all() const;
    QList<Thread> threads(const VaultPath &note) const;
    int count(const VaultPath &note) const;
    int openThreads(const VaultPath &note) const;
    /// A new comment (`text` trimmed; std::nullopt for an empty one or a failed write).
    std::optional<Comment> add(const VaultPath &note, const QString &block, const QString &author, const QString &text,
                               const QString &replyTo, const QDateTime &now);
    bool setResolved(const QString &id, bool resolved);
    /// Into the trash, as any file of the notebook.
    bool remove(const QString &id);
    /// The comments of `from` now name `to` (one file each); how many.
    int followRename(const VaultPath &from, const VaultPath &to);

private:
    std::optional<Comment> read(const QString &id, QString *file = nullptr) const;
    bool write(const Comment &comment, const QString &previous);

    Vault *m_vault;
};

} // namespace brulion::comments
