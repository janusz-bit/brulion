#include "attachments/documenttext.h"
#include "attachments/officebinary_p.h"
#include "attachments/rtftext.h"

#include <QHash>
#include <QIODevice>
#include <QRegularExpression>
#include <QScopeGuard>
#include <QSet>
#include <QUrl>
#include <QXmlStreamReader>

#include <miniz.h>

#include <algorithm>
#include <cstring>
#include <limits>

namespace brulion::attachments {

using namespace Qt::StringLiterals;

namespace {

/// More than any deflate stream can expand (about 1032:1), with room for headers.
constexpr quint64 MaxDeflateRatio = 1100;
/// The most of the central directory read into memory (10,000 entries with long names fit).
constexpr qint64 MaxDirectoryBytes = qint64(16) << 20;
/// The shared strings of a workbook kept (a hostile file listing millions: the rest are none).
constexpr qsizetype MaxSharedStrings = 1'000'000;
/// The tail searched for the end-of-central-directory record (its comment is at most 65,535 bytes).
constexpr qint64 EndRecordSearch = 65'557;
/// The most spaces one ODF `text:s` stands for.
constexpr int MaxOdfSpaces = 1000;
/// Tokens between two asks of `cancelled`.
constexpr int CancelEvery = 4096;
/// The pictures one part may name (each a few bytes of XML: a hostile part naming millions).
constexpr qsizetype MaxPictureRefs = 10'000;

// ---- Where the text goes ------------------------------------------------------------------------

/// Paragraphs collected under the text limit of a whole document.
struct TextBudget {
    qsizetype left = 0;
    bool truncated = false;
    bool exhausted() const { return left <= 0; }
    /// `text` cut to what is left.
    QString take(QString text)
    {
        if (text.size() > left) {
            text.truncate(std::max<qsizetype>(0, left));
            truncated = true;
        }
        left -= text.size();
        return text;
    }
};

/// The paragraphs of one part of the document being read, in order.
struct Paragraphs {
    QStringList list;
    TextBudget *budget = nullptr;
    /// OpenDocument: a sheet (table:table) or a slide (draw:page) ends a page of its own; `breaks`
    /// are the indexes of `list` where one ended.
    bool pagePerPart = false;
    QList<qsizetype> breaks;
    /// Pictures are noted (the document's own text; not its headers, footers or notes).
    bool collectPictures = false;
    /// The pictures seen: the index in `list` of the paragraph each is in, and its entry (while a
    /// part is read: the part's own reference — a relationship id, a path —, resolved by readPart).
    QList<std::pair<qsizetype, QString>> pictures;
    bool full() const { return budget->exhausted(); }
    void add(const QString &text)
    {
        const QString trimmed = text.trimmed();
        if (trimmed.isEmpty() || full())
            return;
        list.append(budget->take(trimmed));
        budget->left -= 1; // (the line break between paragraphs)
    }
};

/// Pages and the index of the paragraph each starts with.
struct Pages {
    QStringList pages;
    QList<qsizetype> starts;
};

/// Pages of about `target` characters: paragraphs are joined by "\n" and a page ends at the first
/// paragraph end past `target` (a paragraph longer than that stays whole: `MaxPageText` cuts it
/// when the record is made). `first`: the index of `paragraphs`' first one (Pages::starts).
Pages paginated(const QStringList &paragraphs, qsizetype target, qsizetype first = 0)
{
    Pages out;
    QString page;
    for (qsizetype i = 0; i < paragraphs.size(); ++i) {
        if (page.isEmpty())
            out.starts.append(first + i);
        else
            page += u'\n';
        page += paragraphs.at(i);
        if (page.size() >= target) {
            out.pages.append(std::move(page));
            page.clear();
        }
    }
    if (!page.isEmpty())
        out.pages.append(std::move(page));
    return out;
}

QStringList paginate(const QStringList &paragraphs, qsizetype target)
{
    return paginated(paragraphs, target).pages;
}

/// Picture files OCR can read (not EMF / WMF / SVG, not GIF: an animation, an icon).
bool isPictureName(QStringView entry)
{
    static constexpr QStringView suffixes[] = {u".png", u".jpg", u".jpeg", u".bmp", u".webp", u".tif", u".tiff"};
    return std::ranges::any_of(suffixes, [entry](QStringView s) { return entry.endsWith(s, Qt::CaseInsensitive); });
}

/// `paragraphs`' pictures onto `result`'s pages: `starts` (Pages::starts) of the pages from
/// `firstPage` (0-based) on; a picture before any text goes on the first of them, one past the
/// pages gets a page "" (a document of pictures only). Each picture once a page, at most `max`.
void placePictures(DocumentText &result, const Paragraphs &paragraphs, const QList<qsizetype> &starts, int firstPage,
                   int max)
{
    for (const auto &[paragraph, entry] : paragraphs.pictures) {
        if (result.pictures.size() >= max)
            return;
        const auto after = std::ranges::upper_bound(starts, paragraph);
        const int page = firstPage + int(std::max<qsizetype>(1, after - starts.begin()));
        while (result.pages.size() < page)
            result.pages.append(QString());
        const DocumentPicture picture{page, entry};
        if (!result.pictures.contains(picture))
            result.pictures.append(picture);
    }
}

// ---- The archive --------------------------------------------------------------------------------

size_t readDevice(void *opaque, mz_uint64 offset, void *buffer, size_t count)
{
    auto *device = static_cast<QIODevice *>(opaque);
    if (offset > quint64(std::numeric_limits<qint64>::max()) || !device->seek(qint64(offset)))
        return 0;
    qint64 done = 0;
    auto *out = static_cast<char *>(buffer);
    while (quint64(done) < count) {
        const qint64 n = device->read(out + done, qint64(count) - done);
        if (n <= 0)
            break;
        done += n;
    }
    return size_t(done);
}

enum class Part : quint8 { Ok, Missing, Locked, Refused };

/// A ZIP archive read through a device: the entries by name, a part unpacked at a time.
class Archive {
public:
    Archive(QIODevice &device, const DocumentLimits &limits) : m_limits(limits), m_device(device) { }
    ~Archive()
    {
        if (m_open)
            mz_zip_reader_end(&m_zip);
    }
    Archive(const Archive &) = delete;
    Archive &operator=(const Archive &) = delete;

    /// False for a file that is no ZIP archive or names too many entries.
    bool open()
    {
        const qint64 size = m_device.size();
        if (size < 22 || size > m_limits.maxFileBytes || !directoryFits(size))
            return false;
        m_zip = {};
        m_zip.m_pRead = readDevice;
        m_zip.m_pIO_opaque = &m_device;
        if (!mz_zip_reader_init(&m_zip, mz_uint64(size), 0))
            return false;
        m_open = true;
        const mz_uint count = mz_zip_reader_get_num_files(&m_zip);
        if (int(count) > m_limits.maxEntries)
            return false;
        for (mz_uint i = 0; i < count; ++i) {
            const mz_uint length = mz_zip_reader_get_filename(&m_zip, i, nullptr, 0);
            if (length <= 1)
                continue;
            QByteArray raw(qsizetype(length), '\0');
            mz_zip_reader_get_filename(&m_zip, i, raw.data(), length);
            raw.truncate(qsizetype(length) - 1);
            const QString name = normalized(QString::fromUtf8(raw));
            if (!name.isEmpty() && !name.endsWith(u'/') && !m_index.contains(name))
                m_index.insert(name, int(i));
        }
        return true;
    }

