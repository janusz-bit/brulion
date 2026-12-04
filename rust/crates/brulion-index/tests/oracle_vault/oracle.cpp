// The C++ VaultIndex, runQuery / QueryCache and planRelocation for the Rust port's differential
// test of the whole index (tests/oracle_vault/generate.py, tests/qt_oracle_vault.rs). Build with
// tests/oracle_vault/build.sh (inside `nix develop`, against a build folder holding
// brulion_core_index). Run with TZ=UTC. Each stdin line is the hex of one session's script
// (records joined by U+001E, fields by U+001F; see generate.py); each output line the SHA-256
// (hex) of every dump of the session, comma-separated. ORACLE_DUMP=<folder> also writes the dumps
// there (NNNN-K.txt). Offsets in the dumps are UTF-8 byte offsets.
#include "index/query.h"
#include "index/querycache.h"
#include "index/vaultindex_p.h"
#include "markdown/inline.h"

#include <QCoreApplication>
#include <QCryptographicHash>
#include <QDir>
#include <QFile>
#include <QStringList>

#include <clocale>
#include <cstdio>
#include <iostream>
#include <map>
#include <memory>
#include <string>

using namespace brulion;
using namespace Qt::StringLiterals;

namespace {

const QChar F(0x1f);
const QChar R(0x1e);

QString n(qint64 v)
{
    return QString::number(v);
}
QString b(bool v)
{
    return v ? u"1"_s : u"0"_s;
}

/// UTF-8 offset of the UTF-16 offset `off` in `text`.
qint64 u8(const QString &text, qint64 off)
{
    off = std::clamp<qint64>(off, 0, text.size());
    return QStringView(text).first(off).toUtf8().size();
}

QString date(const QDate &d)
{
    return d.isValid() ? d.toString(u"yyyy-MM-dd"_s) : u"-"_s;
}
QString date(const std::optional<QDate> &d)
{
    return d ? date(*d) : u"-"_s;
}
QString spec(const DateSpec &s)
{
    return date(s.date) + (s.time ? u"T"_s + s.time->toString(u"HH:mm:ss"_s) : QString());
}
QString spec(const std::optional<DateSpec> &s)
{
    return s ? spec(*s) : u"-"_s;
}

QString statusName(TaskStatus s)
{
    switch (s) {
    case TaskStatus::Todo: return u"todo"_s;
    case TaskStatus::Doing: return u"doing"_s;
    case TaskStatus::Done: return u"done"_s;
    case TaskStatus::Cancelled: return u"cancelled"_s;
    case TaskStatus::Deferred: return u"deferred"_s;
    }
    return {};
}

QString taskText(const Task &t)
{
    return QStringList{statusName(t.status),
                       t.marker,
                       t.text,
                       n(t.line),
                       spec(t.due),
                       spec(t.scheduled),
                       spec(t.start),
                       date(t.created),
                       date(t.doneDate),
                       date(t.cancelledDate),
                       t.recurrence,
                       n(int(t.priority)),
                       t.id,
                       t.dependsOn.join(u','),
                       n(t.clockedSeconds),
                       t.clockStart.isValid() ? t.clockStart.toString(u"yyyy-MM-ddTHH:mm:ss"_s) : u"-"_s}
            .join(u'|');
}

QString reminderText(const Reminder &r)
{
    return QStringList{spec(r.at), b(r.alarm), r.recurrence, r.text, n(r.line)}.join(u'|');
}

QString linkText(const Link &l, const QString &content)
{
    return QStringList{n(int(l.kind)), l.target, l.display,           l.heading,
                       l.blockId,      n(l.line), n(u8(content, l.from)), n(u8(content, l.to))}
            .join(u'|');
}

QString paths(const QList<VaultPath> &l)
{
    return l.join(u',');
}

struct Probes {
    QStringList queries, targets, froms, prefixes, searches, folders, ids, valuePrefixes;
    QList<QList<FileMove>> moves;
};

struct Session {
    Probes probes;
    std::unique_ptr<VaultIndex> index;
    /// One cache per query and week start, kept across the dumps.
    std::map<std::pair<int, int>, std::unique_ptr<QueryCache>> caches;
    QList<std::optional<Query>> parsed;
    int notified = 0; ///< changed() signals so far
};

QString queryResultText(const QueryResult &r)
{
    QStringList out;
    out.append(u"total "_s + n(r.total) + u" type "_s + n(int(r.type)));
    for (const QueryItem &i : r.items) {
        out.append(u"item "_s + i.path + u'|' + n(i.blockIndex) + u'|' + (i.task ? taskText(*i.task) : u"-"_s) + u'|'
                   + (i.reminder ? reminderText(*i.reminder) : u"-"_s));
    }
    for (const QueryGroup &g : r.groups) {
        QStringList items;
        for (const QueryItem &i : g.items)
            items.append(i.path + u':' + n(i.blockIndex));
        out.append(u"group "_s + g.key + u'|' + g.label + u'|' + g.value + u'|' + items.join(u','));
    }
    return out.join(u'\n');
}

QString dump(Session &s)
{
    VaultIndex &index = *s.index;
    const Probes &p = s.probes;
    QStringList out;
    out.append(u"notified "_s + n(s.notified));
    out.append(u"version "_s + n(index.version()) + u" notes "_s + n(index.noteCount()) + u" journals "_s
               + n(index.journalCount()));
    const QList<VaultPath> all = index.paths();
    for (const VaultPath &path : all)
        out.append(u"path "_s + path);
    for (const VaultPath &a : index.attachments())
        out.append(u"attachment "_s + a);
    for (const VaultPath &q : index.notesWithQueries())
        out.append(u"querynote "_s + q);
    for (const JournalRef &j : index.journals())
        out.append(u"journal "_s + date(j.date) + u' ' + j.path);
    for (const TagCount &t : index.tags())
        out.append(u"tag "_s + t.tag + u'|' + n(t.count) + u'|' + t.display + u'|' + paths(t.paths));
    for (const TaskRef &t : index.tasks())
        out.append(u"task "_s + t.path + u'|' + n(t.blockIndex) + u'|' + taskText(t.task));
    for (const ReminderRef &r : index.reminders())
        out.append(u"rem "_s + r.path + u'|' + n(r.blockIndex) + u'|' + reminderText(r.reminder) + u'|'
                   + (r.task ? r.task->text : u"-"_s));
    for (const MissingPage &m : index.missingPages())
        out.append(u"missing "_s + m.name + u'|' + paths(m.sources));
    for (const TaskRef &t : index.runningClocks())
        out.append(u"running "_s + t.path + u'|' + n(t.blockIndex));
    // Per note, per attachment, and a missing page per probe target.
    QStringList subjects = all;
    subjects += index.attachments();
    for (const QString &t : p.targets) {
        const QString page = t.trimmed() + u".md"_s;
        if (!subjects.contains(page))
            subjects.append(page);
    }
    for (const VaultPath &path : std::as_const(subjects)) {
        const QString content = index.content(path);
        const QString h = u"@"_s + path + u' ';
        for (const ResolvedLink &l : index.outgoingLinks(path))
            out.append(h + u"out "_s + linkText(l.link, content) + u'>' + l.target);
        for (const Backlink &bl : index.backlinks(path))
            out.append(h + u"back "_s + bl.path + u'|' + n(bl.blockIndex) + u'|'
                       + linkText(bl.link, index.content(bl.path)));
        out.append(h + u"linksto "_s + paths(index.linksTo(path)));
        for (const UnlinkedRef &u : index.unlinkedReferences(path))
            out.append(h + u"unlinked "_s + u.path + u'|' + n(u.line) + u'|' + u.excerpt);
        out.append(h + u"tagsnaming "_s + index.tagsNaming(path).join(u','));
        for (const TagReference &t : index.tagReferences(path))
            out.append(h + u"tagref "_s + t.path + u'|' + n(t.blockIndex) + u'|' + t.tag);
        out.append(h + u"tagsto "_s + paths(index.tagsTo(path)));
        out.append(h + u"linktarget "_s + index.linkTarget(path).value_or(u"-"_s));
        for (const QString &from : p.froms)
            out.append(h + u"linktarget@"_s + from + u' ' + index.linkTarget(path, from).value_or(u"-"_s));
        out.append(h + u"tagtarget "_s + index.tagTarget(path).value_or(u"-"_s));
        if (const ParsedNote *note = index.note(path)) {
            for (qsizetype i = 0; i < note->blocks.size(); ++i) {
                if (!note->blocks[i].task)
                    continue;
                const TaskDependencies d = index.taskDependencies(path, int(i));
                QStringList deps;
                for (const TaskDependency &dep : d.dependsOn) {
                    QStringList tasks;
                    for (const TaskRef &t : dep.tasks)
                        tasks.append(t.path + u':' + n(t.blockIndex));
                    deps.append(dep.id + u'=' + tasks.join(u';') + u'/' + b(dep.open));
                }
                QStringList dependents;
                for (const TaskRef &t : d.dependents)
                    dependents.append(t.path + u':' + n(t.blockIndex));
                out.append(h + u"deps "_s + n(i) + u'|' + deps.join(u',') + u'|' + dependents.join(u',') + u'|'
                           + b(d.blocked) + b(d.missing) + b(d.cycle) + b(index.isTaskBlocked(path, int(i)))
                           + b(index.isTaskBlocking(path, int(i))));
            }
            for (auto it = note->blockIds.cbegin(); it != note->blockIds.cend(); ++it) {
                const auto ref = index.blockById(it.key());
                out.append(h + u"blockid "_s + it.key() + u' '
                           + (ref ? ref->path + u':' + n(ref->blockIndex) : u"-"_s));
            }
        }
    }
    // Resolution probes.
    QStringList froms = p.froms;
    froms.prepend(QString());
    for (const QString &t : p.targets) {
        for (const QString &from : std::as_const(froms)) {
            out.append(u"resolve "_s + t + u'@' + from + u' ' + index.resolveLink(t, from).value_or(u"-"_s));
            for (int part = 1; part <= 4; ++part) {
                const auto lp = index.resolveLinkPart(t, part, from);
                out.append(u"part "_s + t + u'@' + from + u'#' + n(part) + u' '
                           + (lp ? n(int(lp->kind)) + u'|' + lp->path + u'|' + lp->prefix : u"-"_s));
            }
        }
        out.append(u"resolvetag "_s + t + u' ' + index.resolveTag(t).value_or(u"-"_s));
    }
    for (const QString &f : p.folders)
        out.append(u"folder "_s + f + u' ' + index.noteFolder(f).value_or(u"-"_s));
    for (const QString &id : p.ids) {
        const auto ref = index.blockById(id);
        out.append(u"blockid "_s + id + u' ' + (ref ? ref->path + u':' + n(ref->blockIndex) : u"-"_s));
        out.append(u"taskid "_s + id + u' ' + b(index.hasTaskId(id)) + u' ' + n(index.tasksWithId(id).size()));
    }
    for (const QString &prefix : p.prefixes) {
        for (const PageSuggestion &s : index.suggestPages(prefix, 10))
            out.append(u"suggest "_s + prefix + u' ' + s.path + u'|' + s.title + u'|' + s.alias);
        for (const TagSuggestion &s : index.suggestTags(prefix, 10))
            out.append(u"suggesttag "_s + prefix + u' ' + s.tag + u'|' + n(s.count) + u'|' + b(s.page) + u'|'
                       + s.path);
        for (const BlockRef &r : index.suggestBlocks(prefix, 10))
            out.append(u"suggestblock "_s + prefix + u' ' + r.path + u':' + n(r.blockIndex));
    }
    index.flushSearch();
    for (const QString &q : p.searches) {
        for (const SearchHit &hit : index.search(q, 20)) {
            char score[64];
            std::snprintf(score, sizeof score, "%.17g", hit.score);
            out.append(u"search "_s + q + u' ' + hit.path + u'|' + hit.title + u'|' + QString::fromLatin1(score)
                       + u'|' + n(hit.line) + u'|' + hit.excerpt + u'|' + n(hit.literal));
        }
    }
    const QList<PropertyKeyInfo> keys = index.propertyKeys();
    for (const PropertyKeyInfo &k : keys) {
        out.append(u"propkey "_s + k.key + u'|' + n(k.count) + u'|' + k.type);
        for (const QString &prefix : p.valuePrefixes) {
            for (const PropertyValueCount &v : index.propertyValues(k.key, prefix, 10))
                out.append(u"propvalue "_s + k.key + u'@' + prefix + u' ' + v.value + u'|' + n(v.count));
        }
    }
    for (int g = 0; g < 2; ++g) {
        const GraphData graph = index.graph(g == 1, g == 1);
        for (const GraphNode &node : graph.nodes)
            out.append(u"node"_s + n(g) + u' ' + node.id + u'|' + node.title + u'|' + n(node.degree) + u'|'
                       + b(node.isTag) + b(node.isMissing));
        for (const GraphEdge &e : graph.edges)
            out.append(u"edge"_s + n(g) + u' ' + e.source + u'>' + e.target);
    }
    for (int v = std::max(0, index.version() - 24); v <= index.version(); ++v) {
        const IndexChanges c = index.changesSince(v);
        out.append(u"changes "_s + n(v) + u' ' + b(c.complete) + b(c.names) + u' ' + paths(c.notes));
    }
    for (const QString &line : index_detail::IndexAccess::describeState(index))
        out.append(u"state "_s + line);
    // Queries, through runQuery() and a QueryCache kept across the dumps.
    QueryOptions options;
    options.currentPath = p.froms.value(0);
    options.now = QTime(12, 0);
    const QDate today(2026, 10, 14);
    for (qsizetype q = 0; q < s.parsed.size(); ++q) {
        if (!s.parsed[q])
            continue;
        for (int w = 0; w < 2; ++w) {
            const Qt::DayOfWeek start = w == 0 ? Qt::Monday : Qt::Sunday;
            out.append(u"query "_s + n(q) + u'/' + n(w) + u'\n'
                       + queryResultText(runQuery(*s.parsed[q], index, today, start, options)));
            auto &cache = s.caches[{int(q), w}];
            if (!cache)
                cache = std::make_unique<QueryCache>();
            out.append(u"cache "_s + n(q) + u'/' + n(w) + u'\n'
                       + queryResultText(cache->run(*s.parsed[q], index, today, start, options)));
        }
    }
    // Relocations.
    for (qsizetype m = 0; m < p.moves.size(); ++m) {
        const RelocationPlan plan = index.planRelocation(p.moves[m]);
        QStringList moves;
        for (const FileMove &mv : plan.moves())
            moves.append(mv.from + u'>' + mv.to);
        out.append(u"plan "_s + n(m) + u' ' + moves.join(u',') + u' ' + n(plan.links()) + u'|' + n(plan.tags()) + u'|'
                   + n(plan.queries()));
        for (const RelocationPlan::File &f : plan.files())
            out.append(u"planfile "_s + n(m) + u' ' + f.path + u'|' + f.newPath + u'|' + n(f.links) + u'|'
                       + n(f.tags) + u'|' + n(f.queries) + u'|' + n(f.queryTags) + u'\n' + f.after);
    }
    return out.join(u'\n') + u'\n';
}

QStringList runSession(const QString &script, int number)
{
    Session s;
    s.index = std::make_unique<VaultIndex>();
    QObject::connect(s.index.get(), &VaultIndex::changed, [&s] { ++s.notified; });
    QStringList hashes;
    quint64 base = 0;
    const QByteArray dir = qgetenv("ORACLE_DUMP");
    for (const QString &record : script.split(R)) {
        if (record.isEmpty())
            continue;
        const QStringList f = record.split(F);
        const QString &op = f[0];
        Probes &p = s.probes;
        if (op == u"QY") {
            p.queries.append(f[1]);
            const auto q = parseQuery(f[1]);
            s.parsed.append(std::holds_alternative<Query>(q) ? std::optional<Query>(std::get<Query>(q))
                                                             : std::nullopt);
        } else if (op == u"TG") {
            p.targets.append(f[1]);
        } else if (op == u"FR") {
            p.froms.append(f[1]);
        } else if (op == u"PF") {
            p.prefixes.append(f[1]);
        } else if (op == u"SR") {
            p.searches.append(f[1]);
        } else if (op == u"FO") {
            p.folders.append(f[1]);
        } else if (op == u"ID") {
            p.ids.append(f[1]);
        } else if (op == u"PV") {
            p.valuePrefixes.append(f[1]);
        } else if (op == u"MV") {
            QList<FileMove> moves;
            for (qsizetype i = 1; i + 1 < f.size(); i += 2)
                moves.append({f[i], f[i + 1]});
            p.moves.append(moves);
        } else if (op == u"CF") {
            VaultConfig c = s.index->config();
            c.journalsFolder = f[1];
            s.index->setConfig(c);
        } else if (op == u"CT") {
            VaultConfig c = s.index->config();
            c.defaultReminderTime = QTime::fromString(f[1], u"HH:mm"_s);
            s.index->setConfig(c);
        } else if (op == u"PX") {
            // Prepared with another journals folder: parsed again on the merge.
            VaultConfig other = s.index->config();
            other.journalsFolder = f[3];
            s.index->updatePrepared(VaultIndex::prepare(f[1], f[2], other));
        } else if (op == u"UP") {
            s.index->update(f[1], f[2]);
        } else if (op == u"RM") {
            s.index->remove(f[1]);
        } else if (op == u"RN") {
            s.index->rename(f[1], f[2], f[3]);
        } else if (op == u"BB") {
            s.index->beginBatch(f[1] == u"1" ? VaultIndex::Links::AtEnd : VaultIndex::Links::Now);
        } else if (op == u"EB") {
            s.index->endBatch(f[1] == u"1" ? VaultIndex::Links::AtEnd : VaultIndex::Links::Now);
        } else if (op == u"RS") {
            base = s.index->reserveSequence(f[1].toLongLong());
        } else if (op == u"PR") {
            PreparedNote prepared = VaultIndex::prepare(f[1], f[2], s.index->config());
            const std::optional<quint64> seq =
                    f[3] == u"-" ? std::nullopt : std::optional<quint64>(base + f[3].toULongLong());
            s.index->updatePrepared(std::move(prepared), seq);
        } else if (op == u"DU") {
            const QByteArray text = dump(s).toUtf8();
            hashes.append(QString::fromLatin1(QCryptographicHash::hash(text, QCryptographicHash::Sha256).toHex()));
            if (!dir.isEmpty()) {
                QFile file(QDir(QString::fromUtf8(dir))
                                   .filePath(u"%1-%2.txt"_s.arg(number, 4, 10, QChar(u'0')).arg(hashes.size())));
                if (file.open(QIODevice::WriteOnly))
                    file.write(text);
            }
        }
        // The event loop's turn after each operation: the coalesced changed() comes here.
        QCoreApplication::processEvents();
    }
    return hashes;
}

} // namespace

int main(int argc, char **argv)
{
    QCoreApplication app(argc, argv);
    std::setlocale(LC_ALL, "C"); // %.17g with a '.', whatever the environment
    std::string line;
    int number = 0;
    while (std::getline(std::cin, line)) {
        const QString script = QString::fromUtf8(QByteArray::fromHex(QByteArray::fromStdString(line)));
        const QStringList hashes = runSession(script, number++);
        std::cout << hashes.join(u',').toStdString() << '\n';
        std::cout.flush();
    }
    return 0;
}
