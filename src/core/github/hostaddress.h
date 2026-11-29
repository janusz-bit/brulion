// Repositories on other Git servers (Forgejo, Gitea, GitLab — a server of one's own too): their
// addresses as people paste them, the server's kind told by its API, and the RepoHost of a kind.
// Part of the github module — see github/github.h for the overview.
#pragma once

#include "github/client.h"

#include <QStringList>
#include <QUrl>

#include <functional>
#include <memory>
#include <optional>

namespace brulion::github {

/// The REST API a server speaks.
enum class HostKind { GitHub, Forgejo, GitLab };

/// A repository on a server: "https://codeberg.org/jan/notatki[.git][/src/branch/<branch>/<folder>]"
/// (Forgejo, Gitea), "https://gitlab.com/<group>[/<subgroup>…]/<name>[/-/tree|blob/<branch>/…]"
/// (GitLab), "git@host:owner/name.git", "ssh://git@host/owner/name", "host/owner/name"; GitHub's
/// addresses as parseRepoAddress() reads them.
struct HostedRepo {
    /// The server's root ("https://codeberg.org"; an SSH remote's host over https).
    QUrl server;
    /// Known from the address (github.com, codeberg.org, gitlab.com, GitLab's "/-/", Forgejo's
    /// "/src/"), else std::nullopt: detectHost() asks the server.
    std::optional<HostKind> kind;
    /// The owner may hold "/" (GitLab's subgroups; a server under a path: its segments).
    RepoId repo;
    /// As RepoAddress::refPath: a branch and a folder the repository tells apart (splitRefPath()).
    QStringList refPath;
    bool file = false;
};

/// The repository `text` names on any server; std::nullopt for no http(s)/ssh address of one, an
/// address without an owner and a name, "." or ".." segments, or one carrying a password.
std::optional<HostedRepo> parseHostedAddress(const QString &text);

/// Which API answers at `server`: GET <server>/api/v1/version (Forgejo, Gitea), then
/// <server>/api/v4/version (GitLab: a 401 there says GitLab too); `done(std::nullopt)` when neither.
void detectHost(sync::HttpTransport *transport, const QUrl &server, std::function<void(std::optional<HostKind>)> done);

/// The repository's page on its server, at `branch` and `folder` when given (GitHub: webUrl()).
QUrl hostWebUrl(HostKind kind, const QUrl &server, const RepoId &repo, const QString &branch = {},
                const QString &folder = {});
/// A commit's page there.
QUrl hostCommitUrl(HostKind kind, const QUrl &server, const RepoId &repo, const QString &sha);
/// The page that makes an access token there (GitHub: newTokenUrl(); GitLab: one named Brulion with
/// the `api` scope; Forgejo: the account's applications).
QUrl hostTokenUrl(HostKind kind, const QUrl &server);

/// The client of a kind at `server` (GitHub's ignores it); `transport` must outlive it.
std::unique_ptr<RepoHost> makeHost(HostKind kind, sync::HttpTransport *transport, const QUrl &server);

} // namespace brulion::github
