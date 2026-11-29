#include "attachments/officebinary_p.h"

#include "attachments/compoundfile_p.h"
#include "text/decode.h"

#include <QHash>
#include <QSet>
#include <QtEndian>

using namespace Qt::StringLiterals;

namespace brulion::attachments {

namespace {

/// The bytes of `data` from `at` as a little-endian number (0 outside it).
template<typename T>
T le(const QByteArray &data, qsizetype at)
{
    if (at < 0 || at + qsizetype(sizeof(T)) > data.size())
        return T(0);
    return qFromLittleEndian<T>(data.constData() + at);
}

/// The text kept: paragraphs under the limit of characters.
struct Collected {
    QStringList parts;
    qsizetype left = 0;
    bool truncated = false;
    void add(QString text)
    {
        text = text.trimmed();
        if (text.isEmpty() || left <= 0)
            return;
        if (text.size() > left) {
            text.truncate(left);
            truncated = true;
        }
        left -= text.size() + 1;
        parts.append(text);
    }
};

// ---- Word -----------------------------------------------------------------------------------------

constexpr quint16 WordIdent = 0xA5EC;
/// The first FIB of Word 97 (older ones lay their fields out otherwise).
constexpr quint16 Word97Fib = 0xC1;
constexpr quint16 FlagWhichTable = 0x0200;
constexpr quint16 FlagEncrypted = 0x0100;
constexpr quint16 FlagObfuscated = 0x8000;
/// The pieces of a piece table read (each a few bytes: a hostile table naming millions).
constexpr quint32 MaxPieces = 1'000'000;

/// The text of a Word document: its characters, piece by piece, in CP order.
struct WordFib {
    bool encrypted = false;
    QString table; ///< "0Table" or "1Table"
    qint64 characters = 0; ///< every story's: the main text, footnotes, headers, comments, …
    quint32 clxAt = 0;
    quint32 clxSize = 0;
};

std::optional<WordFib> wordFib(const QByteArray &word)
{
    if (le<quint16>(word, 0) != WordIdent || le<quint16>(word, 2) < Word97Fib)
        return std::nullopt;
    WordFib fib;
    const quint16 flags = le<quint16>(word, 10);
    fib.encrypted = (flags & (FlagEncrypted | FlagObfuscated)) != 0;
    fib.table = (flags & FlagWhichTable) ? u"1Table"_s : u"0Table"_s;
    // FibBase (32 bytes), csw + FibRgW, cslw + FibRgLw (its ccpText … ccpHdrTxbx at 12 … 40), then
    // cbRgFcLcb + FibRgFcLcb (fcClx / lcbClx its 34th pair).
    const qsizetype rgLw = 34 + qsizetype(le<quint16>(word, 32)) * 2 + 2;
    for (qsizetype at = 12; at <= 40; at += 4)
        fib.characters += std::max<qint32>(0, le<qint32>(word, rgLw + at));
    const qsizetype rgFcLcb = rgLw + qsizetype(le<quint16>(word, rgLw - 2)) * 4 + 2;
    fib.clxAt = le<quint32>(word, rgFcLcb + 33 * 8);
    fib.clxSize = le<quint32>(word, rgFcLcb + 33 * 8 + 4);
    return fib;
}

struct Piece {
    quint32 from = 0; ///< CPs
    quint32 to = 0;
    quint32 fc = 0; ///< its first byte in the WordDocument stream
    bool compressed = false; ///< 8-bit (windows-1252) rather than UTF-16
};

/// The PlcPcd of a CLX (its Prc entries skipped); empty when malformed.
QList<Piece> pieces(const QByteArray &clx)
{
    qsizetype at = 0;
    while (at < clx.size() && clx.at(at) == 1) // (Prc: formatting, not text)
        at += 3 + qsizetype(le<quint16>(clx, at + 1));
    if (at >= clx.size() || clx.at(at) != 2)
        return {};
    const quint32 size = le<quint32>(clx, at + 1);
    const qsizetype plc = at + 5;
    if (size < 4 || plc + qint64(size) > clx.size())
        return {};
    const quint32 count = std::min((size - 4) / 12, MaxPieces);
    QList<Piece> out;
    for (quint32 i = 0; i < count; ++i) {
        const quint32 fc = le<quint32>(clx, plc + qsizetype(count + 1) * 4 + qsizetype(i) * 8 + 2);
        const bool compressed = (fc & 0x40000000u) != 0;
        const quint32 raw = fc & 0x3FFFFFFFu;
        out.append({le<quint32>(clx, plc + qsizetype(i) * 4), le<quint32>(clx, plc + qsizetype(i + 1) * 4),
                    compressed ? raw / 2 : raw, compressed});
    }
    return out;
}

/// The characters of `piece` (cut to the stream and to `left`).
QString pieceText(const QByteArray &word, const Piece &piece, qint64 left)
{
    const qint64 count = std::min<qint64>(qint64(piece.to) - qint64(piece.from), left);
    if (count <= 0 || piece.fc >= quint32(word.size()))
        return {};
    const qint64 bytes = std::min<qint64>(count * (piece.compressed ? 1 : 2), word.size() - qint64(piece.fc));
    const QByteArray raw = word.mid(piece.fc, bytes);
    return text::decodeTextAs(raw, piece.compressed ? text::TextEncoding::Windows1252 : text::TextEncoding::Utf16Le);
}

/// Word's text as paragraphs: its marks (paragraph, cell, row, line and page breaks), fields'
/// codes left out (between their begin and separator marks), objects' anchors dropped.
class WordParagraphs {
public:
    explicit WordParagraphs(qsizetype maxChars) { m_out.left = maxChars; }

