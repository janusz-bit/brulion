// The C++ attachments module for the Rust port's differential test (tests/oracle/generate.py,
// tests/qt_oracle.rs). Build with tests/oracle/build.sh (inside `nix develop`, against a build
// folder holding brulion_core_attachments). Each stdin line is the hex of one session (records
// joined by U+001E, fields by U+001F); each output line the hex of its dump (one item per record,
// joined by U+001E):
//   E spec mutations cut            encodeRecord(spec) → bytes; the bytes mutated ("pos:byte"
//                                   joined by ",", pos modulo the size) and cut to `cut` % (size+1)
//                                   (-1: whole); then decodeRecord, decodeRecordInfo and
//                                   decodeRecordPage 1…3 of them, readRecordPage 2 through a QBuffer
//   M entries mutations cut         encodeManifest (path U+001D size U+001D mtime U+001D hash-hex,
//                                   entries joined by U+001C), mutated and cut, decodeManifest
//   F query                         parseSearchFilters
//   X text terms max                AttachmentSearch::excerpt (terms joined by U+001D)
//   T text query terms              AttachmentSearch::findText
//   S files queries                 an AttachmentSearch of `files` (path U+001C spec, joined by
//                                   U+001D) searched for every query (query U+001C limit U+001C
//                                   kinds, joined by U+001D) with the records' page texts
//   D format source mutations cut maxText partChars maxPart
//                                   extractDocumentText (format: rtf, doc, ppt) of the bytes
//                                   `source` gives (hex, or "@name": tests/data/office/name),
//                                   mutated and cut as above
// A record spec: kind,extractor,pageCount,locked,unreadable then pages after U+001D, each
// source U+001C text U+001C languages U+001C words ("start:length:x:y:w:h" joined by ";").
#include "attachments/attachments.h"

#include <QBuffer>
#include <QCoreApplication>
#include <QFile>
#include <QStringList>

#include <iostream>
#include <string>

using namespace brulion;
using namespace brulion::attachments;
using namespace Qt::StringLiterals;

