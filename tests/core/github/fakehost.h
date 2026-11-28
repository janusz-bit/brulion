// What the fake Git hosts of the github module's tests share (FakeForgejo, FakeGitLab): each
// answers its API by translating a request to FakeGitHub's on the same object store.
#pragma once

#include "fakegithub.h"

#include <QJsonObject>
#include <QJsonValue>

namespace githubtest {

/// A JSON answer (an object or an array) with `status`.
brulion::sync::HttpResponse jsonAnswer(int status, const QJsonValue &value);
/// The object in an answer's body.
QJsonObject objectOf(const brulion::sync::HttpResponse &response);
/// `method` of `path` (after https://api.github.com/) asked of `github` with its token.
void askGitHub(FakeGitHub *github, const QByteArray &method, const QString &path, const QByteArray &body,
               std::function<void(const brulion::sync::HttpResponse &)> then, const QByteArray &accept = {});

} // namespace githubtest
