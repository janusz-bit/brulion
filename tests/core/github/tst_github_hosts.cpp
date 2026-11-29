// Repositories on other Git servers: their addresses as people paste them (Forgejo's and Gitea's
// /src/branch/…, GitLab's /-/tree/…, subgroups, SSH remotes), the server's kind told by its API's
// answer, and the RepoHost made for a kind.
#include "fakeforgejo.h"
#include "fakegithub.h"
#include "fakegitlab.h"
#include "github/address.h"
#include "github/forgejo.h"
#include "github/gitlab.h"
#include "github/hostaddress.h"

#include <QSignalSpy>
#include <QTest>

using namespace brulion;
using namespace brulion::github;
using namespace Qt::StringLiterals;
using githubtest::FakeGitHub;

Q_DECLARE_METATYPE(std::optional<brulion::github::HostKind>)

namespace {

/// Answers 404 to everything: a server that is no Git host.
class Nothing : public sync::HttpTransport {
public:
    QStringList asked;
    void send(const sync::HttpRequest &request, sync::HttpCallback done) override
    {
        asked.append(request.url.toString());
        sync::HttpResponse r;
        r.status = 404;
        done(r);
    }
};

std::optional<HostKind> detected(sync::HttpTransport *transport, const QUrl &server)
{
    std::optional<std::optional<HostKind>> result;
    detectHost(transport, server, [&result](std::optional<HostKind> kind) { result = kind; });
    if (!QTest::qWaitFor([&result] { return result.has_value(); }, 5000))
        qFatal("the server's kind was never told");
    return *result;
}

} // namespace

