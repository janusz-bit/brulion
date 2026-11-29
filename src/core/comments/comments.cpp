#include "comments/comments.h"

#include "text/text.h"
#include "util/paths.h"
#include "vault/vault.h"
#include "vault/vaultconfig.h"

#include <QDir>
#include <QHash>
#include <QRandomGenerator>
#include <QRegularExpression>

#include <algorithm>

using namespace Qt::StringLiterals;

namespace brulion::comments {

namespace {

constexpr qsizetype kMaxAuthorChars = 32;

/// The keys Brulion writes, in this order.
const QStringList &knownKeys()
{
    static const QStringList keys{u"note"_s, u"block"_s, u"author"_s, u"created"_s, u"reply-to"_s, u"resolved"_s};
    return keys;
}

QString unquoted(QStringView value)
{
    const QStringView v = value.trimmed();
    if (v.size() >= 2 && ((v.front() == u'"' && v.back() == u'"') || (v.front() == u'\'' && v.back() == u'\'')))
        return v.sliced(1, v.size() - 2).toString();
    return v.toString();
}

/// "---\n<lines>\n---\n<body>": the lines and the body; std::nullopt without a frontmatter.
std::optional<std::pair<QStringList, QString>> split(QStringView text)
{
    if (!text.startsWith(u"---\n") && !text.startsWith(u"---\r\n"))
        return std::nullopt;
    const qsizetype start = text.indexOf(u'\n') + 1;
    for (qsizetype at = start; at < text.size();) {
        qsizetype end = text.indexOf(u'\n', at);
        if (end < 0)
            end = text.size();
        if (text.sliced(at, end - at).trimmed() == u"---") {
            QStringList lines;
            for (const QStringView l : text.sliced(start, at - start).split(u'\n', Qt::SkipEmptyParts))
                lines.append(l.trimmed().toString());
            return std::pair(lines, text.sliced(std::min(end + 1, text.size())).toString());
        }
        at = end + 1;
    }
    return std::nullopt;
}

/// The key of a frontmatter line ("" for none).
QString keyOf(const QString &line)
{
    const qsizetype colon = line.indexOf(u':');
    return colon > 0 ? line.left(colon).trimmed().toLower() : QString();
}

QString valueOf(const QString &line)
{
    return unquoted(QStringView(line).sliced(line.indexOf(u':') + 1));
}

bool isYes(const QString &value)
{
    const QString v = value.toLower();
    return v == u"true" || v == u"yes" || v == u"tak";
}

void readKey(Comment &c, const QString &key, const QString &value)
{
    if (key == u"note")
        c.note = value;
    else if (key == u"block")
        c.block = value.startsWith(u'^') ? value.mid(1) : value;
    else if (key == u"author")
        c.author = value;
    else if (key == u"created")
        c.created = QDateTime::fromString(value, Qt::ISODate);
    else if (key == u"reply-to")
        c.replyTo = value;
    else if (key == u"resolved")
        c.resolved = isYes(value);
}

/// A frontmatter value written so YAML reads it back as the same text.
QString yamlValue(const QString &value)
{
    const bool plain = !value.isEmpty() && !value.startsWith(u' ') && !value.endsWith(u' ') && !value.contains(u": "_s)
                       && !value.contains(u" #"_s) && !QStringLiteral("\"'[]{}&*!|>%@`#,?-").contains(value.front());
    if (plain)
        return value;
    QString escaped = value;
    escaped.replace(u'\\', u"\\\\"_s).replace(u'"', u"\\\""_s);
    return u'"' + escaped + u'"';
}

/// The author as a part of a file name.
QString authorSlug(const QString &author)
{
    static const QRegularExpression others(u"[^a-z0-9]+"_s);
    QString slug = text::foldDiacritics(author).toLower().replace(others, u"-"_s);
    slug = slug.left(kMaxAuthorChars + 1);
    // (Dashes at either end, also where the cut left one.)
    while (slug.startsWith(u'-'))
        slug.remove(0, 1);
    slug = slug.left(kMaxAuthorChars);
    while (slug.endsWith(u'-'))
        slug.chop(1);
    return slug.isEmpty() ? u"anon"_s : slug;
}

/// A page's path as a file names it: a path of the notebook, never above it.
std::optional<VaultPath> notePath(const QString &value)
{
    if (value.isEmpty() || value.startsWith(u'/') || value.contains(u'\\'))
        return std::nullopt;
    for (const QStringView segment : QStringView(value).tokenize(u'/')) {
        if (segment == u"." || segment == u"..")
            return std::nullopt;
    }
    const VaultPath path = paths::normalize(value);
    return path.isEmpty() ? std::nullopt : std::optional(path);
}

/// Brulion's own keys of `c`, one line each, those without a value left out.
QString frontmatterOf(const Comment &c)
{
    const auto line = [](const QString &key, const QString &value) {
        return value.isEmpty() ? QString() : key + u": "_s + yamlValue(value) + u'\n';
    };
    return line(u"note"_s, c.note) + line(u"block"_s, c.block) + line(u"author"_s, c.author)
           + (c.created.isValid() ? u"created: "_s + c.created.toString(u"yyyy-MM-ddTHH:mm:ss"_s) + u'\n' : QString())
           + line(u"reply-to"_s, c.replyTo) + (c.resolved ? u"resolved: true\n"_s : QString());
}

} // namespace

std::optional<Comment> parseComment(const QString &id, QStringView text)
{
    const auto parts = split(text);
    if (!parts)
        return std::nullopt;
    Comment c;
    c.id = id;
    for (const QString &line : parts->first)
        readKey(c, keyOf(line), valueOf(line));
    const std::optional<VaultPath> note = notePath(c.note);
    if (!note)
        return std::nullopt;
    c.note = *note;
    c.text = parts->second;
    return c;
}

QString serializeComment(const Comment &c, QStringView previous)
{
    QString out = u"---\n"_s + frontmatterOf(c);
    // (What Brulion does not know stays, after its own keys.)
    if (const auto parts = split(previous)) {
        for (const QString &line : parts->first) {
            if (!knownKeys().contains(keyOf(line)))
                out += line + u'\n';
        }
    }
    out += u"---\n"_s + c.text;
    if (!c.text.isEmpty() && !c.text.endsWith(u'\n'))
        out += u'\n';
    return out;
}

QString newCommentId(const QDateTime &when, const QString &author, quint32 random)
{
    QString tail(4, u'a');
    for (qsizetype i = 3; i >= 0; --i) {
        tail[i] = QChar(u'a' + int(random % 26));
        random /= 26;
    }
    return when.toString(u"yyyyMMdd-HHmmss"_s) + u'-' + authorSlug(author) + u'-' + tail;
}

VaultPath commentFile(const QString &id)
{
    return commentsFolder() + u'/' + id + u".md"_s;
}

QList<Thread> threadsOf(QList<Comment> comments)
{
    std::ranges::stable_sort(comments, std::less<>(), &Comment::created);
    QHash<QString, QString> rootOf; // comment id -> its thread's first comment
    QList<Thread> threads;
    QHash<QString, qsizetype> threadAt;
    for (const Comment &c : std::as_const(comments)) {
        const QString root = c.replyTo.isEmpty() ? QString() : rootOf.value(c.replyTo);
        if (root.isEmpty()) {
            rootOf.insert(c.id, c.id);
            threadAt.insert(c.id, threads.size());
            threads.append(Thread{c, {}});
            continue;
        }
        rootOf.insert(c.id, root);
        threads[threadAt.value(root)].replies.append(c);
    }
    return threads;
}

CommentStore::CommentStore(Vault *vault) : m_vault(vault) { }

std::optional<Comment> CommentStore::read(const QString &id, QString *file) const
{
    bool ok = false;
    const QString text = m_vault->readText(commentFile(id), &ok);
    if (!ok)
        return std::nullopt;
    if (file)
        *file = text;
    return parseComment(id, text);
}

QList<Comment> CommentStore::all() const
{
    QList<Comment> out;
    const QDir folder(m_vault->rootPath() + u'/' + commentsFolder());
    for (const QString &name : folder.entryList({u"*.md"_s}, QDir::Files, QDir::Name)) {
        if (const std::optional<Comment> c = read(name.chopped(3)))
            out.append(*c);
    }
    return out;
}

QList<Thread> CommentStore::threads(const VaultPath &note) const
{
    QList<Comment> mine;
    for (const Comment &c : all()) {
        if (c.note == note)
            mine.append(c);
    }
    return threadsOf(mine);
}

int CommentStore::count(const VaultPath &note) const
{
    return int(std::ranges::count(all(), note, &Comment::note));
}

int CommentStore::openThreads(const VaultPath &note) const
{
    const QList<Thread> list = threads(note);
    return int(std::ranges::count_if(list, [](const Thread &t) { return !t.first.resolved; }));
}

bool CommentStore::write(const Comment &comment, const QString &previous)
{
    return m_vault->writeText(commentFile(comment.id), serializeComment(comment, previous));
}

std::optional<Comment> CommentStore::add(const VaultPath &note, const QString &block, const QString &author,
                                         const QString &text, const QString &replyTo, const QDateTime &now)
{
    const QString said = text.trimmed();
    if (said.isEmpty() || note.isEmpty())
        return std::nullopt;
    Comment c{{}, note, block, author.trimmed(), now, replyTo, false, said + u'\n'};
    // (A new name: never over another comment, even of the same second and author.)
    do
        c.id = newCommentId(now, author, QRandomGenerator::global()->generate());
    while (m_vault->exists(commentFile(c.id)));
    if (!write(c, {}))
        return std::nullopt;
    return c;
}

bool CommentStore::setResolved(const QString &id, bool resolved)
{
    QString file;
    std::optional<Comment> c = read(id, &file);
    if (!c)
        return false;
    if (c->resolved == resolved)
        return true;
    c->resolved = resolved;
    return write(*c, file);
}

bool CommentStore::remove(const QString &id)
{
    return m_vault->exists(commentFile(id)) && m_vault->remove(commentFile(id));
}

int CommentStore::followRename(const VaultPath &from, const VaultPath &to)
{
    int moved = 0;
    for (const Comment &c : all()) {
        if (c.note != from)
            continue;
        QString file;
        std::optional<Comment> current = read(c.id, &file);
        if (!current)
            continue;
        current->note = to;
        moved += write(*current, file) ? 1 : 0;
    }
    return moved;
}

} // namespace brulion::comments