    void add(QStringView text)
    {
        for (const QChar c : text)
            character(c.unicode());
    }
    Collected finish()
    {
        endParagraph();
        return std::move(m_out);
    }
    bool full() const { return m_out.left <= 0; }

private:
    void character(char16_t c)
    {
        const char16_t before = m_last;
        m_last = c;
        switch (c) {
        case 0x13: m_fields.append(true); return; // a field begins: its code
        case 0x14: setLastField(false); return;   // its result
        case 0x15:
            if (!m_fields.isEmpty())
                m_fields.removeLast();
            return;
        default: break;
        }
        if (m_fields.contains(true))
            return; // (inside a field's code, a nested field's result too)
        text(m_last, before);
    }
    void setLastField(bool code)
    {
        if (!m_fields.isEmpty())
            m_fields.last() = code;
    }
    /// A paragraph's, a page's or section's end, a table's row (after its last cell's mark).
    static bool endsParagraph(char16_t c, char16_t before)
    {
        return c == u'\r' || c == 0x0C || (c == 0x07 && before == 0x07);
    }
    /// What a mark is in the text: a cell's end a tab, a line break, a non-breaking hyphen; an
    /// optional hyphen and anchors (of pictures, notes, objects: below 0x20) nothing.
    static QStringView textOf(const char16_t &c)
    {
        switch (c) {
        case 0x07: return u"\t";
        case 0x0B: return u"\n";
        case 0x1E: return u"-";
        default: return c >= 0x20 && c != 0x1F ? QStringView(&c, 1) : c == u'\t' ? QStringView(u"\t") : QStringView();
        }
    }
    void text(const char16_t &c, char16_t before)
    {
        if (endsParagraph(c, before))
            endParagraph();
        else
            m_paragraph += textOf(c);
    }
    void endParagraph()
    {
        m_out.add(m_paragraph);
        m_paragraph.clear();
    }