namespace {

const QChar F(0x1f);
const QChar R(0x1e);
const QChar I(0x1d);
const QChar J(0x1c);

QString num(double v)
{
    return QString::number(v, 'g', 17);
}

Record recordOf(const QString &spec)
{
    const QStringList parts = spec.split(I);
    const QStringList head = parts.at(0).split(u',');
    Record r;
    r.kind = Kind(head.at(0).toInt());
    r.extractor = head.at(1).toUInt();
    r.pageCount = head.at(2).toInt();
    r.locked = head.at(3) == u"1";
    r.unreadable = head.at(4) == u"1";
    for (qsizetype i = 1; i < parts.size(); ++i) {
        const QStringList f = parts.at(i).split(J);
        Page p;
        p.source = PageSource(f.at(0).toInt());
        p.text = f.at(1);
        p.ocrLanguages = f.at(2);
        for (const QString &w : f.at(3).split(u';', Qt::SkipEmptyParts)) {
            const QStringList v = w.split(u':');
            Word word;
            word.start = v.at(0).toInt();
            word.length = v.at(1).toInt();
            word.box = QRectF(v.at(2).toDouble(), v.at(3).toDouble(), v.at(4).toDouble(), v.at(5).toDouble());
            p.words.append(word);
        }
        r.pages.append(p);
    }
    return r;
}

QString dumpPage(const Page &p)
{
    QStringList words;
    for (const Word &w : p.words)
        words.append(QStringList{QString::number(w.start), QString::number(w.length), num(w.box.left()), num(w.box.top()),
                                 num(w.box.width()), num(w.box.height())}
                             .join(u':'));
    return QStringList{QString::number(int(p.source)), p.text, p.ocrLanguages, words.join(u';')}.join(J);
}

QString dumpPage(const std::optional<Page> &p)
{
    return p ? dumpPage(*p) : u"-"_s;
}

QString dumpRecord(const std::optional<Record> &r)
{
    if (!r)
        return u"-"_s;
    QStringList out{QString::number(int(r->kind)) + u',' + QString::number(r->extractor) + u','
                    + QString::number(r->pageCount) + u',' + QString::number(int(r->locked)) + u','
                    + QString::number(int(r->unreadable))};
    for (const Page &p : r->pages)
        out.append(dumpPage(p));
    return out.join(I);
}

QString dumpInfo(const std::optional<RecordInfo> &info)
{
    if (!info)
        return u"-"_s;
    QStringList sources;
    for (const PageSource s : info->sources)
        sources.append(QString::number(int(s)));
    return QStringList{QString::number(int(info->kind)), QString::number(info->extractor), QString::number(info->pageCount),
                       QString::number(int(info->locked)), QString::number(int(info->unreadable)), sources.join(u',')}
            .join(J);
}

QByteArray mutate(QByteArray bytes, const QString &mutations, const QString &cut)
{
    for (const QString &m : mutations.split(u',', Qt::SkipEmptyParts)) {
        const QStringList v = m.split(u':');
        if (bytes.isEmpty())
            break;
        bytes[qsizetype(v.at(0).toLongLong() % bytes.size())] = char(v.at(1).toInt());
    }
    const qint64 c = cut.toLongLong();
    if (c >= 0)
        bytes.truncate(qsizetype(c % (bytes.size() + 1)));
    return bytes;
}

QString dumpHits(const QList<AttachmentSearch::Hit> &hits)
{
    QStringList out;
    for (const AttachmentSearch::Hit &h : hits)
        out.append(QStringList{h.path, QString::number(int(h.kind)), QString::number(h.page),
                               QString::number(h.matchedPages), QString::number(h.pageCount), num(h.score),
                               QString::number(h.literal), QString::number(int(h.ocr)), QString::number(int(h.nameOnly)),
                               h.terms.join(u','), h.excerpt, h.find}
                           .join(J));
    return out.join(I);
}

QString session(const QString &script)
{
    QStringList out;
    for (const QString &record : script.split(R)) {
        const QStringList f = record.split(F);
        const QString &kind = f.at(0);
        if (kind == u"E") {
            const QByteArray encoded = encodeRecord(recordOf(f.at(1)));
            const QByteArray bytes = mutate(encoded, f.at(2), f.at(3));
            QBuffer buffer;
            buffer.setData(bytes);
            buffer.open(QIODevice::ReadOnly);
            out.append(QStringList{QString::fromLatin1(encoded.toHex()), dumpRecord(decodeRecord(bytes)),
                                   dumpInfo(decodeRecordInfo(bytes)), dumpPage(decodeRecordPage(bytes, 1)),
                                   dumpPage(decodeRecordPage(bytes, 2)), dumpPage(decodeRecordPage(bytes, 3)),
                                   dumpPage(readRecordPage(buffer, 2))}
                               .join(F));
        } else if (kind == u"M") {
            Manifest m;
            for (const QString &e : f.at(1).split(J, Qt::SkipEmptyParts)) {
                const QStringList v = e.split(I);
                m.insert(v.at(0), ManifestEntry{v.at(1).toLongLong(), v.at(2).toLongLong(), QByteArray::fromHex(v.at(3).toLatin1())});
            }
            const QByteArray encoded = encodeManifest(m);
            const std::optional<Manifest> back = decodeManifest(mutate(encoded, f.at(2), f.at(3)));
            QStringList entries;
            if (back) {
                QStringList paths = back->keys();
                paths.sort();
                for (const QString &p : paths)
                    entries.append(p + I + QString::number(back->value(p).size) + I + QString::number(back->value(p).mtime) + I
                                   + QString::fromLatin1(back->value(p).hash.toHex()));
            }
            out.append(QString::fromLatin1(encoded.toHex()) + F + (back ? u"+"_s : u"-"_s) + entries.join(J));
        } else if (kind == u"F") {
            const SearchFilters s = parseSearchFilters(f.at(1));
            out.append(s.text + F + QString::number(s.scopes.toInt()) + F + QString::number(int(s.filtered)));
        } else if (kind == u"X") {
            out.append(AttachmentSearch::excerpt(f.at(1), f.at(2).split(I, Qt::SkipEmptyParts), f.at(3).toInt()));
        } else if (kind == u"T") {
            out.append(AttachmentSearch::findText(f.at(1), f.at(2), f.at(3).split(I, Qt::SkipEmptyParts)));
        } else if (kind == u"S") {
            AttachmentSearch s;
            QHash<QString, Record> records;
            for (const QString &file : f.at(1).split(I, Qt::SkipEmptyParts)) {
                const qsizetype j = file.indexOf(J);
                const QString path = file.first(j);
                // (A record spec's own separators: pages after U+001D — here U+001B.)
                const Record r = recordOf(file.sliced(j + 1).replace(QChar(0x1b), I).replace(QChar(0x1a), J));
                records.insert(path, r);
                s.set(AttachmentSearch::prepare(path, r));
            }
            const auto pageText = [&records](const QString &path, int page) -> std::optional<Page> {
                const Record r = records.value(path);
                if (page < 1 || page > r.pages.size())
                    return std::nullopt;
                return r.pages.at(page - 1);
            };
            QStringList results;
            for (const QString &q : f.at(2).split(I, Qt::SkipEmptyParts)) {
                const QStringList v = q.split(J);
                results.append(dumpHits(s.search(v.at(0), v.at(1).toInt(), Scopes::fromInt(v.at(2).toInt()), pageText)));
            }
            out.append(results.join(QChar(0x1b)));
        } else if (kind == u"D") {
            const DocumentFormat format = f.at(1) == u"rtf" ? DocumentFormat::Rtf
                                          : f.at(1) == u"doc" ? DocumentFormat::Doc
                                                              : DocumentFormat::Ppt;
            DocumentLimits limits;
            limits.maxTextChars = f.at(5).toLongLong();
            limits.partChars = f.at(6).toLongLong();
            limits.maxPartBytes = f.at(7).toLongLong();
            QByteArray bytes;
            if (f.at(2).startsWith(u'@')) {
                QFile file(u"tests/data/office/"_s + f.at(2).sliced(1));
                if (file.open(QIODevice::ReadOnly))
                    bytes = file.readAll();
            } else {
                bytes = QByteArray::fromHex(f.at(2).toLatin1());
            }
            QBuffer buffer;
            buffer.setData(mutate(bytes, f.at(3), f.at(4)));
            buffer.open(QIODevice::ReadOnly);
            const std::optional<DocumentText> t = extractDocumentText(buffer, format, limits);
            out.append(t ? QString::number(int(t->status)) + F + QString::number(int(t->truncated)) + F + t->pages.join(I)
                         : u"-"_s);
        }
    }
    return out.join(R);
}

} // namespace

int main(int argc, char **argv)
{
    QCoreApplication app(argc, argv);
    std::string line;
    while (std::getline(std::cin, line)) {
        const QByteArray script = QByteArray::fromHex(QByteArray::fromStdString(line));
        std::cout << session(QString::fromUtf8(script)).toUtf8().toHex().toStdString() << '\n';
        std::cout.flush();
    }
    return 0;
}
