// The C++ sync module for the Rust port's differential test (tests/oracle/generate.py,
// tests/qt_oracle.rs). Build with tests/oracle/build.sh (inside `nix develop`, against a build
// folder holding brulion_core_sync); run with TZ=UTC. Each stdin line is the hex of one record
// (its kind, then fields joined by U+001F; lists of lines joined by U+001E); each output line the
// hex of the answer:
//   M base local remote          merge3: clean, text, hunks
//   D a o b (lists)              diff3Regions
//   U local remote (lists)       unionLines
//   C base local remote side     mergeCardState (side 0 unknown, 1 local, 2 remote)
//   K line                       cardStateKey
//   J base local remote          mergeJson3
//   W base local remote          mergeWordSet3
//   N path device stamp          conflictCopyPath (stamp yyyyMMddHHmmss, local), sanitizeDeviceName
//   B path                       parseBrulionConflict
//   F paths (list; "/" ending: a folder)  findConflicts
//   X xml                        parseMultistatus (+ writeMultistatus of what it read)
//   H text                       parseHttpDate
//   S line                       parseStatusLine
//   E etag                       normalizeEtag
//   R pathname base              relativeTo
//   P url                        urlPathname
//   Q href requestUrl            hrefPathname
//   V server user folder         nextcloudDavUrl
//   G segment                    decodeSegment, encodePath
//   T ms                         httpDate
//   Y json                       SyncRunRecord::fromJson -> toJson, SyncFileState::fromJson -> toJson
//   Z name                       encryptName, decryptName, encryptPath, decryptPath (notebook key 0..31)
//   L plainHex nonceStart sealedHex   seal (counting random), open
//   O baseUrl url                EncryptingTransport::encrypted (GET): its URL or the refusal
//   I baseUrl xml                the 207 listing as EncryptingTransport rewrites it
//   A password iterations start  createKeyFile (counting random), unlock both ways, keyIdOf
//   SP path                      isSyncablePath, isSyncTextPath
//   DT hex                       decodeSyncText
//   EP entries (list of path I flags, flags: local remote known localChanged remoteChanged as
//      "0"/"1")                  an engine plan: the paths sorted, groupByCase, planSync each
#include "sync/cardmerge.h"
#include "sync/conflicts.h"
#include "sync/davxml.h"
#include "sync/diff.h"
#include "sync/encryptingtransport.h"
#include "sync/encryption.h"
#include "sync/encryptionkeys.h"
#include "sync/merge.h"
#include "sync/syncengine.h"
#include "sync/synchistory.h"
#include "sync/url.h"

#include <QCoreApplication>
#include <QJsonDocument>
#include <QJsonObject>
#include <QStringList>

#include <iostream>
#include <string>

using namespace brulion;
using namespace brulion::sync;
using namespace Qt::StringLiterals;