    bool contains(const QString &name) const { return m_index.contains(normalized(name)); }
    /// The entries' names in archive order.
    QStringList names() const
    {
        QList<std::pair<int, QString>> sorted;
        for (auto it = m_index.cbegin(); it != m_index.cend(); ++it)
            sorted.append({it.value(), it.key()});
        std::ranges::sort(sorted);
        QStringList out;
        for (const auto &entry : std::as_const(sorted))
            out.append(entry.second);
        return out;
    }
    bool anyLocked() const { return m_locked; }
    bool budgetSpent() const { return m_spent; }

    /// The unpacked bytes of the part `name`.
    Part read(const QString &name, QByteArray &out)
    {
        out.clear();
        const auto it = m_index.constFind(normalized(name));
        if (it == m_index.constEnd())
            return Part::Missing;
        mz_zip_archive_file_stat stat{};
        if (!mz_zip_reader_file_stat(&m_zip, mz_uint(*it), &stat))
            return Part::Refused;
        if (stat.m_is_encrypted) {
            m_locked = true;
            return Part::Locked;
        }
        if (!stat.m_is_supported || stat.m_is_directory)
            return Part::Refused;
        // A size its compressed bytes cannot give (a forged header): no memory is set aside for it.
        if (stat.m_method == 0 ? stat.m_uncomp_size != stat.m_comp_size
                               : stat.m_uncomp_size > (stat.m_comp_size + 1) * MaxDeflateRatio)
            return Part::Refused;
        if (stat.m_uncomp_size > quint64(m_limits.maxPartBytes))
            return Part::Refused;
        if (m_total + qint64(stat.m_uncomp_size) > m_limits.maxTotalBytes) {
            m_spent = true;
            return Part::Refused;
        }
        if (stat.m_uncomp_size > 0) {
            out.resize(qsizetype(stat.m_uncomp_size));
            if (!mz_zip_reader_extract_to_mem(&m_zip, mz_uint(*it), out.data(), size_t(out.size()), 0)) {
                out.clear();
                return Part::Refused;
            }
        }
        m_total += out.size();
        return Part::Ok;
    }

    /// "\" → "/", no leading "/", "." and ".." resolved inside the archive.
    static QString normalized(QString name)
    {
        name.replace(u'\\', u'/');
        QStringList kept;
        for (const QString &segment : name.split(u'/')) {
            if (segment.isEmpty() || segment == u"."_s)
                continue;
            if (segment == u".."_s) {
                if (!kept.isEmpty())
                    kept.removeLast();
                continue;
            }
            kept.append(segment);
        }
        return kept.join(u'/') + (name.endsWith(u'/') ? u"/"_s : QString());
    }

private:

    /// The end-of-central-directory record is read first: miniz reads the whole directory into
    /// memory, so a file naming millions of entries is refused before that.
    bool directoryFits(qint64 size)
    {
        const qint64 tail = std::min(size, EndRecordSearch);
        QByteArray bytes(qsizetype(tail), '\0');
        if (readDevice(&m_device, mz_uint64(size - tail), bytes.data(), size_t(tail)) != size_t(tail))
            return false;
        for (qsizetype i = bytes.size() - 22; i >= 0; --i) {
            const auto *p = reinterpret_cast<const unsigned char *>(bytes.constData() + i);
            if (p[0] != 'P' || p[1] != 'K' || p[2] != 5 || p[3] != 6)
                continue;
            const quint32 entries = quint32(p[10]) | (quint32(p[11]) << 8);
            const quint32 directory = quint32(p[12]) | (quint32(p[13]) << 8) | (quint32(p[14]) << 16)
                                      | (quint32(p[15]) << 24);
            // (65,535 entries / a 4 GB directory: a ZIP64 archive, none of the documents.)
            return entries != 0xFFFF && directory != 0xFFFFFFFFu && int(entries) <= m_limits.maxEntries
                   && qint64(directory) <= std::min(MaxDirectoryBytes, size);
        }
        return false;
    }

