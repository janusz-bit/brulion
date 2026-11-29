// The text of documents for the search (attachments/documenttext.h, docs/UI.md "Searching
// attachments"): DOCX, PPTX, ODT and EPUB built here from their XML, Polish text, reading order,
// what is left out; limits and hostile files (a "zip bomb", a forged size, millions of entries,
// entities, encrypted and unsupported parts, truncated archives and XML, random damage); the record
// made of it and its search. The XML is written with single-quoted attributes in plain string
// literals (moc reads this file).
#include "attachments/attachments.h"
#include "io/zip.h"

#include <QBuffer>
#include <QFile>
#include <QElapsedTimer>
#include <QRandomGenerator>
#include <QTest>

using namespace brulion;
using namespace brulion::attachments;
using namespace Qt::StringLiterals;
using Status = DocumentText::Status;

namespace {

const QString W = u"xmlns:w='http://schemas.openxmlformats.org/wordprocessingml/2006/main' "
                  "xmlns:mc='http://schemas.openxmlformats.org/markup-compatibility/2006'"_s;
const QString A = u"xmlns:a='http://schemas.openxmlformats.org/drawingml/2006/main' "
                  "xmlns:p='http://schemas.openxmlformats.org/presentationml/2006/main' "
                  "xmlns:r='http://schemas.openxmlformats.org/officeDocument/2006/relationships'"_s;
const QString Rels = u"xmlns='http://schemas.openxmlformats.org/package/2006/relationships'"_s;
const QString Odf = u"xmlns:office='urn:oasis:names:tc:opendocument:xmlns:office:1.0' "
                    "xmlns:text='urn:oasis:names:tc:opendocument:xmlns:text:1.0' "
                    "xmlns:dc='http://purl.org/dc/elements/1.1/'"_s;

io::FileEntry entry(const QString &path, const QString &xml)
{
    return {path, xml.toUtf8()};
}

QString office(const QString &name)
{
    return QStringLiteral(BRULION_TEST_DATA) + u"/office/"_s + name;
}

QByteArray bytesOf(const QString &file)
{
    QFile f(file);
    return f.open(QIODevice::ReadOnly) ? f.readAll() : QByteArray();
}


void putLe(QByteArray &bytes, qsizetype at, quint32 value, int size = 4)
{
    for (int i = 0; i < size; ++i)
        bytes[at + i] = char((value >> (8 * i)) & 0xFF);
}

/// A compound file of 512-byte sectors with `streams` in its root storage, every one in regular
/// sectors (the mini stream's cutoff 0): the FAT first (with DIFAT sectors past 109 of them), the
/// directory, then the streams' chains in order. `fatAt` gets each stream's first sector.
QByteArray compoundFile(const QList<std::pair<QString, QByteArray>> &streams, QList<quint32> *firstSectors = nullptr)
{
    constexpr quint32 End = 0xFFFFFFFE;
    QList<QByteArray> data;
    QList<quint32> starts;
    QList<quint32> lengths;
    for (const auto &[name, bytes] : streams) {
        starts.append(quint32(data.size()));
        for (qsizetype at = 0; at < bytes.size(); at += 512)
            data.append(bytes.mid(at, 512).leftJustified(512, '\0'));
        lengths.append(quint32((bytes.size() + 511) / 512));
    }
    const quint32 dirSectors = quint32((streams.size() + 1 + 3) / 4);
    quint32 fat = 1;
    quint32 difat = 0;
    for (;;) {
        const quint32 total = fat + difat + dirSectors + quint32(data.size());
        const quint32 neededFat = (total + 127) / 128;
        const quint32 neededDifat = neededFat > 109 ? (neededFat - 109 + 126) / 127 : 0;
        if (neededFat == fat && neededDifat == difat)
            break;
        fat = neededFat;
        difat = neededDifat;
    }
    const quint32 dirStart = fat + difat;
    const quint32 dataStart = dirStart + dirSectors;
    QList<quint32> table(fat * 128, 0xFFFFFFFF);
    for (quint32 i = 0; i < fat; ++i)
        table[i] = 0xFFFFFFFD;
    for (quint32 i = 0; i < difat; ++i)
        table[fat + i] = 0xFFFFFFFC;
    for (quint32 i = 0; i < dirSectors; ++i)
        table[dirStart + i] = i + 1 < dirSectors ? dirStart + i + 1 : End;
    for (qsizetype k = 0; k < starts.size(); ++k) {
        for (quint32 i = 0; i < lengths.at(k); ++i)
            table[dataStart + starts.at(k) + i] = i + 1 < lengths.at(k) ? dataStart + starts.at(k) + i + 1 : End;
        if (firstSectors)
            firstSectors->append(lengths.at(k) ? dataStart + starts.at(k) : End);
    }
    QByteArray header(512, '\0');
    header.replace(0, 8, QByteArray("\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1", 8));
    putLe(header, 24, 0x3E, 2);
    putLe(header, 26, 3, 2);
    putLe(header, 28, 0xFFFE, 2);
    putLe(header, 30, 9, 2);
    putLe(header, 32, 6, 2);
    putLe(header, 44, fat);
    putLe(header, 48, dirStart);
    putLe(header, 56, 0); // (no mini stream)
    putLe(header, 60, End);
    putLe(header, 68, difat ? fat : End);
    putLe(header, 72, difat);
    for (quint32 i = 0; i < 109; ++i)
        putLe(header, 76 + qsizetype(i) * 4, i < fat ? i : 0xFFFFFFFF);
    QByteArray out = header;
    for (quint32 i = 0; i < fat; ++i) {
        QByteArray sector(512, '\0');
        for (int k = 0; k < 128; ++k)
            putLe(sector, k * 4, table.at(i * 128 + k));
        out += sector;
    }
    for (quint32 d = 0; d < difat; ++d) {
        QByteArray sector(512, '\xFF');
        for (quint32 k = 0; k < 127; ++k) {
            const quint32 index = 109 + d * 127 + k;
            putLe(sector, qsizetype(k) * 4, index < fat ? index : 0xFFFFFFFF);
        }
        putLe(sector, 127 * 4, d + 1 < difat ? fat + d + 1 : End);
        out += sector;
    }
    QByteArray dir(qsizetype(dirSectors) * 512, '\0');
    const auto entry = [&dir](int index, const QString &name, quint8 type, quint32 start, quint32 size) {
        const qsizetype at = qsizetype(index) * 128;
        for (qsizetype i = 0; i < name.size(); ++i)
            putLe(dir, at + i * 2, name.at(i).unicode(), 2);
        putLe(dir, at + 64, quint32((name.size() + 1) * 2), 2);
        dir[at + 66] = char(type);
        putLe(dir, at + 68, 0xFFFFFFFF);
        putLe(dir, at + 72, 0xFFFFFFFF);
        putLe(dir, at + 76, 0xFFFFFFFF);
        putLe(dir, at + 116, start);
        putLe(dir, at + 120, size);
        putLe(dir, at + 124, 0xDEADBEEF); // (a version 3 file's high size bits: anything)
    };
    entry(0, u"Root Entry"_s, 5, End, 0);
    for (qsizetype k = 0; k < streams.size(); ++k)
        entry(int(k + 1), streams.at(k).first, 2, lengths.at(k) ? dataStart + starts.at(k) : End,
              quint32(streams.at(k).second.size()));
    out += dir;
    for (const QByteArray &sector : std::as_const(data))
        out += sector;
    return out;
}

/// The FAT entry of `sector` in a compoundFile()'s bytes set to `next`.
void setFat(QByteArray &file, quint32 sector, quint32 next)
{
    putLe(file, 512 + qsizetype(sector) * 4, next);
}

/// A Word 97 file's two streams: a FIB naming `text`'s stories (main `main` characters, then
/// footnotes `footnotes`), its pieces — the first `split` characters 8-bit (windows-1252), the rest
/// UTF-16 — in the table stream `table` ("0Table" / "1Table"), the FIB's flags `flags`.
QList<std::pair<QString, QByteArray>> wordStreams(const QString &text, qint32 main, qint32 footnotes, qsizetype split,
                                                  const QString &table = u"1Table"_s, quint16 flags = 0,
                                                  qsizetype footnotesAt = 16)
{
    QByteArray word(1024, '\0');
    putLe(word, 0, 0xA5EC, 2);
    putLe(word, 2, 0xC1, 2);
    putLe(word, 10, flags | (table == u"1Table" ? 0x0200 : 0), 2);
    putLe(word, 32, 14, 2); // csw: FibRgW 28 bytes
    const qsizetype rgLw = 34 + 28 + 2;
    putLe(word, rgLw - 2, 22, 2); // cslw: FibRgLw 88 bytes
    putLe(word, rgLw + 12, quint32(main));
    putLe(word, rgLw + footnotesAt, quint32(footnotes)); // (16 ccpFtn … 40 ccpHdrTxbx: every story counts)
    const qsizetype rgFcLcb = rgLw + 88 + 2;
    putLe(word, rgFcLcb - 2, 93, 2);
    // The text: the UTF-16 piece from 1024 on, then the 8-bit one (each piece's fc; its length
    // from the CPs — never past it).
    const quint32 utf16At = quint32(word.size());
    const QString rest = text.mid(split);
    word += QByteArray(reinterpret_cast<const char *>(rest.utf16()), rest.size() * 2);
    const quint32 eightBitAt = quint32(word.size());
    word += text.left(split).toLatin1();
    QByteArray clx;
    clx += char(1); // a Prc (formatting): skipped
    clx += QByteArray("\x03\x00\xAA\xBB\xCC", 5);
    QByteArray plc;
    const auto u32 = [](QByteArray &b, quint32 v) {
        QByteArray four(4, '\0');
        putLe(four, 0, v);
        b += four;
    };
    u32(plc, 0);
    u32(plc, quint32(split));
    u32(plc, quint32(text.size()));
    for (const auto &[fc, compressed] : {std::pair{eightBitAt, true}, std::pair{utf16At, false}}) {
        plc += QByteArray(2, '\0');
        u32(plc, compressed ? (fc * 2) | 0x40000000u : fc);
        plc += QByteArray(2, '\0');
    }
    clx += char(2);
    u32(clx, quint32(plc.size()));
    clx += plc;
    QByteArray tableStream(64, '\0');
    putLe(word, rgFcLcb + 33 * 8, quint32(tableStream.size()));
    putLe(word, rgFcLcb + 33 * 8 + 4, quint32(clx.size()));
    tableStream += clx;
    return {{u"WordDocument"_s, word}, {table, tableStream}};
}

/// A PowerPoint record: its header (version, instance, type, length) and `body`.
QByteArray pptRecord(quint16 type, const QByteArray &body, bool container = false, quint16 instance = 0)
{
    QByteArray header(8, '\0');
    putLe(header, 0, quint32((instance << 4) | (container ? 0xF : 0)), 2);
    putLe(header, 2, type, 2);
    putLe(header, 4, quint32(body.size()));
    return header + body;
}

QByteArray le32s(std::initializer_list<quint32> values)
{
    QByteArray out;
    for (const quint32 v : values) {
        QByteArray four(4, '\0');
        putLe(four, 0, v);
        out += four;
    }
    return out;
}

QByteArray utf16(const QString &text)
{
    return QByteArray(reinterpret_cast<const char *>(text.utf16()), text.size() * 2);
}

QByteArray zip(const QList<io::FileEntry> &entries)
{
    return io::writeZip(entries);
}

std::optional<DocumentText> read(const QByteArray &bytes, DocumentFormat format, const DocumentLimits &limits = {},
                                 const std::function<bool()> &cancelled = {})
{
    QBuffer device;
    device.setData(bytes);
    device.open(QIODevice::ReadOnly);
    return extractDocumentText(device, format, limits, cancelled);
}

DocumentText mustRead(const QByteArray &bytes, DocumentFormat format, const DocumentLimits &limits = {})
{
    const std::optional<DocumentText> text = read(bytes, format, limits);
    return text ? *text : DocumentText{};
}

QString docxBody(const QString &body)
{
    return u"<?xml version='1.0' encoding='UTF-8' standalone='yes'?><w:document "_s + W + u"><w:body>"_s + body
           + u"</w:body></w:document>"_s;
}

QString para(const QString &text)
{
    return u"<w:p><w:r><w:t xml:space='preserve'>"_s + text.toHtmlEscaped() + u"</w:t></w:r></w:p>"_s;
}

QByteArray docx(const QString &body, const QList<io::FileEntry> &more = {})
{
    QList<io::FileEntry> entries = {
            entry(u"[Content_Types].xml"_s, u"<Types xmlns='http://schemas.openxmlformats.org/package/2006/content-types'/>"_s),
            entry(u"_rels/.rels"_s,
                  u"<Relationships "_s + Rels
                          + u"><Relationship Id='rId1' Type='http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument' Target='word/document.xml'/></Relationships>"_s),
            entry(u"word/document.xml"_s, docxBody(body)),
            {u"word/media/image1.png"_s, QByteArray(2000, '\x7f')},
    };
    entries += more;
    return zip(entries);
}

QString slide(const QStringList &paragraphs)
{
    QString body;
    for (const QString &p : paragraphs)
        body += u"<a:p><a:r><a:t>"_s + p.toHtmlEscaped() + u"</a:t></a:r></a:p>"_s;
    return u"<p:sld "_s + A + u"><p:cSld><p:spTree><p:sp><p:txBody>"_s + body + u"</p:txBody></p:sp></p:spTree></p:cSld></p:sld>"_s;
}

QList<io::FileEntry> slideEntries()
{
    // Listed in the order 2, 10, 1 (the reading order is the list's, not the file names').
    return {
            entry(u"ppt/presentation.xml"_s,
                  u"<p:presentation "_s + A
                          + u"><p:sldIdLst><p:sldId id='256' r:id='rId5'/><p:sldId id='257' r:id='rId9'/><p:sldId id='258' r:id='rId3'/></p:sldIdLst></p:presentation>"_s),
            entry(u"ppt/_rels/presentation.xml.rels"_s,
                  u"<Relationships "_s + Rels
                          + u"><Relationship Id='rId3' Type='x/slide' Target='slides/slide1.xml'/>"
                            "<Relationship Id='rId5' Type='x/slide' Target='slides/slide2.xml'/>"
                            "<Relationship Id='rId9' Type='x/slide' Target='/ppt/slides/slide10.xml'/></Relationships>"_s),
            entry(u"ppt/slides/slide1.xml"_s, slide({u"Pierwszy slajd"_s, u"Żółć i gęślą"_s})),
            entry(u"ppt/slides/slide2.xml"_s, slide({u"Drugi slajd"_s, u"Zażółć gęślą jaźń"_s})),
            entry(u"ppt/slides/slide10.xml"_s,
                  u"<p:sld "_s + A + u"><p:cSld><p:spTree><p:sp><p:txBody><a:p><a:r><a:t>Dziesiąty</a:t></a:r><a:br/><a:r><a:t>po łamaniu</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"_s),
    };
}

QByteArray odt(const QString &body, const QList<io::FileEntry> &more = {})
{
    QList<io::FileEntry> entries = {
            {u"mimetype"_s, "application/vnd.oasis.opendocument.text"},
            entry(u"content.xml"_s,
                  u"<office:document-content "_s + Odf + u"><office:body><office:text>"_s + body
                          + u"</office:text></office:body></office:document-content>"_s),
            entry(u"META-INF/manifest.xml"_s, u"<manifest/>"_s),
    };
    entries += more;
    return zip(entries);
}

QByteArray epub(const QList<io::FileEntry> &more = {}, const QString &spine = {})
{
    const QString itemrefs = spine.isEmpty() ? u"<itemref idref='ch1'/><itemref idref='ncx'/><itemref idref='ch2'/>"_s
                                             : spine;
    QList<io::FileEntry> entries = {
            {u"mimetype"_s, "application/epub+zip"},
            entry(u"META-INF/container.xml"_s,
                  u"<container xmlns='urn:oasis:names:tc:opendocument:xmlns:container'><rootfiles>"
                  "<rootfile full-path='OEBPS/content.opf' media-type='application/oebps-package+xml'/>"
                  "</rootfiles></container>"_s),
            entry(u"OEBPS/content.opf"_s,
                  u"<package xmlns='http://www.idpf.org/2007/opf'><manifest>"
                  "<item id='ch2' href='text/ch2.xhtml' media-type='application/xhtml+xml'/>"
                  "<item id='ch1' href='text/rozdzia%C5%82%201.xhtml#start' media-type='application/xhtml+xml'/>"
                  "<item id='ncx' href='toc.ncx' media-type='application/x-dtbncx+xml'/>"
                  "<item id='css' href='style.css' media-type='text/css'/></manifest><spine toc='ncx'>"_s
                          + itemrefs + u"</spine></package>"_s),
            entry(u"OEBPS/text/ch2.xhtml"_s,
                  u"<html xmlns='http://www.w3.org/1999/xhtml'><body><h1>Rozdział drugi</h1><p>Wąż i jeż.</p></body></html>"_s),
            entry(u"OEBPS/text/rozdział 1.xhtml"_s,
                  u"<?xml version='1.0'?><!DOCTYPE html PUBLIC '-//W3C//DTD XHTML 1.1//EN' 'http://www.w3.org/TR/xhtml11/DTD/xhtml11.dtd'>"
                  "<html xmlns='http://www.w3.org/1999/xhtml'><head><title>Tytuł głowy</title>"
                  "<style>p { color: red }</style><script>var ukryte = 'skrypt';</script></head>"
                  "<body><h1>Rozdział pierwszy</h1><p>Zażółć&#160;gęślą <b>jaźń</b> i&#322;&#261;ka.</p>"
                  "<p>Druga<br/>linia</p><svg><text>napis svg</text></svg></body></html>"_s),
            entry(u"OEBPS/toc.ncx"_s, u"<ncx><navMap><navLabel><text>Spis</text></navLabel></navMap></ncx>"_s),
            entry(u"OEBPS/style.css"_s, u"p { color: blue }"_s),
    };
    // (`more` replaces a file of the same name.)
    for (const io::FileEntry &e : more)
        entries.removeIf([&e](const io::FileEntry &old) { return old.path == e.path; });
    entries += more;
    return zip(entries);
}

/// The headers of the central directory whose name is `name`: `patch` is given the offset of each.
void patchCentral(QByteArray &zipBytes, const QByteArray &name, const std::function<void(char *)> &patch)
{
    qsizetype at = 0;
    bool found = false;
    while ((at = zipBytes.indexOf("PK\x01\x02", at)) >= 0) {
        const auto *h = reinterpret_cast<const unsigned char *>(zipBytes.constData() + at);
        const int length = h[28] | (h[29] << 8);
        if (zipBytes.mid(at + 46, length) == name) {
            patch(zipBytes.data() + at);
            found = true;
        }
        at += 4;
    }
    QVERIFY2(found, name.constData());
}

void putU32(char *p, quint32 v)
{
    for (int i = 0; i < 4; ++i)
        p[i] = char((v >> (8 * i)) & 0xFF);
}

} // namespace

