#include "sync/webdavclient.h"

#include "log/slowscope.h"
#include "sync/pool_p.h"
#include "sync/request_p.h"
#include "sync/url.h"
#include "sync/util_p.h"
#include "util/paths.h"

#include <QPointer>
#include <QRegularExpression>

#include <algorithm>
#include <cmath>
#include <limits>
#include <utility>

using namespace Qt::StringLiterals;

namespace brulion::sync {

namespace {

/// Downloads of unknown size get this many times the base timeout.
constexpr int kUnknownSizeFactor = 10;
/// Bound for creating missing ancestors of the base URL.
constexpr int kMaxBaseDepth = 32;
/// Answers slower than this get an info line in the log (normal mode).
constexpr qint64 kSlowAnswerMs = 5000;
/// The largest answers accepted (HttpRequest::maxBodyBytes). A folder's listing takes some 600
/// bytes for an entry: this is a folder of two hundred thousand files. Every other answer is a
/// status with, at most, an error page.
constexpr qint64 kMaxListingBytes = 128LL * 1024 * 1024;
constexpr qint64 kMaxStatusBytes = 1024 * 1024;
/// What a download may hold above its expected size when that is small (see GetOptions::size).
constexpr qint64 kDownloadSlackBytes = 1024 * 1024;

/// "https://h/a/b/" -> "https://h/a/"; std::nullopt at the root.
std::optional<QString> parentUrl(const QString &url)
{
    static const QRegularExpression re(u"^([a-z][a-z0-9+.-]*://[^/]+)(/.*)$"_s, QRegularExpression::CaseInsensitiveOption);
    const QRegularExpressionMatch m = re.match(url);
    const QString origin = m.hasMatch() ? m.captured(1) : QString();
    const QString path = trimTrailingSlashes(m.hasMatch() ? m.captured(2) : url);
    const qsizetype slash = path.lastIndexOf(u'/');
    if (slash <= 0)
        return std::nullopt;
    return origin + path.left(slash) + u'/';
}

void stopPool(const std::weak_ptr<detail::JobPool> &pool)
{
    if (const std::shared_ptr<detail::JobPool> p = pool.lock())
        p->stop();
}

RemoteEntry entryFor(const VaultPath &path, const DavResource &res)
{
    return RemoteEntry{path, res.isCollection, res.etag, res.mtime, res.isCollection ? 0 : res.size, res.fileId};
}

/// The normalised ETag of an answer: the `first` header, else `second` ("" when neither is sent).
QString etagOf(const HttpResponse &response, QByteArrayView first, QByteArrayView second)
{
    QByteArray etag = response.header(first);
    if (etag.isEmpty())
        etag = response.header(second);
    return normalizeEtag(QString::fromUtf8(etag));
}

} // namespace

/// State of one list() call.
struct WebDavClient::ListRun {
    ListOptions options;
    ListCallback done;
    /// Weak: the pool's idle callback owns this run (a strong pointer would be a cycle).
    std::weak_ptr<detail::JobPool> pool;
    QList<RemoteEntry> entries;
    QSet<VaultPath> seen;
    WebDavError error;
    int foldersDone = 0;
    int foldersKnown = 1; ///< the base folder
};

WebDavClient::WebDavClient(const QString &baseUrl, const QString &username, const QString &password,
                           HttpTransport *transport, QObject *parent)
    : QObject(parent)
    , m_baseUrl(trimTrailingSlashes(baseUrl.trimmed()))
    , m_username(username)
    , m_authorization(basicAuth(username, password))
    , m_secretPassword(password)
    , m_secretToken(QString::fromLatin1(m_authorization.mid(m_authorization.indexOf(' ') + 1)))
    , m_transport(transport)
    , m_basePathname(urlPathname(m_baseUrl))
{
}

WebDavClient::~WebDavClient() = default;

QString WebDavClient::identity() const
{
    return m_username + u'@' + m_baseUrl;
}

void WebDavClient::setTimeout(int msec)
{
    m_timeoutMs = std::max(0, msec);
}

void WebDavClient::setMinBytesPerSecond(qint64 bytesPerSecond)
{
    m_minBytesPerSecond = std::max<qint64>(1, bytesPerSecond);
}

void WebDavClient::setListConcurrency(int count)
{
    m_listConcurrency = std::max(1, count);
}

void WebDavClient::setListLimits(const ListLimits &limits)
{
    m_listLimits.maxDepth = std::max(1, limits.maxDepth);
    m_listLimits.maxEntries = std::max<qsizetype>(1, limits.maxEntries);
}

qint64 WebDavClient::maxDownloadBytes(std::optional<qint64> size)
{
    if (!size || *size < 0)
        return HttpRequest::DefaultMaxBodyBytes;
    // (A size no file has would overflow twice itself: the default bounds it.)
    if (*size >= HttpRequest::DefaultMaxBodyBytes)
        return *size > std::numeric_limits<qint64>::max() / 2 ? std::numeric_limits<qint64>::max() : *size * 2;
    return std::max(*size * 2, *size + kDownloadSlackBytes);
}

void WebDavClient::setLogTag(const QString &tag)
{
    m_logTag = tag;
}

qint64 WebDavClient::idleMs() const
{
    if (m_inFlight.isEmpty() || !m_lastActivity.isValid())
        return 0;
    return m_lastActivity.elapsed();
}

QStringList WebDavClient::inFlight(int max) const
{
    QStringList out;
    for (auto it = m_inFlight.cbegin(); it != m_inFlight.cend() && out.size() < max; ++it)
        out.append(it.value());
    return out;
}

QString WebDavClient::relativePath(const QUrl &url) const
{
    const QString full = url.toString(QUrl::RemoveUserInfo | QUrl::RemoveQuery | QUrl::RemoveFragment);
    const std::optional<QString> rel = relativeTo(urlPathname(full), m_basePathname);
    if (!rel)
        return full;
    if (!rel->isEmpty() && url.path().endsWith(u'/'))
        return *rel + u'/';
    return *rel;
}

// ---------------------------------------------------------------------------------------------
// Operations
// ---------------------------------------------------------------------------------------------

void WebDavClient::test(TestCallback done)
{
    propfind(QString(), 0, [done = std::move(done)](const WebDavError &error, const QList<DavResource> &) {
        done(WebDavTestResult{!error.isError(), error});
    });
}

void WebDavClient::list(const ListOptions &options, ListCallback done)
{
    auto run = std::make_shared<ListRun>();
    run->options = options;
    run->done = std::move(done);
    run->seen.insert(QString());
    const auto pool = std::make_shared<detail::JobPool>(m_listConcurrency, this);
    run->pool = pool;
    m_knownDirs.clear();
    m_remoteNames.clear();
    listDir(run, QString(), true);
    pool->start([this, run] {
        ListResult result;
        result.error = run->error;
        if (!result.error.isError()) {
            result.entries = run->entries;
            std::ranges::sort(result.entries, {}, &RemoteEntry::path);
        }
        detail::post(this, [callback = std::move(run->done), result = std::move(result)] { callback(result); });
    });
}

void WebDavClient::listDir(const std::shared_ptr<ListRun> &run, const QString &raw, bool isBase)
{
    const std::shared_ptr<detail::JobPool> pool = run->pool.lock();
    if (!pool)
        return;
    pool->add([this, run, raw, isBase](const detail::JobPool::Done &jobDone) {
        if (run->error.isError()) {
            jobDone();
            return;
        }
        if (run->options.cancelled && run->options.cancelled()) {
            run->error = WebDavError::make(WebDavErrorCode::Cancelled, u"Listing cancelled"_s, m_baseUrl);
            stopPool(run->pool);
            jobDone();
            return;
        }
        propfindRaw(
                raw, 1,
                [this, run, raw, isBase, jobDone](const WebDavError &error, const QList<DavResource> &resources) {
                    if (!error.isError()) {
                        addListing(run, raw, resources);
                    } else if (isBase
                               || !error.is(WebDavErrorCode::NotFound)) { // a sub-folder deleted meanwhile is skipped
                        if (!run->error.isError())
                            run->error = error;
                        stopPool(run->pool);
                    }
                    jobDone();
                });
    });
}

void WebDavClient::addListing(const std::shared_ptr<ListRun> &run, const QString &raw,
                              const QList<DavResource> &resources)
{
    const VaultPath folder = paths::normalize(raw);
    m_knownDirs.insert(folder);
    ++run->foldersDone;
    const QString requestUrl = joinUrl(m_baseUrl, raw, true);
    const auto giveUp = [this, &run](const QString &what) {
        if (!run->error.isError())
            run->error = WebDavError::make(WebDavErrorCode::Oversized,
                                           u"The server lists %1: no notebook is this large"_s.arg(what), m_baseUrl);
        stopPool(run->pool);
    };
    for (const DavResource &res : resources) {
        const std::optional<QString> rawRel = relativeRaw(res.href, requestUrl);
        if (!rawRel)
            continue;
        const VaultPath path = paths::normalize(*rawRel);
        if (path.isEmpty() || path == folder || run->seen.contains(path))
            continue;
        run->seen.insert(path);
        if (*rawRel != path)
            m_remoteNames.insert(path, *rawRel);
        run->entries.append(entryFor(path, res));
        if (run->entries.size() > m_listLimits.maxEntries) {
            giveUp(u"more than %1 files and folders"_s.arg(m_listLimits.maxEntries));
            return;
        }
        if (!res.isCollection)
            continue;
        m_knownDirs.insert(path);
        if (!(run->options.skipDir && run->options.skipDir(path))) {
            // (The folder is listed itself; what it holds is deeper than any notebook goes.)
            if (path.count(u'/') + 1 >= m_listLimits.maxDepth) {
                giveUp(u"folders more than %1 deep (%2)"_s.arg(m_listLimits.maxDepth).arg(path.left(200)));
                return;
            }
            ++run->foldersKnown;
            listDir(run, *rawRel, false);
        }
    }
    if (run->options.onProgress)
        run->options.onProgress(run->foldersDone, run->foldersKnown, int(run->entries.size()));
}

void WebDavClient::stat(const VaultPath &path, StatCallback done)
{
    const VaultPath p = paths::normalize(path);
    propfind(p, 0, [p, done = std::move(done)](const WebDavError &error, const QList<DavResource> &resources) {
        if (error.isError() && !error.is(WebDavErrorCode::NotFound))
            done(StatResult{std::nullopt, error});
        else if (resources.isEmpty()) // NotFound (propfindRaw passes no resources), or none listed
            done(StatResult{});
        else
            done(StatResult{entryFor(p, resources.first()), {}});
    });
}

void WebDavClient::get(const VaultPath &path, const GetOptions &options, GetCallback done)
{
    const QString url = urlFor(path);
    const int timeoutMs = options.size ? timeoutFor(*options.size) : unknownSizeTimeout();
    // A sink that refused a piece ends the download as the caller's (Cancelled), not the network's.
    auto refused = std::make_shared<bool>(false);
    std::function<bool(QByteArrayView)> sink;
    if (options.sink && m_transport && m_transport->streams()) {
        sink = [refused, keep = options.sink](QByteArrayView piece) {
            if (*refused)
                return false;
            *refused = !keep(piece);
            return !*refused;
        };
    }
    request(
            "GET", url, {}, {}, timeoutMs, maxDownloadBytes(options.size),
            [this, url, refused, streamed = bool(sink), keep = options.sink,
             done = std::move(done)](const HttpResponse &response) {
                const auto cancelled = [&] {
                    done(GetResult{
                            {},
                            {},
                            WebDavError{WebDavErrorCode::Cancelled, 0, u"The download could not be kept"_s, url}});
                };
                if (*refused) {
                    cancelled();
                    return;
                }
                if (const WebDavError error = check(response, "GET", url, {200}); error.isError()) {
                    done(GetResult{{}, {}, error});
                    return;
                }
                if (keep && !streamed) {
                    // A transport that does not stream: the whole body, handed over at once.
                    if (!response.body.isEmpty() && !keep(response.body)) {
                        cancelled();
                        return;
                    }
                    done(GetResult{{}, etagOf(response, "etag", "oc-etag"), {}});
                    return;
                }
                done(GetResult{response.body, etagOf(response, "etag", "oc-etag"), {}});
            },
            {}, sink);
}

void WebDavClient::put(const VaultPath &path, const QByteArray &data, const PutOptions &options, PutCallback done)
{
    putBody(path, PutBody{data, {}, data.size()}, options, std::move(done));
}

void WebDavClient::putFrom(const VaultPath &path, qint64 size, UploadSource source, const PutOptions &options,
                           PutCallback done)
{
    if (!source) {
        fail(WebDavError::make(WebDavErrorCode::Cancelled, u"Nothing to upload"_s, urlFor(path)),
             [done = std::move(done)](const WebDavError &error) { done(PutResult{{}, error}); });
        return;
    }
    putBody(path, PutBody{{}, std::move(source), std::max<qint64>(0, size)}, options, std::move(done));
}

void WebDavClient::putBody(const VaultPath &path, const PutBody &body, const PutOptions &options, PutCallback done)
{
    const VaultPath p = paths::normalize(path);
    if (p.isEmpty()) {
        fail(WebDavError::make(WebDavErrorCode::Http, u"Cannot PUT the base folder"_s, m_baseUrl),
             [done = std::move(done)](const WebDavError &error) { done(PutResult{{}, error}); });
        return;
    }
    auto callback = std::make_shared<PutCallback>(std::move(done));
    auto finish = [this, p, callback, refused = body.refused](const HttpResponse &response) {
        if (!refused->isEmpty()) {
            (*callback)(PutResult{{}, WebDavError{WebDavErrorCode::Cancelled, 0, *refused, urlFor(p)}});
            return;
        }
        if (const WebDavError error = check(response, "PUT", urlFor(p), {200, 201, 204}); error.isError()) {
            (*callback)(PutResult{{}, error});
            return;
        }
        (*callback)(PutResult{etagOf(response, "oc-etag", "etag"), {}});
    };
    ensureParents(p, false, [this, p, body, options, finish, callback](const WebDavError &error) {
        if (error.isError()) {
            (*callback)(PutResult{{}, error});
            return;
        }
        sendPutBody(p, body, options, [this, p, body, options, finish, callback](const HttpResponse &response) {
            if (response.status != 409) {
                finish(response);
                return;
            }
            // The parent folder is missing after all (deleted by someone else): create, retry once.
            ensureParents(p, true, [this, p, body, options, finish, callback](const WebDavError &retryError) {
                if (retryError.isError()) {
                    (*callback)(PutResult{{}, retryError});
                    return;
                }
                sendPutBody(p, body, options, finish);
            });
        });
    });
}

void WebDavClient::remove(const VaultPath &path, const RemoveOptions &options, DoneCallback done)
{
    const VaultPath p = paths::normalize(path);
    if (p.isEmpty()) {
        fail(WebDavError::make(WebDavErrorCode::Http, u"Refusing to DELETE the base folder"_s, m_baseUrl),
             std::move(done));
        return;
    }
    const QString url = urlFor(p);
    Headers headers;
    if (!options.ifMatch.isEmpty())
        headers.emplaceBack("If-Match", quoteEtag(options.ifMatch).toUtf8());
    request("DELETE", url, headers, {}, m_timeoutMs, kMaxStatusBytes,
            [this, p, url, done = std::move(done)](const HttpResponse &response) {
                if (response.status == 404) {
                    done({});
                    return;
                }
                if (const WebDavError error = check(response, "DELETE", url, {200, 202, 204}); error.isError()) {
                    done(error);
                    return;
                }
                forgetKnown(p);
                done({});
            });
}

void WebDavClient::move(const VaultPath &from, const VaultPath &to, const MoveOptions &options, DoneCallback done)
{
    const VaultPath p = paths::normalize(from);
    const VaultPath q = paths::normalize(to);
    if (p.isEmpty() || q.isEmpty()) {
        fail(WebDavError::make(WebDavErrorCode::Http, u"Refusing to MOVE the base folder"_s, m_baseUrl),
             std::move(done));
        return;
    }
    if (p == q || q.startsWith(p + u'/')) {
        fail(WebDavError::make(WebDavErrorCode::Http, u"Refusing to MOVE %1 into itself"_s.arg(p), m_baseUrl),
             std::move(done));
        return;
    }
    ensureParents(q, false, [this, p, q, options, done = std::move(done)](const WebDavError &parentError) {
        if (parentError.isError()) {
            done(parentError);
            return;
        }
        const QString url = urlFor(p, options.folder);
        const QString spelledTo = serverName(q);
        const QString destination = joinUrl(m_baseUrl, spelledTo, options.folder);
        const Headers headers = {
                {"Destination", destination.toUtf8()},
                {"Overwrite", options.overwrite ? "T" : "F"},
        };
        request("MOVE", url, headers, {}, m_timeoutMs, kMaxStatusBytes,
                [this, p, q, spelledTo, url, done](const HttpResponse &response) {
                    if (const WebDavError error = check(response, "MOVE", url, {201, 204}); error.isError()) {
                        done(error);
                        return;
                    }
                    rebaseKnown(p, q, spelledTo);
                    done({});
                });
    });
}

void WebDavClient::listFolder(const VaultPath &path, ListCallback done)
{
    const VaultPath folder = paths::normalize(path);
    const QString raw = serverName(folder);
    propfindRaw(
            raw, 1,
            [this, folder, raw, done = std::move(done)](const WebDavError &error, const QList<DavResource> &resources) {
                ListResult result;
                result.error = error;
                if (error.isError()) {
                    done(result);
                    return;
                }
                // Callers decide from this answer that a folder is empty (and DELETE it with
                // everything in it): an entry that cannot be named as a child of the folder
                // (an href elsewhere, a name such as "\" that collapses onto the folder) is not
                // skipped but fails the listing, and so does a second entry for the folder.
                const QString requestUrl = joinUrl(m_baseUrl, raw, true);
                const QString childPrefix = folder.isEmpty() ? QString() : folder + u'/';
                bool self = false;
                for (const DavResource &res : resources) {
                    const std::optional<QString> rawRel = relativeRaw(res.href, requestUrl);
                    const VaultPath child = rawRel ? paths::normalize(*rawRel) : QString();
                    if (rawRel && child == folder && !std::exchange(self, true))
                        continue; // the folder itself
                    if (!rawRel || child == folder || !child.startsWith(childPrefix)) {
                        const QString message = u"PROPFIND %1: an entry that is not a child of the folder (%2)"_s;
                        result.error =
                                WebDavError::make(WebDavErrorCode::Parse, message.arg(folder, res.href), requestUrl);
                        result.entries.clear();
                        break;
                    }
                    result.entries.append(entryFor(child, res));
                }
                std::ranges::sort(result.entries, {}, &RemoteEntry::path);
                done(result);
            });
}

void WebDavClient::mkcol(const VaultPath &path, DoneCallback done)
{
    const VaultPath p = paths::normalize(path);
    const QString url = urlFor(p, true);
    request("MKCOL", url, {}, {}, m_timeoutMs, kMaxStatusBytes,
            [this, p, url, done = std::move(done)](const HttpResponse &response) {
                if (const WebDavError error = mkcolResult(response, url); error.isError()) {
                    done(error);
                    return;
                }
                m_knownDirs.insert(p);
                done({});
            });
}

void WebDavClient::mkdirs(const VaultPath &path, DoneCallback done)
{
    const VaultPath p = paths::normalize(path);
    if (p.isEmpty()) {
        ensureBase(std::move(done));
        return;
    }
    // ensureParents() creates the folders of a file path: "<p>/" names a file inside <p>.
    ensureParents(p + u'/', false, std::move(done));
}

void WebDavClient::ensureBase(DoneCallback done)
{
    mkcolUrl(m_baseUrl + u'/', 0, [this, done = std::move(done)](const WebDavError &error) {
        if (!error.isError())
            m_knownDirs.insert(QString());
        done(error);
    });
}

// ---------------------------------------------------------------------------------------------
// Internals
// ---------------------------------------------------------------------------------------------

QString WebDavClient::serverName(const VaultPath &path) const
{
    if (const auto it = m_remoteNames.constFind(path); it != m_remoteNames.cend())
        return *it;
    // A new file or folder inside a folder the server spells differently (NFD): keep that
    // folder's spelling, else a normalisation-sensitive server sees a missing parent (409).
    for (qsizetype slash = path.lastIndexOf(u'/'); slash > 0; slash = path.lastIndexOf(u'/', slash - 1)) {
        if (const auto it = m_remoteNames.constFind(path.left(slash)); it != m_remoteNames.cend())
            return *it + path.mid(slash);
    }
    return path;
}

QString WebDavClient::urlFor(const VaultPath &path, bool dir) const
{
    return joinUrl(m_baseUrl, serverName(paths::normalize(path)), dir);
}

std::optional<QString> WebDavClient::versionsUrl(const QString &fileId) const
{
    QUrl url(m_baseUrl);
    const QString path = url.path(QUrl::FullyEncoded);
    const qsizetype at = path.indexOf(u"/dav/files/"_s);
    const QString user = at < 0 ? QString() : path.mid(at + 11).section(u'/', 0, 0);
    if (user.isEmpty() || fileId.isEmpty())
        return std::nullopt;
    url.setPath(path.left(at) + u"/dav/versions/"_s + user + u"/versions/"_s
                        + QString::fromLatin1(QUrl::toPercentEncoding(fileId)),
                QUrl::TolerantMode);
    return url.toString(QUrl::FullyEncoded);
}

void WebDavClient::versions(const VaultPath &path, VersionsCallback done)
{
    QPointer<WebDavClient> self(this);
    stat(path, [self, done = std::move(done)](const StatResult &file) {
        if (!self)
            return;
        if (file.error.isError() || !file.entry) {
            done(VersionsResult{{},
                                true,
                                file.error.isError()
                                        ? file.error
                                        : WebDavError{WebDavErrorCode::NotFound, 404, u"No such file"_s, {}}});
            return;
        }
        const std::optional<QString> url = self->versionsUrl(file.entry->fileId);
        if (!url) {
            done(VersionsResult{{}, false, {}});
            return;
        }
        self->listVersions(*url, done);
    });
}

namespace {

/// The versions a listing of a file's versions folder names, newest first (the folder left out).
QList<FileVersion> versionsOf(const QList<DavResource> &resources)
{
    QList<FileVersion> versions;
    for (const DavResource &r : resources) {
        const QString name =
                QUrl::fromPercentEncoding(r.href.section(u'/', -1, -1, QString::SectionSkipEmpty).toUtf8());
        if (!r.isCollection && !name.isEmpty())
            versions.append(FileVersion{name, r.mtime, r.size, r.versionAuthor});
    }
    std::ranges::sort(versions, std::greater<>(), &FileVersion::mtime);
    return versions;
}

} // namespace

void WebDavClient::listVersions(const QString &url, VersionsCallback done)
{
    const Headers headers = {{"Depth", "1"}, {"Content-Type", "application/xml; charset=utf-8"}};
    request("PROPFIND", url + u'/', headers, versionsPropfindBody(), m_timeoutMs, kMaxListingBytes,
            [this, url, done = std::move(done)](const HttpResponse &response) {
                // (No versions app there: the folder is not found — none kept, not an error.)
                if (response.status == 404 || response.status == 405) {
                    done(VersionsResult{{}, false, {}});
                    return;
                }
                if (const WebDavError error = check(response, "PROPFIND", url, {207}); error.isError()) {
                    done(VersionsResult{{}, true, error});
                    return;
                }
                const MultistatusResult parsed = parseMultistatus(response.body);
                if (!parsed.ok()) {
                    done(VersionsResult{
                            {}, true, WebDavError{WebDavErrorCode::Parse, response.status, parsed.error, url}});
                    return;
                }
                done(VersionsResult{versionsOf(parsed.resources), true, {}});
            });
}

void WebDavClient::getVersion(const VaultPath &path, const QString &id, GetCallback done)
{
    QPointer<WebDavClient> self(this);
    stat(path, [self, id, done = std::move(done)](const StatResult &file) {
        if (!self)
            return;
        const std::optional<QString> url = file.entry ? self->versionsUrl(file.entry->fileId) : std::nullopt;
        if (!url) {
            done(GetResult{{},
                           {},
                           file.error.isError()
                                   ? file.error
                                   : WebDavError{WebDavErrorCode::NotFound, 404, u"No such version"_s, {}}});
            return;
        }
        const QString versionUrl = *url + u'/' + QString::fromLatin1(QUrl::toPercentEncoding(id));
        self->request("GET", versionUrl, {}, {}, self->unknownSizeTimeout(), maxDownloadBytes(std::nullopt),
                      [self, versionUrl, done](const HttpResponse &response) {
                          if (!self)
                              return;
                          const WebDavError error = self->check(response, "GET", versionUrl, {200});
                          done(GetResult{error.isError() ? QByteArray() : response.body, {}, error});
                      });
    });
}

std::optional<QString> WebDavClient::relativeRaw(const QString &href, const QString &requestUrl) const
{
    return relativeTo(hrefPathname(href, requestUrl), m_basePathname);
}

int WebDavClient::unknownSizeTimeout() const
{
    const qint64 ms = qint64(m_timeoutMs) * kUnknownSizeFactor;
    return static_cast<int>(std::min<qint64>(ms, std::numeric_limits<int>::max()));
}

int WebDavClient::timeoutFor(qint64 bytes) const
{
    if (m_timeoutMs <= 0)
        return 0;
    const double extra = std::ceil(static_cast<double>(std::max<qint64>(0, bytes)) * 1000.0
                                   / static_cast<double>(m_minBytesPerSecond));
    const double total = static_cast<double>(m_timeoutMs) + extra;
    return total >= std::numeric_limits<int>::max() ? std::numeric_limits<int>::max() : static_cast<int>(total);
}

void WebDavClient::request(const QByteArray &method, const QString &url, const Headers &headers, const QByteArray &body,
                           int timeoutMs, qint64 maxBodyBytes, ResponseCallback done,
                           std::shared_ptr<QIODevice> bodyDevice, std::function<bool(QByteArrayView)> sink)
{
    HttpRequest req;
    req.method = method;
    req.url = QUrl(url, QUrl::TolerantMode);
    req.headers = {{"Authorization", m_authorization}, {"X-Requested-With", "XMLHttpRequest"}};
    req.headers += headers;
    req.body = body;
    req.bodyDevice = std::move(bodyDevice);
    req.bodySink = std::move(sink);
    req.timeoutMs = timeoutMs;
    req.maxBodyBytes = maxBodyBytes;
    const quint64 id = ++m_nextRequestId;
    if (m_inFlight.isEmpty())
        m_lastActivity.start(); // idle time counts from the first open request
    m_inFlight.insert(id, shownRequest(method, req.url));
    req.onProgress = [self = QPointer<WebDavClient>(this)](qint64, qint64) {
        if (self)
            self->m_lastActivity.start();
    };
    detail::sendRequest(m_transport, this, req, std::move(done), [this, id](const HttpExchange &exchange) {
        m_inFlight.remove(id);
        m_lastActivity.start();
        logExchange(exchange);
        Q_EMIT exchanged(exchange);
    });
}

QString WebDavClient::shownRequest(const QByteArray &method, const QUrl &url) const
{
    const QString path = relativePath(url);
    return QString::fromLatin1(method) + u' ' + (path.isEmpty() ? u"(base)"_s : path);
}

QString WebDavClient::logPrefix() const
{
    return m_logTag.isEmpty() ? QString() : m_logTag + u' ';
}

void WebDavClient::logExchange(const HttpExchange &exchange) const
{
    const QString prefix = logPrefix();
    const QString what = shownRequest(exchange.method, exchange.url);
    if (exchange.status == 0) {
        if (exchange.timedOut) {
            qCWarning(detail::lcNet).noquote()
                    << u"%1%2 timed out after %3"_s.arg(prefix, what, logging::formatMs(exchange.elapsedMs));
        } else {
            qCWarning(detail::lcNet).noquote() << u"%1%2 failed after %3: %4"_s.arg(
                    prefix, what, logging::formatMs(exchange.elapsedMs),
                    exchange.networkError.isEmpty() ? u"no response"_s : exchange.networkError);
        }
        return;
    }
    if (exchange.elapsedMs >= kSlowAnswerMs) {
        qCInfo(detail::lcNet).noquote() << u"%1slow answer: %2 -> %3 in %4 (%5)"_s.arg(
                prefix, what, QString::number(exchange.status), logging::formatMs(exchange.elapsedMs),
                logging::formatBytes(exchange.bytesSent + exchange.bytesReceived));
        return;
    }
    if (!detail::lcNet().isDebugEnabled())
        return;
    QString details = u"sent %1, received %2"_s.arg(logging::formatBytes(exchange.bytesSent),
                                                    logging::formatBytes(exchange.bytesReceived));
    if (!exchange.protocol.isEmpty())
        details += u", "_s + QString::fromLatin1(exchange.protocol);
    qCDebug(detail::lcNet).noquote() << u"%1%2 -> %3 in %4 (%5)"_s.arg(prefix, what, QString::number(exchange.status),
                                                                       logging::formatMs(exchange.elapsedMs), details);
}

WebDavError WebDavClient::check(const HttpResponse &response, const QByteArray &method, const QString &url,
                                std::initializer_list<int> ok) const
{
    if (response.status == 0) {
        if (response.tooLarge)
            return WebDavError{WebDavErrorCode::Oversized, 0, response.networkError, url};
        if (response.timedOut)
            return WebDavError{WebDavErrorCode::Timeout, 0, response.networkError, url};
        const QString reason = response.networkError.isEmpty() ? u"no response"_s : response.networkError;
        return WebDavError{WebDavErrorCode::Network, 0,
                           u"%1 %2 failed: %3"_s.arg(QString::fromLatin1(method), url, reason), url};
    }
    if (std::ranges::find(ok, response.status) != ok.end())
        return {};
    QString message = u"%1 %2 failed: HTTP %3"_s.arg(QString::fromLatin1(method), url, QString::number(response.status));
    if (!response.reason.isEmpty())
        message += u" ("_s + response.reason + u')';
    return WebDavError::fromStatus(response.status, message, url);
}

WebDavError WebDavClient::mkcolResult(const HttpResponse &response, const QString &url) const
{
    return response.status == 405 ? WebDavError() : check(response, "MKCOL", url, {200, 201});
}

void WebDavClient::propfindRaw(const QString &rawPath, int depth, PropfindCallback done)
{
    const QString url = joinUrl(m_baseUrl, rawPath, true);
    const Headers headers = {
            {"Depth", QByteArray::number(depth)},
            {"Content-Type", "application/xml; charset=utf-8"},
    };
    request("PROPFIND", url, headers, propfindBody(), m_timeoutMs, kMaxListingBytes,
            [this, url, done = std::move(done)](const HttpResponse &response) {
                if (const WebDavError error = check(response, "PROPFIND", url, {200, 207}); error.isError()) {
                    done(error, {});
                    return;
                }
                const MultistatusResult parsed = parseMultistatus(response.body);
                if (!parsed.ok()) {
                    qCInfo(detail::lcNet).noquote()
                            << u"%1%2 -> %3 %4: not a WebDAV answer (a login page? check the server address)"_s.arg(
                                       logPrefix(), shownRequest("PROPFIND", QUrl(url, QUrl::TolerantMode)),
                                       QString::number(response.status),
                                       QString::fromLatin1(response.header("content-type").left(60)));
                    done(WebDavError{WebDavErrorCode::Parse, response.status, parsed.error, url}, {});
                    return;
                }
                done({}, parsed.resources);
            });
}

void WebDavClient::propfind(const VaultPath &path, int depth, PropfindCallback done)
{
    propfindRaw(serverName(paths::normalize(path)), depth, std::move(done));
}

void WebDavClient::sendPut(const VaultPath &path, const QByteArray &data, const PutOptions &options,
                           ResponseCallback done)
{
    sendPutBody(path, PutBody{data, {}, data.size()}, options, std::move(done));
}

void WebDavClient::sendPutBody(const VaultPath &path, const PutBody &body, const PutOptions &options,
                               ResponseCallback done)
{
    Headers headers = {{"Content-Type", "application/octet-stream"}};
    if (!options.ifMatch.isEmpty())
        headers.emplaceBack("If-Match", quoteEtag(options.ifMatch).toUtf8());
    if (options.ifNoneMatch)
        headers.emplaceBack("If-None-Match", "*");
    if (options.mtime)
        headers.emplaceBack("X-OC-MTime", QByteArray::number(static_cast<qint64>(std::floor(*options.mtime / 1000.0))));
    if (!body.source) {
        request("PUT", urlFor(path), headers, body.data, timeoutFor(body.data.size()), kMaxStatusBytes,
                std::move(done));
        return;
    }
    // Opened for this attempt; a file that cannot be read, or is not the size it was, is no upload.
    const auto refuse = [this, &body, &done](const QString &why) {
        *body.refused = why;
        detail::post(this, [done = std::move(done), why] {
            HttpResponse response;
            response.networkError = why;
            done(response);
        });
    };
    QString error;
    std::unique_ptr<QIODevice> device = body.source(&error);
    if (!device) {
        refuse(error.isEmpty() ? u"The file to upload cannot be read"_s : error);
        return;
    }
    if (device->size() != body.size) {
        refuse(u"The file to upload changed its size (%1 bytes, not %2)"_s.arg(device->size()).arg(body.size));
        return;
    }
    if (m_transport && m_transport->streams()) {
        request("PUT", urlFor(path), headers, {}, timeoutFor(body.size), kMaxStatusBytes, std::move(done),
                std::shared_ptr<QIODevice>(std::move(device)));
        return;
    }
    // A transport that does not stream: read whole, as put() would have been given it.
    const QByteArray data = device->readAll();
    if (data.size() != body.size) {
        refuse(u"The file to upload cannot be read: %1"_s.arg(device->errorString()));
        return;
    }
    request("PUT", urlFor(path), headers, data, timeoutFor(data.size()), kMaxStatusBytes, std::move(done));
}

void WebDavClient::ensureParents(const VaultPath &path, bool force, DoneCallback done)
{
    QStringList segments = path.split(u'/');
    segments.removeLast();
    ensureParentsFrom(segments, 0, QString(), force, path, std::move(done));
}

void WebDavClient::ensureParentsFrom(const QStringList &segments, int index, QString dir, bool force,
                                     const VaultPath &path, DoneCallback done)
{
    for (; index < segments.size(); ++index) {
        dir = dir.isEmpty() ? segments.at(index) : dir + u'/' + segments.at(index);
        if (force || !m_knownDirs.contains(dir))
            break;
    }
    if (index >= segments.size()) {
        done({});
        return;
    }
    const QString url = urlFor(dir, true);
    request("MKCOL", url, {}, {}, m_timeoutMs, kMaxStatusBytes,
            [this, segments, index, dir, force, path, url, done = std::move(done)](const HttpResponse &response) {
                if (response.status == 409 && !force) {
                    // A folder above is missing although we thought it existed: start over.
                    ensureParents(path, true, done);
                    return;
                }
                if (const WebDavError error = mkcolResult(response, url); error.isError()) {
                    done(error);
                    return;
                }
                m_knownDirs.insert(dir);
                ensureParentsFrom(segments, index + 1, dir, force, path, done);
            });
}

void WebDavClient::mkcolUrl(const QString &url, int depth, DoneCallback done)
{
    request("MKCOL", url, {}, {}, m_timeoutMs, kMaxStatusBytes,
            [this, url, depth, done = std::move(done)](const HttpResponse &response) {
                // 409: the parent is missing — create it first (bounded), then retry.
                const std::optional<QString> parent =
                        response.status == 409 && depth < kMaxBaseDepth ? parentUrl(url) : std::nullopt;
                if (!parent) {
                    done(mkcolResult(response, url));
                    return;
                }
                mkcolUrl(*parent, depth + 1, [this, url, done](const WebDavError &error) {
                    if (error.isError()) {
                        done(error);
                        return;
                    }
                    request("MKCOL", url, {}, {}, m_timeoutMs, kMaxStatusBytes,
                            [this, url, done](const HttpResponse &retry) { done(mkcolResult(retry, url)); });
                });
            });
}

void WebDavClient::rebaseKnown(const VaultPath &from, const VaultPath &to, const QString &spelledTo)
{
    const QString spelledFrom = serverName(from);
    const auto within = [&from](const QString &path) { return path == from || path.startsWith(from + u'/'); };
    QSet<QString> dirs;
    for (const QString &dir : std::as_const(m_knownDirs))
        dirs.insert(within(dir) ? to + dir.mid(from.size()) : dir);
    m_knownDirs = dirs;
    QHash<VaultPath, QString> names;
    for (const auto &[path, spelledPath] : std::as_const(m_remoteNames).asKeyValueRange()) {
        if (!within(path)) {
            names.insert(path, spelledPath);
            continue;
        }
        const VaultPath key = to + path.mid(from.size());
        const QString spelled = spelledTo + spelledPath.mid(spelledFrom.size());
        if (spelled != key)
            names.insert(key, spelled);
    }
    if (spelledTo != to)
        names.insert(to, spelledTo);
    m_remoteNames = names;
}

void WebDavClient::forgetKnown(const VaultPath &path)
{
    const QString prefix = path + u'/';
    m_knownDirs.removeIf([&](const QString &dir) { return dir == path || dir.startsWith(prefix); });
    m_remoteNames.removeIf([&](const QHash<VaultPath, QString>::iterator it) {
        return it.key() == path || it.key().startsWith(prefix);
    });
}

void WebDavClient::fail(const WebDavError &error, DoneCallback done)
{
    detail::post(this, [error, done = std::move(done)] { done(error); });
}

} // namespace brulion::sync