    DocumentLimits m_limits;
    QIODevice &m_device;
    mz_zip_archive m_zip{};
    bool m_open = false;
    bool m_locked = false;
    bool m_spent = false;
    qint64 m_total = 0;
    QHash<QString, int> m_index;
};

// ---- XML ----------------------------------------------------------------------------------------

/// A reader that never reads anything outside the part: no external entity, the DTD's own entities
/// refused.
void configure(QXmlStreamReader &xml)
{
    xml.setEntityExpansionLimit(256);
    xml.setNamespaceProcessing(true);
}

/// The value of the attribute `name` (its local name; any namespace).
QString attribute(const QXmlStreamReader &xml, QStringView name)
{
    for (const QXmlStreamAttribute &a : xml.attributes()) {
        if (a.name() == name)
            return a.value().toString();
    }
    return {};
}

/// The value of the attribute `name` whose namespace holds `namespacePart` (`r:id` among `id`s).
QString attributeIn(const QXmlStreamReader &xml, QStringView name, QLatin1StringView namespacePart)
{
    for (const QXmlStreamAttribute &a : xml.attributes()) {
        if (a.name() == name && a.namespaceUri().contains(namespacePart))
            return a.value().toString();
    }
    return {};
}

bool inNamespace(const QXmlStreamReader &xml, QLatin1StringView part)
{
    return xml.namespaceUri().contains(part);
}

/// A DOCTYPE that declares entities (nothing legitimate in these formats does) — a part to refuse.
bool declaresEntities(const QXmlStreamReader &xml)
{
    return !xml.entityDeclarations().isEmpty();
}

/// What an entity of HTML 4 that XML does not know stands for (an EPUB 2's XHTML names them without
/// declaring them: the reader cannot resolve them).
enum class Token : quint8 { Start, End, Text, Other };

/// The next token of `xml`: an element's start or end, text, or anything else; nullopt at the
/// end, on an error, or at a DOCTYPE declaring entities.
std::optional<Token> nextToken(QXmlStreamReader &xml)
{
    if (xml.atEnd())
        return std::nullopt;
    switch (xml.readNext()) {
    case QXmlStreamReader::StartElement: return Token::Start;
    case QXmlStreamReader::EndElement: return Token::End;
    case QXmlStreamReader::Characters: return Token::Text;
    case QXmlStreamReader::DTD: return declaresEntities(xml) ? std::nullopt : std::optional(Token::Other);
    case QXmlStreamReader::Invalid: return std::nullopt;
    default: return Token::Other;
    }
}

QString htmlEntity(QStringView name)
{
    static const QHash<QString, QString> known = {
            {u"nbsp"_s, u" "_s},      {u"shy"_s, QString()},         {u"ensp"_s, u" "_s},
            {u"emsp"_s, u" "_s},      {u"thinsp"_s, u" "_s},         {u"ndash"_s, u"–"_s},
            {u"mdash"_s, u"—"_s},     {u"hellip"_s, u"…"_s},         {u"laquo"_s, u"«"_s},
            {u"raquo"_s, u"»"_s},     {u"ldquo"_s, u"“"_s},          {u"rdquo"_s, u"”"_s},
            {u"lsquo"_s, u"‘"_s},     {u"rsquo"_s, u"’"_s},          {u"bdquo"_s, u"„"_s},
            {u"copy"_s, u"©"_s},      {u"reg"_s, u"®"_s},            {u"trade"_s, u"™"_s},
            {u"deg"_s, u"°"_s},       {u"middot"_s, u"·"_s},         {u"bull"_s, u"•"_s},
            {u"times"_s, u"×"_s},     {u"eacute"_s, u"é"_s},         {u"egrave"_s, u"è"_s},
            {u"agrave"_s, u"à"_s},    {u"ouml"_s, u"ö"_s},           {u"uuml"_s, u"ü"_s},
            {u"auml"_s, u"ä"_s},      {u"szlig"_s, u"ß"_s},          {u"ccedil"_s, u"ç"_s},
    };
    return known.value(name.toString());
}

// ---- DOCX / PPTX / ODT: paragraphs --------------------------------------------------------------

enum class Dialect : quint8 { Word, Slide, OpenDocument };

/// Does the OpenDocument element ending at `xml` end a page of its own (a sheet or a slide, when
/// `out` pages them)?
bool endsPart(const QXmlStreamReader &xml, const Paragraphs &out)
{
    const QStringView name = xml.name();
    return out.pagePerPart
           && ((name == u"table" && inNamespace(xml, "opendocument:xmlns:table"_L1))
               || (name == u"page" && inNamespace(xml, "opendocument:xmlns:drawing"_L1)));
}

/// The reference of a picture starting at `xml`: a relationship id (DrawingML's a:blip r:embed,
/// VML's v:imagedata r:id) or OpenDocument's draw:image xlink:href; "" for any other element.
QString pictureRef(const QXmlStreamReader &xml, Dialect dialect)
{
    const QStringView name = xml.name();
    if (dialect == Dialect::OpenDocument)
        return name == u"image" && inNamespace(xml, "opendocument:xmlns:drawing"_L1)
                       ? attributeIn(xml, u"href", "xlink"_L1)
                       : QString();
    if (name == u"blip" && inNamespace(xml, "drawingml"_L1))
        return attributeIn(xml, u"embed", "relationships"_L1);
    if (name == u"imagedata" && inNamespace(xml, "vml"_L1))
        return attributeIn(xml, u"id", "relationships"_L1);
    return {};
}

/// An element whose text is one character (a tab, a line break) in a dialect.
struct TextElement {
    QStringView name;
    QStringView text;
};
constexpr TextElement WordTexts[] = {{u"tab", u"\t"}, {u"br", u"\n"}, {u"cr", u"\n"}, {u"noBreakHyphen", u"-"}};
constexpr TextElement SlideTexts[] = {{u"br", u"\n"}};
constexpr TextElement OdfTexts[] = {{u"tab", u"\t"}, {u"line-break", u"\n"}};

/// The text of the element `name` among `elements` (nullopt: none of them).
template<size_t N>
std::optional<QStringView> textOf(const TextElement (&elements)[N], QStringView name)
{
    const auto it = std::ranges::find(elements, name, &TextElement::name);
    return it == std::end(elements) ? std::nullopt : std::optional(it->text);
}

enum class ReadEnd : quint8 { Done, Stopped, Cancelled };

/// `xml` read token by token into `reader` (its start(), end(), characters(), entity()) until its
/// end or `out` full: Stopped at a DOCTYPE declaring entities (what was read stays), Cancelled when
/// `cancelled` says so.
template<typename Reader>
ReadEnd readTokens(QXmlStreamReader &xml, const Paragraphs &out, const std::function<bool()> &cancelled, Reader &reader)
{
    int tokens = 0;
    while (!xml.atEnd() && !out.full()) {
        if (++tokens % CancelEvery == 0 && cancelled && cancelled())
            return ReadEnd::Cancelled;
        switch (xml.readNext()) {
        case QXmlStreamReader::DTD:
            if (declaresEntities(xml))
                return ReadEnd::Stopped;
            break;
        case QXmlStreamReader::StartElement: reader.start(); break;
        case QXmlStreamReader::EndElement: reader.end(); break;
        case QXmlStreamReader::Characters: reader.characters(); break;
        case QXmlStreamReader::EntityReference: reader.entity(); break;
        default: break;
        }
    }
    return ReadEnd::Done;
}

/// The paragraphs of an Office Open XML or OpenDocument part: a stack of open paragraphs (a text
/// box or a footnote inside one nests), the text pieces by dialect.
class ParagraphReader {
public:
    ParagraphReader(QByteArrayView data, Dialect dialect, Paragraphs &out)
        : m_xml(data.toByteArray()), m_dialect(dialect), m_out(out)
    {
        configure(m_xml);
    }

    /// False: stopped by `cancelled`.
    bool run(const std::function<bool()> &cancelled)
    {
        const ReadEnd ended = readTokens(m_xml, m_out, cancelled, *this);
        // A cut part: the paragraphs still open keep the text they have.
        while (ended == ReadEnd::Done && !m_open.isEmpty() && !m_out.full())
            m_out.add(m_open.takeLast());
        return ended != ReadEnd::Cancelled;
    }

    void characters()
    {
        // Only the OpenDocument text is loose in its paragraphs; the others' is in w:t / a:t.
        if (m_dialect == Dialect::OpenDocument && !m_open.isEmpty())
            m_open.last() += m_xml.text();
    }
    void entity() { }

    void start()
    {
        if (inNamespace(m_xml, "markup-compatibility"_L1) && m_xml.name() == u"Fallback") {
            m_xml.skipCurrentElement(); // (the same text again, for programs that lack the first)
            return;
        }
        notePicture();
        switch (m_dialect) {
        case Dialect::Word: officeStart("wordprocessingml"_L1, WordTexts); break;
        case Dialect::Slide: officeStart("drawingml"_L1, SlideTexts); break;
        case Dialect::OpenDocument: openDocumentStart(); break;
        }
    }

private:
    void notePicture()
    {
        if (!m_out.collectPictures || m_out.pictures.size() >= MaxPictureRefs)
            return;
        if (const QString ref = pictureRef(m_xml, m_dialect); !ref.isEmpty())
            m_out.pictures.append({m_out.list.size(), ref});
    }

