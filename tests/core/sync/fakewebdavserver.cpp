#include "fakewebdavserver.h"

#include "sync/davxml.h"
#include "sync/url.h"

#include <QDateTime>
#include <QIODevice>
#include <QLocale>
#include <QStringList>
#include <QTimeZone>
#include <QTimer>
#include <QUrl>

using namespace Qt::StringLiterals;

namespace synctest {

namespace {

QString encodeHref(const QString &path)
{
    QStringList parts = path.split(u'/');
    for (QString &part : parts) {
        if (!part.isEmpty())
            part = QString::fromLatin1(QUrl::toPercentEncoding(part));
    }
    return parts.join(u'/');
}

QString decodePath(const QUrl &url)
{
    QStringList parts = url.path(QUrl::FullyEncoded).split(u'/');
    for (QString &part : parts)
        part = QUrl::fromPercentEncoding(part.toLatin1());
    QString path = parts.join(u'/');
    while (path.size() > 1 && path.endsWith(u'/'))
        path.chop(1);
    return path.isEmpty() ? u"/"_s : path;
}

QString parentOf(const QString &path)
{
    return path.left(qMax<qsizetype>(0, path.lastIndexOf(u'/')));
}

QString unquote(const QByteArray &etag)
{
    QString s = QString::fromUtf8(etag).trimmed();
    if (s.startsWith(u"W/"_s))
        s = s.mid(2);
    if (s.size() >= 2 && s.startsWith(u'"') && s.endsWith(u'"'))
        s = s.mid(1, s.size() - 2);
    return s;
}

QString escapeXml(QString s)
{
    return s.replace(u'&', u"&amp;"_s).replace(u'<', u"&lt;"_s).replace(u'>', u"&gt;"_s).replace(u'"', u"&quot;"_s);
}

QByteArray quoted(const QString &etag)
{
    return "\"" + etag.toUtf8() + "\"";
}

HttpResponse response(int status, const QByteArray &body = {}, QHash<QByteArray, QByteArray> headers = {})
{
    HttpResponse r;
    r.status = status;
    r.body = body;
    r.headers = std::move(headers);
    return r;
}

} // namespace

QByteArray FakeWebDavServer::LoggedRequest::header(QByteArrayView name) const
{
    for (const auto &[key, value] : headers) {
        if (key.compare(name, Qt::CaseInsensitive) == 0)
            return value;
    }
    return {};
}

FakeWebDavServer::FakeWebDavServer()
    : FakeWebDavServer(Options())
{
}

FakeWebDavServer::FakeWebDavServer(Options options, QObject *parent)
    : QObject(parent)
    , m_options(std::move(options))
{
    // The user's root and its ancestors exist.
    mkdirs(m_options.root);
}

FakeWebDavServer::~FakeWebDavServer() = default;

HttpResponse FakeWebDavServer::noResponse()
{
    return response(-1);
}

HttpResponse FakeWebDavServer::status(int code)
{
    return response(code);
}

qint64 FakeWebDavServer::now() const
{
    if (m_options.now)
        return m_options.now();
    return QDateTime(QDate(2026, 10, 14), QTime(8, 0), QTimeZone::UTC).toMSecsSinceEpoch();
}

QString FakeWebDavServer::url(const QString &folder) const
{
    QString out = m_options.origin + m_options.root;
    if (!folder.isEmpty())
        out += u'/' + encodeHref(folder);
    return out;
}

QString FakeWebDavServer::abs(const QString &rel) const
{
    return rel.isEmpty() ? m_options.root : m_options.root + u'/' + rel;
}

void FakeWebDavServer::send(const HttpRequest &sent, HttpCallback done)
{
    HttpRequest request = sent;
    if (request.bodyDevice) {
        if (!m_options.streams)
            qFatal("A body device for a transport that does not stream");
        // Read in pieces as a network transport sends it (the server keeps all, as servers do).
        QByteArray body;
        for (;;) {
            const QByteArray piece = request.bodyDevice->read(m_options.streamPiece);
            if (piece.isEmpty())
                break;
            body += piece;
        }
        request.body = body;
        request.bodyDevice.reset();
    } else {
        m_largestPayload = std::max(m_largestPayload, request.body.size());
    }
    const QString path = decodePath(request.url);
    m_log.append(LoggedRequest{request.method, path, request.headers});
    std::optional<HttpResponse> answer;
    const QList<Hook> current = hooks; // hooks may add hooks
    for (const Hook &hook : current) {
        if ((answer = hook(request, path)))
            break;
    }
    if (!answer)
        answer = handle(request, path);
    if (answer->status == -1)
        return; // stalled: never answers
    const QByteArray method = request.method;
    const int inFlight = ++m_inFlight[method];
    m_peak[method] = qMax(m_peak.value(method), inFlight);
    const bool streamOut = m_options.streams && request.bodySink && answer->status >= 200 && answer->status < 300;
    const qint64 dropAfter = streamOut && !m_dropSuffix.isNull() && path.endsWith(m_dropSuffix) ? m_dropAfter : -1;
    if (!streamOut)
        m_largestPayload = std::max(m_largestPayload, answer->body.size());
    QTimer::singleShot(m_latency.value(method), this,
                       [this, method, done = std::move(done), r = *answer, streamOut, dropAfter,
                        sink = request.bodySink, piece = m_options.streamPiece]() mutable {
                           --m_inFlight[method];
                           if (streamOut) {
                               const QByteArray body = std::exchange(r.body, {});
                               const qint64 end =
                                       dropAfter >= 0 ? std::min<qint64>(dropAfter, body.size()) : body.size();
                               for (qint64 at = 0; at < end; at += piece) {
                                   if (!sink(QByteArrayView(body).sliced(at, std::min(piece, end - at)))) {
                                       HttpResponse stopped;
                                       stopped.networkError = u"Operation canceled"_s;
                                       done(stopped);
                                       return;
                                   }
                               }
                               if (end < body.size()) {
                                   HttpResponse dropped;
                                   dropped.networkError = u"Connection closed"_s;
                                   done(dropped);
                                   return;
                               }
                           }
                           done(r);
                       });
}

HttpResponse FakeWebDavServer::handle(const HttpRequest &request, const QString &path)
{
    if (request.header("authorization") != brulion::sync::basicAuth(m_options.username, m_options.password))
        return response(401, "Unauthorized");
    if (m_options.versions && path.startsWith(u"/remote.php/dav/versions/"_s))
        return versions(request, path);
    if (!path.startsWith(m_options.root))
        return response(404);
    if (request.method == "PROPFIND")
        return propfind(request, path);
    if (request.method == "GET")
        return get(path);
    if (request.method == "PUT")
        return put(request, path);
    if (request.method == "DELETE")
        return del(request, path);
    if (request.method == "MKCOL")
        return mkcol(path);
    if (request.method == "MOVE")
        return move(request, path);
    return response(405);
}

HttpResponse FakeWebDavServer::propfind(const HttpRequest &request, const QString &path) const
{
    const QByteArray depth = request.hasHeader("depth") ? request.header("depth") : QByteArray("infinity");
    if (depth == "infinity")
        return response(403, "Depth infinity not allowed");
    const auto found = m_nodes.constFind(path);
    if (found == m_nodes.cend())
        return response(404);
    QList<std::pair<QString, Node>> items{{path, *found}};
    if (depth == "1" && found->isDir) {
        for (auto it = m_nodes.cbegin(); it != m_nodes.cend(); ++it) {
            if (it.key() != path && parentOf(it.key()) == path)
                items.append({it.key(), it.value()});
        }
    }
    const QString &prefix = m_options.prefix;
    const QString p = prefix.isEmpty() ? QString() : prefix + u':';
    const QString ns = prefix.isEmpty() ? u"xmlns=\"DAV:\""_s : u"xmlns:%1=\"DAV:\""_s.arg(prefix);
    QString body;
    for (const auto &[key, node] : items) {
        const QString hrefPath = encodeHref(key) + (node.isDir ? u"/"_s : QString());
        const QString href = m_options.fullUrlHrefs ? m_options.origin + hrefPath : hrefPath;
        const QString modified = QLocale::c().toString(QDateTime::fromMSecsSinceEpoch(node.mtime, QTimeZone::UTC),
                                                       u"ddd, dd MMM yyyy HH:mm:ss 'GMT'"_s);
        const QString etag = m_options.noEtags ? QString()
                                               : u"<%1getetag>&quot;%2&quot;</%1getetag>"_s.arg(p, node.etag);
        const QString lastModified = u"<%1getlastmodified>%2</%1getlastmodified>"_s.arg(p, modified);
        QString props;
        QString missing;
        QString fileId;
        if (m_options.fileIds)
            fileId = u"<oc:fileid>%1</oc:fileid>"_s.arg(node.fileId);
        else if (m_options.fileIdsUnknown)
            missing += u"<%1propstat><%1prop><oc:fileid/></%1prop><%1status>HTTP/1.1 404 Not Found</%1status></%1propstat>"_s
                               .arg(p);
        if (node.isDir) {
            props = lastModified + u"<%1resourcetype><%1collection/></%1resourcetype>"_s.arg(p) + etag;
            missing += u"<%1propstat><%1prop><%1getcontentlength/></%1prop><%1status>HTTP/1.1 404 Not Found</%1status></%1propstat>"_s
                          .arg(p);
        } else {
            props = lastModified + u"<%1getcontentlength>%2</%1getcontentlength><%1resourcetype/>"_s.arg(p).arg(node.data.size())
                + etag;
        }
        props += fileId;
        body += u"<%1response><%1href>%2</%1href><%1propstat><%1prop>%3</%1prop><%1status>HTTP/1.1 200 OK</%1status></%1propstat>%4</%1response>"_s
                    .arg(p, escapeXml(href), props, missing);
    }
    const QString xml = u"<?xml version=\"1.0\"?>\n<%1multistatus %2 xmlns:s=\"http://sabredav.org/ns\" xmlns:oc=\"http://owncloud.org/ns\">%3</%1multistatus>"_s
                            .arg(p, ns, body);
    return response(207, xml.toUtf8(), {{"content-type", "application/xml; charset=utf-8"}});
}

HttpResponse FakeWebDavServer::get(const QString &path) const
{
    const auto node = m_nodes.constFind(path);
    if (node == m_nodes.cend())
        return response(404);
    if (node->isDir)
        return response(405);
    QHash<QByteArray, QByteArray> headers{{"content-length", QByteArray::number(node->data.size())}};
    if (!m_options.noEtags)
        headers.insert("etag", quoted(node->etag));
    return response(200, node->data, headers);
}

HttpResponse FakeWebDavServer::put(const HttpRequest &request, const QString &path)
{
    const auto node = m_nodes.constFind(path);
    const bool exists = node != m_nodes.cend();
    const auto parent = m_nodes.constFind(parentOf(path));
    if (parent == m_nodes.cend() || !parent->isDir)
        return response(409, "Parent missing");
    if (exists && node->isDir)
        return response(405);
    if (request.hasHeader("if-match") && (!exists || unquote(request.header("if-match")) != node->etag))
        return response(412);
    if (request.header("if-none-match") == "*" && exists)
        return response(412);
    const QString etag = nextEtag();
    const int status = exists ? 204 : 201;
    const QString id = exists ? node->fileId : nextFileId(); // Nextcloud keeps it on overwrite
    if (exists)
        keepVersion(*node);
    m_nodes.insert(path, Node{false, request.body, now(), etag, id, m_options.username});
    QHash<QByteArray, QByteArray> headers;
    if (m_options.putEtag && !m_options.noEtags) {
        headers.insert("etag", quoted(etag));
        headers.insert("oc-etag", quoted(etag));
    }
    return response(status, {}, headers);
}

HttpResponse FakeWebDavServer::del(const HttpRequest &request, const QString &path)
{
    const auto node = m_nodes.constFind(path);
    if (node == m_nodes.cend())
        return response(404);
    if (request.hasHeader("if-match") && unquote(request.header("if-match")) != node->etag)
        return response(412);
    const QString prefix = path + u'/';
    m_nodes.removeIf([&](QMap<QString, Node>::iterator it) { return it.key() == path || it.key().startsWith(prefix); });
    return response(204);
}

HttpResponse FakeWebDavServer::mkcol(const QString &path)
{
    if (m_nodes.contains(path))
        return response(405, "Already exists");
    const auto parent = m_nodes.constFind(parentOf(path));
    if (parent == m_nodes.cend() || !parent->isDir)
        return response(409, "Parent missing");
    m_nodes.insert(path, Node{true, {}, now(), nextEtag(), nextFileId(), {}});
    return response(201);
}

HttpResponse FakeWebDavServer::move(const HttpRequest &request, const QString &path)
{
    if (!m_options.supportsMove)
        return response(405, "MOVE not allowed");
    const QByteArray destinationHeader = request.header("destination");
    if (destinationHeader.isEmpty())
        return response(400, "Destination missing");
    const QString target = decodePath(QUrl(QString::fromUtf8(destinationHeader), QUrl::TolerantMode));
    if (!target.startsWith(m_options.root + u'/'))
        return response(502, "Destination on another server");
    const auto source = m_nodes.constFind(path);
    if (source == m_nodes.cend() || path == m_options.root)
        return response(404);
    if (target == path || target.startsWith(path + u'/'))
        return response(403, "Cannot move into itself");
    const auto parent = m_nodes.constFind(parentOf(target));
    if (parent == m_nodes.cend() || !parent->isDir)
        return response(409, "Parent missing");
    const bool overwrite = request.header("overwrite") != "F";
    const bool exists = m_nodes.contains(target);
    if (exists && !overwrite)
        return response(412, "Destination exists");
    if (exists)
        m_nodes.removeIf([&](QMap<QString, Node>::iterator it) {
            return it.key() == target || it.key().startsWith(target + u'/');
        });
    moveNodes(path, target);
    return response(exists ? 204 : 201);
}

void FakeWebDavServer::moveNodes(const QString &fromAbs, const QString &toAbs)
{
    // The node and the ones below it (a contiguous range of the sorted map from "<from>/"):
    // a move costs what it moves, not the whole tree.
    const QString prefix = fromAbs + u'/';
    QList<std::pair<QString, Node>> moved;
    if (const auto self = m_nodes.find(fromAbs); self != m_nodes.end()) {
        moved.append({toAbs, self.value()});
        m_nodes.erase(self);
    }
    for (auto it = m_nodes.lowerBound(prefix); it != m_nodes.end() && it.key().startsWith(prefix);) {
        moved.append({toAbs + it.key().mid(fromAbs.size()), it.value()});
        it = m_nodes.erase(it);
    }
    for (auto &[key, node] : moved) {
        if (!m_options.moveKeepsEtags)
            node.etag = nextEtag();
        m_nodes.insert(key, node);
    }
}

bool FakeWebDavServer::moveNode(const QString &fromRel, const QString &toRel)
{
    const QString from = abs(fromRel);
    const QString to = abs(toRel);
    if (!m_nodes.contains(from) || m_nodes.contains(to))
        return false;
    mkdirs(parentOf(to));
    moveNodes(from, to);
    return true;
}

QString FakeWebDavServer::nextEtag()
{
    return u"e%1"_s.arg(++m_etagCounter, 6, 16, QLatin1Char('0'));
}

QString FakeWebDavServer::nextFileId()
{
    return u"%1ocfake"_s.arg(++m_fileIdCounter, 8, 10, QLatin1Char('0'));
}

void FakeWebDavServer::mkdirs(const QString &absPath)
{
    QString current;
    for (const QString &segment : absPath.split(u'/', Qt::SkipEmptyParts)) {
        current += u'/' + segment;
        if (!m_nodes.contains(current))
            m_nodes.insert(current, Node{true, {}, now(), nextEtag(), nextFileId(), {}});
    }
}

void FakeWebDavServer::putFile(const QString &rel, const QByteArray &content)
{
    const QString p = abs(rel);
    mkdirs(parentOf(p));
    const auto existing = m_nodes.constFind(p);
    const QString id = existing != m_nodes.cend() && !existing->isDir ? existing->fileId : nextFileId();
    m_nodes.insert(p, Node{false, content, now(), nextEtag(), id, m_options.username});
}

void FakeWebDavServer::putFile(const QString &rel, const QByteArray &content, const QString &author)
{
    const QString p = abs(rel);
    const auto existing = m_nodes.constFind(p);
    if (existing != m_nodes.cend() && !existing->isDir)
        keepVersion(*existing);
    putFile(rel, content);
    m_nodes[p].author = author;
}

void FakeWebDavServer::keepVersion(const Node &node)
{
    if (m_options.versions)
        m_versions[node.fileId].append(Version{QString::number(node.mtime / 1000), node.data, node.mtime, node.author});
}

HttpResponse FakeWebDavServer::versions(const HttpRequest &request, const QString &path) const
{
    // /remote.php/dav/versions/<user>/versions/<fileid>[/<version>]
    const QStringList parts = path.split(u'/', Qt::SkipEmptyParts);
    if (parts.size() < 6 || parts.at(3) != m_options.username || parts.at(4) != u"versions"_s)
        return response(404);
    const QList<Version> list = m_versions.value(parts.at(5));
    const bool known = std::ranges::any_of(m_nodes, [&](const Node &n) { return n.fileId == parts.at(5); });
    if (!known)
        return response(404);
    if (request.method == "GET" && parts.size() == 7) {
        for (const Version &v : list) {
            if (v.id == parts.at(6))
                return response(200, v.data);
        }
        return response(404);
    }
    if (request.method != "PROPFIND")
        return response(405);
    QString body = u"<?xml version=\"1.0\"?><d:multistatus xmlns:d=\"DAV:\" xmlns:nc=\"http://nextcloud.org/ns\">"_s;
    body += u"<d:response><d:href>%1/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype>"
            "</d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>"_s.arg(path);
    for (const Version &v : list) {
        body += u"<d:response><d:href>%1/%2</d:href><d:propstat><d:prop><d:resourcetype/>"
                "<d:getlastmodified>%3</d:getlastmodified><d:getcontentlength>%4</d:getcontentlength>"
                "<nc:version-author>%5</nc:version-author></d:prop><d:status>HTTP/1.1 200 OK</d:status>"
                "</d:propstat></d:response>"_s.arg(path, v.id, brulion::sync::httpDate(v.mtime),
                                                   QString::number(v.data.size()), v.author);
    }
    body += u"</d:multistatus>"_s;
    return response(207, body.toUtf8());
}

void FakeWebDavServer::mkdir(const QString &rel)
{
    mkdirs(abs(rel));
}

void FakeWebDavServer::remove(const QString &rel)
{
    const QString p = abs(rel);
    const QString prefix = p + u'/';
    m_nodes.removeIf([&](QMap<QString, Node>::iterator it) { return it.key() == p || it.key().startsWith(prefix); });
}

std::optional<QString> FakeWebDavServer::text(const QString &rel) const
{
    const std::optional<QByteArray> data = bytes(rel);
    return data ? std::optional<QString>(QString::fromUtf8(*data)) : std::nullopt;
}

std::optional<QByteArray> FakeWebDavServer::bytes(const QString &rel) const
{
    const auto node = m_nodes.constFind(abs(rel));
    if (node == m_nodes.cend() || node->isDir)
        return std::nullopt;
    return node->data;
}

QString FakeWebDavServer::etag(const QString &rel) const
{
    return m_nodes.value(abs(rel)).etag;
}

QString FakeWebDavServer::fileId(const QString &rel) const
{
    return m_nodes.value(abs(rel)).fileId;
}

bool FakeWebDavServer::isDir(const QString &rel) const
{
    const auto node = m_nodes.constFind(abs(rel));
    return node != m_nodes.cend() && node->isDir;
}

void FakeWebDavServer::touchEtag(const QString &rel)
{
    const auto node = m_nodes.find(abs(rel));
    if (node != m_nodes.end())
        node->etag = nextEtag();
}

void FakeWebDavServer::setEtag(const QString &rel, const QString &etag)
{
    const auto node = m_nodes.find(abs(rel));
    if (node != m_nodes.end())
        node->etag = etag;
}

QMap<QString, QString> FakeWebDavServer::files(const QString &folder) const
{
    const QString base = abs(folder) + u'/';
    QMap<QString, QString> out;
    for (auto it = m_nodes.cbegin(); it != m_nodes.cend(); ++it) {
        if (!it->isDir && it.key().startsWith(base))
            out.insert(it.key().mid(base.size()), QString::fromUtf8(it->data));
    }
    return out;
}

QList<FakeWebDavServer::LoggedRequest> FakeWebDavServer::requests(const QByteArray &method) const
{
    if (method.isEmpty())
        return m_log;
    QList<LoggedRequest> out;
    for (const LoggedRequest &r : m_log) {
        if (r.method == method)
            out.append(r);
    }
    return out;
}

} // namespace synctest