    Collected m_out;
    QString m_paragraph;
    QList<bool> m_fields; ///< open fields: true while in their code
    char16_t m_last = 0;
};

// ---- PowerPoint -----------------------------------------------------------------------------------

constexpr quint32 CurrentUserToken = 0xE391C05F;
constexpr quint32 EncryptedToken = 0xF3D1C4DF;
constexpr quint16 UserEditAtom = 0x0FF5;
constexpr quint16 PersistDirectoryAtom = 0x1772;
constexpr quint16 DocumentContainer = 0x03E8;
constexpr quint16 SlideListWithText = 0x0FF0;
constexpr quint16 SlidePersistAtom = 0x03F3;
constexpr quint16 SlideAtom = 0x03EF;
constexpr quint16 TextCharsAtom = 0x0FA0;
constexpr quint16 TextBytesAtom = 0x0FA8;
/// Edits followed back, records nested (a hostile file's loops and depths).
constexpr int MaxEdits = 1000;
constexpr int MaxDepth = 32;

struct PptRecord {
    qint64 at = 0; ///< its header
    quint16 version = 0;
    quint16 instance = 0;
    quint16 type = 0;
    qint64 body = 0;
    qint64 end = 0;
    bool container() const { return version == 0xF; }
};

std::optional<PptRecord> recordAt(const QByteArray &s, qint64 at)
{
    if (at + 8 > s.size()) // (an offset is never negative: from 32 bits)
        return std::nullopt;
    const quint16 vi = le<quint16>(s, at);
    PptRecord r{at, quint16(vi & 0xF), quint16(vi >> 4), le<quint16>(s, at + 2), at + 8, at + 8 + le<quint32>(s, at + 4)};
    if (r.end > s.size())
        return std::nullopt;
    return r;
}

/// The records directly inside `parent`.
QList<PptRecord> children(const QByteArray &s, const PptRecord &parent)
{
    QList<PptRecord> out;
    for (qint64 at = parent.body; at < parent.end;) {
        const std::optional<PptRecord> r = recordAt(s, at);
        if (!r || r->end > parent.end)
            break;
        out.append(*r);
        at = r->end;
    }
    return out;
}

/// The text atoms inside `r`, in order, joined by line breaks (a paragraph mark is "\r").
void textOf(const QByteArray &s, const PptRecord &r, int depth, QStringList &out)
{
    if (r.type == TextCharsAtom)
        out.append(text::decodeTextAs(s.mid(r.body, r.end - r.body), text::TextEncoding::Utf16Le));
    else if (r.type == TextBytesAtom)
        out.append(QString::fromLatin1(s.mid(r.body, r.end - r.body)));
    else if (r.container() && depth < MaxDepth) {
        for (const PptRecord &child : children(s, r))
            textOf(s, child, depth + 1, out);
    }
}

QString recordText(const QByteArray &s, qint64 at)
{
    const std::optional<PptRecord> r = recordAt(s, at);
    if (!r)
        return {};
    QStringList parts;
    textOf(s, *r, 0, parts);
    QString text = parts.join(u'\n');
    text.replace(u'\r', u'\n').replace(QChar(0x0B), u'\n');
    return text.trimmed();
}

/// The entries of the PersistDirectoryAtom at `at` into `out` (ones there already — a newer
/// edit's — kept): runs of a first persist id (20 bits) and a count (12 bits), then the offsets.
void readPersistAtom(const QByteArray &s, qint64 at, QHash<quint32, quint32> &out)
{
    const std::optional<PptRecord> dir = recordAt(s, at);
    if (!dir || dir->type != PersistDirectoryAtom)
        return;
    for (qint64 p = dir->body; p + 4 <= dir->end;) {
        const quint32 head = le<quint32>(s, p);
        const quint32 first = head & 0xFFFFF;
        const quint32 count = head >> 20;
        for (quint32 k = 0; k < count && p + 8 + qint64(k) * 4 <= dir->end; ++k)
            out.insert(first + k, out.value(first + k, le<quint32>(s, p + 4 + qint64(k) * 4)));
        p += 4 + qint64(count) * 4;
    }
}

/// persist id → offset in the PowerPoint Document stream, from the edit at `edit` back (a newer
/// edit's entry wins); `document`: the last edit's document container's persist id.
QHash<quint32, quint32> persistDirectory(const QByteArray &s, qint64 edit, quint32 *document)
{
    QHash<quint32, quint32> out;
    QSet<qint64> seen;
    for (int n = 0; n < MaxEdits && edit > 0 && !seen.contains(edit); ++n) {
        seen.insert(edit);
        const std::optional<PptRecord> user = recordAt(s, edit);
        if (!user || user->type != UserEditAtom)
            break;
        if (n == 0)
            *document = le<quint32>(s, user->body + 16);
        readPersistAtom(s, le<quint32>(s, user->body + 12), out);
        edit = le<quint32>(s, user->body + 8); // (the edit before: 0 none)
    }
    return out;
}

struct SlideRef {
    quint32 persist = 0;
    quint32 slideId = 0;
};

/// The slide list (instance 0) or the notes list (2) of the document container.
QList<SlideRef> slideList(const QByteArray &s, const PptRecord &document, quint16 instance)
{
    QList<SlideRef> out;
    for (const PptRecord &list : children(s, document)) {
        if (list.type != SlideListWithText || list.instance != instance)
            continue;
        for (const PptRecord &atom : children(s, list)) {
            if (atom.type == SlidePersistAtom)
                out.append({le<quint32>(s, atom.body), le<quint32>(s, atom.body + 12)});
        }
    }
    return out;
}

/// The notes slide's id a slide names (its SlideAtom's notesIdRef; 0 none).
quint32 notesIdOf(const QByteArray &s, qint64 slide)
{
    const std::optional<PptRecord> r = recordAt(s, slide);
    if (!r)
        return 0;
    for (const PptRecord &child : children(s, *r)) {
        if (child.type == SlideAtom)
            return le<quint32>(s, child.body + 16);
    }
    return 0;
}

} // namespace

namespace {

/// The paragraphs of the pieces `clx` names in `word` (nullopt: cancelled).
std::optional<BinaryText> wordText(const QByteArray &word, const WordFib &fib, const QByteArray &clx,
                                   const DocumentLimits &limits, const std::function<bool()> &cancelled)
{
    WordParagraphs paragraphs(limits.maxTextChars);
    qint64 left = fib.characters;
    for (const Piece &piece : pieces(clx)) {
        if (left <= 0 || paragraphs.full())
            break;
        if (cancelled && cancelled())
            return std::nullopt;
        paragraphs.add(pieceText(word, piece, left));
        left -= qint64(piece.to) - qint64(piece.from);
    }
    BinaryText result;
    result.status = DocumentText::Status::Ok;
    result.truncated = paragraphs.full();
    Collected out = paragraphs.finish();
    result.parts = std::move(out.parts);
    result.truncated = result.truncated || out.truncated;
    return result;
}

BinaryText withStatus(DocumentText::Status status)
{
    BinaryText result;
    result.status = status;
    return result;
}

} // namespace

std::optional<BinaryText> readWordBinary(QIODevice &device, const DocumentLimits &limits,
                                         const std::function<bool()> &cancelled)
{
    CompoundFile file(device, limits.maxPartBytes);
    const std::optional<QByteArray> word = file.open() ? file.stream(u"WordDocument") : std::nullopt;
    const std::optional<WordFib> fib = word ? wordFib(*word) : std::nullopt;
    if (!fib || fib->encrypted)
        return withStatus(fib ? DocumentText::Status::Locked : DocumentText::Status::Unreadable);
    const std::optional<QByteArray> table = file.stream(fib->table);
    if (!table || qint64(fib->clxAt) + fib->clxSize > table->size())
        return withStatus(DocumentText::Status::Unreadable);
    return wordText(*word, *fib, table->mid(fib->clxAt, fib->clxSize), limits, cancelled);
}

namespace {

/// What the Current User stream says of the presentation: Ok (its token), Locked (encrypted) or
/// Unreadable (no such streams, another token).
DocumentText::Status userStatus(const std::optional<QByteArray> &user, const std::optional<QByteArray> &document)
{
    const quint32 token = user && document ? le<quint32>(*user, 12) : 0;
    if (token == CurrentUserToken)
        return DocumentText::Status::Ok;
    return token == EncryptedToken ? DocumentText::Status::Locked : DocumentText::Status::Unreadable;
}

/// A presentation's records: the stream and the persist directory of its last edit.
struct Presentation {
    const QByteArray &s;
    QHash<quint32, quint32> persist;
    QHash<quint32, quint32> notes; ///< notes slide id → its persist id