    /// Office Open XML: w:p / a:p open a paragraph, w:t / a:t are its text, the others one
    /// character.
    template<size_t N>
    void officeStart(QLatin1StringView space, const TextElement (&texts)[N])
    {
        if (!inNamespace(m_xml, space))
            return;
        const QStringView name = m_xml.name();
        if (name == u"p")
            m_open.append(QString());
        else if (name == u"t")
            append(m_xml.readElementText(QXmlStreamReader::SkipChildElements));
        else if (const std::optional<QStringView> text = textOf(texts, name))
            append(text->toString());
    }

    static bool isOdfParagraph(QStringView name) { return name == u"p" || name == u"h"; }
    /// Elements whose text is no part of the document's: a comment's author and date (outside the
    /// text namespace), a tracked change's deleted text and a footnote's number (inside it).
    bool skipsOdf(QStringView name, bool textSpace) const
    {
        static constexpr QStringView outside[] = {u"creator", u"date", u"date-string"};
        static constexpr QStringView inside[] = {u"tracked-changes", u"note-citation"};
        return textSpace ? std::ranges::find(inside, name) != std::end(inside)
                         : std::ranges::find(outside, name) != std::end(outside);
    }

    void openDocumentStart()
    {
        const QStringView name = m_xml.name();
        const bool textSpace = inNamespace(m_xml, "opendocument:xmlns:text"_L1);
        if (skipsOdf(name, textSpace))
            m_xml.skipCurrentElement();
        else if (!textSpace)
            return;
        else if (isOdfParagraph(name))
            m_open.append(QString());
        else if (name == u"s")
            append(QString(spaces(), u' '));
        else if (const std::optional<QStringView> text = textOf(OdfTexts, name))
            append(text->toString());
    }

    /// text:s's count of spaces (1 without one).
    int spaces() const
    {
        bool ok = false;
        const int count = attribute(m_xml, u"c").toInt(&ok);
        return ok ? std::clamp(count, 1, MaxOdfSpaces) : 1;
    }

    bool endsParagraph() const
    {
        const QStringView name = m_xml.name();
        if (m_dialect == Dialect::OpenDocument)
            return inNamespace(m_xml, "opendocument:xmlns:text"_L1) && isOdfParagraph(name);
        return name == u"p" && inNamespace(m_xml, m_dialect == Dialect::Word ? "wordprocessingml"_L1 : "drawingml"_L1);
    }

public:
    void end()
    {
        if (endsParagraph() && !m_open.isEmpty())
            m_out.add(m_open.takeLast());
        if (m_dialect == Dialect::OpenDocument && endsPart(m_xml, m_out))
            m_out.breaks.append(m_out.list.size());
    }

private:
    void append(const QString &text)
    {
        if (m_open.isEmpty())
            m_out.add(text); // (text outside any paragraph: its own)
        else
            m_open.last() += text;
    }