class TestDocumentText : public QObject {
    Q_OBJECT

private Q_SLOTS:
    // ---- names and kinds ----
    void formats_data()
    {
        QTest::addColumn<QString>("path");
        QTest::addColumn<int>("format"); // -1: none
        QTest::newRow("docx") << u"zał/Umowa.docx"_s << int(DocumentFormat::Docx);
        QTest::newRow("DOCX upper") << u"UMOWA.DOCX"_s << int(DocumentFormat::Docx);
        QTest::newRow("pptx") << u"Wykład 3.pptx"_s << int(DocumentFormat::Pptx);
        QTest::newRow("odt") << u"a/b.odt"_s << int(DocumentFormat::Odt);
        QTest::newRow("epub") << u"książka.epub"_s << int(DocumentFormat::Epub);
        QTest::newRow("only a suffix") << u".docx"_s << -1;
        QTest::newRow("doc") << u"stare.doc"_s << int(DocumentFormat::Doc);
        QTest::newRow("ppt") << u"Wykład.PPT"_s << int(DocumentFormat::Ppt);
        QTest::newRow("dot") << u"szablon.dot"_s << -1;
        QTest::newRow("macro docm") << u"makro.docm"_s << -1;
        QTest::newRow("xlsx") << u"arkusz.xlsx"_s << int(DocumentFormat::Xlsx);
        QTest::newRow("ods") << u"Budżet.ODS"_s << int(DocumentFormat::Ods);
        QTest::newRow("odp") << u"slajdy/Wykład.odp"_s << int(DocumentFormat::Odp);
        QTest::newRow("macro xlsm") << u"makro.xlsm"_s << -1;
        QTest::newRow("a note") << u"Notatka.md"_s << -1;
        QTest::newRow("a docx folder") << u"docx/Notatka.md"_s << -1;
        QTest::newRow("empty") << QString() << -1;
    }
    void formats()
    {
        QFETCH(QString, path);
        QFETCH(int, format);
        const std::optional<DocumentFormat> f = documentFormatOf(path);
        QCOMPARE(f.has_value(), format >= 0);
        if (f) {
            QCOMPARE(int(*f), format);
            QCOMPARE(documentFormatOf(kindOf(*f)), f);
            QVERIFY(isDocumentKind(kindOf(*f)));
        }
        QVERIFY(!isDocumentKind(Kind::Pdf));
        QVERIFY(!isDocumentKind(Kind::Picture));
    }

    // ---- DOCX ----
    void docxText()
    {
        const QByteArray file = docx(
                u"<w:p><w:r><w:t>Zażółć gęślą jaźń</w:t></w:r><w:r><w:tab/><w:t xml:space='preserve'>Żółw </w:t></w:r>"
                 "<w:r><w:t>idzie</w:t></w:r></w:p>"
                 "<w:p><w:r><w:t>Pierwsza linia</w:t><w:br/><w:t>druga linia</w:t><w:noBreakHyphen/><w:t>x</w:t></w:r></w:p>"
                 // A text box: the same text in the choice and in its fallback — once.
                 "<w:p><w:r><mc:AlternateContent><mc:Choice><w:drawing><w:txbxContent><w:p><w:r><w:t>Napis w ramce</w:t></w:r></w:p>"
                 "</w:txbxContent></w:drawing></mc:Choice><mc:Fallback><w:pict><w:txbxContent><w:p><w:r><w:t>Napis w ramce</w:t></w:r></w:p>"
                 "</w:txbxContent></w:pict></mc:Fallback></mc:AlternateContent></w:r></w:p>"
                 // Tracked changes: the deleted text and the field's code are no text.
                 "<w:p><w:del><w:r><w:delText>usunięte słowo</w:delText></w:r></w:del><w:r><w:instrText>PAGE</w:instrText></w:r>"
                 "<w:ins><w:r><w:t>Zostało</w:t></w:r></w:ins></w:p>"
                 "<w:p/><w:p><w:r><w:t>   </w:t></w:r></w:p>"_s,
                {entry(u"word/footnotes.xml"_s,
                       u"<w:footnotes "_s + W
                               + u"><w:footnote w:type='separator'><w:p><w:r><w:separator/></w:r></w:p></w:footnote>"
                                 "<w:footnote w:id='1'><w:p><w:r><w:t>Przypis o łące</w:t></w:r></w:p></w:footnote></w:footnotes>"_s),
                 entry(u"word/endnotes.xml"_s,
                       u"<w:endnotes "_s + W
                               + u"><w:endnote w:id='1'><w:p><w:r><w:t>Przypis końcowy</w:t></w:r></w:p></w:endnote></w:endnotes>"_s)});
        const DocumentText text = mustRead(file, DocumentFormat::Docx);
        QCOMPARE(text.status, Status::Ok);
        QVERIFY(!text.truncated);
        QCOMPARE(text.pages,
                 QStringList{u"Zażółć gęślą jaźń\tŻółw idzie\nPierwsza linia\ndruga linia-x\nNapis w ramce\nZostało\n"
                             "Przypis o łące\nPrzypis końcowy"_s});
    }
    void docxMainPartFromRelationships()
    {
        // _rels/.rels names the main part: not always word/document.xml.
        QList<io::FileEntry> entries = {
                entry(u"_rels/.rels"_s,
                      u"<Relationships "_s + Rels
                              + u"><Relationship Id='r' Type='http://purl.oclc.org/ooxml/officeDocument/relationships/officeDocument' Target='/word/główny.xml'/></Relationships>"_s),
                entry(u"word/główny.xml"_s, docxBody(para(u"Tekst w innym pliku"_s))),
                entry(u"word/document.xml"_s, docxBody(para(u"Nie ten"_s)))};
        QCOMPARE(mustRead(zip(entries), DocumentFormat::Docx).pages, QStringList{u"Tekst w innym pliku"_s});
    }
    // Headers, footers and comments: the parts the main part's relationships name, after its text,
    // its footnotes and endnotes — each once, however many sections use it.
    void docxHeadersFootersComments()
    {
        const QString rel = u"http://schemas.openxmlformats.org/officeDocument/2006/relationships/"_s;
        QList<io::FileEntry> entries = {
                entry(u"word/document.xml"_s, docxBody(para(u"Treść umowy"_s))),
                entry(u"word/_rels/document.xml.rels"_s,
                      u"<Relationships "_s + Rels + u"><Relationship Id='h1' Type='"_s + rel + u"header' Target='header1.xml'/>"
                              + u"<Relationship Id='h2' Type='"_s + rel + u"header' Target='header1.xml'/>"
                              + u"<Relationship Id='f1' Type='"_s + rel + u"footer' Target='footer1.xml'/>"
                              + u"<Relationship Id='c1' Type='"_s + rel + u"comments' Target='comments.xml'/>"
                              + u"<Relationship Id='s' Type='"_s + rel + u"styles' Target='styles.xml'/></Relationships>"_s),
                entry(u"word/header1.xml"_s,
                      u"<w:hdr "_s + W + u"><w:p><w:r><w:t>Nagłówek: Spółka Żółw</w:t></w:r></w:p></w:hdr>"_s),
                entry(u"word/footer1.xml"_s, u"<w:ftr "_s + W + u"><w:p><w:r><w:t>Stopka — strona</w:t></w:r></w:p></w:ftr>"_s),
                entry(u"word/comments.xml"_s,
                      u"<w:comments "_s + W
                              + u"><w:comment w:id='0' w:author='Łucja'><w:p><w:r><w:t>Sprawdzić termin</w:t></w:r></w:p>"
                                "</w:comment></w:comments>"_s),
                entry(u"word/styles.xml"_s, u"<w:styles "_s + W + u"><w:p><w:r><w:t>nie tekst</w:t></w:r></w:p></w:styles>"_s)};
        QCOMPARE(mustRead(zip(entries), DocumentFormat::Docx).pages,
                 QStringList{u"Treść umowy\nSprawdzić termin\nNagłówek: Spółka Żółw\nStopka — strona"_s});
    }
    void docxParts()
    {
        QString body;
        for (int i = 0; i < 100; ++i)
            body += para(u"Akapit numer %1: zażółć gęślą jaźń, wąż i jeż w łące."_s.arg(i));
        DocumentLimits limits;
        limits.partChars = 1000;
        const DocumentText text = mustRead(docx(body), DocumentFormat::Docx, limits);
        QCOMPARE(text.status, Status::Ok);
        QVERIFY2(text.pages.size() >= 5 && text.pages.size() <= 10, qPrintable(QString::number(text.pages.size())));
        // Every paragraph is in some page, whole, in order.
        QString all = text.pages.join(u'\n');
        for (int i = 0; i < 100; ++i)
            QVERIFY(all.contains(u"Akapit numer %1: zażółć"_s.arg(i)));
        QVERIFY(all.indexOf(u"numer 7:"_s) < all.indexOf(u"numer 8:"_s));
        for (const QString &page : text.pages)
            QVERIFY(!page.isEmpty());
        // The default part is longer: a few pages for this text.
        QVERIFY(mustRead(docx(body), DocumentFormat::Docx).pages.size() < text.pages.size());
    }
    void docxNoText()
    {
        const DocumentText text = mustRead(docx(u"<w:p/>"_s), DocumentFormat::Docx);
        QCOMPARE(text.status, Status::Ok);
        QVERIFY(text.pages.isEmpty());
    }
    void docxMissingMainPart()
    {
        const QByteArray file = zip({entry(u"word/other.xml"_s, u"<x/>"_s)});
        QCOMPARE(mustRead(file, DocumentFormat::Docx).status, Status::Unreadable);
    }