class TestGitHubHosts : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void parse_data()
    {
        QTest::addColumn<QString>("text");
        QTest::addColumn<QString>("server");
        QTest::addColumn<int>("kind"); // -1 unknown
        QTest::addColumn<QString>("owner");
        QTest::addColumn<QString>("name");
        QTest::addColumn<QStringList>("refPath");
        QTest::addColumn<bool>("file");
        const int forgejo = int(HostKind::Forgejo);
        const int gitlab = int(HostKind::GitLab);
        const int github = int(HostKind::GitHub);
        QTest::newRow("GitHub as before")
                << u"https://github.com/jan/notatki/tree/main/Dziennik"_s << u"https://github.com"_s << github
                << u"jan"_s << u"notatki"_s << QStringList{u"main"_s, u"Dziennik"_s} << false;
        QTest::newRow("Codeberg") << u"https://codeberg.org/jan/notatki"_s << u"https://codeberg.org"_s << forgejo
                                  << u"jan"_s << u"notatki"_s << QStringList{} << false;
        QTest::newRow("Forgejo's folder of a branch")
                << u"https://git.example.org/jan/notatki.git/src/branch/main/Zażółć%20gęślą"_s
                << u"https://git.example.org"_s << forgejo << u"jan"_s << u"notatki"_s
                << QStringList{u"main"_s, u"Zażółć gęślą"_s} << false;
        QTest::newRow("Forgejo's file") << u"https://codeberg.org/jan/notatki/src/branch/main/a/b.md"_s
                                        << u"https://codeberg.org"_s << forgejo << u"jan"_s << u"notatki"_s
                                        << QStringList{u"main"_s, u"a"_s, u"b.md"_s} << true;
        QTest::newRow("gitlab.com") << u"gitlab.com/jan/notatki"_s << u"https://gitlab.com"_s << gitlab << u"jan"_s
                                    << u"notatki"_s << QStringList{} << false;
        QTest::newRow("a subgroup's folder")
                << u"https://gitlab.example.org/grupa/podgrupa/notatki/-/tree/feature/x/Notatki?ref_type=heads"_s
                << u"https://gitlab.example.org"_s << gitlab << u"grupa/podgrupa"_s << u"notatki"_s
                << QStringList{u"feature"_s, u"x"_s, u"Notatki"_s} << false;
        QTest::newRow("GitLab's file") << u"https://gitlab.com/jan/notatki/-/blob/main/Witaj.md"_s
                                       << u"https://gitlab.com"_s << gitlab << u"jan"_s << u"notatki"_s
                                       << QStringList{u"main"_s, u"Witaj.md"_s} << true;
        QTest::newRow("a server of one's own")
                << u"http://192.168.1.5:3000/jan/notatki/"_s << u"http://192.168.1.5:3000"_s << -1 << u"jan"_s
                << u"notatki"_s << QStringList{} << false;
        QTest::newRow("under a path") << u"https://example.org/git/jan/notatki"_s << u"https://example.org"_s << -1
                                      << u"git/jan"_s << u"notatki"_s << QStringList{} << false;
        QTest::newRow("SSH remote") << u"git@codeberg.org:jan/notatki.git"_s << u"https://codeberg.org"_s << forgejo
                                    << u"jan"_s << u"notatki"_s << QStringList{} << false;
        QTest::newRow("ssh:// remote") << u"ssh://git@gitlab.com/grupa/notatki.git"_s << u"https://gitlab.com"_s
                                       << gitlab << u"grupa"_s << u"notatki"_s << QStringList{} << false;
    }
    void parse()
    {
        QFETCH(QString, text);
        QFETCH(QString, server);
        QFETCH(int, kind);
        QFETCH(QString, owner);
        QFETCH(QString, name);
        QFETCH(QStringList, refPath);
        QFETCH(bool, file);
        const std::optional<HostedRepo> repo = parseHostedAddress(text);
        QVERIFY(repo);
        QCOMPARE(repo->server, QUrl(server));
        QCOMPARE(repo->kind ? int(*repo->kind) : -1, kind);
        QCOMPARE(repo->repo.owner, owner);
        QCOMPARE(repo->repo.name, name);
        QCOMPARE(repo->refPath, refPath);
        QCOMPARE(repo->file, file);
    }

    void refused_data()
    {
        QTest::addColumn<QString>("text");
        QTest::newRow("empty") << QString();
        QTest::newRow("a server alone") << u"https://codeberg.org/"_s;
        QTest::newRow("an owner alone") << u"https://codeberg.org/jan"_s;
        QTest::newRow("not the web") << u"ftp://codeberg.org/jan/notatki"_s;
        QTest::newRow("a dot segment") << u"https://codeberg.org/jan/../notatki"_s;
        QTest::newRow("GitLab's marker first") << u"https://gitlab.com/-/tree/main"_s;
        QTest::newRow("a user's password") << u"https://jan:haslo@codeberg.org/jan/notatki"_s;
    }
    void refused()
    {
        QFETCH(QString, text);
        QVERIFY(!parseHostedAddress(text));
    }

    void detectsTheServer()
    {
        // The server's API says what it is: Forgejo's /api/v1/version first, then GitLab's
        // /api/v4/version (which may want a token: its 401 says GitLab as well); else nothing.
        FakeGitHub github;
        githubtest::FakeForgejo forgejo(&github);
        githubtest::FakeGitLab gitlab(&github);
        Nothing nothing;
        QCOMPARE(detected(&forgejo, QUrl(u"https://codeberg.org"_s)), HostKind::Forgejo);
        QCOMPARE(detected(&gitlab, QUrl(u"https://gitlab.example.org"_s)), HostKind::GitLab);
        QCOMPARE(detected(&nothing, QUrl(u"https://example.org/git"_s)), std::nullopt);
        QCOMPARE(nothing.asked, (QStringList{u"https://example.org/git/api/v1/version"_s,
                                             u"https://example.org/git/api/v4/version"_s}));
    }

    void urls()
    {
        const RepoId repo{u"grupa/podgrupa"_s, u"notatki"_s};
        const QUrl lab(u"https://gitlab.example.org"_s);
        QCOMPARE(
                hostWebUrl(HostKind::GitLab, lab, repo, u"main"_s, u"Zażółć gęślą"_s).toString(QUrl::FullyEncoded),
                u"https://gitlab.example.org/grupa/podgrupa/notatki/-/tree/main/Za%C5%BC%C3%B3%C5%82%C4%87%20g%C4%99%C5%9Bl%C4%85"_s);
        QCOMPARE(hostWebUrl(HostKind::GitLab, lab, repo).toString(),
                 u"https://gitlab.example.org/grupa/podgrupa/notatki"_s);
        QCOMPARE(hostCommitUrl(HostKind::GitLab, lab, repo, u"abc"_s).toString(),
                 u"https://gitlab.example.org/grupa/podgrupa/notatki/-/commit/abc"_s);
        const QUrl berg(u"https://codeberg.org"_s);
        const RepoId jan{u"jan"_s, u"notatki"_s};
        QCOMPARE(hostWebUrl(HostKind::Forgejo, berg, jan, u"main"_s, u"Notatki"_s).toString(),
                 u"https://codeberg.org/jan/notatki/src/branch/main/Notatki"_s);
        QCOMPARE(hostCommitUrl(HostKind::Forgejo, berg, jan, u"abc"_s).toString(),
                 u"https://codeberg.org/jan/notatki/commit/abc"_s);
        QCOMPARE(hostWebUrl(HostKind::GitHub, QUrl(u"https://github.com"_s), jan, u"main"_s).toString(),
                 u"https://github.com/jan/notatki/tree/main"_s);
        QCOMPARE(hostTokenUrl(HostKind::Forgejo, berg).toString(),
                 u"https://codeberg.org/user/settings/applications"_s);
        QCOMPARE(hostTokenUrl(HostKind::GitLab, lab).toString(),
                 u"https://gitlab.example.org/-/user_settings/personal_access_tokens?name=Brulion&scopes=api"_s);
        QCOMPARE(hostTokenUrl(HostKind::GitHub, QUrl(u"https://github.com"_s)), newTokenUrl());
        // A server under a path keeps it.
        QCOMPARE(hostWebUrl(HostKind::Forgejo, QUrl(u"https://example.org/git"_s), jan).toString(),
                 u"https://example.org/git/jan/notatki"_s);
    }

    void makesTheHost()
    {
        FakeGitHub github;
        auto forgejo = makeHost(HostKind::Forgejo, &github, QUrl(u"https://codeberg.org"_s));
        QVERIFY(qobject_cast<ForgejoClient *>(forgejo.get()));
        auto gitlab = makeHost(HostKind::GitLab, &github, QUrl(u"https://gitlab.com"_s));
        QVERIFY(qobject_cast<GitLabClient *>(gitlab.get()));
        auto hub = makeHost(HostKind::GitHub, &github, QUrl(u"https://github.com"_s));
        QVERIFY(qobject_cast<GitHubClient *>(hub.get()));
        QVERIFY(hub->writesTrees());
        QVERIFY(!gitlab->writesTrees());
    }
};

QTEST_GUILESS_MAIN(TestGitHubHosts)
#include "tst_github_hosts.moc"