    QXmlStreamReader m_xml;
    Dialect m_dialect;
    Paragraphs &m_out;
    QStringList m_open;
};

/// The paragraphs of an Office Open XML or OpenDocument part. False: stopped by `cancelled`.
bool readParagraphs(QByteArrayView data, Dialect dialect, Paragraphs &out, const std::function<bool()> &cancelled)
{
    return ParagraphReader(data, dialect, out).run(cancelled);
}

// ---- Relationships and the EPUB package --------------------------------------------------------

/// The part `target` names from the part `base` (a path in the archive): "/x" from the root, others
/// relative to `base`'s folder; a fragment or a query dropped, percent-decoding undone.
QString resolveTarget(const QString &base, QString target)
{
    for (const QChar mark : {u'#', u'?'}) {
        if (const qsizetype at = target.indexOf(mark); at >= 0)
            target.truncate(at);
    }
    target = QUrl::fromPercentEncoding(target.toUtf8());
    if (target.startsWith(u'/'))
        return target.mid(1);
    const qsizetype slash = base.lastIndexOf(u'/');
    return slash < 0 ? target : base.first(slash + 1) + target;
}

struct Relationship {
    QString id;
    QString type;
    QString target;
    /// TargetMode="External": a link outside the archive.
    bool external = false;
};

QList<Relationship> readRelationships(QByteArrayView data)
{
    QList<Relationship> out;
    QXmlStreamReader xml(data.toByteArray());
    configure(xml);
    while (!xml.atEnd() && out.size() < 5000) {
        if (xml.readNext() == QXmlStreamReader::DTD && declaresEntities(xml))
            break;
        if (xml.isStartElement() && xml.name() == u"Relationship")
            out.append({attribute(xml, u"Id"), attribute(xml, u"Type"), attribute(xml, u"Target"),
                        attribute(xml, u"TargetMode").compare(u"External", Qt::CaseInsensitive) == 0});
    }
    return out;
}

/// The part of a relationships file next to `part` ("ppt/presentation.xml" →
/// "ppt/_rels/presentation.xml.rels").
QString relationshipsOf(const QString &part)
{
    const qsizetype slash = part.lastIndexOf(u'/');
    return (slash < 0 ? QString() : part.first(slash + 1)) + u"_rels/"_s + part.mid(slash + 1) + u".rels"_s;
}

// ---- The formats --------------------------------------------------------------------------------

struct Context {
    Archive &archive;
    const DocumentLimits &limits;
    const std::function<bool()> &cancelled;
    TextBudget budget;
    bool cancelledNow = false;
    bool locked = false;
};

/// The entry a picture reference of the part `part` names ("" none: outside the archive, no picture
/// OCR reads, an unknown id): OpenDocument's a path from the part, the others' a relationship id.
QString pictureEntry(const QString &part, const QString &ref, Dialect dialect, const QList<Relationship> &rels)
{
    QString target;
    if (dialect == Dialect::OpenDocument) {
        if (!ref.contains(u':')) // (no scheme: inside the archive)
            target = resolveTarget(part, ref);
    } else if (const auto it = std::ranges::find(rels, ref, &Relationship::id); it != rels.end() && !it->external) {
        target = resolveTarget(part, it->target);
    }
    target = Archive::normalized(target);
    return isPictureName(target) ? target : QString();
}

/// The pictures `out` noted from `from` on in the part `part`: their entries, the others dropped.
void resolvePictures(Context &c, const QString &part, Dialect dialect, Paragraphs &out, qsizetype from)
{
    if (out.pictures.size() <= from)
        return;
    QList<Relationship> rels;
    if (QByteArray data; dialect != Dialect::OpenDocument && c.archive.read(relationshipsOf(part), data) == Part::Ok)
        rels = readRelationships(data);
    QList<std::pair<qsizetype, QString>> kept = out.pictures.first(from);
    for (qsizetype i = from; i < out.pictures.size(); ++i) {
        if (const QString entry = pictureEntry(part, out.pictures.at(i).second, dialect, rels); !entry.isEmpty())
            kept.append({out.pictures.at(i).first, entry});
    }
    out.pictures = std::move(kept);
}

/// A part's paragraphs (an unreadable part: none; Part::Locked / Missing in `status`) and, when
/// `out` collects them, its pictures.
Part readPart(Context &c, const QString &name, Dialect dialect, Paragraphs &out)
{
    QByteArray data;
    const Part status = c.archive.read(name, data);
    if (status != Part::Ok)
        return status;
    const qsizetype pictures = out.pictures.size();
    if (!readParagraphs(data, dialect, out, c.cancelled))
        c.cancelledNow = true;
    resolvePictures(c, name, dialect, out, pictures);
    return Part::Ok;
}

/// `parts` read after each other into `paragraphs` (until cancelled or full).
void readParts(Context &c, const QStringList &parts, Paragraphs &paragraphs)
{
    for (const QString &part : parts) {
        if (c.cancelledNow || paragraphs.full())
            return;
        readPart(c, part, Dialect::Word, paragraphs);
    }
}

/// The comments, headers and footers `main`'s relationships name, in that order, each once (a
/// header several sections use is one part).
QStringList wordSideParts(Context &c, const QString &main)
{
    QByteArray rels;
    if (c.archive.read(relationshipsOf(main), rels) != Part::Ok)
        return {};
    const QList<Relationship> all = readRelationships(rels);
    QStringList out;
    for (const QStringView kind : {u"/comments", u"/header", u"/footer"}) {
        for (const Relationship &r : all) {
            const QString target = resolveTarget(main, r.target);
            if (r.type.endsWith(kind) && !r.target.isEmpty() && !out.contains(target))
                out.append(target);
        }
    }
    return out;
}

DocumentText readWord(Context &c)
{
    DocumentText result;
    QString main = u"word/document.xml"_s;
    QByteArray rels;
    if (c.archive.read(u"_rels/.rels"_s, rels) == Part::Ok) {
        for (const Relationship &r : readRelationships(rels)) {
            if (r.type.endsWith(u"/officeDocument"_s) && !r.target.isEmpty()) {
                main = resolveTarget(QString(), r.target);
                break;
            }
        }
    }
    Paragraphs paragraphs;
    paragraphs.budget = &c.budget;
    paragraphs.collectPictures = true;
    const Part status = readPart(c, main, Dialect::Word, paragraphs);
    paragraphs.collectPictures = false;
    if (status == Part::Locked)
        c.locked = true;
    if (status != Part::Ok)
        return result; // (unreadable)
    result.status = DocumentText::Status::Ok;
    // The footnotes and endnotes after the text (the parts a main part's relationships name: in
    // Word's own layout they are next to it).
    const QString folder = main.left(main.lastIndexOf(u'/') + 1);
    readParts(c, QStringList{folder + u"footnotes.xml"_s, folder + u"endnotes.xml"_s} + wordSideParts(c, main),
              paragraphs);
    Pages pages = paginated(paragraphs.list, c.limits.partChars);
    result.pages = std::move(pages.pages);
    placePictures(result, paragraphs, pages.starts, 0, c.limits.maxPictures);
    return result;
}

/// The speaker notes of `slide` (its relationship of type …/notesSlide), "" none.
QString speakerNotes(Context &c, const QString &slide)
{
    QByteArray rels;
    if (c.archive.read(relationshipsOf(slide), rels) != Part::Ok)
        return {};
    for (const Relationship &r : readRelationships(rels)) {
        if (!r.type.endsWith(u"/notesSlide"_s))
            continue;
        Paragraphs notes;
        notes.budget = &c.budget;
        readPart(c, resolveTarget(slide, r.target), Dialect::Slide, notes);
        return notes.list.join(u'\n');
    }
    return {};
}

/// The relationships of `part` by id: their targets resolved (nullopt: unreadable).
std::optional<QHash<QString, QString>> relationshipTargets(Context &c, const QString &part)
{
    QByteArray rels;
    if (c.archive.read(relationshipsOf(part), rels) != Part::Ok)
        return std::nullopt;
    QHash<QString, QString> targets;
    for (const Relationship &r : readRelationships(rels))
        targets.insert(r.id, resolveTarget(part, r.target));
    return targets;
}

/// The parts `list` names in its order: its `element`s' relationship ids through the list's own
/// relationships (empty: the list or its relationships unreadable).
QStringList listedParts(Context &c, const QString &list, QStringView element)
{
    QStringList parts;
    QByteArray data;
    const auto targets = relationshipTargets(c, list);
    if (c.archive.read(list, data) != Part::Ok || !targets)
        return parts;
    QXmlStreamReader xml(data);
    configure(xml);
    while (parts.size() < MaxPages) {
        const auto token = nextToken(xml);
        if (!token)
            break;
        if (*token != Token::Start || xml.name() != element)
            continue;
        const QString target = targets->value(attributeIn(xml, u"id", "relationships"_L1));
        if (!target.isEmpty() && !parts.contains(target))
            parts.append(target);
    }
    return parts;
}

/// The archive's parts whose names match `pattern` (its first group a number), by that number.
QStringList partsByNumber(Context &c, const QRegularExpression &pattern)
{
    QList<std::pair<int, QString>> numbered;
    for (const QString &name : c.archive.names()) {
        if (const QRegularExpressionMatch m = pattern.match(name); m.hasMatch())
            numbered.append({m.captured(1).toInt(), name});
    }
    std::ranges::sort(numbered);
    QStringList out;
    for (const auto &entry : std::as_const(numbered))
        out.append(entry.second);
    return out;
}

/// The office document `_rels/.rels` names (its officeDocument relationship), else `fallback`.
QString officeDocument(Context &c, const QString &fallback)
{
    QByteArray rels;
    if (c.archive.read(u"_rels/.rels"_s, rels) != Part::Ok)
        return fallback;
    for (const Relationship &r : readRelationships(rels)) {
        if (r.type.endsWith(u"/officeDocument"_s) && !r.target.isEmpty())
            return resolveTarget(QString(), r.target);
    }
    return fallback;
}

/// A slide's page onto `result`: its paragraphs, then (after a blank line) its speaker notes; its
/// pictures.
void addSlidePage(Context &c, const QString &slide, DocumentText &result)
{
    Paragraphs paragraphs;
    paragraphs.budget = &c.budget;
    paragraphs.collectPictures = true;
    if (readPart(c, slide, Dialect::Slide, paragraphs) == Part::Locked)
        c.locked = true;
    QString page = paragraphs.list.join(u'\n');
    if (const QString notes = speakerNotes(c, slide); !notes.isEmpty())
        page += u"\n\n"_s + notes;
    result.pages.append(page);
    placePictures(result, paragraphs, {}, int(result.pages.size()) - 1, c.limits.maxPictures);
}

DocumentText readSlides(Context &c)
{
    DocumentText result;
    const QString presentation = officeDocument(c, u"ppt/presentation.xml"_s);
    QStringList slides = listedParts(c, presentation, u"sldId");
    // No (readable) list: the slide files in the order of their numbers.
    static const QRegularExpression slide(u"^ppt/slides/slide(\\d+)\\.xml$"_s);
    if (slides.isEmpty())
        slides = partsByNumber(c, slide);
    if (slides.isEmpty() && !c.archive.contains(presentation))
        return result; // (no presentation at all)
    result.status = DocumentText::Status::Ok;
    for (const QString &part : std::as_const(slides)) {
        if (c.cancelledNow || result.pages.size() >= MaxPages)
            break;
        addSlidePage(c, part, result);
    }
    return result;
}

/// The shared strings of a workbook as they are read: each si's text — its t elements, not those
/// of its phonetic runs (rPh).
struct SharedStrings {
    QStringList list;
    QString current;
    int phonetic = 0;
    bool inText = false;

