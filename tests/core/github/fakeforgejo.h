// A Forgejo server for the github module's tests: the REST API (/api/v1) ForgejoClient uses,
// answered by translating each request to FakeGitHub's on the same object store — repositories,
// branches (their commit's id), commits (their tree), recursive trees, the contents API, blobs (as
// base64), a file's commits, raw files — and ChangeFiles (POST …/contents) as GitHub's blobs, tree,
// commit and branch move, refusing (422) a file whose blob is no longer the one named (`sha`).
#pragma once

#include "fakegithub.h"

namespace githubtest {

class FakeForgejo : public brulion::sync::HttpTransport {
public:
    explicit FakeForgejo(FakeGitHub *github) : m_github(github) { }
    /// Requests translated so far (method and the API path after /api/v1/).
    QStringList log;
    void send(const brulion::sync::HttpRequest &request, brulion::sync::HttpCallback done) override;

private:
    void github(const QByteArray &method, const QString &path, const QByteArray &body,
                std::function<void(const brulion::sync::HttpResponse &)> then, const QByteArray &accept = {});
    void changeFiles(const QString &repo, const QJsonObject &body, brulion::sync::HttpCallback done);
    FakeGitHub *m_github;
};

} // namespace githubtest
