// The C++ gitcli parsers for the Rust port's differential test (tests/oracle/generate.py). Build
// (inside `nix develop`, after `scripts/dev-build.sh brulion_core_gitcli` made build-clang):
//   clang++ -std=c++20 -O1 -DQT_NO_CAST_FROM_ASCII -DQT_NO_CAST_TO_ASCII -DQT_NO_KEYWORDS -fPIC \
//       $(pkg-config --cflags Qt6Core) -I src/core oracle.cpp build-clang/src/core/gitcli/libbrulion_core_gitcli.a \
//       -o oracle $(pkg-config --libs Qt6Core)
// Each stdin line is "<mode> <input as hex>"; each output line the hex of the answer's UTF-8: fields
// joined by U+001F, records by U+001E, bytes as hex (the Rust test writes the same).
#include "gitcli/gitcli.h"

#include <QByteArray>
#include <QStringList>

#include <iostream>
#include <string>

using namespace brulion::gitcli;
using namespace Qt::StringLiterals;

namespace {

const QChar F(0x1f);
const QChar R(0x1e);

QString b(bool v) { return v ? u"1"_s : u"0"_s; }
QString n(qint64 v) { return QString::number(v); }
QString hex(const QByteArray &a) { return QString::fromLatin1(a.toHex()); }
QString ch(char c) { return QString(QChar::fromLatin1(c)); }

QString join(std::initializer_list<QString> fields)
{
    QString out;
    bool first = true;
    for (const QString &f : fields) {
        if (!first)
            out += F;
        out += f;
        first = false;
    }
    return out;
}

QString status(QByteArrayView data)
{
    const Status s = parseStatus(data);
    const BranchStatus &br = s.branch;
    QString out = join({br.oid, br.head, b(br.detached), b(br.initial), br.upstream, n(br.ahead), n(br.behind),
                        b(br.aheadBehindKnown), n(s.stashCount), n(s.skipped)});
    for (const StatusEntry &e : s.entries)
        out += R + join({n(int(e.kind)), ch(e.staged), ch(e.unstaged), e.path, e.oldPath, n(e.score), b(e.submodule),
                         n(e.headMode), n(e.indexMode), n(e.worktreeMode)});
    return out;
}

QString diff(QByteArrayView data)
{
    const DiffRecords d = parseDiff(data);
    QString out = u"diff"_s;
    for (const RawEntry &e : d.raw)
        out += R + join({u"raw"_s, n(e.oldMode), n(e.newMode), e.oldOid, e.newOid, ch(e.status), n(e.score), e.path,
                         e.oldPath});
    for (const NumstatEntry &e : d.numstat)
        out += R + join({u"num"_s, e.path, e.oldPath, n(e.additions), n(e.deletions), b(e.binary)});
    return out;
}

QString worktrees(QByteArrayView data)
{
    QString out = u"worktrees"_s;
    for (const Worktree &w : parseWorktrees(data))
        out += R + join({w.path, w.head, w.branch, b(w.bare), b(w.detached), b(w.locked), w.lockReason, b(w.prunable),
                         w.prunableReason});
    return out;
}

QString branches(QByteArrayView data)
{
    const QList<Branch> list = parseBranches(data);
    QString out = u"branches"_s;
    for (const Branch &x : list)
        out += R + join({x.name, x.refName, x.oid, x.upstream, n(x.ahead), n(x.behind), b(x.upstreamGone), b(x.current),
                         b(x.remote), x.worktreePath});
    for (const QString &head : {u"origin/main"_s, QString()}) {
        for (const PickedBranch &p : pickerBranches(list, head))
            out += R + join({u"pick"_s, p.branch.name, b(p.isDefault)});
    }
    return out;
}

QString log(QByteArrayView data)
{
    QString out = u"log"_s;
    for (const Commit &c : parseLog(data))
        out += R + join({c.oid, c.parents.join(u' '), c.authorName, c.authorEmail, n(c.authorTime), c.subject});
    return out;
}

QString stashes(QByteArrayView data)
{
    QString out = u"stashes"_s;
    for (const Stash &s : parseStashes(data))
        out += R + join({n(s.index), s.oid, n(s.time), s.message, s.branch});
    return out;
}

QString remotes(QByteArrayView data)
{
    const QList<Remote> list = parseRemotes(data);
    QString out = u"remotes"_s;
    for (const Remote &r : list)
        out += R + join({r.name, r.fetchUrl, r.pushUrl});
    for (const QString &push : {QString(), u"origin"_s, u"upstream"_s, u"fork"_s}) {
        const ForkTarget t = forkTarget(list, push, u"x"_s);
        out += R + join({u"fork"_s, t.repo, t.head});
    }
    return out;
}

QString prView(QByteArrayView data)
{
    const PullRequestInfo pr = parsePullRequestView(data);
    return join({n(pr.number), pr.url, pr.state, pr.title, pr.baseRefName});
}

QString repoList(QByteArrayView data)
{
    QString out = u"repos"_s;
    for (const HostedRepository &r : parseRepositoryList(data))
        out += R + join({r.nameWithOwner, r.description, r.url, r.sshUrl, b(r.isPrivate), b(r.isFork), b(r.isArchived),
                         r.updatedAt});
    return out;
}

QString hunks(const FilePatch &p)
{
    QString out = join({hex(p.header), b(p.binary)});
    for (const Hunk &h : p.hunks) {
        QStringList lines;
        for (const QByteArray &l : h.lines)
            lines << hex(l);
        out += R + join({n(h.oldStart), n(h.oldLines), n(h.newStart), n(h.newLines), hex(h.section), lines.join(u','),
                         n(h.oldFirst), n(h.oldLast), n(h.newFirst), n(h.newLast)});
    }
    return out;
}

QString patch(QByteArrayView data)
{
    const FilePatch p = parsePatch(data);
    QString out = hunks(p);
    const struct {
        int first, last;
        bool newSide;
    } ranges[] = {{1, 1, true}, {1, 5, true}, {3, 10, false}, {10, 3, true}, {0, 100, true}, {0, 100, false}, {5, 5, false}};
    for (const auto &r : ranges) {
        QStringList found;
        for (const int i : hunksTouching(p, r.first, r.last, r.newSide))
            found << n(i);
        out += R + u"t"_s + F + found.join(u',');
    }
    QList<int> all;
    for (int i = 0; i < p.hunks.size(); ++i)
        all << i;
    for (const bool reverse : {false, true}) {
        for (int i = 0; i < std::min<int>(p.hunks.size(), 4); ++i)
            out += R + u"of"_s + F + hex(patchOf(p, {i}, reverse));
        out += R + u"all"_s + F + hex(patchOf(p, all, reverse));
        if (p.hunks.size() > 2)
            out += R + u"skip"_s + F + hex(patchOf(p, {2, 0}, reverse));
    }
    const struct {
        int oldFirst, oldLast, newFirst, newLast;
        bool reverse;
    } cuts[] = {{1, 3, 1, 3, false}, {2, 2, 2, 2, true}, {0, 0, 1, 100, false}, {1, 100, 0, 0, true}, {4, 9, 0, 0, false}};
    for (const auto &c : cuts) {
        const FilePatch cut = linesOnly(p, c.oldFirst, c.oldLast, c.newFirst, c.newLast, c.reverse);
        QList<int> cutAll;
        for (int i = 0; i < cut.hunks.size(); ++i)
            cutAll << i;
        out += R + u"cut"_s + F + hunks(cut) + F + hex(patchOf(cut, cutAll, c.reverse));
    }
    return out;
}

QString cloneSource(const QString &t)
{
    const CloneSource s = parseCloneSource(t);
    return join({s.url, s.host, s.path, s.name, b(s.shorthand), b(s.local), s.error, s.displayName()});
}

QString progress(const QString &t)
{
    const CloneProgress p = parseCloneProgress(t);
    return join({n(int(p.stage)), n(p.percent), p.detail, cloneStageName(p.stage)});
}

QString remoteUrl(const QString &t)
{
    const RepoSlug s = parseRemoteUrl(t);
    return join({s.host, s.owner, s.name});
}

QString rules(const QString &t)
{
    return join({b(isValidBranchName(t)), b(isValidCheckpointId(t)), b(isSafeRelativePath(t)), b(isSafeRevision(t)),
                 b(isValidRepositoryName(t)), subjectOf(t)});
}

} // namespace