    /// The offset of persist id `id` (past the stream: none).
    qint64 at(quint32 id) const { return persist.value(id, quint32(-1)); }

    /// A slide's page: its text, then (a blank line apart) its notes'.
    QString page(const SlideRef &slide) const
    {
        const qint64 offset = at(slide.persist);
        const QString text = recordText(s, offset);
        const auto notesSlide = notes.constFind(notesIdOf(s, offset));
        const QString said = notesSlide == notes.constEnd() ? QString() : recordText(s, at(*notesSlide));
        return text.isEmpty() || said.isEmpty() ? QString(text + said) : QString(text + u"\n\n"_s + said);
    }
};

/// The slides of the document container, a page each (nullopt: cancelled).
std::optional<BinaryText> slidesText(Presentation &p, const PptRecord &document, const DocumentLimits &limits,
                                     const std::function<bool()> &cancelled)
{
    for (const SlideRef &ref : slideList(p.s, document, 2))
        p.notes.insert(ref.slideId, ref.persist);
    BinaryText result;
    result.status = DocumentText::Status::Ok;
    qsizetype left = limits.maxTextChars;
    for (const SlideRef &slide : slideList(p.s, document, 0)) {
        if (left <= 0 || result.parts.size() >= MaxPages)
            break;
        if (cancelled && cancelled())
            return std::nullopt;
        const QString page = p.page(slide);
        // (A slide without text keeps its place: an empty page.)
        result.parts.append(page.left(left));
        result.truncated = result.truncated || page.size() > left;
        left -= page.size() + 1;
    }
    return result;
}

} // namespace

std::optional<BinaryText> readPowerPointBinary(QIODevice &device, const DocumentLimits &limits,
                                               const std::function<bool()> &cancelled)
{
    CompoundFile file(device, limits.maxPartBytes);
    const std::optional<QByteArray> user = file.open() ? file.stream(u"Current User") : std::nullopt;
    const std::optional<QByteArray> s = user ? file.stream(u"PowerPoint Document") : std::nullopt;
    if (const DocumentText::Status status = userStatus(user, s); status != DocumentText::Status::Ok)
        return withStatus(status);
    quint32 documentId = 0;
    Presentation presentation{*s, persistDirectory(*s, le<quint32>(*user, 16), &documentId), {}};
    const std::optional<PptRecord> document = recordAt(*s, presentation.at(documentId));
    if (!document || document->type != DocumentContainer)
        return withStatus(DocumentText::Status::Unreadable);
    return slidesText(presentation, *document, limits, cancelled);
}

} // namespace brulion::attachments