    // ---- PPTX ----
    void pptxSlidesInTheListsOrder()
    {
        const DocumentText text = mustRead(zip(slideEntries()), DocumentFormat::Pptx);
        QCOMPARE(text.status, Status::Ok);
        QCOMPARE(text.pages, (QStringList{u"Drugi slajd\nZażółć gęślą jaźń"_s, u"Dziesiąty\npo łamaniu"_s,
                                          u"Pierwszy slajd\nŻółć i gęślą"_s}));
    }
    void pptxSlidesByNumber()
    {
        // No slide list: slide1, slide2, slide10 (not slide1, slide10, slide2).
        QList<io::FileEntry> entries = slideEntries();
        entries.removeFirst();
        entries.removeFirst();
        const DocumentText text = mustRead(zip(entries), DocumentFormat::Pptx);
        QCOMPARE(text.status, Status::Ok);
        QCOMPARE(text.pages, (QStringList{u"Pierwszy slajd\nŻółć i gęślą"_s, u"Drugi slajd\nZażółć gęślą jaźń"_s,
                                          u"Dziesiąty\npo łamaniu"_s}));
    }
    void pptxEmptySlideKeepsItsPlace()
    {
        QList<io::FileEntry> entries = slideEntries();
        entries[2] = entry(u"ppt/slides/slide1.xml"_s, slide({}));
        const DocumentText text = mustRead(zip(entries), DocumentFormat::Pptx);
        QCOMPARE(text.pages.size(), 3);
        QCOMPARE(text.pages.at(2), QString());
    }
    void pptxSpeakerNotes()
    {
        // The speaker notes of a slide (its notesSlide relationship) after the slide's own text.
        QList<io::FileEntry> entries = slideEntries();
        entries.append(entry(u"ppt/slides/_rels/slide2.xml.rels"_s,
                             u"<Relationships "_s + Rels
                                     + u"><Relationship Id='rId1' Type='http://x/relationships/notesSlide' "
                                       "Target='../notesSlides/notesSlide7.xml'/></Relationships>"_s));
        entries.append(entry(u"ppt/notesSlides/notesSlide7.xml"_s,
                             u"<p:notes "_s + A + u"><p:cSld><p:spTree><p:sp><p:txBody><a:p><a:r><a:t>Powiedzieć o żółwiu"
                                                  "</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:notes>"_s));
        const DocumentText text = mustRead(zip(entries), DocumentFormat::Pptx);
        QCOMPARE(text.pages.first(), u"Drugi slajd\nZażółć gęślą jaźń\n\nPowiedzieć o żółwiu"_s);
        QCOMPARE(text.pages.at(2), u"Pierwszy slajd\nŻółć i gęślą"_s); // (no notes)
    }
    void pptxPresentationFromRelationships()
    {
        // The presentation where _rels/.rels says (not ppt/presentation.xml), a slide listed twice
        // read once.
        QList<io::FileEntry> entries = slideEntries();
        entries[0] = entry(u"deck/main.xml"_s,
                           u"<p:presentation "_s + A
                                   + u"><p:sldIdLst><p:sldId id='256' r:id='rId5'/><p:sldId id='257' r:id='rId5'/>"
                                     "</p:sldIdLst></p:presentation>"_s);
        entries[1] = entry(u"deck/_rels/main.xml.rels"_s,
                           u"<Relationships "_s + Rels
                                   + u"><Relationship Id='rId5' Type='x/slide' Target='../ppt/slides/slide2.xml'/></Relationships>"_s);
        entries.append(entry(u"_rels/.rels"_s,
                             u"<Relationships "_s + Rels
                                     + u"><Relationship Id='rId0' Type='x/metadata/core-properties' Target='docProps/core.xml'/>"
                                       "<Relationship Id='rId1' Type='http://x/relationships/officeDocument' "
                                       "Target='/deck/main.xml'/></Relationships>"_s));
        QCOMPARE(mustRead(zip(entries), DocumentFormat::Pptx).pages, QStringList{u"Drugi slajd\nZażółć gęślą jaźń"_s});
    }
    void pptxNotAPresentation()
    {
        QCOMPARE(mustRead(zip({entry(u"x.xml"_s, u"<x/>"_s)}), DocumentFormat::Pptx).status, Status::Unreadable);
    }

    // ---- ODT ----
    void odtText()
    {
        const DocumentText text = mustRead(
                odt(u"<text:h text:outline-level='1'>Rozdział pierwszy</text:h>"
                     "<text:p>Zażółć<text:s text:c='3'/>gęślą<text:tab/>jaźń<text:line-break/>nowa linia<text:s/>koniec</text:p>"
                     "<text:tracked-changes><text:changed-region><text:deletion><text:p>skasowane</text:p></text:deletion>"
                     "</text:changed-region></text:tracked-changes>"
                     "<text:p>Przypis<text:note text:note-class='footnote'><text:note-citation>1</text:note-citation>"
                     "<text:note-body><text:p>Treść przypisu o łące</text:p></text:note-body></text:note> dalej</text:p>"
                     "<text:p><office:annotation><dc:creator>Jan Kowalski</dc:creator><dc:date>2024-01-01T10:00:00</dc:date>"
                     "<text:p>Uwaga recenzenta</text:p></office:annotation>Po uwadze</text:p>"
                     "<text:list><text:list-item><text:p>Punkt listy</text:p></text:list-item></text:list>"_s),
                DocumentFormat::Odt);
        QCOMPARE(text.status, Status::Ok);
        QCOMPARE(text.pages,
                 QStringList{u"Rozdział pierwszy\nZażółć   gęślą\tjaźń\nnowa linia koniec\nTreść przypisu o łące\n"
                             "Przypis dalej\nUwaga recenzenta\nPo uwadze\nPunkt listy"_s});
    }
    // A text's headers and footers are its master pages' in styles.xml: after its text.
    void odtHeadersAndFooters()
    {
        const QString styles = u"<office:document-styles "_s + Odf
                               + u" xmlns:style='urn:oasis:names:tc:opendocument:xmlns:style:1.0'><office:master-styles><style:master-page style:name='Standard'>"
                                 "<style:header><text:p>Nagłówek firmy Żółw</text:p></style:header>"
                                 "<style:footer><text:p>Stopka — poufne</text:p></style:footer>"
                                 "</style:master-page></office:master-styles></office:document-styles>"_s;
        QCOMPARE(mustRead(odt(u"<text:p>Treść</text:p>"_s, {entry(u"styles.xml"_s, styles)}), DocumentFormat::Odt).pages,
                 QStringList{u"Treść\nNagłówek firmy Żółw\nStopka — poufne"_s});
        // No styles.xml: the text alone.
        QCOMPARE(mustRead(odt(u"<text:p>Treść</text:p>"_s), DocumentFormat::Odt).pages, QStringList{u"Treść"_s});
    }
    void odsAndOdp()
    {
        // A spreadsheet's and a presentation's content.xml: the same paragraphs as a text's.
        const QString cells = u"<office:spreadsheet><table:table table:name='Budżet'><table:table-row>"
                               "<table:table-cell><text:p>Czynsz</text:p></table:table-cell>"
                               "<table:table-cell office:value-type='float' office:value='1200'><text:p>1200</text:p></table:table-cell>"
                               "</table:table-row></table:table></office:spreadsheet>"_s;
        QList<io::FileEntry> ods = {
                {u"mimetype"_s, "application/vnd.oasis.opendocument.spreadsheet"},
                entry(u"content.xml"_s,
                      u"<office:document-content "_s + Odf
                              + u" xmlns:table='urn:oasis:names:tc:opendocument:xmlns:table:1.0'><office:body>"_s + cells
                              + u"</office:body></office:document-content>"_s),
                entry(u"META-INF/manifest.xml"_s, u"<manifest/>"_s)};
        QCOMPARE(mustRead(zip(ods), DocumentFormat::Ods).pages, QStringList{u"Czynsz\n1200"_s});
        QList<io::FileEntry> odp = {
                {u"mimetype"_s, "application/vnd.oasis.opendocument.presentation"},
                entry(u"content.xml"_s,
                      u"<office:document-content "_s + Odf
                              + u" xmlns:draw='urn:oasis:names:tc:opendocument:xmlns:drawing:1.0'><office:body>"
                                "<office:presentation><draw:page><draw:frame><draw:text-box><text:p>Slajd o łące</text:p>"
                                "</draw:text-box></draw:frame></draw:page></office:presentation></office:body>"
                                "</office:document-content>"_s),
                entry(u"META-INF/manifest.xml"_s, u"<manifest/>"_s)};
        QCOMPARE(mustRead(zip(odp), DocumentFormat::Odp).pages, QStringList{u"Slajd o łące"_s});
        // Each sheet and each slide a page of its own (a hit names it), an empty one none.
        const QString two = u"<office:spreadsheet><table:table table:name='A'><table:table-row><table:table-cell>"
                             "<text:p>Pierwszy arkusz</text:p></table:table-cell></table:table-row></table:table>"
                             "<table:table table:name='Pusty'/>"
                             "<table:table table:name='B'><table:table-row><table:table-cell><text:p>Drugi arkusz</text:p>"
                             "</table:table-cell></table:table-row></table:table></office:spreadsheet>"_s;
        ods[1] = entry(u"content.xml"_s, u"<office:document-content "_s + Odf
                                                 + u" xmlns:table='urn:oasis:names:tc:opendocument:xmlns:table:1.0'><office:body>"_s
                                                 + two + u"</office:body></office:document-content>"_s);
        QCOMPARE(mustRead(zip(ods), DocumentFormat::Ods).pages, (QStringList{u"Pierwszy arkusz"_s, u"Drugi arkusz"_s}));
        odp[1] = entry(u"content.xml"_s,
                       u"<office:document-content "_s + Odf
                               + u" xmlns:draw='urn:oasis:names:tc:opendocument:xmlns:drawing:1.0'><office:body>"
                                 "<office:presentation><draw:page><draw:frame><draw:text-box><text:p>Slajd 1</text:p>"
                                 "</draw:text-box></draw:frame></draw:page><draw:page><draw:frame><draw:text-box>"
                                 "<text:p>Slajd 2</text:p></draw:text-box></draw:frame></draw:page></office:presentation>"
                                 "</office:body></office:document-content>"_s);
        QCOMPARE(mustRead(zip(odp), DocumentFormat::Odp).pages, (QStringList{u"Slajd 1"_s, u"Slajd 2"_s}));
        // A text's tables stay in its text.
        QCOMPARE(mustRead(odt(u"<text:p>Przed</text:p><table:table xmlns:table='urn:oasis:names:tc:opendocument:xmlns:table:1.0'>"
                               "<table:table-row><table:table-cell><text:p>Komórka</text:p></table:table-cell></table:table-row>"
                               "</table:table><text:p>Po</text:p>"_s),
                          DocumentFormat::Odt)
                         .pages,
                 QStringList{u"Przed\nKomórka\nPo"_s});
        QCOMPARE(kindName(kindOf(DocumentFormat::Odp)), u"document"_s);
        QCOMPARE(kindName(kindOf(DocumentFormat::Xlsx)), u"document"_s);
    }

