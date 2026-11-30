#include "planningactions.h"
#include "dates/languages.h"

#include "dates/format.h"
#include "dates/local.h"
#include "editorhost.h"
#include "index/vaultindex.h"
#include "markdown/blockdocument.h"
#include "markdown/edit.h"
#include "markdown/inline.h"
#include "markdown/logbook.h"
#include "markdown/parse.h"
#include "markdown/taskdeps.h"
#include "markdown/tokenedit.h"
#include "markdown/tokens.h"
#include "notebook/links.h"
#include "notebook/tasktools.h"
#include "planningutil.h"
#include "reminders/snooze.h"
#include "taskhelpers.h"

#include <QClipboard>
#include <QGuiApplication>
#include <QUrl>

#include <cstdlib>
#include <utility>

namespace brulion::planning {

using namespace Qt::StringLiterals;

PlanningActions::PlanningActions(QObject *parent) : QObject(parent) { }

PlanningActions::~PlanningActions() = default;

void PlanningActions::setHost(EditorHost *host)
{
    if (m_host == host)
        return;
    m_host = host;
    m_undo = {};
    Q_EMIT hostChanged();
    Q_EMIT undoChanged();
}

VaultIndex *PlanningActions::vaultIndex() const
{
    return m_index.data();
}

void PlanningActions::setVaultIndex(VaultIndex *index)
{
    if (m_index == index)
        return;
    m_index = index;
    Q_EMIT vaultIndexChanged();
}

QObject *PlanningActions::vaultIndexObject() const
{
    return m_index.data();
}

void PlanningActions::setVaultIndexObject(QObject *index)
{
    setVaultIndex(qobject_cast<VaultIndex *>(index));
}

void PlanningActions::setToday(const QString &today)
{
    if (m_today == today)
        return;
    m_today = today;
    Q_EMIT todayChanged();
}

void PlanningActions::setNow(const QString &now)
{
    if (m_now == now)
        return;
    m_now = now;
    Q_EMIT nowChanged();
}

void PlanningActions::setWeekStart(int weekStart)
{
    if (m_weekStart == weekStart)
        return;
    m_weekStart = weekStart;
    Q_EMIT weekStartChanged();
}

void PlanningActions::setLocale(const QString &locale)
{
    if (m_locale == locale)
        return;
    m_locale = locale;
    Q_EMIT localeChanged();
}

bool PlanningActions::canUndo() const
{
    return m_host && !m_undo.path.isEmpty();
}

QDate PlanningActions::currentDay() const
{
    const QDate d = parseIsoDate(m_today);
    return d.isValid() ? d : currentTime().date();
}

QDateTime PlanningActions::currentTime() const
{
    const QDateTime t = QDateTime::fromString(m_now, u"yyyy-MM-dd HH:mm"_s);
    return t.isValid() ? t : QDateTime::currentDateTime();
}

VaultConfig PlanningActions::config() const
{
    return m_index ? m_index->config() : VaultConfig();
}

int PlanningActions::locateTask(const QString &path, const QString &content, int line, const QString &text) const
{
    const ParsedNote note = markdown::parseNote(path, content, config());
    int best = -1; // the nearest task with that text
    for (const Task &t : note.tasks) {
        const bool sameText = text.isEmpty() || plainText(t.text) == text;
        if (sameText && t.line == line)
            return line;
        if (sameText && !text.isEmpty() && (best < 0 || std::abs(t.line - line) < std::abs(best - line)))
            best = t.line;
    }
    return best;
}

bool PlanningActions::fail(const QString &message)
{
    Q_EMIT failed(message);
    return false;
}

bool PlanningActions::writeChange(const QString &path, const QString &before, const QString &after)
{
    if (!m_host->write(path, after))
        return fail(tr("The change could not be saved."));
    m_undo = {path, before, after};
    Q_EMIT undoChanged();
    return true;
}

bool PlanningActions::toggleTask(const QString &path, int line, const QString &text)
{
    if (!m_host)
        return false;
    bool ok = false;
    const QString content = m_host->read(path, &ok);
    if (!ok)
        return fail(tr("The page could not be read."));
    const int at = locateTask(path, content, line, text);
    if (at < 0)
        return fail(tr("The task was changed in the meantime."));
    const QString after = markdown::toggleTaskLogged(content, at, statusLog());
    if (after == content || !writeChange(path, content, after))
        return false;
    // Report the new status of the toggled task. Completing a recurring task inserts its next
    // instance on `at`, the completed one moves one line down.
    const ParsedNote note = markdown::parseNote(path, after, config());
    std::optional<TaskStatus> status;
    for (const Task &t : note.tasks) {
        if (t.line == at || (t.line == at + 1 && status && !isClosed(*status) && isClosed(t.status)))
            status = t.status;
    }
    Q_EMIT taskChanged(path, at, status ? statusName(*status) : QString());
    return true;
}

bool PlanningActions::setTaskStatus(const QString &path, int line, const QString &status, const QString &text)
{
    // "" = no status: the task marker goes (the status menus' "No status").
    const auto s = statusFromName(status);
    if (!m_host || (!s && !status.isEmpty()))
        return false;
    bool ok = false;
    const QString content = m_host->read(path, &ok);
    if (!ok)
        return fail(tr("The page could not be read."));
    const int at = locateTask(path, content, line, text);
    if (at < 0)
        return fail(tr("The task was changed in the meantime."));
    const markdown::StatusLogOptions log = statusLog();
    QString after = s ? markdown::setTaskStatusLogged(content, at, *s, log) : markdown::removeTaskMarker(content, at);
    if (after == content)
        return false;
    if (log.history && s == TaskStatus::Doing) {
        // The status history started its clock: one clock at a time.
        stopTaskClocksElsewhere(*m_host, log.now, path);
        after = stopTaskClocksIn(after, log.now, markdown::taskBlockLine(after, at));
    }
    if (!writeChange(path, content, after))
        return false;
    Q_EMIT taskChanged(path, at, status);
    return true;
}

markdown::StatusLogOptions PlanningActions::statusLog() const
{
    markdown::StatusLogOptions log;
    log.history = m_host && m_host->taskStatusHistory();
    // The ✅ date is today's (`today` may be set without `now`).
    const QDateTime t = currentTime();
    log.now =
            m_now.isEmpty() ? QDateTime(currentDay(), QTime(t.time().hour(), t.time().minute(), t.time().second())) : t;
    return log;
}

bool PlanningActions::toggleClock(const QString &path, int line, const QString &text)
{
    if (!m_host)
        return false;
    bool ok = false;
    const QString content = m_host->read(path, &ok);
    if (!ok)
        return fail(tr("The page could not be read."));
    const int found = locateTask(path, content, line, text);
    const int at = found < 0 ? -1 : markdown::taskBlockLine(content, found);
    if (at < 0)
        return fail(tr("The task was changed in the meantime."));
    const QDateTime now = statusLog().now;
    const bool running = markdown::taskLogbook(content, at).running() != nullptr;
    if (!running)
        stopTaskClocksElsewhere(*m_host, now, path); // one clock at a time
    const QString after = running ? markdown::stopTaskClock(content, at, now)
                                  : markdown::startTaskClock(stopTaskClocksIn(content, now, at), at, now);
    if (after == content || !writeChange(path, content, after))
        return false;
    Q_EMIT clockToggled(path, at, !running);
    return true;
}

QVariantList PlanningActions::dependencyCandidates(const QString &path, int line, const QString &text) const
{
    return m_index ? notebook::dependencyCandidates(*m_index, text, path, line) : QVariantList();
}

bool PlanningActions::addDependency(const QString &path, int line, const QString &text, const QString &onPath,
                                    int onLine)
{
    if (!m_host)
        return false;
    bool ok = false;
    const QString content = m_host->read(path, &ok);
    if (!ok)
        return fail(tr("The page could not be read."));
    const int at = locateTask(path, content, line, text);
    if (at < 0)
        return fail(tr("The task was changed in the meantime."));
    // The task waited for: its 🆔, else a new one written to it first.
    const QString other = onPath == path ? content : m_host->read(onPath, &ok);
    if (!ok)
        return false;
    const ParsedNote note = markdown::parseNote(onPath, other, config());
    const int b = markdown::blockAtLine(note, onLine);
    if (b < 0 || !note.blocks[b].task
        || (onPath == path && markdown::taskBlockLine(content, at) == note.blocks[b].line))
        return false;
    QString id = note.blocks[b].task->id;
    QString before = content;
    if (id.isEmpty()) {
        id = markdown::generateTaskId(
                [&](const QString &c) { return (m_index && m_index->hasTaskId(c)) || other.contains(c); });
        const QString withId = markdown::setTaskId(other, onLine, id);
        if (onPath == path)
            before = withId;
        else if (m_host->writeIfUnchanged(onPath, withId, other) != EditorHost::WriteResult::Written)
            return fail(tr("The change could not be saved."));
    }
    const QString after = markdown::addTaskDependency(before, at, id);
    return after != content && writeChange(path, content, after);
}

bool PlanningActions::undo()
{
    if (!canUndo())
        return false;
    const UndoSnapshot change = std::exchange(m_undo, {});
    bool ok = false;
    const QString current = m_host->read(change.path, &ok);
    Q_EMIT undoChanged();
    if (!ok || current != change.after)
        return fail(tr("The page changed in the meantime; nothing was undone."));
    if (!m_host->write(change.path, change.before))
        return fail(tr("The change could not be saved."));
    return true;
}

bool PlanningActions::appendBlock(const QString &path, const QString &block)
{
    if (!m_host || path.isEmpty() || block.trimmed().isEmpty())
        return false;
    bool ok = false;
    const QString content = m_host->read(path, &ok);
    // A missing page is created; one the index knows is not replaced because it could not be read.
    if (!ok && m_index && m_index->contains(path))
        return fail(tr("The page could not be read."));
    const QString before = ok ? content : QString();
    const QString after = planning::appendBlock(before, block);
    return after != before && writeChange(path, before, after);
}

bool PlanningActions::editToken(const QString &path, int line, const QString &text, const QString &kind,
                                const QString &value, const QString &action, const QVariant &a, const QVariant &b)
{
    const auto ref = tokenRefOf(kind, value);
    if (!m_host || !ref)
        return false;
    bool ok = false;
    const QString content = m_host->read(path, &ok);
    if (!ok)
        return fail(tr("The page could not be read."));
    const int at = tokenBlockLine(path, content, line, text, *ref);
    if (at < 0)
        return fail(tr("The task was changed in the meantime."));
    const VaultConfig cfg = config();
    const markdown::TokenEditContext context{
            .today = currentDay(), .defaultReminderTime = cfg.defaultReminderTime, .config = cfg};
    const QString after = markdown::editBlockToken(content, at, *ref, action, a, b, context);
    return after != content && writeChange(path, content, after);
}

bool PlanningActions::setTaskDate(const QString &path, int line, const QString &text, const QString &field,
                                  const QString &spec)
{
    using markdown::TokenKind;
    static const QHash<QString, std::pair<TokenKind, QStringView>> fields{
            {u"due"_s, {TokenKind::Due, markdown::tokens::Due}},
            {u"scheduled"_s, {TokenKind::Scheduled, markdown::tokens::Scheduled}},
            {u"start"_s, {TokenKind::Start, markdown::tokens::Start}},
    };
    const auto it = fields.constFind(field);
    if (!m_host || it == fields.cend())
        return false;
    QString token;
    if (!spec.trimmed().isEmpty()) {
        const auto parsed = dates::parseDateSpec(spec.trimmed());
        if (!parsed)
            return false;
        token = it->second.toString() + u' ' + parsed->toString();
    }
    bool ok = false;
    const QString content = m_host->read(path, &ok);
    if (!ok)
        return fail(tr("The page could not be read."));
    const int at = locateTask(path, content, line, text);
    if (at < 0)
        return fail(tr("The task was changed in the meantime."));
    const QString after = markdown::setBlockToken(content, at, it->first, token);
    return after != content && writeChange(path, content, after);
}

namespace {

// `content` without the list item `range` and its line break (the one before it when it is the
// last line).
QString withoutItem(const QString &content, markdown::TextRange range)
{
    qsizetype from = range.from;
    qsizetype to = range.to;
    if (content.mid(to, 2) == u"\r\n")
        to += 2;
    else if (to < content.size())
        to += 1; // "\n" (or a lone "\r")
    else if (from > 0)
        from -= from >= 2 && content.mid(from - 2, 2) == u"\r\n" ? 2 : 1;
    return content.left(from) + content.mid(to);
}

} // namespace

bool PlanningActions::deleteTask(const QString &path, int line, const QString &text)
{
    if (!m_host)
        return false;
    bool ok = false;
    const QString content = m_host->read(path, &ok);
    if (!ok)
        return fail(tr("The page could not be read."));
    const int at = locateTask(path, content, line, text);
    const std::optional<markdown::TextRange> item = at < 0 ? std::nullopt : markdown::listItemRange(content, at);
    if (!item)
        return fail(tr("The task was changed in the meantime."));
    return writeChange(path, content, withoutItem(content, *item));
}

bool PlanningActions::addTaskReminder(const QString &path, int line, const QString &text, const QString &at,
                                      bool alarm)
{
    const auto spec = dates::parseDateSpec(at.trimmed());
    if (!m_host || !spec)
        return false;
    bool ok = false;
    const QString content = m_host->read(path, &ok);
    if (!ok)
        return fail(tr("The page could not be read."));
    const int found = locateTask(path, content, line, text);
    if (found < 0)
        return fail(tr("The task was changed in the meantime."));
    const QString after = markdown::setBlockToken(content, found, markdown::TokenKind::Reminder,
                                                  markdown::formatReminderToken(*spec, alarm), true);
    return after != content && writeChange(path, content, after);
}

int PlanningActions::tokenBlockLine(const QString &path, const QString &content, int line, const QString &text,
                                    const markdown::TokenRef &ref) const
{
    const markdown::BlockDocument doc(content);
    const auto hasToken = [&](int at) {
        const int i = doc.indexAtLine(at);
        return i >= 0 && markdown::findTokenRef(doc.at(i).body, ref).has_value();
    };
    // The task with that text nearest to the line — the line itself while it holds it: the index
    // may be a moment behind (a line added above, a sync), and the line may hold another task with
    // an equal token by now. A block that is no task (a reminder of a plain bullet): its line.
    const int task = text.isEmpty() ? -1 : locateTask(path, content, line, text);
    if (task >= 0 && hasToken(task))
        return task;
    return hasToken(line) ? line : -1;
}

std::optional<markdown::TokenRef> PlanningActions::tokenRefOf(const QString &kind, const QString &value) const
{
    using markdown::TokenKind;
    static const QHash<QString, TokenKind> kinds{
            {u"due"_s, TokenKind::Due},           {u"scheduled"_s, TokenKind::Scheduled},
            {u"start"_s, TokenKind::Start},       {u"created"_s, TokenKind::Created},
            {u"done"_s, TokenKind::Done},         {u"cancelled"_s, TokenKind::Cancelled},
            {u"reminder"_s, TokenKind::Reminder}, {u"recurrence"_s, TokenKind::Recurrence},
            {u"priority"_s, TokenKind::Priority},
    };
    const auto it = kinds.constFind(kind);
    if (it == kinds.cend() || value.isEmpty())
        return std::nullopt;
    // The models' reminders have the default time filled in.
    return markdown::TokenRef{.kind = *it, .value = value, .defaultTime = config().defaultReminderTime};
}

QVariantMap PlanningActions::tokenMenu(const QString &path, int line, const QString &text, const QString &kind,
                                       const QString &value) const
{
    const auto ref = tokenRefOf(kind, value);
    if (!m_host || !ref)
        return {};
    bool ok = false;
    const QString content = m_host->read(path, &ok);
    if (!ok)
        return {};
    const int at = tokenBlockLine(path, content, line, text, *ref);
    if (at < 0)
        return {}; // not written as a token (a Logseq SCHEDULED: line, a .+1w repeater) or gone
    const markdown::BlockDocument doc(content);
    const QString body = doc.at(doc.indexAtLine(at)).body;
    const auto range = markdown::findTokenRef(body, *ref);
    const auto token = range ? markdown::tokenAt(body, range->first, range->second) : std::nullopt;
    if (!token)
        return {};
    QString rule = markdown::blockRecurrence(body);
    auto [priority, logseq] = markdown::blockPriority(body);
    if (token->kind == markdown::TokenKind::Recurrence)
        rule = token->canonical;
    if (token->kind == markdown::TokenKind::Priority || token->kind == markdown::TokenKind::LogseqPriority) {
        priority = token->priority;
        logseq = token->kind == markdown::TokenKind::LogseqPriority;
    }
    return {{u"rule"_s, rule}, {u"priority"_s, markdown::priorityName(priority)}, {u"logseq"_s, logseq}};
}

bool PlanningActions::snoozeReminder(const QString &path, int line, const QString &text, const QString &value,
                                     const QString &at)
{
    const QDateTime when = QDateTime::fromString(at, u"yyyy-MM-dd HH:mm"_s);
    const auto ref = tokenRefOf(u"reminder"_s, value);
    if (!m_host || !when.isValid() || !ref)
        return false;
    bool ok = false;
    const QString content = m_host->read(path, &ok);
    if (!ok)
        return fail(tr("The page could not be read."));
    // The reminder found again (the line may have moved since the menu opened, or hold another
    // task's reminder by now), then the line of its block that holds it.
    const int block = tokenBlockLine(path, content, line, text, *ref);
    const markdown::BlockDocument doc(content);
    const int i = block < 0 ? -1 : doc.indexAtLine(block);
    const auto range = i < 0 ? std::nullopt : markdown::findTokenRef(doc.at(i).body, *ref);
    if (!range)
        return fail(tr("The reminder was changed in the meantime."));
    const int reminderLine = doc.at(i).line + int(QStringView(doc.at(i).body).left(range->first).count(u'\n'));
    const QString after = brulion::snoozeReminder(content, reminderLine, when);
    if (after == content)
        return fail(tr("The reminder was changed in the meantime."));
    return writeChange(path, content, after);
}

notebook::CopiedLink PlanningActions::copiedLink(const QString &url, const QString &fromPath) const
{
    return notebook::copiedLink(
            url, fromPath, config(),
            [this](const QString &target, const QString &from) {
                return m_host ? m_host->resolveLink(target, from) : QString();
            },
            [this](const VaultPath &p) { return m_host ? m_host->linkTarget(p, QString()) : QString(); },
            [this](const QString &target, int part, const QString &from) {
                return m_host ? linkPartFromMap(m_host->linkPart(target, part, from)) : std::nullopt;
            });
}

QString PlanningActions::linkText(const QString &url, const QString &fromPath) const
{
    return copiedLink(url, fromPath).text;
}

bool PlanningActions::linkMissing(const QString &url, const QString &fromPath) const
{
    if (url.startsWith(u"part:"_s))
        return linkPartTarget(url, fromPath) == u"new";
    return url.startsWith(u"page:"_s) && copiedLink(url, fromPath).path.isEmpty();
}

QString PlanningActions::linkPartTarget(const QString &url, const QString &fromPath) const
{
    const auto part = markdown::parseLinkPartUrl(url);
    if (!part || !m_host)
        return {};
    return m_host->linkPart(part->target, part->part, fromPath).value(u"kind"_s).toString();
}

bool PlanningActions::copyText(const QString &text) const
{
    QClipboard *clipboard = qGuiApp ? QGuiApplication::clipboard() : nullptr;
    if (!clipboard || text.isEmpty())
        return false;
    clipboard->setText(text);
    return clipboard->text() == text; // read back: a refused copy is never reported as copied
}

bool PlanningActions::openLink(const QString &url, const QString &fromPath, bool newPane)
{
    const qsizetype colon = url.indexOf(u':');
    if (!m_host || colon <= 0)
        return false;
    const QString scheme = url.left(colon);
    const QString rest = url.mid(colon + 1);
    if (scheme == u"ext") {
        m_host->openUrl(QUrl(rest));
        return true;
    }
    if (scheme == u"tag") {
        m_host->navigate({{u"view"_s, u"tag"_s}, {u"tag"_s, QUrl::fromPercentEncoding(rest.toUtf8())}}, newPane);
        return true;
    }
    if (scheme == u"block") {
        m_host->navigate({{u"view"_s, u"page"_s}, {u"blockId"_s, rest}}, newPane);
        return true;
    }
    if (scheme == u"taskdep") {
        // A ⛔ id: the task it waits for (docs/SYNTAX.md §5).
        const auto place = m_index ? notebook::firstTaskWithId(*m_index, rest) : std::nullopt;
        if (!place)
            return fail(tr("No task in the notebook has the id %1").arg(rest));
        m_host->navigate({{u"view"_s, u"page"_s}, {u"path"_s, place->path}, {u"line"_s, place->line}}, newPane);
        return true;
    }
    if (scheme == u"part") {
        // A path part of a link (the host opens the page, the folder or a new page).
        const QVariantMap route = linkPartRoute(url, fromPath);
        if (route.isEmpty())
            return false;
        m_host->navigate(route, newPane);
        return true;
    }
    if (scheme == u"page") {
        const qsizetype hash = rest.indexOf(u'#'); // -1: left() keeps the whole text
        const QString target = QUrl::fromPercentEncoding(rest.left(hash).toUtf8());
        const QString fragment = hash < 0 ? QString() : QUrl::fromPercentEncoding(rest.mid(hash + 1).toUtf8());
        QVariantMap route{{u"view"_s, u"page"_s}};
        const QString resolved = target.isEmpty() ? fromPath : m_host->resolveLink(target, fromPath);
        if (resolved.isEmpty())
            route[u"target"_s] = target; // a page that does not exist yet: the host resolves it
        else
            route[u"path"_s] = resolved;
        if (fragment.startsWith(u'^'))
            route[u"blockId"_s] = fragment.mid(1);
        else if (!fragment.isEmpty())
            route[u"heading"_s] = fragment;
        m_host->navigate(route, newPane);
        return true;
    }
    return false;
}

QString PlanningActions::taskLine(const QString &text, const QString &date) const
{
    const QDate d = parseIsoDate(date);
    return planning::taskLine(text, d.isValid() ? std::optional<DateSpec>(DateSpec{d, std::nullopt}) : std::nullopt);
}

QString PlanningActions::reminderLine(const QString &text, const QString &at, bool alarm, const QString &recurrence) const
{
    const auto spec = dates::parseDateSpec(at);
    if (!spec)
        return planning::reminderLine(text, DateSpec{});
    DateSpec s = *spec;
    if (!s.time)
        s.time = config().defaultReminderTime;
    return planning::reminderLine(text, s, alarm, recurrence);
}

QVariantMap PlanningActions::parseQuickAdd(const QString &input) const
{
    const Qt::DayOfWeek ws = m_weekStart > 0 ? dates::sanitizeWeekStart(m_weekStart) : config().weekStartsOn;
    const QDateTime now = currentTime();
    const dates::UiLocale loc = dates::uiLocaleOr(m_locale);
    const QuickAdd r = planning::parseQuickAdd(input, now, ws, loc);
    const bool hasTime = r.when && r.when->hasTime();
    return {
            {u"ok"_s, r.ok},
            {u"text"_s, r.text},
            {u"line"_s, r.line},
            {u"phrase"_s, r.phrase},
            {u"date"_s, r.when ? isoDate(r.when->date) : QString()},
            {u"time"_s, hasTime ? clockTime(r.when->time) : QString()},
            {u"hasTime"_s, hasTime},
            {u"kind"_s, !r.when ? u"task"_s : hasTime ? u"reminder"_s : u"due"_s},
            {u"when"_s, r.when ? humanDate(*r.when, loc, now.date()) : QString()},
    };
}

} // namespace brulion::planning
#include "moc_planningactions.cpp"
