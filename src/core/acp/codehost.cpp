#include "acp/codehost.h"

#include <QDir>
#include <QJsonArray>
#include <QJsonDocument>
#include <QSet>

#include <algorithm>
#include <array>

using namespace Qt::StringLiterals;

namespace brulion::acp {

namespace {

/// A checkpoint's id: 1–200 of [A-Za-z0-9_-], '/'-separated parts (none empty) — gitcli's rule.
bool isCheckpointId(QStringView id)
{
    if (id.isEmpty() || id.size() > 200 || id.startsWith(u'/') || id.endsWith(u'/') || id.contains(u"//"))
        return false;
    for (const QChar c : id) {
        const char16_t u = c.unicode();
        const bool ok = (u >= u'a' && u <= u'z') || (u >= u'A' && u <= u'Z') || (u >= u'0' && u <= u'9') || u == u'_'
                        || u == u'-' || u == u'/';
        if (!ok)
            return false;
    }
    return true;
}

/// An absolute path the host may be named: clean, without a NUL, not too long.
bool absolutePath(const QString &path)
{
    return !path.isEmpty() && path.size() <= MaxRemotePathChars && !path.contains(QChar(u'\0'))
           && QDir::isAbsolutePath(path);
}

/// A value of the address's query (percent-encoded: a path's spaces, "&", "#" …).
QString queryValue(const QString &value)
{
    return QString::fromLatin1(QUrl::toPercentEncoding(value));
}

/// A path inside a work tree, as git writes it: relative, '/'-separated, no part "", "." or "..",
/// nothing of .git, no NUL or backslash.
bool workTreePart(QStringView part)
{
    return !part.isEmpty() && part != u"." && part != u".." && part.compare(u".git", Qt::CaseInsensitive) != 0;
}

bool workTreePath(QStringView path)
{
    if (path.isEmpty() || path.size() > MaxRemotePathChars || path.contains(u'\0') || path.contains(u'\\'))
        return false;
    return !QDir::isAbsolutePath(path.toString()) && std::ranges::all_of(path.tokenize(u'/'), workTreePart);
}

/// A name a branch may have, as far as this side tells (the host asks git's own rule too).
bool branchChar(QChar c)
{
    return c.unicode() > u' ' && c.unicode() != 0x7f && !QStringView(u"~^:?*[\\").contains(c);
}

/// A part of a name git refuses in a branch's ("..", "@{", "//", ".lock" at its end).
bool badBranchPart(QStringView name)
{
    return name.endsWith(u".lock") || name.contains(u"..") || name.contains(u"@{") || name.contains(u"//");
}

bool branchLike(QStringView name)
{
    if (name.isEmpty() || name.size() > 250 || name.startsWith(u'-') || name.startsWith(u'/') || name.endsWith(u'/'))
        return false;
    return !badBranchPart(name) && std::ranges::all_of(name, branchChar);
}

/// The strings of a JSON list (at most `max`; what is no text left out).
QStringList stringsOf(const QJsonValue &value, qsizetype max)
{
    QStringList out;
    for (const QJsonValue &v : value.toArray()) {
        if (out.size() >= max)
            break;
        if (v.isString())
            out.append(v.toString());
    }
    return out;
}

} // namespace

QString projectSlug(QStringView text)
{
    // (Letters without their marks: "żółw" → "zolw"; "ł" has no decomposition.)
    QString out;
    bool dash = false;
    for (const QChar c : text.toString().normalized(QString::NormalizationForm_KD)) {
        QChar a = c;
        if (c == u'ł' || c == u'Ł')
            a = u'l';
        if (a.isLetterOrNumber() && a.unicode() < 128) {
            if (dash && !out.isEmpty())
                out += u'-';
            out += a.toLower();
            dash = false;
        } else if (a.category() != QChar::Mark_NonSpacing) {
            dash = true;
        }
        if (out.size() >= 40)
            break;
    }
    while (out.endsWith(u'-'))
        out.chop(1);
    return out.isEmpty() ? u"project"_s : out;
}

bool isProjectId(QStringView id)
{
    if (id.isEmpty() || id.size() > 60 || id.startsWith(u'-') || id.endsWith(u'-') || id.contains(u"--"))
        return false;
    for (const QChar c : id) {
        const char16_t u = c.unicode();
        if (!((u >= u'a' && u <= u'z') || (u >= u'0' && u <= u'9') || u == u'-'))
            return false;
    }
    return true;
}

std::optional<QList<HostProject>> parseHostProjects(const QByteArray &json, QString *error)
{
    QJsonParseError parse;
    const QJsonDocument doc = QJsonDocument::fromJson(json, &parse);
    if (!doc.isArray()) {
        if (error)
            *error = parse.error != QJsonParseError::NoError ? parse.errorString()
                                                             : u"no JSON list of projects ([{id, name, path}])"_s;
        return std::nullopt;
    }
    QList<HostProject> out;
    for (const QJsonValue &v : doc.array()) {
        const QJsonObject o = v.toObject();
        HostProject p;
        p.id = o.value(u"id"_s).toString();
        p.name = o.value(u"name"_s).toString().simplified().left(80);
        const QString path = o.value(u"path"_s).toString();
        const QString root = o.value(u"worktreesRoot"_s).toString();
        if (!isProjectId(p.id) || !absolutePath(path) || (!root.isEmpty() && !absolutePath(root))
            || std::ranges::any_of(out, [&p](const HostProject &q) { return q.id == p.id; }))
            continue;
        p.path = QDir::cleanPath(path);
        p.worktreesRoot = root.isEmpty() ? QString() : QDir::cleanPath(root);
        if (p.name.isEmpty())
            p.name = p.id;
        out.append(p);
        if (out.size() >= MaxHostProjects)
            break;
    }
    return out;
}

QByteArray hostProjectsJson(const QList<HostProject> &projects)
{
    QJsonArray list;
    for (const HostProject &p : projects) {
        QJsonObject o{{u"id"_s, p.id}, {u"name"_s, p.name}, {u"path"_s, p.path}};
        if (!p.worktreesRoot.isEmpty())
            o.insert(u"worktreesRoot"_s, p.worktreesRoot);
        list.append(o);
    }
    return QJsonDocument(list).toJson();
}

QString defaultWorktreesRoot()
{
    return QDir::home().filePath(u".brulion/worktrees"_s);
}

QString defaultScratchRoot()
{
    return QDir::home().filePath(u".brulion/scratch"_s);
}

WorktreePlace worktreePlace(const QString &root, const QString &id, QStringView title,
                            const std::function<bool(const QString &)> &taken)
{
    const QString base = projectSlug(title);
    const QDir dir(QDir(root.isEmpty() ? defaultWorktreesRoot() : root).filePath(id));
    QString name = base;
    for (int n = 2; taken && taken(dir.filePath(name)); ++n)
        name = base + u'-' + QString::number(n);
    return {QDir::cleanPath(dir.filePath(name)), u"brulion/"_s + name};
}

bool CodeSession::threadFits() const
{
    // A thread without a project names its folder there (a project id's characters); a project's none.
    return isScratch() ? isProjectId(thread) : thread.isEmpty();
}

QJsonObject CodeSession::toJson() const
{
    QJsonObject o{{u"project"_s, project}};
    if (!worktree.isEmpty())
        o.insert(u"worktree"_s, worktree);
    if (!branch.isEmpty())
        o.insert(u"branch"_s, branch);
    if (!thread.isEmpty())
        o.insert(u"thread"_s, thread);
    return o;
}

std::optional<CodeSession> CodeSession::fromJson(const QJsonValue &value)
{
    if (!value.isObject())
        return std::nullopt;
    const QJsonObject o = value.toObject();
    CodeSession s;
    s.project = o.value(u"project"_s).toString();
    s.worktree = o.value(u"worktree"_s).toString();
    s.branch = o.value(u"branch"_s).toString();
    s.thread = o.value(u"thread"_s).toString();
    if (!s.threadFits())
        return std::nullopt;
    if (!isProjectId(s.project) || (!s.worktree.isEmpty() && !absolutePath(s.worktree)) || s.branch.size() > 250
        || s.branch.contains(u'\n') || s.branch.contains(u'\r') || s.branch.contains(QChar(u'\0')))
        return std::nullopt;
    if (!s.worktree.isEmpty())
        s.worktree = QDir::cleanPath(s.worktree);
    return s;
}

QJsonObject withCodeSession(QJsonObject params, const CodeSession &session)
{
    QJsonObject meta = params.value(u"_meta"_s).toObject();
    meta.insert(CodeMetaKey, session.toJson());
    params.insert(u"_meta"_s, meta);
    return params;
}

std::optional<CodeSession> takeCodeSession(QJsonObject &message, bool *malformed)
{
    if (malformed)
        *malformed = false;
    const QString method = message.value(u"method"_s).toString();
    if (method != u"session/new" && method != u"session/load" && method != u"session/resume")
        return std::nullopt;
    QJsonObject params = message.value(u"params"_s).toObject();
    QJsonObject meta = params.value(u"_meta"_s).toObject();
    if (!meta.contains(CodeMetaKey))
        return std::nullopt;
    const std::optional<CodeSession> session = CodeSession::fromJson(meta.value(CodeMetaKey));
    if (!session && malformed)
        *malformed = true;
    meta.remove(CodeMetaKey);
    if (meta.isEmpty())
        params.remove(u"_meta"_s);
    else
        params.insert(u"_meta"_s, meta);
    message.insert(u"params"_s, params);
    return session;
}

QJsonObject checkpointNotification(const RemoteCheckpoint &c)
{
    QJsonObject params{{u"sessionId"_s, c.session},
                       {u"checkpoint"_s, QJsonObject{{u"id"_s, c.id}, {u"at"_s, c.at}}}};
    if (!c.turn.isEmpty())
        params.insert(u"turn"_s, c.turn);
    return QJsonObject{{u"jsonrpc"_s, u"2.0"_s}, {u"method"_s, QString(CheckpointMethod)}, {u"params"_s, params}};
}

std::optional<RemoteCheckpoint> readCheckpoint(const QJsonObject &params)
{
    const QJsonObject checkpoint = params.value(u"checkpoint"_s).toObject();
    RemoteCheckpoint c;
    c.session = params.value(u"sessionId"_s).toString().left(500);
    c.turn = params.value(u"turn"_s).toString().left(200);
    c.id = checkpoint.value(u"id"_s).toString();
    c.at = checkpoint.value(u"at"_s).toString().left(40);
    if (c.session.isEmpty() || !isCheckpointId(c.id))
        return std::nullopt;
    return c;
}

// ---- The device's side ---------------------------------------------------------------------------

void fetchRemoteProjects(sync::HttpTransport *transport, const QUrl &base, const QString &token,
                         std::function<void(const QList<RemoteProject> &, const RemoteError &)> done)
{
    transport->send(remoteRequest("GET", base, u"projects"_s, token, nullptr),
                    [done](const sync::HttpResponse &response) {
                        QJsonObject o;
                        const RemoteError e = remoteErrorOf(response, &o);
                        QList<RemoteProject> projects;
                        if (!e.failed()) {
                            for (const QJsonValue &v : o.value(u"projects"_s).toArray()) {
                                const QJsonObject p = v.toObject();
                                RemoteProject r{p.value(u"id"_s).toString(),
                                                p.value(u"name"_s).toString().simplified().left(80),
                                                p.value(u"path"_s).toString()};
                                if (!isProjectId(r.id) || !absolutePath(r.path)
                                    || std::ranges::any_of(projects,
                                                           [&r](const RemoteProject &q) { return q.id == r.id; }))
                                    continue;
                                if (r.name.isEmpty())
                                    r.name = r.id;
                                projects.append(r);
                                if (projects.size() >= MaxHostProjects)
                                    break;
                            }
                        }
                        done(projects, e);
                    });
}

void createRemoteWorktree(sync::HttpTransport *transport, const QUrl &base, const QString &token,
                          const QString &project, const QString &title, const QString &from,
                          std::function<void(const RemoteWorktree &, const RemoteError &)> done)
{
    QJsonObject body{{u"title"_s, title.left(MaxWorktreeTitleChars)}};
    if (!from.isEmpty())
        body.insert(u"base"_s, from);
    sync::HttpRequest request =
            remoteRequest("POST", base, u"projects/%1/worktrees"_s.arg(queryValue(project)), token, &body);
    request.timeoutMs += 60000; // (git makes the worktree: a big repository takes a while)
    transport->send(request, [done](const sync::HttpResponse &response) {
        QJsonObject o;
        RemoteError e = remoteErrorOf(response, &o);
        RemoteWorktree w;
        if (!e.failed()) {
            w.folder = o.value(u"folder"_s).toString();
            w.branch = o.value(u"branch"_s).toString();
            if (!absolutePath(w.folder))
                e = RemoteError{RemoteError::Kind::Malformed, response.status, QString(), u"no folder in the answer"_s};
        }
        done(w, e);
    });
}

QJsonArray remoteBranchesJson(const QList<RemoteBranch> &branches)
{
    QJsonArray list;
    for (const RemoteBranch &b : branches) {
        QJsonObject o{{u"name"_s, b.name}};
        if (b.remote)
            o.insert(u"remote"_s, true);
        if (b.current)
            o.insert(u"current"_s, true);
        if (b.isDefault)
            o.insert(u"isDefault"_s, true);
        list.append(o);
    }
    return list;
}

QList<RemoteBranch> remoteBranchesFromJson(const QJsonObject &answer)
{
    QList<RemoteBranch> branches;
    QSet<QString> seen;
    for (const QJsonValue &v : answer.value(u"branches"_s).toArray()) {
        const QJsonObject o = v.toObject();
        const QString name = o.value(u"name"_s).toString();
        if (!branchLike(name) || seen.contains(name))
            continue;
        seen.insert(name);
        branches.append({name, o.value(u"remote"_s).toBool(), o.value(u"current"_s).toBool(),
                         o.value(u"isDefault"_s).toBool()});
        if (branches.size() >= MaxRemoteBranches)
            break;
    }
    return branches;
}

void fetchRemoteBranches(sync::HttpTransport *transport, const QUrl &base, const QString &token, const QString &project,
                         std::function<void(const QList<RemoteBranch> &, const RemoteError &)> done)
{
    const QString endpoint = u"projects/%1/branches"_s.arg(queryValue(project));
    transport->send(remoteRequest("GET", base, endpoint, token, nullptr), [done](const sync::HttpResponse &response) {
        QJsonObject o;
        const RemoteError e = remoteErrorOf(response, &o);
        done(e.failed() ? QList<RemoteBranch>() : remoteBranchesFromJson(o), e);
    });
}

void fetchRemoteChanges(sync::HttpTransport *transport, const QUrl &base, const QString &token, const QString &project,
                        const QString &worktree, const QString &since,
                        std::function<void(const QList<RemoteChange> &, bool, const RemoteError &)> done)
{
    QString endpoint = u"projects/%1/changes?worktree=%2&since=%3"_s.arg(queryValue(project), queryValue(worktree),
                                                                          queryValue(since));
    transport->send(remoteRequest("GET", base, endpoint, token, nullptr), [done](const sync::HttpResponse &response) {
        QJsonObject o;
        const RemoteError e = remoteErrorOf(response, &o);
        QList<RemoteChange> changes;
        if (!e.failed()) {
            for (const QJsonValue &v : o.value(u"changes"_s).toArray()) {
                const QJsonObject c = v.toObject();
                RemoteChange r{c.value(u"path"_s).toString(), c.value(u"oldPath"_s).toString(),
                               c.value(u"change"_s).toString(),  c.value(u"additions"_s).toInt(-1),
                               c.value(u"deletions"_s).toInt(-1), c.value(u"binary"_s).toBool()};
                if (r.path.isEmpty() || r.path.size() > MaxRemotePathChars)
                    continue;
                changes.append(r);
                if (changes.size() >= MaxRemoteChanges)
                    break;
            }
        }
        done(changes, o.value(u"truncated"_s).toBool(), e);
    });
}

void fetchRemoteDiff(sync::HttpTransport *transport, const QUrl &base, const QString &token, const QString &project,
                     const QString &worktree, const QString &since, const QString &path, const QString &oldPath,
                     std::function<void(const RemoteDiff &, const RemoteError &)> done)
{
    const QString endpoint = u"projects/%1/diff?worktree=%2&since=%3&path=%4&oldPath=%5"_s.arg(
            queryValue(project), queryValue(worktree), queryValue(since), queryValue(path), queryValue(oldPath));
    transport->send(remoteRequest("GET", base, endpoint, token, nullptr), [done](const sync::HttpResponse &response) {
        QJsonObject o;
        const RemoteError e = remoteErrorOf(response, &o);
        RemoteDiff d;
        if (!e.failed()) {
            d.path = o.value(u"path"_s).toString();
            d.oldText = o.value(u"oldText"_s).toString();
            d.newText = o.value(u"newText"_s).toString();
            d.oldExists = o.value(u"oldExists"_s).toBool();
            d.newExists = o.value(u"newExists"_s).toBool();
            d.binary = o.value(u"binary"_s).toBool();
            d.tooLarge = o.value(u"tooLarge"_s).toBool();
        }
        done(d, e);
    });
}

// ---- Git of a project there ---------------------------------------------------------------------------

QString RemoteGitRequest::endpoint(Kind kind)
{
    // (By the kinds' order.)
    static constexpr std::array<QLatin1StringView, 4> names{"commit"_L1, "push"_L1, "pr"_L1, "revert"_L1};
    return QString(names.at(std::min<size_t>(size_t(kind), names.size() - 1)));
}

std::optional<RemoteGitRequest::Kind> RemoteGitRequest::kindOf(QStringView endpoint)
{
    for (const Kind k : {Kind::Commit, Kind::Push, Kind::PullRequest, Kind::Revert}) {
        if (endpoint == RemoteGitRequest::endpoint(k))
            return k;
    }
    return std::nullopt;
}

QJsonObject RemoteGitRequest::toJson() const
{
    QJsonObject o;
    if (!worktree.isEmpty())
        o.insert(u"worktree"_s, worktree);
    switch (kind) {
    case Kind::Commit:
        o.insert(u"message"_s, message);
        if (!files.isEmpty())
            o.insert(u"files"_s, QJsonArray::fromStringList(files));
        break;
    case Kind::PullRequest:
        o.insert(u"title"_s, title);
        o.insert(u"body"_s, body);
        if (!base.isEmpty())
            o.insert(u"base"_s, base);
        if (draft)
            o.insert(u"draft"_s, true);
        break;
    case Kind::Revert: o.insert(u"checkpoint"_s, checkpoint); break;
    case Kind::Push: break;
    }
    return o;
}

namespace {

/// The text of `key` ("" when it is not there); false when it is there and no text.
bool textOf(const QJsonObject &o, QLatin1StringView key, QString *out)
{
    const QJsonValue v = o.value(key);
    if (v.isUndefined() || v.isNull()) {
        out->clear();
        return true;
    }
    *out = v.toString();
    return v.isString();
}

/// A text field of a request: its key, where it goes, the error code when it is no text.
struct TextField {
    QLatin1StringView key;
    QString RemoteGitRequest::*member;
    QLatin1StringView code;
};

QList<TextField> textFieldsOf(RemoteGitRequest::Kind kind)
{
    using Kind = RemoteGitRequest::Kind;
    QList<TextField> fields{{"worktree"_L1, &RemoteGitRequest::worktree, "bad_worktree"_L1}};
    if (kind == Kind::Commit)
        fields.append({"message"_L1, &RemoteGitRequest::message, "bad_message"_L1});
    else if (kind == Kind::PullRequest)
        fields << TextField{"title"_L1, &RemoteGitRequest::title, "bad_title"_L1}
               << TextField{"body"_L1, &RemoteGitRequest::body, "bad_body"_L1}
               << TextField{"base"_L1, &RemoteGitRequest::base, "bad_base"_L1};
    else if (kind == Kind::Revert)
        fields.append({"checkpoint"_L1, &RemoteGitRequest::checkpoint, "bad_checkpoint"_L1});
    return fields;
}

/// A commit's `files`: a list of texts, or none; false when it is something else.
bool readFiles(const QJsonValue &files, QStringList *out)
{
    if (!files.isUndefined() && !files.isArray())
        return false;
    for (const QJsonValue &f : files.toArray()) {
        if (!f.isString())
            return false;
        out->append(f.toString());
    }
    return true;
}

/// The fields of `o` a request of its kind takes; the code of the first that does not read ("" all do).
QString readGitFields(const QJsonObject &o, RemoteGitRequest *r)
{
    for (const TextField &f : textFieldsOf(r->kind)) {
        if (!textOf(o, f.key, &(r->*f.member)))
            return QString(f.code);
    }
    if (!r->worktree.isEmpty() && QDir::isAbsolutePath(r->worktree))
        r->worktree = QDir::cleanPath(r->worktree);
    if (r->kind == RemoteGitRequest::Kind::Commit && !readFiles(o.value(u"files"_s), &r->files))
        return u"bad_files"_s;
    r->draft = r->kind == RemoteGitRequest::Kind::PullRequest && o.value(u"draft"_s).toBool();
    return QString();
}

QString commitProblem(const RemoteGitRequest &r)
{
    if (r.message.trimmed().isEmpty() || r.message.size() > MaxCommitMessageChars)
        return u"bad_message"_s;
    if (r.files.size() > MaxRemoteChanges || !std::ranges::all_of(r.files, workTreePath))
        return u"bad_files"_s;
    return QString();
}

QString pullRequestProblem(const RemoteGitRequest &r)
{
    if (r.title.trimmed().isEmpty() || r.title.size() > MaxPullRequestTitleChars)
        return u"bad_title"_s;
    if (r.body.size() > MaxPullRequestBodyChars)
        return u"bad_body"_s;
    if (!r.base.isEmpty() && !branchLike(r.base))
        return u"bad_base"_s;
    return QString();
}

} // namespace

std::optional<RemoteGitRequest> RemoteGitRequest::fromJson(Kind kind, const QJsonValue &body, QString *code)
{
    RemoteGitRequest r;
    r.kind = kind;
    QString why = body.isObject() ? readGitFields(body.toObject(), &r) : u"bad_request"_s;
    if (why.isEmpty())
        why = r.problem();
    if (code)
        *code = why;
    if (!why.isEmpty())
        return std::nullopt;
    return r;
}

QString RemoteGitRequest::problem() const
{
    if (!worktree.isEmpty() && !absolutePath(worktree))
        return u"bad_worktree"_s;
    switch (kind) {
    case Kind::Commit: return commitProblem(*this);
    case Kind::PullRequest: return pullRequestProblem(*this);
    case Kind::Revert: return isCheckpointId(checkpoint) ? QString() : u"bad_checkpoint"_s;
    case Kind::Push: break;
    }
    return QString();
}

QJsonObject RemoteGitResult::toJson() const
{
    QJsonObject o;
    const auto text = [&o](const QString &key, const QString &value) {
        if (!value.isEmpty())
            o.insert(key, value);
    };
    const auto list = [&o](const QString &key, const QStringList &value) {
        if (!value.isEmpty())
            o.insert(key, QJsonArray::fromStringList(value));
    };
    text(u"message"_s, message);
    text(u"commit"_s, commit);
    text(u"branch"_s, branch);
    text(u"remote"_s, remote);
    text(u"url"_s, url);
    if (number > 0)
        o.insert(u"number"_s, number);
    list(u"restored"_s, restored);
    list(u"removed"_s, removed);
    list(u"kept"_s, kept);
    return o;
}

RemoteGitResult RemoteGitResult::fromJson(const QJsonObject &o)
{
    RemoteGitResult r;
    r.message = o.value(u"message"_s).toString().left(2000);
    r.commit = o.value(u"commit"_s).toString().left(100);
    r.branch = o.value(u"branch"_s).toString().left(250);
    r.remote = o.value(u"remote"_s).toString().left(250);
    r.url = o.value(u"url"_s).toString().left(2000);
    r.number = std::max(0, o.value(u"number"_s).toInt());
    r.restored = stringsOf(o.value(u"restored"_s), MaxRemoteChanges);
    r.removed = stringsOf(o.value(u"removed"_s), MaxRemoteChanges);
    r.kept = stringsOf(o.value(u"kept"_s), MaxRemoteChanges);
    return r;
}

int pullRequestNumber(QStringView url)
{
    const qsizetype at = url.lastIndexOf(u"/pull/");
    if (at < 0)
        return 0;
    QStringView rest = url.mid(at + 6);
    const qsizetype slash = rest.indexOf(u'/');
    if (slash >= 0)
        rest = rest.left(slash);
    bool ok = false;
    const int n = rest.toInt(&ok);
    return ok && n > 0 ? n : 0;
}

void remoteGit(sync::HttpTransport *transport, const QUrl &base, const QString &token, const QString &project,
               const RemoteGitRequest &request, std::function<void(const RemoteGitResult &, const RemoteError &)> done)
{
    if (const QString why = request.problem(); !why.isEmpty()) {
        done({}, RemoteError{RemoteError::Kind::Refused, 400, why, u"The request cannot be sent: %1"_s.arg(why)});
        return;
    }
    const QJsonObject body = request.toJson();
    const QString endpoint = u"projects/%1/%2"_s.arg(queryValue(project), RemoteGitRequest::endpoint(request.kind));
    sync::HttpRequest r = remoteRequest("POST", base, endpoint, token, &body);
    // (Hooks run there; a push and gh go over the network.)
    const bool network =
            request.kind == RemoteGitRequest::Kind::Push || request.kind == RemoteGitRequest::Kind::PullRequest;
    r.timeoutMs += network ? 180000 : 60000;
    transport->send(r, [done](const sync::HttpResponse &response) {
        QJsonObject o;
        const RemoteError e = remoteErrorOf(response, &o);
        RemoteGitResult result = e.failed() ? RemoteGitResult{} : RemoteGitResult::fromJson(o);
        if (result.number == 0)
            result.number = pullRequestNumber(result.url);
        done(result, e);
    });
}

} // namespace brulion::acp