    void element(QStringView name, bool start)
    {
        if (name == u"si")
            start ? current.clear() : list.append(current);
        else if (name == u"rPh")
            phonetic += start ? 1 : -1;
        else if (name == u"t")
            inText = start;
    }
    void text(QStringView t)
    {
        if (inText && phonetic == 0)
            current += t;
    }
};

QStringList sharedStrings(Context &c)
{
    QByteArray data;
    SharedStrings out;
    if (c.archive.read(u"xl/sharedStrings.xml"_s, data) != Part::Ok)
        return {};
    QXmlStreamReader xml(data);
    configure(xml);
    while (out.list.size() < MaxSharedStrings) {
        const auto token = nextToken(xml);
        if (!token)
            break;
        if (*token == Token::Text)
            out.text(xml.text());
        else if (*token != Token::Other)
            out.element(xml.name(), *token == Token::Start);
    }
    return out.list;
}

/// The sheet parts of a workbook in its order, else xl/worksheets/sheetN.xml by number.
QStringList sheetParts(Context &c)
{
    const QStringList sheets = listedParts(c, u"xl/workbook.xml"_s, u"sheet");
    static const QRegularExpression sheet(u"^xl/worksheets/sheet(\\d+)\\.xml$"_s);
    return sheets.isEmpty() ? partsByNumber(c, sheet) : sheets;
}

/// A sheet's cells as they are read: a line per row, its cells' texts by tabs — a shared string
/// (t="s"), an inline string (t="inlineStr"), else the value as written (a number, a formula's
/// cached result, a boolean, an error).
struct SheetRows {
    const QStringList &shared;
    Paragraphs &out;
    QStringList cells;
    QString type;
    QString value;
    bool inValue = false;

    void element(QStringView name, bool start, const QXmlStreamReader &xml)
    {
        if (name == u"row" && !start) {
            out.add(cells.join(u'\t'));
            cells.clear();
        } else if (name == u"c") {
            start ? cellStarts(attribute(xml, u"t")) : cellEnds();
        } else if (name == u"v" || (name == u"t" && type == u"inlineStr")) {
            inValue = start;
        }
    }
    void cellStarts(const QString &t)
    {
        type = t;
        value.clear();
    }
    void cellEnds()
    {
        const QString text = (type == u"s" ? shared.value(value.trimmed().toInt()) : value).trimmed();
        if (!text.isEmpty())
            cells.append(text);
    }
};

void readSheet(QByteArrayView data, const QStringList &shared, Paragraphs &out)
{
    QXmlStreamReader xml(data.toByteArray());
    configure(xml);
    SheetRows rows{shared, out, {}, {}, {}, false};
    while (!out.full()) {
        const auto token = nextToken(xml);
        if (!token)
            break;
        if (*token == Token::Text && rows.inValue)
            rows.value += xml.text();
        else if (*token == Token::Start || *token == Token::End)
            rows.element(xml.name(), *token == Token::Start, xml);
    }
}

DocumentText readWorkbook(Context &c)
{
    DocumentText result;
    const QStringList sheets = sheetParts(c);
    if (sheets.isEmpty())
        return result;
    const QStringList shared = sharedStrings(c);
    result.status = DocumentText::Status::Ok;
    for (const QString &sheet : sheets) {
        if (c.cancelledNow || result.pages.size() >= MaxPages || (c.cancelled && c.cancelled()))
            break;
        QByteArray data;
        Paragraphs rows;
        rows.budget = &c.budget;
        if (c.archive.read(sheet, data) == Part::Ok)
            readSheet(data, shared, rows);
        result.pages.append(rows.list.join(u'\n'));
    }
    return result;
}

/// `paragraphs` cut at `breaks` (each part's own pages, an empty part none), else as one text.
Pages paginateParts(const QStringList &paragraphs, const QList<qsizetype> &breaks, qsizetype target)
{
    Pages out;
    qsizetype from = 0;
    for (const qsizetype end : breaks + QList<qsizetype>{paragraphs.size()}) {
        const Pages part = paginated(paragraphs.mid(from, end - from), target, from);
        out.pages += part.pages;
        out.starts += part.starts;
        from = end;
    }
    return out;
}

DocumentText readOpenDocumentParts(Context &c, bool pagePerPart)
{
    DocumentText result;
    QByteArray manifest;
    if (c.archive.read(u"META-INF/manifest.xml"_s, manifest) == Part::Ok && manifest.contains("encryption-data")) {
        c.locked = true; // (encrypted parts: their bytes would be no XML)
        return result;
    }
    Paragraphs paragraphs;
    paragraphs.budget = &c.budget;
    paragraphs.pagePerPart = pagePerPart;
    paragraphs.collectPictures = true;
    const Part status = readPart(c, u"content.xml"_s, Dialect::OpenDocument, paragraphs);
    paragraphs.collectPictures = false;
    if (status == Part::Locked)
        c.locked = true;
    if (status != Part::Ok)
        return result;
    result.status = DocumentText::Status::Ok;
    // The master pages' headers and footers (their only paragraphs in styles.xml), after the text.
    if (!c.cancelledNow && !paragraphs.full())
        readPart(c, u"styles.xml"_s, Dialect::OpenDocument, paragraphs);
    Pages pages = paginateParts(paragraphs.list, paragraphs.breaks, c.limits.partChars);
    result.pages = std::move(pages.pages);
    placePictures(result, paragraphs, pages.starts, 0, c.limits.maxPictures);
    return result;
}

/// A text: one flow of paragraphs.
DocumentText readOpenDocument(Context &c)
{
    return readOpenDocumentParts(c, false);
}

/// A spreadsheet or a presentation: each sheet or slide its own pages.
DocumentText readOpenDocumentSheets(Context &c)
{
    return readOpenDocumentParts(c, true);
}

/// XHTML elements that end a paragraph (before and after them).
bool isBlock(QStringView name)
{
    static const QSet<QString> blocks = {
            u"p"_s,     u"div"_s,        u"h1"_s,         u"h2"_s,    u"h3"_s,     u"h4"_s,     u"h5"_s,
            u"h6"_s,    u"li"_s,         u"ul"_s,         u"ol"_s,    u"dl"_s,     u"dt"_s,     u"dd"_s,
            u"tr"_s,    u"td"_s,         u"th"_s,         u"table"_s, u"caption"_s, u"blockquote"_s,
            u"section"_s, u"article"_s,  u"aside"_s,      u"header"_s, u"footer"_s, u"nav"_s,    u"pre"_s,
            u"hr"_s,    u"br"_s,         u"figure"_s,     u"figcaption"_s, u"address"_s, u"body"_s,
            u"title"_s, u"main"_s,       u"details"_s,    u"summary"_s,
    };
    return blocks.contains(name.toString());
}

/// XHTML elements whose text is no part of the book's (and SVG's: a picture's).
bool isSkippedXhtml(QStringView name)
{
    static constexpr QStringView skipped[] = {u"script", u"style", u"head", u"svg", u"rp", u"noscript", u"template"};
    return std::ranges::find(skipped, name) != std::end(skipped);
}

/// The body's text of an XHTML part, a paragraph at every block element; its pictures (img src).
class XhtmlReader {
public:
    XhtmlReader(QByteArrayView data, Paragraphs &out) : m_xml(data.toByteArray()), m_out(out) { configure(m_xml); }