    // ---- XLSX ----
    void xlsxSheets()
    {
        // One page per sheet in the workbook's order: shared strings, inline strings, numbers and
        // formulas' results, a row's cells joined by tabs; a hidden part's text is no cell's.
        const QString ns = u"xmlns='http://schemas.openxmlformats.org/spreadsheetml/2006/main' "
                            "xmlns:r='http://schemas.openxmlformats.org/officeDocument/2006/relationships'"_s;
        const QList<io::FileEntry> entries = {
                entry(u"xl/workbook.xml"_s,
                      u"<workbook "_s + ns
                              + u"><sheets><sheet name='Druga' sheetId='2' r:id='rId2'/><sheet name='Pierwsza' sheetId='1' "
                                "r:id='rId1'/></sheets></workbook>"_s),
                entry(u"xl/_rels/workbook.xml.rels"_s,
                      u"<Relationships "_s + Rels
                              + u"><Relationship Id='rId1' Type='x/worksheet' Target='worksheets/sheet1.xml'/>"
                                "<Relationship Id='rId2' Type='x/worksheet' Target='worksheets/sheet2.xml'/></Relationships>"_s),
                entry(u"xl/sharedStrings.xml"_s,
                      u"<sst "_s + ns
                              + u"><si><t>Zażółć</t></si><si><r><t>gęślą </t></r><r><t>jaźń</t></r></si>"
                                "<si><t>Łąka</t><rPh><t>fonetyka</t></rPh></si></sst>"_s),
                entry(u"xl/worksheets/sheet1.xml"_s,
                      u"<worksheet "_s + ns
                              + u"><sheetData><row r='1'><c r='A1' t='s'><v>0</v></c><c r='B1' t='s'><v>1</v></c></row>"
                                "<row r='2'><c r='A2'><v>42.5</v></c><c r='B2' t='inlineStr'><is><t>w linii</t></is></c>"
                                "<c r='C2'><f>A2*2</f><v>85</v></c><c r='D2' t='s'><v>99</v></c></row></sheetData></worksheet>"_s),
                entry(u"xl/worksheets/sheet2.xml"_s,
                      u"<worksheet "_s + ns + u"><sheetData><row r='1'><c r='A1' t='s'><v>2</v></c></row></sheetData></worksheet>"_s),
        };
        const DocumentText text = mustRead(zip(entries), DocumentFormat::Xlsx);
        QCOMPARE(text.status, Status::Ok);
        QCOMPARE(text.pages, (QStringList{u"Łąka"_s, u"Zażółć\tgęślą jaźń\n42.5\tw linii\t85"_s}));
        QCOMPARE(mustRead(zip({entry(u"x.xml"_s, u"<x/>"_s)}), DocumentFormat::Xlsx).status, Status::Unreadable);
        // Shared strings with a DOCTYPE of their own entities ("billion laughs"): none of them; a
        // sheet with one: no rows. The workbook still reads.
        QList<io::FileEntry> hostile = entries;
        hostile[2] = entry(u"xl/sharedStrings.xml"_s,
                           u"<!DOCTYPE sst [<!ENTITY a 'ha'><!ENTITY b '&a;&a;&a;&a;'>]><sst "_s + ns
                                   + u"><si><t>&b;</t></si></sst>"_s);
        hostile[4] = entry(u"xl/worksheets/sheet2.xml"_s,
                           u"<!DOCTYPE worksheet [<!ENTITY x 'y'>]><worksheet "_s + ns
                                   + u"><sheetData><row><c t='inlineStr'><is><t>&x;</t></is></c></row></sheetData></worksheet>"_s);
        const DocumentText guarded = mustRead(zip(hostile), DocumentFormat::Xlsx);
        QCOMPARE(guarded.status, Status::Ok);
        QCOMPARE(guarded.pages, (QStringList{QString(), u"42.5\tw linii\t85"_s}));
        // A record of these kinds survives the cache.
        for (const DocumentFormat f : {DocumentFormat::Xlsx, DocumentFormat::Ods, DocumentFormat::Odp}) {
            const Record r = documentRecord(f, text, 3);
            QCOMPARE(decodeRecord(encodeRecord(r))->kind, kindOf(f));
        }
    }

    void odtEncrypted()
    {
        QList<io::FileEntry> entries = {
                {u"mimetype"_s, "application/vnd.oasis.opendocument.text"},
                entry(u"META-INF/manifest.xml"_s,
                      u"<manifest xmlns:manifest='urn:oasis:names:tc:opendocument:xmlns:manifest:1.0'><manifest:file-entry>"
                      "<manifest:encryption-data manifest:checksum='x'/></manifest:file-entry></manifest>"_s),
                {u"content.xml"_s, QByteArray("\x01\x02garbage")}};
        const DocumentText text = mustRead(zip(entries), DocumentFormat::Odt);
        QCOMPARE(text.status, Status::Locked);
        QVERIFY(text.pages.isEmpty());
    }

    // ---- EPUB ----
    void epubSpineOrder()
    {
        const DocumentText text = mustRead(epub(), DocumentFormat::Epub);
        QCOMPARE(text.status, Status::Ok);
        // The spine: ch1 (a percent-encoded name with a fragment), the NCX is no text, ch2. Not the
        // archive's order (ch2 first); no script, style, head, SVG; &nbsp;-like references; <br> splits.
        QCOMPARE(text.pages,
                 (QStringList{u"Rozdział pierwszy\nZażółć gęślą jaźń iłąka.\nDruga\nlinia"_s,
                              u"Rozdział drugi\nWąż i jeż."_s}));
    }
    void epubNamedEntities()
    {
        // EPUB 2's XHTML uses HTML's named entities that XML does not declare.
        QList<io::FileEntry> entries = {
                {u"mimetype"_s, "application/epub+zip"},
                entry(u"META-INF/container.xml"_s,
                      u"<container><rootfiles><rootfile full-path='o.opf'/></rootfiles></container>"_s),
                entry(u"o.opf"_s,
                      u"<package><manifest><item id='a' href='a.xhtml' media-type='application/xhtml+xml'/></manifest>"
                      "<spine><itemref idref='a'/></spine></package>"_s),
                entry(u"a.xhtml"_s,
                      u"<?xml version='1.0'?><!DOCTYPE html PUBLIC '-//W3C//DTD XHTML 1.0 Strict//EN' 'http://www.w3.org/TR/xhtml1/DTD/xhtml1-strict.dtd'>"
                      "<html xmlns='http://www.w3.org/1999/xhtml'><body><p>Zażółć&nbsp;gęślą &mdash; &eacute;lan &hellip; &unknownentity; koniec</p></body></html>"_s)};
        const DocumentText text = mustRead(zip(entries), DocumentFormat::Epub);
        QCOMPARE(text.status, Status::Ok);
        QCOMPARE(text.pages, QStringList{u"Zażółć gęślą — élan … koniec"_s});
    }
    void epubWithoutPackageReadsFilesByName()
    {
        QList<io::FileEntry> entries = {
                {u"mimetype"_s, "application/epub+zip"},
                entry(u"b.xhtml"_s, u"<html><body><p>Drugi plik</p></body></html>"_s),
                entry(u"a.html"_s, u"<html><body><p>Pierwszy plik</p></body></html>"_s)};
        const DocumentText text = mustRead(zip(entries), DocumentFormat::Epub);
        QCOMPARE(text.status, Status::Ok);
        QCOMPARE(text.pages, (QStringList{u"Pierwszy plik"_s, u"Drugi plik"_s}));
    }
    void epubLongFileIsCut()
    {
        QString body;
        for (int i = 0; i < 60; ++i)
            body += u"<p>Akapit %1 o zażółconej gęślej jaźni, długi akapit wypełniający stronę tekstem.</p>"_s.arg(i);
        QList<io::FileEntry> entries = {
                {u"mimetype"_s, "application/epub+zip"},
                entry(u"META-INF/container.xml"_s,
                      u"<container><rootfiles><rootfile full-path='o.opf'/></rootfiles></container>"_s),
                entry(u"o.opf"_s,
                      u"<package><manifest><item id='a' href='a.xhtml' media-type='application/xhtml+xml'/></manifest>"
                      "<spine><itemref idref='a'/></spine></package>"_s),
                entry(u"a.xhtml"_s, u"<html><body>"_s + body + u"</body></html>"_s)};
        DocumentLimits limits;
        limits.epubUnitChars = 1000;
        const DocumentText text = mustRead(zip(entries), DocumentFormat::Epub, limits);
        QVERIFY(text.pages.size() >= 4);
        QVERIFY(text.pages.join(u'\n').contains(u"Akapit 59 o zażółconej"_s));
    }
    void epubMissingFileIsSkipped()
    {
        // A spine item that is not in the archive: the others are read.
        const DocumentText text = mustRead(
                epub({}, u"<itemref idref='ch1'/><itemref idref='ghost'/><itemref idref='ch2'/>"_s), DocumentFormat::Epub);
        QCOMPARE(text.pages.size(), 2);
    }

