// A GitLab server for the github module's tests: the REST API (/api/v4) GitLabClient uses,
// answered by translating each request to FakeGitHub's on the same object store — the user, a
// project (by its url-encoded path), branches, the repository's tree by commit and path (paged,
// `pageSize` entries a page, the next page's number in X-Next-Page), raw blobs and files, a file's
// commits — and commits of actions (POST …/repository/commits), refusing (400) a file created that
// is there or updated or deleted that is not.
#pragma once

#include "fakegithub.h"

namespace githubtest {

class FakeGitLab : public brulion::sync::HttpTransport {
public:
    explicit FakeGitLab(FakeGitHub *github) : m_github(github) { }
    /// Requests translated so far (method and the API path after /api/v4/, decoded).
    QStringList log;
    /// The PRIVATE-TOKEN header of the last request ("" none).
    QByteArray token;
    /// Entries a page of a tree's listing (GitLab's per_page, capped at it).
    int pageSize = 2;
    void send(const brulion::sync::HttpRequest &request, brulion::sync::HttpCallback done) override;

private:
    void project(const QString &repo, const QString &rest, const brulion::sync::HttpRequest &request,
                 brulion::sync::HttpCallback done);
    void treeListing(const QString &repo, const brulion::sync::HttpRequest &request, brulion::sync::HttpCallback done);
    void commitActions(const QString &repo, const QJsonObject &body, brulion::sync::HttpCallback done);
    void putFile(const QString &repo, const QString &path, const QJsonObject &body, brulion::sync::HttpCallback done);
    QString commitOf(const QString &repo, const QString &ref) const;
    FakeGitHub *m_github;
};

} // namespace githubtest