    /// False: stopped by `cancelled`. (An XHTML DOCTYPE only names its DTD: nothing is fetched.
    /// Own entities: refused.)
    bool run(const std::function<bool()> &cancelled)
    {
        const ReadEnd ended = readTokens(m_xml, m_out, cancelled, *this);
        if (ended == ReadEnd::Done)
            flush();
        return ended != ReadEnd::Cancelled;
    }

    void end()
    {
        if (isBlock(m_xml.name()))
            flush();
    }
    void characters() { m_current += m_xml.text(); }
    void entity() { m_current += htmlEntity(m_xml.name()); }

    void start()
    {
        const QStringView name = m_xml.name();
        if (isSkippedXhtml(name)) {
            m_xml.skipCurrentElement();
            return;
        }
        if (isBlock(name))
            flush();
        if (name == u"img" && m_out.collectPictures && m_out.pictures.size() < MaxPictureRefs)
            m_out.pictures.append({m_out.list.size(), attribute(m_xml, u"src")});
    }

private:
    void flush()
    {
        if (m_current.isEmpty())
            return;
        m_out.add(m_current.simplified());
        m_current.clear();
    }

    QXmlStreamReader m_xml;
    Paragraphs &m_out;
    QString m_current;
};

bool readXhtml(QByteArrayView data, Paragraphs &out, const std::function<bool()> &cancelled)
{
    return XhtmlReader(data, out).run(cancelled);
}

/// The package (OPF) META-INF/container.xml names ("" none).
QString epubPackage(Context &c)
{
    QByteArray bytes;
    if (c.archive.read(u"META-INF/container.xml"_s, bytes) != Part::Ok)
        return {};
    QXmlStreamReader xml(bytes);
    configure(xml);
    while (const auto token = nextToken(xml)) {
        if (*token == Token::Start && xml.name() == u"rootfile")
            return resolveTarget(QString(), attribute(xml, u"full-path"));
    }
    return {};
}

/// An item of an EPUB package's manifest.
struct EpubItem {
    QString href;
    QString type;
    bool isText() const { return type.isEmpty() || type.contains(u"html"_s) || type.contains(u"dtbook"_s); }
};

/// The text files of `spine` (item ids) by `manifest`, from the package `package`, each once.
QStringList spineFiles(const QString &package, const QHash<QString, EpubItem> &manifest, const QStringList &spine)
{
    QStringList files;
    for (const QString &id : spine) {
        const EpubItem item = manifest.value(id);
        const QString file = item.href.isEmpty() ? QString() : resolveTarget(package, item.href);
        if (item.isText() && !file.isEmpty() && !files.contains(file))
            files.append(file);
    }
    return files;
}

/// The package's text files in its spine's order (empty: unreadable).
QStringList epubSpine(Context &c, const QString &package)
{
    QByteArray bytes;
    if (package.isEmpty() || c.archive.read(package, bytes) != Part::Ok)
        return {};
    QHash<QString, EpubItem> manifest;
    QStringList spine;
    QXmlStreamReader xml(bytes);
    configure(xml);
    while (manifest.size() < 100'000 && spine.size() < 100'000) {
        const auto token = nextToken(xml);
        if (!token)
            break;
        if (*token != Token::Start)
            continue;
        if (xml.name() == u"item")
            manifest.insert(attribute(xml, u"id"), {attribute(xml, u"href"), attribute(xml, u"media-type")});
        else if (xml.name() == u"itemref")
            spine.append(attribute(xml, u"idref"));
    }
    return spineFiles(package, manifest, spine);
}

/// Without a readable package: every XHTML file by its name.
QStringList epubFilesByName(Context &c)
{
    QStringList files;
    for (const QString &name : c.archive.names()) {
        const QString lower = name.toLower();
        if (lower.endsWith(u".xhtml"_s) || lower.endsWith(u".html"_s) || lower.endsWith(u".htm"_s))
            files.append(name);
    }
    std::ranges::sort(files);
    return files;
}

/// One XHTML file's pages (one over epubUnitChars is cut) and pictures onto `result`.
void readEpubFile(Context &c, const QString &file, DocumentText &result)
{
    QByteArray data;
    const Part status = c.archive.read(file, data);
    if (status == Part::Locked)
        c.locked = true;
    if (status != Part::Ok)
        return; // (a part missing or refused: the rest is read)
    Paragraphs paragraphs;
    paragraphs.budget = &c.budget;
    paragraphs.collectPictures = true;
    if (!readXhtml(data, paragraphs, c.cancelled))
        c.cancelledNow = true;
    if (paragraphs.list.isEmpty())
        return; // (a cover, a title page of pictures: no page for it)
    // (img's src: a path from the file, as OpenDocument's references are.)
    resolvePictures(c, file, Dialect::OpenDocument, paragraphs, 0);
    const int first = int(result.pages.size());
    const Pages pages = paginated(paragraphs.list, c.limits.epubUnitChars);
    result.pages.append(pages.pages);
    placePictures(result, paragraphs, pages.starts, first, c.limits.maxPictures);
}

DocumentText readEpub(Context &c)
{
    DocumentText result;
    const QString package = epubPackage(c);
    QStringList files = epubSpine(c, package);
    if (files.isEmpty()) {
        if (package.isEmpty() && !c.archive.contains(u"mimetype"_s))
            return result; // (no EPUB at all)
        files = epubFilesByName(c);
    }
    result.status = DocumentText::Status::Ok;
    for (const QString &file : std::as_const(files)) {
        if (c.cancelledNow || c.budget.exhausted() || result.pages.size() >= MaxPages)
            break;
        readEpubFile(c, file, result);
    }
    return result;
}

} // namespace

namespace {

/// Each format: its kind, its file name's suffix, its reader.
struct FormatInfo {
    DocumentFormat format;
    Kind kind;
    QStringView suffix;
    DocumentText (*read)(Context &);
};

constexpr FormatInfo Formats[] = {
        {DocumentFormat::Docx, Kind::Docx, u".docx", readWord},
        {DocumentFormat::Pptx, Kind::Pptx, u".pptx", readSlides},
        {DocumentFormat::Odt, Kind::Odt, u".odt", readOpenDocument},
        {DocumentFormat::Epub, Kind::Epub, u".epub", readEpub},
        {DocumentFormat::Xlsx, Kind::Xlsx, u".xlsx", readWorkbook},
        {DocumentFormat::Ods, Kind::Ods, u".ods", readOpenDocumentSheets},
        {DocumentFormat::Odp, Kind::Odp, u".odp", readOpenDocumentSheets},
        {DocumentFormat::Rtf, Kind::Rtf, u".rtf", nullptr}, // (no archive: readRtf)
        {DocumentFormat::Doc, Kind::Doc, u".doc", nullptr}, // (compound files: officebinary_p.h)
        {DocumentFormat::Ppt, Kind::Ppt, u".ppt", nullptr},
};

/// `result` as its reading ended: locked when a part was (an ODT's encrypted parts) and nothing was
/// read, truncated when the text or the archive's budget ran out.
void finish(DocumentText &result, bool locked, bool truncated)
{
    if (locked && result.status != DocumentText::Status::Ok)
        result.status = DocumentText::Status::Locked;
    result.truncated = truncated;
}

/// A device a document can be read from: open, readable, seekable.
bool readableDevice(const QIODevice &device)
{
    return device.isOpen() && device.isReadable() && !device.isSequential();
}

const FormatInfo &infoOf(DocumentFormat format)
{
    return *std::ranges::find(Formats, format, &FormatInfo::format);
}

} // namespace

std::optional<DocumentFormat> documentFormatOf(QStringView path)
{
    const auto it = std::ranges::find_if(Formats, [path](const FormatInfo &f) {
        return path.size() > f.suffix.size() && path.endsWith(f.suffix, Qt::CaseInsensitive);
    });
    return it == std::end(Formats) ? std::nullopt : std::optional(it->format);
}

Kind kindOf(DocumentFormat format)
{
    return infoOf(format).kind;
}

std::optional<DocumentFormat> documentFormatOf(Kind kind)
{
    const auto it = std::ranges::find(Formats, kind, &FormatInfo::kind);
    return it == std::end(Formats) ? std::nullopt : std::optional(it->format);
}

bool isDocumentKind(Kind kind)
{
    return documentFormatOf(kind).has_value();
}

QString kindName(Kind kind)
{
    // (An ODP's pages are no slides yet: parts of its text, as a document's.)
    if (kind == Kind::Pdf)
        return u"pdf"_s;
    if (kind == Kind::Picture)
        return u"picture"_s;
    return kind == Kind::Pptx || kind == Kind::Ppt ? u"presentation"_s : u"document"_s;
}

namespace {

/// An RTF file's text: its paragraphs paginated as a DOCX's.
std::optional<DocumentText> readRtf(QIODevice &device, const DocumentLimits &limits, const std::function<bool()> &cancelled)
{
    DocumentText result;
    const QByteArray data = device.readAll();
    bool truncated = false;
    const std::optional<QStringList> paragraphs = rtfParagraphs(data, limits.maxTextChars, &truncated, cancelled);
    if (cancelled && cancelled())
        return std::nullopt;
    if (!paragraphs)
        return result;
    result.status = DocumentText::Status::Ok;
    result.pages = paginate(*paragraphs, limits.partChars);
    result.truncated = truncated;
    return result;
}

/// A DOC's paragraphs paginated as a DOCX's, a PPT's slides a page each.
std::optional<DocumentText> readBinary(QIODevice &device, DocumentFormat format, const DocumentLimits &limits,
                                       const std::function<bool()> &cancelled)
{
    const bool word = format == DocumentFormat::Doc;
    const std::optional<BinaryText> read = word ? readWordBinary(device, limits, cancelled)
                                                : readPowerPointBinary(device, limits, cancelled);
    if (!read)
        return std::nullopt;
    DocumentText result;
    result.status = read->status;
    result.pages = word ? paginate(read->parts, limits.partChars) : read->parts;
    result.truncated = read->truncated;
    return result;
}

} // namespace

std::optional<DocumentText> extractDocumentText(QIODevice &device, DocumentFormat format, const DocumentLimits &limits,
                                                const std::function<bool()> &cancelled)
{
    DocumentText result;
    if (!readableDevice(device))
        return result;
    if (device.size() > limits.maxFileBytes) {
        result.status = DocumentText::Status::TooLarge;
        return result;
    }
    if (format == DocumentFormat::Rtf)
        return readRtf(device, limits, cancelled);
    if (format == DocumentFormat::Doc || format == DocumentFormat::Ppt)
        return readBinary(device, format, limits, cancelled);
    Archive archive(device, limits);
    if (!archive.open())
        return result;
    Context context{archive, limits, cancelled, TextBudget{limits.maxTextChars}};
    result = infoOf(format).read(context);
    if (context.cancelledNow || (cancelled && cancelled()))
        return std::nullopt;
    finish(result, context.locked, context.budget.truncated || archive.budgetSpent());
    return result;
}

Record documentRecord(DocumentFormat format, const DocumentText &text, quint32 extractor)
{
    Record record;
    record.kind = kindOf(format);
    record.extractor = extractor;
    record.locked = text.status == DocumentText::Status::Locked;
    record.unreadable = text.status == DocumentText::Status::Unreadable || text.status == DocumentText::Status::TooLarge;
    if (text.status != DocumentText::Status::Ok)
        return record;
    const int pages = int(std::min<qsizetype>(text.pages.size(), MaxPages));
    record.pageCount = pages;
    record.pages.reserve(pages);
    for (int i = 0; i < pages; ++i) {
        Page page;
        const bool pictures = std::ranges::any_of(text.pictures, [i](const DocumentPicture &p) { return p.page == i + 1; });
        page.source = pictures ? PageSource::NeedsOcr : PageSource::TextLayer;
        page.text = text.pages.at(i).left(MaxPageText);
        record.pages.append(std::move(page));
    }
    return record;
}

std::optional<QByteArray> readDocumentPicture(QIODevice &device, const QString &entry, const DocumentLimits &limits)
{
    if (!readableDevice(device) || device.size() > limits.maxFileBytes || !isPictureName(entry))
        return std::nullopt;
    Archive archive(device, limits);
    QByteArray bytes;
    if (!archive.open() || archive.read(entry, bytes) != Part::Ok)
        return std::nullopt;
    return bytes;
}

} // namespace brulion::attachments
