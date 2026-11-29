// A shared notebook's comments (docs/SYNTAX.md "Comments"): comment list, comment add — over core
// comments::CommentStore, one file each under .brulion/comments; add takes the device's write lock
// and keeps --dry-run (nothing written then).
#include "commands_p.h"

#include "comments/comments.h"
#include "vault/vault.h"

using namespace Qt::StringLiterals;

namespace brulion::cli {

namespace {

QJsonObject commentJson(const comments::Comment &c)
{
    QJsonObject o{{u"id"_s, c.id},
                  {u"page"_s, c.note},
                  {u"author"_s, c.author},
                  {u"created"_s, c.created.toString(u"yyyy-MM-ddTHH:mm:ss"_s)},
                  {u"text"_s, c.text.trimmed()},
                  {u"resolved"_s, c.resolved}};
    if (!c.block.isEmpty())
        o.insert(u"block"_s, c.block);
    if (!c.replyTo.isEmpty())
        o.insert(u"replyTo"_s, c.replyTo);
    return o;
}

/// "Ania (2026-11-29 10:12): Czy parter zostaje?" — an answer indented.
QString commentLine(const comments::Comment &c, bool answer)
{
    return QString(answer ? u"    "_s : QString()) + c.author + u" ("_s + c.created.toString(u"yyyy-MM-dd HH:mm"_s)
           + u"): "_s + c.text.trimmed().replace(u'\n', u' ');
}

Result commentList(Call &call)
{
    const auto page = call.page(call.str(u"page"_s), true);
    if (!page)
        return call.failed();
    comments::CommentStore store(call.vault());
    QJsonArray threads;
    QString text;
    for (const comments::Thread &t : store.threads(page->path)) {
        QJsonArray replies;
        text += commentLine(t.first, false) + (t.first.resolved ? u" ✔"_s : QString()) + u'\n';
        for (const comments::Comment &r : t.replies) {
            replies.append(commentJson(r));
            text += commentLine(r, true) + u'\n';
        }
        QJsonObject o = commentJson(t.first);
        o.insert(u"replies"_s, replies);
        threads.append(o);
    }
    if (threads.isEmpty())
        text = tr("No comments on %1").arg(page->path) + u'\n';
    return call.ok(QJsonObject{{u"page"_s, page->path}, {u"threads"_s, threads}}, text);
}

Result commentAdd(Call &call)
{
    const auto page = call.page(call.str(u"page"_s), true);
    if (!page)
        return call.failed();
    const QString said = call.text(u"text"_s).trimmed();
    const QString author = call.str(u"author"_s).trimmed();
    if (said.isEmpty())
        return call.fail(ExitUsage, u"empty_text"_s, tr("Write the comment's text."));
    if (author.isEmpty())
        return call.fail(ExitUsage, u"no_author"_s, tr("Name the comment's author with --author."));
    comments::Comment c{{},    page->path,  call.str(u"block"_s), author, call.ctx.now(), call.str(u"replyTo"_s),
                        false, said + u'\n'};
    if (call.dryRun())
        return call.ok(QJsonObject{{u"comment"_s, commentJson(c)}, {u"dryRun"_s, true}}, commentLine(c, false) + u'\n');
    if (!call.lock())
        return call.failed();
    comments::CommentStore store(call.vault());
    const std::optional<comments::Comment> made = store.add(c.note, c.block, c.author, said, c.replyTo, c.created);
    if (!made)
        return call.fail(ExitInternal, u"write_failed"_s, tr("The comment could not be written."));
    return call.ok(QJsonObject{{u"comment"_s, commentJson(*made)}}, commentLine(*made, false) + u'\n');
}

} // namespace

void addCommentCommands(QList<Command> &out)
{
    const Arg page = positional(u"page"_s, ArgType::Ref, QT_TRANSLATE_NOOP("brulion::cli", "The page"));
    Command c;
    c.id = u"comment.list"_s;
    c.summary = cliText(QT_TRANSLATE_NOOP("brulion::cli", "A page's comments in a shared notebook, as threads"));
    c.help = cliText(QT_TRANSLATE_NOOP("brulion::cli",
                                       "Each comment is a file of its own under .brulion/comments (docs/SYNTAX.md "
                                       "\"Comments\"): who wrote it, when, its text; answers under their thread."));
    c.args = {page};
    c.run = commentList;
    out.append(c);
    c = Command();
    c.id = u"comment.add"_s;
    c.summary = cliText(QT_TRANSLATE_NOOP("brulion::cli", "Comment on a page (or answer a comment)"));
    c.args = {
            page,
            stdinable(positional(u"text"_s, ArgType::Text, QT_TRANSLATE_NOOP("brulion::cli", "The comment's text"),
                                 true, true)),
            option(u"author"_s, ArgType::String, QT_TRANSLATE_NOOP("brulion::cli", "Who writes it"), true),
            option(u"block"_s, ArgType::String,
                   QT_TRANSLATE_NOOP("brulion::cli", "The id of the block commented on (without ^)")),
            option(u"replyTo"_s, ArgType::String, QT_TRANSLATE_NOOP("brulion::cli", "The id of the comment answered"))};
    c.run = commentAdd;
    c.writes = true;
    out.append(c);
}

} // namespace brulion::cli