int main()
{
    std::string line;
    while (std::getline(std::cin, line)) {
        const qsizetype space = qsizetype(line.find(' '));
        const QByteArray mode = QByteArray::fromStdString(line.substr(0, space));
        const QByteArray data = QByteArray::fromHex(QByteArray::fromStdString(line.substr(space + 1)));
        const QString t = QString::fromUtf8(data);
        QString out;
        if (mode == "status")
            out = status(data);
        else if (mode == "diff")
            out = diff(data);
        else if (mode == "worktrees")
            out = worktrees(data);
        else if (mode == "branches")
            out = branches(data);
        else if (mode == "log")
            out = log(data);
        else if (mode == "stashes")
            out = stashes(data);
        else if (mode == "remotes")
            out = remotes(data);
        else if (mode == "prview")
            out = prView(data);
        else if (mode == "repolist")
            out = repoList(data);
        else if (mode == "patch")
            out = patch(data);
        else if (mode == "conflict")
            out = b(hasConflictMarkers(data));
        else if (mode == "binary")
            out = b(looksBinary(data));
        else if (mode == "clone")
            out = cloneSource(t);
        else if (mode == "proto")
            out = join({cloneUrlForProtocol(t, true), cloneUrlForProtocol(t, false)});
        else if (mode == "cred")
            out = withoutUrlCredentials(t);
        else if (mode == "progress")
            out = progress(t);
        else if (mode == "auth")
            out = b(isAuthenticationFailure(t));
        else if (mode == "remoteurl")
            out = remoteUrl(t);
        else if (mode == "rules")
            out = rules(t);
        else if (mode == "prurl")
            out = parsePullRequestUrl(t);
        else
            out = u"?"_s;
        std::cout << out.toUtf8().toHex().toStdString() << "\n";
    }
}