    // ---- hostile and damaged files ----
    void notAZip_data()
    {
        QTest::addColumn<QByteArray>("bytes");
        QTest::newRow("empty") << QByteArray();
        QTest::newRow("text") << QByteArray("To nie jest archiwum ZIP, tylko tekst z ąęś.");
        QTest::newRow("PK only") << QByteArray("PK\x03\x04");
        QTest::newRow("an empty archive") << QByteArray("PK\x05\x06" + QByteArray(18, '\0'));
        // An encrypted DOCX is an OLE2 file.
        QTest::newRow("OLE2") << (QByteArray("\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1") + QByteArray(600, '\0'));
        QTest::newRow("zeros") << QByteArray(5000, '\0');
        QByteArray random;
        for (int i = 0; i < 4000; ++i)
            random.append(char(QRandomGenerator(7).bounded(256) ^ (i * 31)));
        QTest::newRow("random") << random;
    }
    void notAZip()
    {
        QFETCH(QByteArray, bytes);
        for (const DocumentFormat format :
             {DocumentFormat::Docx, DocumentFormat::Pptx, DocumentFormat::Odt, DocumentFormat::Epub}) {
            const DocumentText text = mustRead(bytes, format);
            QCOMPARE(text.status, Status::Unreadable);
            QVERIFY(text.pages.isEmpty());
        }
    }
    void truncatedArchive()
    {
        const QByteArray file = docx(para(u"Zażółć gęślą jaźń"_s));
        // (The central directory is at the end: a cut file has none.)
        for (const qsizetype keep : {file.size() / 2, file.size() - 30, qsizetype(10)})
            QCOMPARE(mustRead(file.left(keep), DocumentFormat::Docx).status, Status::Unreadable);
    }
    void truncatedXmlKeepsWhatWasRead()
    {
        const DocumentText text = mustRead(
                docx(para(u"Pierwszy akapit"_s) + u"<w:r><w:t>Luźny tekst</w:t></w:r>"_s + para(u"Drugi akapit"_s)
                             + u"<w:p><w:r><w:t>Trzeci akapit</w:t></w:r><w:r><w:t>urw"_s),
                DocumentFormat::Docx);
        QCOMPARE(text.status, Status::Ok);
        QVERIFY2(!text.pages.isEmpty(), "nothing read");
        // (Text outside a paragraph is one of its own; the paragraph still open keeps what it had.)
        QCOMPARE(text.pages.first(), u"Pierwszy akapit\nLuźny tekst\nDrugi akapit\nTrzeci akapiturw"_s);
        // An e-book's text after its body (kept, at the end), and a container naming no package (its
        // files by name).
        const DocumentText book = mustRead(
                epub({entry(u"OEBPS/text/ch2.xhtml"_s, u"<html xmlns='http://www.w3.org/1999/xhtml'><body><h1>Rozdział</h1></body>Ogon</html>"_s)}),
                DocumentFormat::Epub);
        QVERIFY2(book.pages.size() == 2 && book.pages.at(1) == u"Rozdział\nOgon"_s, qPrintable(book.pages.join(u" | "_s)));
        const DocumentText byName = mustRead(epub({entry(u"META-INF/container.xml"_s, u"<container><rootfiles/></container>"_s)}),
                                             DocumentFormat::Epub);
        QCOMPARE(byName.status, Status::Ok);
        QCOMPARE(byName.pages.size(), 2);
    }
    void notXml()
    {
        const DocumentText text = mustRead(zip({entry(u"word/document.xml"_s, u"to nie jest XML ąęś"_s)}), DocumentFormat::Docx);
        QVERIFY(text.pages.isEmpty());
    }
    void zipBombPart()
    {
        // A part that unpacks to 64 MB of "a" (some 64 KB packed): over the part limit — never unpacked.
        QString xml = docxBody(QString());
        xml.insert(xml.indexOf(u"<w:body>"_s) + 8, u"<w:p><w:r><w:t>"_s + QString(64 << 20, u'a') + u"</w:t></w:r></w:p>"_s);
        const QByteArray file = zip({entry(u"word/document.xml"_s, xml)});
        QVERIFY2(file.size() < (1 << 20), "the fixture is not a bomb");
        QElapsedTimer timer;
        timer.start();
        const DocumentText text = mustRead(file, DocumentFormat::Docx);
        QCOMPARE(text.status, Status::Unreadable);
        QVERIFY(text.pages.isEmpty());
        QVERIFY(timer.elapsed() < 2000 * qMax(1, qEnvironmentVariableIntValue("BRULION_TEST_SLOWDOWN")));
    }
    void forgedSize()
    {
        // The header says 2 GB for a few bytes: refused before memory is set aside for it.
        QByteArray file = docx(para(u"Zażółć gęślą jaźń"_s));
        patchCentral(file, "word/document.xml", [](char *h) { putU32(h + 24, 0x7FFFFFFF); });
        QCOMPARE(mustRead(file, DocumentFormat::Docx).status, Status::Unreadable);
        // A size under the limit but more than any deflate stream gives (a 40-byte part claiming 20 MB).
        QByteArray small = docx(para(u"Zażółć"_s));
        patchCentral(small, "word/document.xml", [](char *h) { putU32(h + 24, 20 << 20); });
        QCOMPARE(mustRead(small, DocumentFormat::Docx).status, Status::Unreadable);
    }
    void forgedSmallerSize()
    {
        // A size smaller than the real one: the part is damaged, not cut quietly into something else.
        QByteArray file = docx(para(u"Zażółć gęślą jaźń, wąż i jeż"_s) + para(QString(500, u'x')));
        patchCentral(file, "word/document.xml", [](char *h) { putU32(h + 24, 40); });
        const DocumentText text = mustRead(file, DocumentFormat::Docx);
        QVERIFY(text.pages.isEmpty() || !text.pages.join(QString()).contains(u"xxxxxxxxxx"_s));
    }
    void tooManyEntries()
    {
        QList<io::FileEntry> entries = {entry(u"word/document.xml"_s, docxBody(para(u"Tekst"_s)))};
        for (int i = 0; i < 100; ++i)
            entries.append({u"junk/%1.bin"_s.arg(i), QByteArray("x")});
        const QByteArray file = zip(entries);
        DocumentLimits limits;
        limits.maxEntries = 50;
        QCOMPARE(mustRead(file, DocumentFormat::Docx, limits).status, Status::Unreadable);
        QCOMPARE(mustRead(file, DocumentFormat::Docx).status, Status::Ok);
        // The directory's own size in the end record: far more than the file holds.
        QByteArray forged = file;
        const qsizetype end = forged.lastIndexOf("PK\x05\x06");
        putU32(forged.data() + end + 12, 0x7FFFFFFF);
        QCOMPARE(mustRead(forged, DocumentFormat::Docx).status, Status::Unreadable);
        // ZIP64 markers: not one of these formats' files.
        forged = file;
        forged[end + 10] = '\xff';
        forged[end + 11] = '\xff';
        QCOMPARE(mustRead(forged, DocumentFormat::Docx).status, Status::Unreadable);
    }
    void fileTooLarge()
    {
        const QByteArray file = docx(para(u"Tekst"_s));
        DocumentLimits limits;
        limits.maxFileBytes = file.size() - 1;
        QCOMPARE(mustRead(file, DocumentFormat::Docx, limits).status, Status::TooLarge);
        limits.maxFileBytes = file.size();
        QCOMPARE(mustRead(file, DocumentFormat::Docx, limits).status, Status::Ok);
    }
    void totalUnpackedLimit()
    {
        // Slides of 1 MB each (before their unpacking they are tiny): the sum stops at 3 MB.
        QList<io::FileEntry> entries;
        QString list;
        QString rels;
        for (int i = 1; i <= 6; ++i) {
            const QString name = u"ppt/slides/slide%1.xml"_s.arg(i);
            entries.append(entry(name, slide({u"Slajd %1 "_s.arg(i) + QString(1 << 20, u'z')})));
            list += u"<p:sldId id='%1' r:id='r%1'/>"_s.arg(i);
            rels += u"<Relationship Id='r%1' Target='slides/slide%1.xml'/>"_s.arg(i);
        }
        entries.append(entry(u"ppt/presentation.xml"_s, u"<p:presentation "_s + A + u"><p:sldIdLst>"_s + list + u"</p:sldIdLst></p:presentation>"_s));
        entries.append(entry(u"ppt/_rels/presentation.xml.rels"_s, u"<Relationships "_s + Rels + u">"_s + rels + u"</Relationships>"_s));
        DocumentLimits limits;
        limits.maxTotalBytes = 3'500'000;
        const DocumentText text = mustRead(zip(entries), DocumentFormat::Pptx, limits);
        QCOMPARE(text.status, Status::Ok);
        QVERIFY(text.truncated);
        QVERIFY(text.pages.size() >= 3);
        QCOMPARE(text.pages.size(), 6); // (the slides are listed; those past the limit have no text)
        QVERIFY(text.pages.at(0).startsWith(u"Slajd 1 "_s));
        QVERIFY(text.pages.at(5).isEmpty());
    }
    void textLimit()
    {
        QString body;
        for (int i = 0; i < 200; ++i)
            body += para(u"Zażółć gęślą jaźń numer %1 — wąż i jeż."_s.arg(i));
        DocumentLimits limits;
        limits.maxTextChars = 1500;
        const DocumentText text = mustRead(docx(body), DocumentFormat::Docx, limits);
        QCOMPARE(text.status, Status::Ok);
        QVERIFY(text.truncated);
        qsizetype total = 0;
        for (const QString &page : text.pages)
            total += page.size();
        QVERIFY2(total <= 1500 + 1, qPrintable(QString::number(total)));
        QVERIFY(total > 1000);
        QVERIFY(text.pages.join(QString()).contains(u"numer 0 "_s));
        QVERIFY(!text.pages.join(QString()).contains(u"numer 199"_s));
    }
    void encryptedEntry()
    {
        // The "encrypted" bit of the entry: its bytes are skipped, never read as XML.
        QByteArray file = docx(para(u"Tajne"_s));
        patchCentral(file, "word/document.xml", [](char *h) { h[8] = char(h[8] | 1); });
        const DocumentText text = mustRead(file, DocumentFormat::Docx);
        QCOMPARE(text.status, Status::Locked);
        QVERIFY(text.pages.isEmpty());
    }
    void unsupportedCompression()
    {
        // Method 99 (AES) / 12 (bzip2): not deflate — the entry is skipped.
        QByteArray file = docx(para(u"Tekst"_s));
        patchCentral(file, "word/document.xml", [](char *h) { h[10] = 12; h[11] = 0; });
        const DocumentText text = mustRead(file, DocumentFormat::Docx);
        QCOMPARE(text.status, Status::Unreadable);
        QVERIFY(text.pages.isEmpty());
    }
    void entitiesNeverExpand_data()
    {
        QTest::addColumn<QString>("doctype");
        QTest::addColumn<QString>("reference");
        // "Billion laughs".
        QString bomb = u"<!DOCTYPE w:document ["_s;
        bomb += u"<!ENTITY a0 'lol lol lol lol lol lol lol lol lol lol'>"_s;
        for (int i = 1; i <= 9; ++i)
            bomb += u"<!ENTITY a%1 '&a%2;&a%2;&a%2;&a%2;&a%2;&a%2;&a%2;&a%2;&a%2;&a%2;'>"_s.arg(i).arg(i - 1);
        bomb += u"]>"_s;
        QTest::newRow("billion laughs") << bomb << u"&a9;"_s;
        QTest::newRow("a file") << u"<!DOCTYPE w:document [<!ENTITY x SYSTEM 'file:///etc/passwd'>]>"_s << u"&x;"_s;
        QTest::newRow("a file, public") << u"<!DOCTYPE w:document [<!ENTITY x PUBLIC 'a' 'file:///etc/hostname'>]>"_s << u"&x;"_s;
        QTest::newRow("a web address") << u"<!DOCTYPE w:document [<!ENTITY x SYSTEM 'http://127.0.0.1:1/x'>]>"_s << u"&x;"_s;
        QTest::newRow("a parameter entity")
                << u"<!DOCTYPE w:document [<!ENTITY % p SYSTEM 'file:///etc/passwd'> %p;]>"_s << u"x"_s;
        QTest::newRow("small own entity") << u"<!DOCTYPE w:document [<!ENTITY x 'ukryte'>]>"_s << u"&x;"_s;
    }
    void entitiesNeverExpand()
    {
        QFETCH(QString, doctype);
        QFETCH(QString, reference);
        const QString xml = u"<?xml version='1.0'?>"_s + doctype + u"<w:document "_s + W
                            + u"><w:body><w:p><w:r><w:t>Przed</w:t></w:r></w:p><w:p><w:r><w:t>"_s + reference
                            + u"</w:t></w:r></w:p></w:body></w:document>"_s;
        QElapsedTimer timer;
        timer.start();
        const DocumentText text = mustRead(zip({entry(u"word/document.xml"_s, xml)}), DocumentFormat::Docx);
        QVERIFY(timer.elapsed() < 2000 * qMax(1, qEnvironmentVariableIntValue("BRULION_TEST_SLOWDOWN")));
        const QString all = text.pages.join(u'\n');
        QVERIFY2(all.size() < 200, qPrintable(QString::number(all.size())));
        QVERIFY(!all.contains(u"root:"_s));
        QVERIFY(!all.contains(u"lol"_s));
        QVERIFY(!all.contains(u"ukryte"_s));
        // The same in an EPUB's XHTML and an ODT.
        const QString xhtml = u"<?xml version='1.0'?>"_s + doctype.replace(u"w:document"_s, u"html"_s)
                              + u"<html><body><p>Przed</p><p>"_s + reference + u"</p></body></html>"_s;
        const DocumentText book = mustRead(
                zip({{u"mimetype"_s, "application/epub+zip"}, entry(u"a.xhtml"_s, xhtml)}), DocumentFormat::Epub);
        const QString bookText = book.pages.join(u'\n');
        QVERIFY(bookText.size() < 200 && !bookText.contains(u"root:"_s) && !bookText.contains(u"lol"_s));
    }
    void randomDamage()
    {
        // Flipped bytes everywhere in valid files: some status, no crash, no hang, no huge text.
        const QList<std::pair<DocumentFormat, QByteArray>> files = {
                {DocumentFormat::Docx, docx(para(u"Zażółć gęślą jaźń"_s) + para(u"Wąż i jeż w łące"_s))},
                {DocumentFormat::Pptx, zip(slideEntries())},
                {DocumentFormat::Odt, odt(u"<text:p>Zażółć gęślą jaźń</text:p>"_s)},
                {DocumentFormat::Epub, epub()}};
        QRandomGenerator random(20261123);
        for (const auto &[format, original] : files) {
            for (int round = 0; round < 150; ++round) {
                QByteArray bytes = original;
                const int flips = 1 + random.bounded(6);
                for (int i = 0; i < flips; ++i)
                    bytes[random.bounded(int(bytes.size()))] = char(random.bounded(256));
                if (round % 5 == 0)
                    bytes.truncate(random.bounded(int(bytes.size())));
                const DocumentText text = mustRead(bytes, format);
                qsizetype total = 0;
                for (const QString &page : text.pages)
                    total += page.size();
                QVERIFY(total < 10'000);
            }
        }
    }
    void damagedXmlInsideAValidArchive()
    {
        // Damage inside the XML (the archive's checksum is right: the parts are written damaged).
        QRandomGenerator random(7);
        const QString good = docxBody(para(u"Zażółć gęślą jaźń"_s) + para(u"Wąż i jeż w łące"_s));
        for (int round = 0; round < 200; ++round) {
            QByteArray xml = good.toUtf8();
            for (int i = 0; i < 1 + random.bounded(5); ++i)
                xml[random.bounded(int(xml.size()))] = char(random.bounded(256));
            if (round % 4 == 0)
                xml.truncate(random.bounded(int(xml.size())));
            const DocumentText text = mustRead(zip({{u"word/document.xml"_s, xml}}), DocumentFormat::Docx);
            QVERIFY(text.pages.join(QString()).size() < 1000);
        }
    }
    void cancelled()
    {
        // Asked every few thousand tokens: a long part is stopped.
        QString body;
        for (int i = 0; i < 20000; ++i)
            body += para(u"Zażółć gęślą jaźń"_s);
        const QByteArray file = docx(body);
        int asked = 0;
        const std::optional<DocumentText> text =
                read(file, DocumentFormat::Docx, {}, [&asked] { return ++asked > 2; });
        QVERIFY(!text);
        QVERIFY(asked >= 3);
        // Already cancelled before it begins to read the parts.
        QVERIFY(!read(docx(para(u"x"_s)), DocumentFormat::Docx, {}, [] { return true; }));
        QVERIFY(read(file, DocumentFormat::Docx, {}, [] { return false; }));
    }
    void unusableDevices()
    {
        QBuffer closed;
        closed.setData(docx(para(u"x"_s)));
        QCOMPARE(extractDocumentText(closed, DocumentFormat::Docx)->status, Status::Unreadable);
        QBuffer writeOnly;
        writeOnly.open(QIODevice::WriteOnly);
        QCOMPARE(extractDocumentText(writeOnly, DocumentFormat::Docx)->status, Status::Unreadable);
    }

    // ---- records and search ----
    void record()
    {
        const DocumentText text = mustRead(zip(slideEntries()), DocumentFormat::Pptx);
        const Record record = documentRecord(DocumentFormat::Pptx, text, 7);
        QCOMPARE(record.kind, Kind::Pptx);
        QCOMPARE(record.extractor, 7u);
        QCOMPARE(record.pageCount, 3);
        QVERIFY(!record.locked && !record.unreadable);
        QCOMPARE(record.pages.size(), 3);
        QCOMPARE(record.pages.at(0).source, PageSource::TextLayer);
        QCOMPARE(record.pages.at(0).text, text.pages.at(0));
        const std::optional<Record> back = decodeRecord(encodeRecord(record));
        QVERIFY(back);
        QCOMPARE(*back, record);
        // One page alone, and the header's kind.
        const QByteArray bytes = encodeRecord(record);
        QCOMPARE(decodeRecordPage(bytes, 2)->text, text.pages.at(1));
        QCOMPARE(decodeRecordInfo(bytes)->kind, Kind::Pptx);
    }
    void recordKindsRoundTrip()
    {
        for (const Kind kind : {Kind::Docx, Kind::Pptx, Kind::Odt, Kind::Epub, Kind::Doc, Kind::Ppt}) {
            Record r;
            r.kind = kind;
            r.pageCount = 1;
            r.pages = {Page{PageSource::TextLayer, u"Zażółć"_s, {}, {}}};
            QCOMPARE(decodeRecord(encodeRecord(r))->kind, kind);
        }
        // A kind past the known ones is no record.
        Record r;
        r.kind = Kind::Epub;
        QByteArray bytes = encodeRecord(r);
        bytes[12] = 7;
        QVERIFY(!decodeRecord(bytes));
    }
    void recordOfBadFiles()
    {
        DocumentText locked;
        locked.status = Status::Locked;
        const Record l = documentRecord(DocumentFormat::Odt, locked, 1);
        QVERIFY(l.locked && !l.unreadable && l.pages.isEmpty() && l.pageCount == 0);
        DocumentText broken;
        const Record b = documentRecord(DocumentFormat::Docx, broken, 1);
        QVERIFY(!b.locked && b.unreadable && b.pages.isEmpty());
        // A page is cut at the record's limit.
        DocumentText big;
        big.status = Status::Ok;
        big.pages = {QString(MaxPageText + 500, u'a')};
        QCOMPARE(documentRecord(DocumentFormat::Epub, big, 1).pages.at(0).text.size(), MaxPageText);
    }
    void search()
    {
        AttachmentSearch s;
        const DocumentText slides = mustRead(zip(slideEntries()), DocumentFormat::Pptx);
        s.set(AttachmentSearch::prepare(u"wykłady/Algebra.pptx"_s, documentRecord(DocumentFormat::Pptx, slides, 1)));
        const DocumentText doc = mustRead(docx(para(u"Umowa o dzieło: żółw zielony"_s)), DocumentFormat::Docx);
        s.set(AttachmentSearch::prepare(u"umowy/Umowa.docx"_s, documentRecord(DocumentFormat::Docx, doc, 1)));
        Record pdf;
        pdf.kind = Kind::Pdf;
        pdf.pageCount = 1;
        pdf.pages = {Page{PageSource::TextLayer, u"Żółw w pliku PDF"_s, {}, {}}};
        s.set(AttachmentSearch::prepare(u"a.pdf"_s, pdf));
        const AttachmentSearch::PageText pageText = [&](const QString &path, int page) -> std::optional<Page> {
            if (path == u"wykłady/Algebra.pptx"_s)
                return Page{PageSource::TextLayer, slides.pages.value(page - 1), {}, {}};
            if (path == u"umowy/Umowa.docx"_s)
                return Page{PageSource::TextLayer, doc.pages.value(page - 1), {}, {}};
            return std::nullopt;
        };
        // The slide's page, its excerpt and what the viewer would search for (diacritics optional).
        const QList<AttachmentSearch::Hit> slideHits = s.search(u"zazolc gesla"_s, 10, Scope::Documents, pageText);
        QCOMPARE(slideHits.size(), 1);
        QCOMPARE(slideHits.at(0).path, u"wykłady/Algebra.pptx"_s);
        QCOMPARE(slideHits.at(0).kind, Kind::Pptx);
        QCOMPARE(slideHits.at(0).page, 1);
        QCOMPARE(slideHits.at(0).pageCount, 3);
        QVERIFY(slideHits.at(0).excerpt.contains(u"Zażółć gęślą"_s));
        // The kinds: documents are not PDFs.
        const auto paths = [&](Scopes kinds) {
            QStringList out;
            for (const AttachmentSearch::Hit &h : s.search(u"zolw"_s, 10, kinds, pageText))
                out.append(h.path);
            return out;
        };
        QVERIFY(paths(Scope::Documents).contains(u"umowy/Umowa.docx"_s));
        QVERIFY(!paths(Scope::Documents).contains(u"a.pdf"_s));
        QCOMPARE(paths(Scope::Pdf), QStringList{u"a.pdf"_s});
        QVERIFY(paths(AttachmentScopes).contains(u"a.pdf"_s) && paths(AttachmentScopes).contains(u"umowy/Umowa.docx"_s));
        QVERIFY(paths(Scope::Pictures).isEmpty());
        // The file's name.
        const QList<AttachmentSearch::Hit> byName = s.search(u"algebra"_s, 10, Scope::Documents, pageText);
        QCOMPARE(byName.size(), 1);
        QVERIFY(byName.at(0).nameOnly);
    }
    void nameOnlyForAnUnreadableFile()
    {
        AttachmentSearch s;
        DocumentText broken;
        s.set(AttachmentSearch::prepare(u"Zepsuty plik.docx"_s, documentRecord(DocumentFormat::Docx, broken, 1)));
        const QList<AttachmentSearch::Hit> hits = s.search(u"zepsuty"_s, 10);
        QCOMPARE(hits.size(), 1);
        QVERIFY(hits.at(0).nameOnly);
        QCOMPARE(hits.at(0).kind, Kind::Docx);
    }

    // ---- RTF ----
    // ---- Pictures in documents (for OCR: docs/UI.md "Searching attachments") ----------------
    // DOCX: the main part's pictures (DrawingML a:blip r:embed, VML v:imagedata r:id) by its
    // relationships, at the page (part) of their paragraph; an external link, a format OCR cannot
    // read (EMF) and the headers' pictures (a logo on every page) are left out; one picture once.
    void docxPictures()
    {
        const QString drawing = u"<w:p><w:r><w:drawing><wp:inline xmlns:wp='http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing'>"
                                "<a:graphic xmlns:a='http://schemas.openxmlformats.org/drawingml/2006/main'><a:graphicData>"
                                "<pic:pic xmlns:pic='http://schemas.openxmlformats.org/drawingml/2006/picture'><pic:blipFill>"
                                "<a:blip xmlns:r='http://schemas.openxmlformats.org/officeDocument/2006/relationships' r:embed='%1'/>"
                                "</pic:blipFill></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"
                                "<w:r><w:t>Rysunek %2</w:t></w:r></w:p>"_s;
        const QString vml = u"<w:p><w:r><w:pict><v:shape xmlns:v='urn:schemas-microsoft-com:vml'>"
                            "<v:imagedata xmlns:r='http://schemas.openxmlformats.org/officeDocument/2006/relationships' r:id='rOld'/>"
                            "<v:fill xmlns:r='http://schemas.openxmlformats.org/officeDocument/2006/relationships' r:id='rFill'/>"
                            "</v:shape></w:pict></w:r></w:p>"_s;
        QString body = para(u"Wstęp o żółwiach, który zajmuje całą pierwszą część."_s);
        body += drawing.arg(u"rImg", u"1") + drawing.arg(u"rImg", u"1 jeszcze raz") + vml + drawing.arg(u"rLink", u"2")
                + drawing.arg(u"rEmf", u"3") + drawing.arg(u"rBrak", u"4");
        const QString rels = u"<Relationships "_s + Rels
                             + u"><Relationship Id='rImg' Type='x/image' Target='media/image1.png'/>"
                               "<Relationship Id='rOld' Type='x/image' Target='media/stary.JPEG'/>"
                               "<Relationship Id='rFill' Type='x/image' Target='media/wypelnienie.png'/>"
                               "<Relationship Id='rLink' Type='x/image' Target='https://example.pl/a.png' TargetMode='External'/>"
                               "<Relationship Id='rEmf' Type='x/image' Target='media/image3.emf'/>"
                               "<Relationship Id='rHead' Type='x/header' Target='header1.xml'/></Relationships>"_s;
        const QString header = u"<w:hdr "_s + W + u">"_s + drawing.arg(u"rLogo", u"logo") + u"</w:hdr>"_s;
        const QString headerRels = u"<Relationships "_s + Rels
                                   + u"><Relationship Id='rLogo' Type='x/image' Target='media/logo.png'/></Relationships>"_s;
        DocumentLimits limits;
        limits.partChars = 20;
        const DocumentText text = mustRead(docx(body, {entry(u"word/_rels/document.xml.rels"_s, rels),
                                                       entry(u"word/header1.xml"_s, header),
                                                       entry(u"word/_rels/header1.xml.rels"_s, headerRels),
                                                       {u"word/media/stary.JPEG"_s, QByteArray(10, 'j')},
                                                       {u"word/media/logo.png"_s, QByteArray(10, 'l')}}),
                                           DocumentFormat::Docx, limits);
        QCOMPARE(text.status, Status::Ok);
        // The pictures' paragraph ("Rysunek 1") starts the second part.
        QVERIFY(text.pages.at(1).startsWith(u"Rysunek 1"_s));
        // (The fourth page: the header's text, after the document's; its logo is no picture of it.)
        QCOMPARE(text.pages.size(), 4);
        QCOMPARE(text.pages.at(3), u"Rysunek logo"_s);
        QCOMPARE(text.pictures, (QList<DocumentPicture>{{2, u"word/media/image1.png"_s}, {3, u"word/media/stary.JPEG"_s}}));
    }
    // A document of pictures only (pages scanned into Word): a page for them, without text.
    void docxPicturesOnly()
    {
        const QString drawing = u"<w:p><w:r><w:drawing><a:blip xmlns:a='http://schemas.openxmlformats.org/drawingml/2006/main' "
                                "xmlns:r='http://schemas.openxmlformats.org/officeDocument/2006/relationships' r:embed='rImg'/>"
                                "</w:drawing></w:r></w:p>"_s;
        const QString rels = u"<Relationships "_s + Rels
                             + u"><Relationship Id='rImg' Type='x/image' Target='media/image1.png'/></Relationships>"_s;
        const DocumentText text =
                mustRead(docx(drawing, {entry(u"word/_rels/document.xml.rels"_s, rels)}), DocumentFormat::Docx);
        QCOMPARE(text.pages, QStringList{QString()});
        QCOMPARE(text.pictures, (QList<DocumentPicture>{{1, u"word/media/image1.png"_s}}));
        // Its record: the page waits for OCR; a page without pictures is the file's own text.
        const Record record = documentRecord(DocumentFormat::Docx, text, 3);
        QCOMPARE(record.pageCount, 1);
        QCOMPARE(record.pages.at(0).source, PageSource::NeedsOcr);
        QCOMPARE(documentRecord(DocumentFormat::Docx, mustRead(docx(para(u"Tekst"_s)), DocumentFormat::Docx), 3)
                         .pages.at(0).source,
                 PageSource::TextLayer);
        // The picture itself: its bytes from the archive; another entry, a missing one, one over
        // the limit — none.
        QBuffer device;
        device.setData(docx(drawing, {entry(u"word/_rels/document.xml.rels"_s, rels)}));
        device.open(QIODevice::ReadOnly);
        QCOMPARE(readDocumentPicture(device, u"word/media/image1.png"_s), std::optional(QByteArray(2000, '\x7f')));
        QCOMPARE(readDocumentPicture(device, u"word/document.xml"_s), std::nullopt);
        QCOMPARE(readDocumentPicture(device, u"word/media/brak.png"_s), std::nullopt);
        DocumentLimits exact;
        exact.maxFileBytes = device.size();
        QVERIFY(readDocumentPicture(device, u"word/media/image1.png"_s, exact));
        exact.maxFileBytes = device.size() - 1;
        QCOMPARE(readDocumentPicture(device, u"word/media/image1.png"_s, exact), std::nullopt);
        DocumentLimits small;
        small.maxPartBytes = 1000;
        QCOMPARE(readDocumentPicture(device, u"word/media/image1.png"_s, small), std::nullopt);
        QBuffer notZip;
        notZip.setData("nie zip");
        notZip.open(QIODevice::ReadOnly);
        QCOMPARE(readDocumentPicture(notZip, u"word/media/image1.png"_s), std::nullopt);
    }
    // PPTX: a slide's pictures on that slide's page (its own relationships).
    void pptxPictures()
    {
        QList<io::FileEntry> entries = slideEntries();
        const QString pic = u"<p:pic><p:blipFill><a:blip r:embed='rP'/></p:blipFill></p:pic>"_s;
        entries[3] = entry(u"ppt/slides/slide2.xml"_s,
                           u"<p:sld "_s + A + u"><p:cSld><p:spTree>"_s + pic + u"</p:spTree></p:cSld></p:sld>"_s);
        entries.append(entry(u"ppt/slides/_rels/slide2.xml.rels"_s,
                             u"<Relationships "_s + Rels
                                     + u"><Relationship Id='rP' Type='x/image' Target='../media/image7.jpg'/></Relationships>"_s));
        entries.append(entry(u"ppt/slides/_rels/slide1.xml.rels"_s,
                             u"<Relationships "_s + Rels
                                     + u"><Relationship Id='rP' Type='x/image' Target='../media/image9.png'/></Relationships>"_s));
        const DocumentText text = mustRead(zip(entries), DocumentFormat::Pptx);
        // Slide 2 is the first in the list; slide 1 (third) names rP but shows no picture.
        QCOMPARE(text.pages.size(), 3);
        QCOMPARE(text.pictures, (QList<DocumentPicture>{{1, u"ppt/media/image7.jpg"_s}}));
    }
    // ODT / ODP: draw:image's xlink:href inside the archive (not a link outside it), at its page.
    void odtPictures()
    {
        const QString draw = u" xmlns:draw='urn:oasis:names:tc:opendocument:xmlns:drawing:1.0' xmlns:xlink='http://www.w3.org/1999/xlink'"_s;
        QString body = u"<text:p"_s + draw + u">Zdjęcie tablicy<draw:frame><draw:image xlink:href='Pictures/tablica.png'/></draw:frame></text:p>"
                       "<text:p"_s + draw + u"><draw:frame><draw:image xlink:href='https://example.pl/x.png'/></draw:frame>Dalej</text:p>"_s;
        const DocumentText text = mustRead(odt(body), DocumentFormat::Odt);
        QCOMPARE(text.pages, QStringList{u"Zdjęcie tablicy\nDalej"_s});
        QCOMPARE(text.pictures, (QList<DocumentPicture>{{1, u"Pictures/tablica.png"_s}}));
    }
    // EPUB: an XHTML file's img src, relative to the file, on its page.
    void epubPictures()
    {
        QList<io::FileEntry> more = {entry(u"OEBPS/text/ch2.xhtml"_s,
                                           u"<html xmlns='http://www.w3.org/1999/xhtml'><body><h1>Rozdział drugi</h1>"
                                           "<p>Wykres:<img src='../images/wykres%201.png' alt=''/></p><img src='okładka.gif'/></body></html>"_s)};
        const DocumentText text = mustRead(epub(more), DocumentFormat::Epub);
        QCOMPARE(text.pages.size(), 2);
        QVERIFY(text.pages.at(1).startsWith(u"Rozdział drugi"_s));
        QCOMPARE(text.pictures, (QList<DocumentPicture>{{2, u"OEBPS/images/wykres 1.png"_s}}));
    }
    // At most limits.maxPictures of them.
    void picturesLimit()
    {
        QString body;
        QString rels;
        for (int i = 0; i < 30; ++i) {
            body += u"<w:p><w:r><w:t>Strona %1</w:t></w:r><w:r><w:drawing><a:blip xmlns:a='http://schemas.openxmlformats.org/drawingml/2006/main' "
                    "xmlns:r='http://schemas.openxmlformats.org/officeDocument/2006/relationships' r:embed='r%1'/></w:drawing></w:r></w:p>"_s.arg(i);
            rels += u"<Relationship Id='r%1' Type='x/image' Target='media/image%1.png'/>"_s.arg(i);
        }
        DocumentLimits limits;
        limits.maxPictures = 12;
        const DocumentText text = mustRead(
                docx(body, {entry(u"word/_rels/document.xml.rels"_s, u"<Relationships "_s + Rels + u">"_s + rels + u"</Relationships>"_s)}),
                DocumentFormat::Docx, limits);
        QCOMPARE(text.pictures.size(), 12);
        QCOMPARE(text.pictures.last().entry, u"word/media/image11.png"_s);
    }
    // ---- Word 97–2003 and PowerPoint 97–2003 (compound files, officebinary_p.h) ------------------
    // Files LibreOffice wrote (tests/data/office/make-fixtures.sh).
    void docText()
    {
        const DocumentText text = mustRead(bytesOf(office(u"stary.doc"_s)), DocumentFormat::Doc);
        QCOMPARE(text.status, Status::Ok);
        // The main text (a line break, a footnote's mark dropped, a table's cells by tabs, a
        // page-number field's result without its code), then the footnote, then the header.
        QCOMPARE(text.pages, QStringList{u"Sprawozdanie roczne\nZażółć gęślą jaźń — żółw przechodzi przez łąkę.\n"
                                          "Druga linia akapitu.\nPrzypis tutaj i dalej.\nKomórka jeden\tKomórka dwa\n"
                                          "Strona: 1 koniec.\nTreść przypisu o wężu\nNagłówek urzędu"_s});
        QCOMPARE(mustRead(bytesOf(office(u"ascii.doc"_s)), DocumentFormat::Doc).pages,
                 QStringList{u"Plain report about turtles.\nSecond paragraph, cafe and naive."_s});
        QCOMPARE(kindName(Kind::Doc), u"document"_s);
        // Its record and pages as a DOCX's.
        DocumentLimits limits;
        limits.partChars = 40;
        QCOMPARE(mustRead(bytesOf(office(u"stary.doc"_s)), DocumentFormat::Doc, limits).pages.size(), 3);
        limits.maxTextChars = 30;
        const DocumentText cut = mustRead(bytesOf(office(u"stary.doc"_s)), DocumentFormat::Doc, limits);
        QVERIFY(cut.truncated);
        QCOMPARE(cut.pages.join(u'\n'), u"Sprawozdanie roczne\nZażółć gęś"_s);
    }
    void pptText()
    {
        const DocumentText text = mustRead(bytesOf(office(u"slajdy.ppt"_s)), DocumentFormat::Ppt);
        QCOMPARE(text.status, Status::Ok);
        // The slides in the presentation's order, the first one's speaker notes after its text.
        QCOMPARE(text.pages, (QStringList{u"Wstęp do algebry\nZażółć gęślą jaźń\n\nNotatka prelegenta o łące"_s,
                                          u"Macierze i wyznaczniki"_s, u"Plain ASCII slide three"_s}));
        QCOMPARE(kindName(Kind::Ppt), u"presentation"_s);
        DocumentLimits limits;
        limits.maxTextChars = 20;
        const DocumentText cut = mustRead(bytesOf(office(u"slajdy.ppt"_s)), DocumentFormat::Ppt, limits);
        QVERIFY(cut.truncated);
        QCOMPARE(cut.pages.constFirst(), u"Wstęp do algebry\nZaż"_s);
    }
    // Protected (Word's encryption flag, PowerPoint's encrypted user token): locked; a file that is
    // no compound file, or one cut or damaged anywhere: unreadable or what could be read — never a
    // crash, a hang or a huge allocation.
    void binaryOfficeDamaged()
    {
        QByteArray word = bytesOf(office(u"stary.doc"_s));
        const qsizetype fib = word.indexOf(QByteArray("\xEC\xA5", 2));
        QVERIFY(fib > 0);
        QByteArray locked = word;
        locked[fib + 11] = char(locked.at(fib + 11) | 0x01); // (fEncrypted: 0x0100 of the flags at 10)
        QCOMPARE(mustRead(locked, DocumentFormat::Doc).status, Status::Locked);
        QByteArray slides = bytesOf(office(u"slajdy.ppt"_s));
        const qsizetype token = slides.indexOf(QByteArray("\x5F\xC0\x91\xE3", 4));
        QVERIFY(token > 0);
        slides.replace(token, 4, QByteArray("\xDF\xC4\xD1\xF3", 4));
        QCOMPARE(mustRead(slides, DocumentFormat::Ppt).status, Status::Locked);
        QCOMPARE(mustRead("to nie jest dokument Worda", DocumentFormat::Doc).status, Status::Unreadable);
        QCOMPARE(mustRead(bytesOf(office(u"stary.doc"_s)), DocumentFormat::Ppt).status, Status::Unreadable);
        QCOMPARE(mustRead(bytesOf(office(u"slajdy.ppt"_s)), DocumentFormat::Doc).status, Status::Unreadable);
        // (A DOCX is no compound file.)
        QCOMPARE(mustRead(docx(para(u"x"_s)), DocumentFormat::Doc).status, Status::Unreadable);
        QElapsedTimer timer;
        timer.start();
        QRandomGenerator random(20261129);
        for (const auto &[name, format] : {std::pair{u"stary.doc"_s, DocumentFormat::Doc}, std::pair{u"slajdy.ppt"_s, DocumentFormat::Ppt}}) {
            const QByteArray bytes = bytesOf(office(name));
            for (qsizetype size = 0; size < bytes.size(); size += 509)
                QVERIFY(read(bytes.left(size), format));
            for (int round = 0; round < 300; ++round) {
                QByteArray damaged = bytes;
                for (int n = 0; n < 8; ++n)
                    damaged[random.bounded(int(damaged.size()))] = char(random.bounded(256));
                QVERIFY(read(damaged, format));
            }
        }
        QVERIFY2(timer.elapsed() < 30'000 * BRULION_TEST_SLOWDOWN, qPrintable(QString::number(timer.elapsed())));
    }
    // Compound files built here: chains, the DIFAT, loops and sectors outside the file.
    void compoundFiles()
    {
        const QString text = u"Plain cafe\r"_s + u"Żółw drugi\r"_s;
        QList<quint32> first;
        QByteArray file = compoundFile(wordStreams(text, int(text.size()), 0, 11), &first);
        const QStringList expected{u"Plain cafe\nŻółw drugi"_s};
        QCOMPARE(mustRead(file, DocumentFormat::Doc).pages, expected);
        // More than 109 FAT sectors: the rest named by the DIFAT's chain.
        QList<std::pair<QString, QByteArray>> big = wordStreams(text, int(text.size()), 0, 11);
        big.prepend({u"Wypełnienie"_s, QByteArray(240 * 128 * 512, 'x')}); // (two DIFAT sectors)
        QCOMPARE(mustRead(compoundFile(big), DocumentFormat::Doc).pages, expected);
        // A chain that loops, one that leaves the FAT: no stream.
        QByteArray loop = file;
        setFat(loop, first.at(0) + 1, first.at(0));
        QCOMPARE(mustRead(loop, DocumentFormat::Doc).status, Status::Unreadable);
        QByteArray outside = file;
        setFat(outside, first.at(0), 0x00FFFFFF);
        QCOMPARE(mustRead(outside, DocumentFormat::Doc).status, Status::Unreadable);
        // A sector size that is neither 512 nor 4096 bytes; a FAT naming more sectors than the file.
        QByteArray shift = file;
        putLe(shift, 30, 10, 2);
        QCOMPARE(mustRead(shift, DocumentFormat::Doc).status, Status::Unreadable);
        QByteArray fat = file;
        putLe(fat, 44, 100000);
        QCOMPARE(mustRead(fat, DocumentFormat::Doc).status, Status::Unreadable);
        // A stream over the part limit is none.
        DocumentLimits limits;
        limits.maxPartBytes = 600;
        QCOMPARE(mustRead(file, DocumentFormat::Doc, limits).status, Status::Unreadable);
        limits.maxPartBytes = wordStreams(text, int(text.size()), 0, 11).constFirst().second.size(); // (exactly)
        QCOMPARE(mustRead(file, DocumentFormat::Doc, limits).pages, expected);
    }
    // Word's marks: a field's code left out (a nested one's whole), its result kept; a table's cells
    // by tabs and its row's end a paragraph's; a line break, a non-breaking and an optional hyphen,
    // an anchor; the footnotes after the text, nothing past the stories' characters.
    void wordMarks()
    {
        const QString main = u"Plain cafe\r"_s
                             + u"Żółw \x13 PAGE \x13 wewnątrz \x14x\x15 \x14 3\x15 dalej\x07"
                               "komórka\x07\x07\x0bkoniec\x1epo\x1f"
                               "łam\x01\r"_s;
        const QString footnote = u"Przypis\r"_s;
        const QString text = main + footnote + u"Ukryte poza historiami\r"_s;
        const DocumentText read = mustRead(
                compoundFile(wordStreams(text, int(main.size()), int(footnote.size()), 11, u"0Table"_s, 0, 40)),
                DocumentFormat::Doc);
        QCOMPARE(read.status, Status::Ok);
        QCOMPARE(read.pages, QStringList{u"Plain cafe\nŻółw  3 dalej\tkomórka\nkoniec-połam\nPrzypis"_s});
        // An older FIB (Word 6 / 95), the obfuscation flag, a piece table outside its stream, one
        // without its pieces.
        QList<std::pair<QString, QByteArray>> old = wordStreams(text, int(main.size()), 0, 11);
        putLe(old[0].second, 2, 0x65, 2);
        QCOMPARE(mustRead(compoundFile(old), DocumentFormat::Doc).status, Status::Unreadable);
        QCOMPARE(mustRead(compoundFile(wordStreams(text, int(main.size()), 0, 11, u"1Table"_s, 0x8000)), DocumentFormat::Doc).status,
                 Status::Locked);
        QList<std::pair<QString, QByteArray>> outside = wordStreams(text, int(main.size()), 0, 11);
        putLe(outside[0].second, 64 + 88 + 2 + 33 * 8 + 4, 100000);
        QCOMPARE(mustRead(compoundFile(outside), DocumentFormat::Doc).status, Status::Unreadable);
        QList<std::pair<QString, QByteArray>> noPieces = wordStreams(text, int(main.size()), 0, 11);
        noPieces[1].second[64 + 6] = 3; // (after the Prc: no Pcdt)
        const DocumentText none = mustRead(compoundFile(noPieces), DocumentFormat::Doc);
        QCOMPARE(none.status, Status::Ok);
        QVERIFY(none.pages.isEmpty());
        // The table stream the flags do not name: unreadable.
        QList<std::pair<QString, QByteArray>> wrongTable = wordStreams(text, int(main.size()), 0, 11, u"0Table"_s);
        wrongTable[1].first = u"1Table"_s;
        QCOMPARE(mustRead(compoundFile(wrongTable), DocumentFormat::Doc).status, Status::Unreadable);
    }
    // PowerPoint: the slides in the slide list's order (not the stream's), the newest edit's
    // persist entries over older ones, text atoms of both kinds at any depth, a slide's notes after
    // it, a slide the directory does not know an empty page; an edit chain that loops ends.
    void powerPointRecords()
    {
        const auto slide = [](const QByteArray &text, quint32 notesId) {
            QByteArray atom(24, '\0');
            putLe(atom, 16, notesId);
            const QByteArray textbox = pptRecord(0xF00D, text, true);
            return pptRecord(0x03EE, pptRecord(0x03EF, atom) + pptRecord(0x040C, pptRecord(0xF002, textbox, true), true), true);
        };
        QByteArray s;
        QHash<quint32, quint32> at;
        const auto add = [&s, &at](quint32 persist, const QByteArray &record) {
            at.insert(persist, quint32(s.size()));
            s += record;
        };
        add(3, slide(pptRecord(0x0FA8, "Plain slide A"), 600));
        add(4, slide(pptRecord(0x0FA0, utf16(u"STARY"_s)), 0));
        add(5, pptRecord(0x03F0, pptRecord(0xF00D, pptRecord(0x0FA0, utf16(u"Notatka o łące"_s)), true), true));
        const QByteArray slides = pptRecord(0x03F3, le32s({4, 0, 0, 256, 0})) + pptRecord(0x03F3, le32s({3, 0, 0, 257, 0}))
                                  + pptRecord(0x03F3, le32s({9, 0, 0, 258, 0}));
        const QByteArray notes = pptRecord(0x03F3, le32s({5, 0, 0, 600, 0}));
        add(1, pptRecord(0x03E8, pptRecord(0x0FF0, slides, true, 0) + pptRecord(0x0FF0, notes, true, 2), true));
        const auto edit = [&s](const QList<std::pair<quint32, quint32>> &entries, quint32 last) {
            QByteArray dir;
            for (const auto &[persist, offset] : entries)
                dir += le32s({persist | (1u << 20), offset});
            const quint32 dirAt = quint32(s.size());
            s += pptRecord(0x1772, dir);
            const quint32 editAt = quint32(s.size());
            s += pptRecord(0x0FF5, le32s({0, 0, last, dirAt, 1, 0, 0}));
            return editAt;
        };
        const quint32 older = edit({{1, at[1]}, {3, at[3]}, {4, at[4]}, {5, at[5]}}, 0);
        add(4, slide(pptRecord(0x0FA0, utf16(u"Slajd Bę\rDruga\x0bLinia"_s)), 0));
        const quint32 newer = edit({{4, at[4]}}, older);
        const auto file = [&](quint32 current, const QByteArray &stream) {
            QByteArray user = pptRecord(0x0FF6, le32s({20, 0xE391C05F, current, 0, 0}));
            return compoundFile({{u"Current User"_s, user}, {u"PowerPoint Document"_s, stream}});
        };
        const DocumentText read = mustRead(file(newer, s), DocumentFormat::Ppt);
        QCOMPARE(read.status, Status::Ok);
        QCOMPARE(read.pages, (QStringList{u"Slajd Bę\nDruga\nLinia"_s, u"Plain slide A\n\nNotatka o łące"_s, QString()}));
        // Text atoms at most 32 records deep (the slide the first): a deeper one is left out.
        const auto nested = [](int depth) {
            QByteArray record = pptRecord(0x0FA8, "gleboko");
            for (int i = 1; i < depth; ++i)
                record = pptRecord(0xF003, record, true);
            return pptRecord(0x03EE, record, true);
        };
        for (const int depth : {32, 33}) {
            QByteArray deep = s;
            const quint32 slideAt = quint32(deep.size());
            deep += nested(depth);
            const quint32 dirAt = quint32(deep.size());
            deep += pptRecord(0x1772, le32s({4 | (1u << 20), slideAt}));
            const quint32 editAt = quint32(deep.size());
            deep += pptRecord(0x0FF5, le32s({0, 0, newer, dirAt, 1, 0, 0}));
            QCOMPARE(mustRead(file(editAt, deep), DocumentFormat::Ppt).pages.constFirst(), depth == 32 ? u"gleboko"_s : QString());
        }
        // The older edit alone: its slide.
        QCOMPARE(mustRead(file(older, s), DocumentFormat::Ppt).pages.constFirst(), u"STARY"_s);
        // The older edit naming the newer as the one before it (a loop): each read once.
        QByteArray looped = s;
        putLe(looped, older + 8 + 8, newer);
        QCOMPARE(mustRead(file(newer, looped), DocumentFormat::Ppt).pages.size(), 3);
        // The current edit is no UserEditAtom, the document no container: unreadable.
        QCOMPARE(mustRead(file(at[3], s), DocumentFormat::Ppt).status, Status::Unreadable);
        QByteArray noDocument = s;
        putLe(noDocument, at[1] + 2, 0x03E9, 2);
        QCOMPARE(mustRead(file(newer, noDocument), DocumentFormat::Ppt).status, Status::Unreadable);
    }
    void binaryOfficeCancelled()
    {
        QCOMPARE(read(bytesOf(office(u"stary.doc"_s)), DocumentFormat::Doc, {}, [] { return true; }), std::nullopt);
        QCOMPARE(read(bytesOf(office(u"slajdy.ppt"_s)), DocumentFormat::Ppt, {}, [] { return true; }), std::nullopt);
    }
    void rtfText_data()
    {
        QTest::addColumn<QByteArray>("rtf");
        QTest::addColumn<QStringList>("pages");
        QTest::newRow("paragraphs, groups, a font table left out")
                << QByteArray("{\\rtf1\\ansi\\ansicpg1250\\deff0{\\fonttbl{\\f0\\fswiss Arial;}}{\\colortbl;\\red0\\green0\\blue0;}"
                              "\\pard\\f0\\fs24 Pierwszy {\\b pogrubiony} akapit.\\par\nDrugi\\tab po tabulatorze\\line nowa linia\\par}")
                << QStringList{u"Pierwszy pogrubiony akapit.\nDrugi\tpo tabulatorze\nnowa linia"_s};
        QTest::newRow("windows-1250 bytes") << QByteArray("{\\rtf1\\ansi\\ansicpg1250 Za\\'bf\\'f3\\'b3\\'e6 g\\'ea\\'9cl\\'b9 ja\\'9f\\'f1\\par}")
                                            << QStringList{u"Zażółć gęślą jaźń"_s};
        QTest::newRow("windows-1252 by default") << QByteArray("{\\rtf1\\ansi Caf\\'e9 na\\'efve\\par}")
                                                 << QStringList{u"Café naïve"_s};
        QTest::newRow("unicode with its fallback skipped")
                << QByteArray("{\\rtf1\\ansi\\uc1 \\u380?\\u243?\\u322?w \\uc2 \\u8212??x\\uc1 \\u-10179?\\u-8704?\\par}")
                << QStringList{u"żółw —x😀"_s};
        QTest::newRow("escapes, an optional hyphen, a non-breaking space")
                << QByteArray("{\\rtf1 a\\{b\\}c\\\\d e\\-f g\\~h\\_i\\par}") << QStringList{u"a{b}c\\d ef g h‑i"_s};
        QTest::newRow("skipped destinations: \\* , info, a picture, a field's instruction")
                << QByteArray("{\\rtf1{\\info{\\title Tytu\\'b3}{\\author Jan}}{\\*\\generator Word;}"
                              "{\\pict\\pngblip 89504e47}{\\field{\\*\\fldinst HYPERLINK \"x\"}{\\fldrslt link}} tekst\\par}")
                << QStringList{u"link tekst"_s};
        QTest::newRow("a stray closing brace") << QByteArray("{\\rtf1 a}} b\\par}") << QStringList{u"a b"_s};
        QTest::newRow("a backslash at the end") << QByteArray("{\\rtf1 a\\") << QStringList{u"a"_s};
        QTest::newRow("a number of too many digits") << QByteArray("{\\rtf1 \\fs1234567890123x\\par}")
                                                     << QStringList{u"23x"_s};
        QTest::newRow("a byte at the very end") << QByteArray("{\\rtf1 x\\'41") << QStringList{u"xA"_s};
        QTest::newRow("no fallback after \\u") << QByteArray("{\\rtf1\\uc0 \\u380 x\\par}") << QStringList{u"żx"_s};
        QTest::newRow("a fallback written as a byte") << QByteArray("{\\rtf1\\uc1 \\u380\\'bfa\\par}")
                                                      << QStringList{u"ża"_s};
        QTest::newRow("not RTF") << QByteArray("Zwykły tekst") << QStringList{};
        QTest::newRow("unclosed, nested too deep") << QByteArray("{\\rtf1" + QByteArray(5000, '{') + " x") << QStringList{u"x"_s};
    }
    void rtfText()
    {
        QFETCH(QByteArray, rtf);
        QFETCH(QStringList, pages);
        const DocumentText text = mustRead(rtf, DocumentFormat::Rtf);
        if (pages.isEmpty()) {
            QCOMPARE(text.status, Status::Unreadable);
            return;
        }
        QCOMPARE(text.status, Status::Ok);
        QCOMPARE(text.pages, pages);
    }
    void rtfLimits()
    {
        // The text cut at the limit: whole paragraphs, then the part of the next one that fits.
        DocumentLimits limits;
        limits.maxTextChars = 10;
        const DocumentText text = mustRead("{\\rtf1 abcdef\\par ghijkl\\par mnop\\par}", DocumentFormat::Rtf, limits);
        QCOMPARE(text.status, Status::Ok);
        QVERIFY(text.truncated);
        QCOMPARE(text.pages, QStringList{u"abcdef\nghi"_s});
        limits.maxTextChars = 100;
        const DocumentText whole = mustRead("{\\rtf1 abcdef\\par ghijkl\\par mnop\\par}", DocumentFormat::Rtf, limits);
        QVERIFY(!whole.truncated);
        QCOMPARE(whole.pages, QStringList{u"abcdef\nghijkl\nmnop"_s});
        // Cancelled: nothing.
        QBuffer device;
        device.setData("{\\rtf1 abc\\par}");
        device.open(QIODevice::ReadOnly);
        QVERIFY(!extractDocumentText(device, DocumentFormat::Rtf, {}, [] { return true; }));
    }
    void rtfFormat()
    {
        QCOMPARE(documentFormatOf(u"Umowa.RTF"), std::optional<DocumentFormat>(DocumentFormat::Rtf));
        QCOMPARE(kindName(kindOf(DocumentFormat::Rtf)), u"document"_s);
        QVERIFY(isDocumentKind(Kind::Rtf));
    }
};

QTEST_GUILESS_MAIN(TestDocumentText)
#include "tst_documenttext.moc"