namespace {

const QChar F(0x1f);
const QChar R(0x1e);
const QChar I(0x1d);
const QChar J(0x1c);

QStringList listOf(const QString &s)
{
    return s.isEmpty() ? QStringList() : s.split(R);
}

QString joined(const QStringList &l)
{
    return l.join(R);
}

QString opt(const std::optional<QString> &s)
{
    return s ? u"+"_s + *s : u"-"_s;
}

QByteArray notebookKey()
{
    QByteArray key;
    for (int i = 0; i < 32; ++i)
        key.append(char(i));
    return key;
}

crypto::RandomSource counting(int from)
{
    return [n = from](char *out, qsizetype size) mutable {
        for (qsizetype i = 0; i < size; ++i)
            out[i] = char(n++);
    };
}

QString resourceDump(const DavResource &r)
{
    return QStringList{r.href,
                       QString::number(int(r.isCollection)),
                       r.etag,
                       QString::number(r.mtime),
                       QString::number(r.size),
                       r.fileId,
                       r.versionAuthor}
            .join(J);
}

class Canned : public HttpTransport {
public:
    HttpResponse answer;
    void send(const HttpRequest &, HttpCallback done) override { done(answer); }
};

QString compact(const QJsonObject &o)
{
    return QString::fromUtf8(QJsonDocument(o).toJson(QJsonDocument::Compact));
}

QString answer(const QStringList &f)
{
    const QString kind = f.value(0);
    if (kind == u"M") {
        const MergeResult r = merge3(f.value(1), f.value(2), f.value(3));
        QStringList hunks;
        for (const MergeHunk &h : r.hunks) {
            if (h.kind == MergeHunk::Kind::Ok)
                hunks.append(u"O"_s + joined(h.lines));
            else
                hunks.append(u"C"_s + joined(h.base) + J + joined(h.local) + J + joined(h.remote));
        }
        return QString::number(int(r.clean)) + I + r.text + I + hunks.join(I);
    }
    if (kind == u"D") {
        QStringList out;
        for (const Diff3Region &r : diff3Regions(listOf(f.value(1)), listOf(f.value(2)), listOf(f.value(3)))) {
            out.append(r.conflict ? u"C"_s + joined(r.a) + J + joined(r.o) + J + joined(r.b) : u"O"_s + joined(r.ok));
        }
        return out.join(I);
    }
    if (kind == u"U")
        return joined(unionLines(listOf(f.value(1)), listOf(f.value(2))));
    if (kind == u"C") {
        const std::optional<QStringList> r = mergeCardState(listOf(f.value(1)), listOf(f.value(2)),
                                                             listOf(f.value(3)), CardSide(f.value(4).toInt()));
        return r ? u"+"_s + joined(*r) : u"-"_s;
    }
    if (kind == u"K")
        return cardStateKey(f.value(1)) + I + QString::number(int(isCardProperty(f.value(1))));
    if (kind == u"J")
        return opt(mergeJson3(f.value(1), f.value(2), f.value(3)));
    if (kind == u"W")
        return mergeWordSet3(f.value(1), f.value(2), f.value(3));
    if (kind == u"N") {
        const QDateTime t = QDateTime::fromString(f.value(3), u"yyyyMMddHHmmss"_s);
        return conflictCopyPath(f.value(1), f.value(2), t) + I + sanitizeDeviceName(f.value(2));
    }
    if (kind == u"B") {
        const std::optional<BrulionConflict> c = parseBrulionConflict(f.value(1));
        return c ? u"+"_s + c->original + J + c->time + J + c->device : u"-"_s;
    }
    if (kind == u"F") {
        QList<FileStat> files;
        for (const QString &p : listOf(f.value(1))) {
            const bool dir = p.endsWith(u'/');
            files.append(FileStat{dir ? p.chopped(1) : p, dir, 1, 0});
        }
        QStringList out;
        for (const ConflictCopy &c : findConflicts(files))
            out.append(QStringList{c.original, c.copy, c.time, c.device, QString::number(int(c.source))}.join(J));
        return out.join(I);
    }
    if (kind == u"X") {
        const MultistatusResult r = parseMultistatus(f.value(1).toUtf8());
        QStringList out{QString::number(int(r.ok()))};
        for (const DavResource &res : r.resources)
            out.append(resourceDump(res));
        out.append(QString::fromUtf8(writeMultistatus(r.resources)));
        return out.join(I);
    }
    if (kind == u"H")
        return QString::number(parseHttpDate(f.value(1)));
    if (kind == u"S") {
        const std::optional<int> s = parseStatusLine(f.value(1));
        return s ? QString::number(*s) : u"-"_s;
    }
    if (kind == u"E")
        return normalizeEtag(f.value(1)) + I + quoteEtag(f.value(1));
    if (kind == u"R")
        return opt(relativeTo(f.value(1), f.value(2)));
    if (kind == u"P")
        return urlPathname(f.value(1));
    if (kind == u"Q")
        return hrefPathname(f.value(1), f.value(2));
    if (kind == u"V")
        return nextcloudDavUrl(f.value(1), f.value(2), f.value(3));
    if (kind == u"G")
        return decodeSegment(f.value(1)) + I + encodePath(f.value(1)) + I + trimTrailingSlashes(f.value(1)) + I
               + joinUrl(u"https://h/dav/"_s, f.value(1), true);
    if (kind == u"T")
        return httpDate(f.value(1).toLongLong());
    if (kind == u"Y") {
        const QJsonObject o = QJsonDocument::fromJson(f.value(1).toUtf8()).object();
        const std::optional<SyncRunRecord> r = SyncRunRecord::fromJson(o);
        const std::optional<SyncFileState> s = SyncFileState::fromJson(o);
        return (r ? u"+"_s + compact(r->toJson()) : u"-"_s) + I + (s ? u"+"_s + compact(s->toJson()) : u"-"_s);
    }
    if (kind == u"Z") {
        const encryption::Keys keys = encryption::Keys::fromNotebookKey(notebookKey());
        const QString name = f.value(1);
        return QStringList{opt(encryption::encryptName(keys, name)), opt(encryption::decryptName(keys, name)),
                           opt(encryption::encryptPath(keys, name)), opt(encryption::decryptPath(keys, name))}
                .join(I);
    }
    if (kind == u"L") {
        const encryption::Keys keys = encryption::Keys::fromNotebookKey(notebookKey());
        const QByteArray sealed = encryption::seal(keys, QByteArray::fromHex(f.value(1).toLatin1()), counting(f.value(2).toInt()));
        const std::optional<crypto::SecureBytes> opened = encryption::open(keys, QByteArray::fromHex(f.value(3).toLatin1()));
        const std::optional<qint64> plain = encryption::plainSize(f.value(4).toLongLong());
        return QString::fromLatin1(sealed.toHex()) + I
               + (opened ? u"+"_s + QString::fromLatin1(opened->toByteArray().toHex()) : u"-"_s) + I
               + (plain ? QString::number(*plain) : u"-"_s) + I
               + QString::number(encryption::encryptedSize(f.value(4).toLongLong()));
    }
    if (kind == u"O") {
        EncryptingTransport transport(nullptr, f.value(1), encryption::Keys::fromNotebookKey(notebookKey()));
        HttpRequest request;
        request.method = "GET";
        request.url = QUrl(f.value(2));
        HttpResponse refusal;
        const std::optional<HttpRequest> out = transport.encrypted(request, &refusal);
        return out ? u"+"_s + out->url.toString(QUrl::FullyEncoded) : u"-"_s + QString::number(refusal.status);
    }
    if (kind == u"I") {
        Canned inner;
        inner.answer.status = 207;
        inner.answer.body = f.value(2).toUtf8();
        EncryptingTransport transport(&inner, f.value(1), encryption::Keys::fromNotebookKey(notebookKey()));
        HttpRequest request;
        request.method = "PROPFIND";
        request.url = QUrl(f.value(1));
        QString out = u"?"_s;
        transport.send(request, [&out](const HttpResponse &r) { out = QString::number(r.status) + I + QString::fromUtf8(r.body); });
        return out;
    }
    if (kind == u"A") {
        const std::optional<encryption::NewNotebook> made =
                encryption::createKeyFile(f.value(1), counting(f.value(3).toInt()), f.value(2).toUInt());
        if (!made)
            return u"-"_s;
        const encryption::Unlocked byPassword = encryption::unlockWithPassword(made->keyFile, f.value(1));
        const encryption::Unlocked byRecovery = encryption::unlockWithRecoveryKey(made->keyFile, made->recoveryKey);
        const std::optional<QByteArray> changed =
                encryption::changePassword(made->keyFile, made->notebookKey, f.value(1) + u"!"_s,
                                           counting(f.value(3).toInt() + 7), f.value(2).toUInt());
        return QStringList{QString::fromUtf8(made->keyFile), made->recoveryKey,
                           QString::fromLatin1(made->notebookKey.toByteArray().toHex()),
                           QString::number(int(byPassword.error)), QString::number(int(byRecovery.error)),
                           encryption::keyIdOf(made->keyFile),
                           changed ? QString::fromUtf8(*changed) : u"-"_s}
                .join(I);
    }
    if (kind == u"SP")
        return QString::number(int(isSyncablePath(f.value(1)))) + QString::number(int(isSyncTextPath(f.value(1))));
    if (kind == u"DT") {
        const std::optional<QString> t = decodeSyncText(QByteArray::fromHex(f.value(1).toLatin1()));
        return opt(t);
    }
    if (kind == u"EP") {
        QHash<QString, SyncFacts> facts;
        QStringList paths;
        for (const QString &e : listOf(f.value(1))) {
            const QStringList pf = e.split(I);
            const QString fl = pf.value(1);
            SyncFacts sf;
            sf.local = fl.at(0) == u'1';
            sf.remote = fl.at(1) == u'1';
            sf.known = fl.at(2) == u'1';
            sf.localChanged = fl.at(3) == u'1';
            sf.remoteChanged = fl.at(4) == u'1';
            if (!facts.contains(pf.value(0)))
                paths.append(pf.value(0));
            facts.insert(pf.value(0), sf);
        }
        paths.sort();
        QStringList out;
        const auto groups = groupByCase(
                paths, [&](const VaultPath &p) { return facts.value(p).local; },
                [&](const VaultPath &p) { return facts.value(p).remote; });
        for (const QStringList &g : groups) {
            QStringList items;
            for (const QString &p : g)
                items.append(p + J + QString::number(int(planSync(facts.value(p)))));
            out.append(items.join(I));
        }
        return joined(out);
    }
    return u"?"_s;
}

} // namespace

int main(int argc, char **argv)
{
    QCoreApplication app(argc, argv);
    std::string line;
    while (std::getline(std::cin, line)) {
        const QByteArray record = QByteArray::fromHex(QByteArray::fromStdString(line));
        const QByteArray dump = answer(QString::fromUtf8(record).split(F)).toUtf8();
        std::cout << dump.toHex().toStdString() << '\n';
        std::cout.flush();
    }
    return 0;
}
