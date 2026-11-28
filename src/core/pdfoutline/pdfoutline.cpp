#include "pdfoutline/pdfoutline.h"
#include "pdfoutline/pdfannotate.h"

#include "io/zip.h"

#include <QByteArray>
#include <QHash>
#include <QMap>
#include <QPointF>
#include <QRectF>
#include <QSet>

#include <algorithm>
#include <array>
#include <cmath>
#include <memory>
#include <optional>
#include <string_view>
#include <variant>

using namespace Qt::StringLiterals;

namespace brulion::pdfoutline {

namespace {

// ---- objects ------------------------------------------------------------------------------------

struct Object;
using Array = QList<Object>;
using Dict = QMap<QByteArray, Object>;
struct Ref {
    int num = 0;
    int gen = 0;
};
struct Name {
    QByteArray name;
};
struct String {
    QByteArray bytes;
};
struct Null { };

/// A PDF object: null, a boolean, a number, a string, a name, an array, a dictionary or a reference.
/// (A stream is its dictionary; its data is read by Document::streamData.)
struct Object {
    std::variant<Null, bool, double, String, Name, std::shared_ptr<Array>, std::shared_ptr<Dict>, Ref> value;

    /// The dictionary or array held (nullptr: it holds another kind).
    template<typename T>
    const T *held() const
    {
        const auto *p = std::get_if<std::shared_ptr<T>>(&value);
        return p ? p->get() : nullptr;
    }
    const Dict *dict() const { return held<Dict>(); }
    const Array *array() const { return held<Array>(); }
    const Ref *ref() const { return std::get_if<Ref>(&value); }
    std::optional<double> number() const
    {
        const auto *n = std::get_if<double>(&value);
        return n ? std::optional<double>(*n) : std::nullopt;
    }
    const QByteArray *name() const
    {
        const auto *n = std::get_if<Name>(&value);
        return n ? &n->name : nullptr;
    }
    const QByteArray *string() const
    {
        const auto *s = std::get_if<String>(&value);
        return s ? &s->bytes : nullptr;
    }
    bool isNull() const { return std::holds_alternative<Null>(value); }
};

const Object NullObject{};

const Object &get(const Dict *d, const char *key)
{
    if (!d)
        return NullObject;
    const auto it = d->constFind(QByteArray(key));
    return it == d->constEnd() ? NullObject : *it;
}

// ---- the lexer and parser -----------------------------------------------------------------------

constexpr int MaxNesting = 64;

bool oneOf(char c, std::string_view set)
{
    return set.find(c) != std::string_view::npos;
}

bool isSpace(char c)
{
    return oneOf(c, std::string_view(" \n\r\t\f\0", 6));
}

bool isDelimiter(char c)
{
    return oneOf(c, "()<>[]{}/%");
}

bool isDigit(char c)
{
    return c >= '0' && c <= '9';
}

/// Reads objects from `data` at `pos`.
class Parser {
public:
    /// (`pos` comes from the file — an offset of its tables, an object stream's header —: one
    /// outside the data is its end.)
    Parser(QByteArrayView data, qsizetype pos) : m_data(data), m_pos(std::clamp<qsizetype>(pos, 0, data.size())) { }

    qsizetype pos() const { return m_pos; }
    bool atEnd() { return skipSpace(), m_pos >= m_data.size(); }

    /// The next object; nullopt at the end, on a malformed or too deeply nested one.
    std::optional<Object> object(int depth = 0)
    {
        if (depth > MaxNesting || atEnd())
            return std::nullopt;
        const char c = m_data[m_pos];
        if (c == '/')
            return Object{Name{name()}};
        if (c == '(')
            return literal();
        if (c == '<')
            return angle(depth);
        if (c == '[')
            return array(depth);
        if (oneOf(c, "+-.") || isDigit(c))
            return numberOrRef();
        return keyword();
    }

    /// "<<": a dictionary, "<": a hexadecimal string.
    std::optional<Object> angle(int depth)
    {
        const bool twice = m_pos + 1 < m_data.size() && m_data[m_pos + 1] == '<';
        return twice ? dictionary(depth) : hexString();
    }

    /// true, false or null; nullopt for any other word.
    std::optional<Object> keyword()
    {
        const QByteArray w = word();
        if (w == "null")
            return Object{};
        if (w != "true" && w != "false")
            return std::nullopt;
        return Object{w == "true"};
    }

    /// The next word (keyword, number) without moving past it when `peek`.
    QByteArray word(bool peek = false)
    {
        skipSpace();
        qsizetype end = m_pos;
        while (end < m_data.size() && !isSpace(m_data[end]) && !isDelimiter(m_data[end]))
            ++end;
        const QByteArray w = m_data.sliced(m_pos, end - m_pos).toByteArray();
        if (!peek)
            m_pos = end;
        return w;
    }

    void skipSpace()
    {
        while (m_pos < m_data.size()) {
            if (isSpace(m_data[m_pos])) {
                ++m_pos;
            } else if (m_data[m_pos] == '%') {
                while (m_pos < m_data.size() && m_data[m_pos] != '\n' && m_data[m_pos] != '\r')
                    ++m_pos;
            } else {
                break;
            }
        }
    }

private:
    QByteArray name()
    {
        ++m_pos;
        QByteArray out;
        while (m_pos < m_data.size() && !isSpace(m_data[m_pos]) && !isDelimiter(m_data[m_pos])) {
            if (m_data[m_pos] == '#' && m_pos + 2 < m_data.size()) {
                bool ok = false;
                const int c = m_data.sliced(m_pos + 1, 2).toByteArray().toInt(&ok, 16);
                if (ok) {
                    out += char(c);
                    m_pos += 3;
                    continue;
                }
            }
            out += m_data[m_pos++];
        }
        return out;
    }

    std::optional<Object> literal()
    {
        ++m_pos;
        QByteArray out;
        int open = 1;
        while (m_pos < m_data.size()) {
            const char c = m_data[m_pos++];
            if (c == '\\') {
                escape(out);
            } else if (c == '(') {
                ++open;
                out += c;
            } else if (c == ')') {
                if (--open == 0)
                    return Object{String{out}};
                out += c;
            } else {
                out += c;
            }
        }
        return std::nullopt; // unterminated
    }

    /// After a backslash of a literal string: its escape into `out`.
    void escape(QByteArray &out)
    {
        if (m_pos >= m_data.size())
            return;
        const char c = m_data[m_pos++];
        static const QHash<char, char> simple{{'n', '\n'}, {'r', '\r'}, {'t', '\t'}, {'b', '\b'},
                                              {'f', '\f'}, {'(', '('},  {')', ')'},  {'\\', '\\'}};
        if (const auto it = simple.constFind(c); it != simple.constEnd())
            out += *it;
        else if (isOctal(c))
            out += octal(c - '0');
        else if (c == '\r')
            skipIf('\n'); // a continued line
        else if (c != '\n')
            out += c; // an unknown escape: the character itself
    }

    static bool isOctal(char c) { return c >= '0' && c <= '7'; }

    /// An octal escape's character, its first digit `v` read (up to two more follow).
    char octal(int v)
    {
        for (int k = 0; k < 2 && m_pos < m_data.size() && isOctal(m_data[m_pos]); ++k)
            v = v * 8 + (m_data[m_pos++] - '0');
        return char(v & 0xff);
    }

    void skipIf(char c)
    {
        if (m_pos < m_data.size() && m_data[m_pos] == c)
            ++m_pos;
    }

    std::optional<Object> hexString()
    {
        ++m_pos;
        QByteArray hex;
        while (m_pos < m_data.size() && m_data[m_pos] != '>') {
            if (!isSpace(m_data[m_pos]))
                hex += m_data[m_pos];
            ++m_pos;
        }
        if (m_pos >= m_data.size())
            return std::nullopt;
        ++m_pos;
        if (hex.size() % 2)
            hex += '0';
        return Object{String{QByteArray::fromHex(hex)}};
    }

    std::optional<Object> array(int depth)
    {
        ++m_pos;
        auto out = std::make_shared<Array>();
        for (;;) {
            if (atEnd())
                return std::nullopt;
            if (m_data[m_pos] == ']') {
                ++m_pos;
                return Object{out};
            }
            auto item = object(depth + 1);
            if (!item)
                return std::nullopt;
            out->append(std::move(*item));
        }
    }

    std::optional<Object> dictionary(int depth)
    {
        m_pos += 2;
        auto out = std::make_shared<Dict>();
        for (;;) {
            if (atEnd())
                return std::nullopt;
            if (m_data[m_pos] == '>') {
                if (m_pos + 1 >= m_data.size() || m_data[m_pos + 1] != '>')
                    return std::nullopt;
                m_pos += 2;
                return Object{out};
            }
            if (m_data[m_pos] != '/')
                return std::nullopt;
            const QByteArray key = name();
            auto value = object(depth + 1);
            if (!value)
                return std::nullopt;
            out->insert(key, std::move(*value));
        }
    }

    std::optional<Object> numberOrRef()
    {
        bool ok = false;
        const double n = word().toDouble(&ok);
        if (!ok)
            return std::nullopt;
        // "n g R": a reference.
        const qsizetype back = m_pos;
        bool genOk = false;
        const QByteArray gen = word();
        const int g = gen.toInt(&genOk);
        if (genOk && n == std::floor(n) && n >= 0 && word() == "R")
            return Object{Ref{int(n), g}};
        m_pos = back;
        return Object{n};
    }

    QByteArrayView m_data;
    qsizetype m_pos = 0;
};

// ---- the document ---------------------------------------------------------------------------------

/// Where an object is: at an offset of the file, or in an object stream (found by its number in
/// the stream's header).
struct Location {
    qsizetype offset = -1;
    int stream = 0;
};

class Document {
public:
    Document(QByteArrayView data, const Limits &limits) : m_data(data), m_limits(limits) { readXref(); }

    const Dict *trailer() const { return m_trailer.dict(); }

    /// Object `num`, references followed (a chain of them at most a few long); null when none.
    Object resolve(const Object &o, int depth = 0)
    {
        const Ref *r = o.ref();
        if (!r || depth > 8)
            return r ? Object{} : o;
        return resolve(objectNumber(r->num), depth + 1);
    }

    Object objectNumber(int num)
    {
        if (const auto it = m_cache.constFind(num); it != m_cache.constEnd())
            return *it;
        if (m_cache.size() >= m_limits.maxObjects || m_loading.contains(num))
            return {};
        m_loading.insert(num);
        Object o = load(num);
        m_loading.remove(num);
        m_cache.insert(num, o);
        return o;
    }

private:
    Object load(int num)
    {
        const Location at = m_xref.value(num);
        if (at.stream > 0)
            return fromObjectStream(at.stream, num);
        if (at.offset >= 0) {
            if (auto o = objectAt(at.offset, num))
                return *o;
        }
        // The table is wrong (or there is none): the file's own "n g obj".
        scanOnce();
        if (const qsizetype offset = m_scanned.value(num, -1); offset >= 0 && offset != at.offset) {
            if (auto o = objectAt(offset, num))
                return *o;
        }
        return {};
    }

    /// The object "num g obj …" at `offset` (nullopt when that is not there); a stream's data
    /// offset remembered for streamData().
    std::optional<Object> objectAt(qsizetype offset, int num)
    {
        Parser p(m_data, offset);
        bool ok = false;
        if (p.word().toInt(&ok) != num || !ok)
            return std::nullopt;
        p.word(); // the generation
        if (p.word() != "obj")
            return std::nullopt;
        auto o = p.object();
        if (o && o->dict() && p.word(true) == "stream") {
            p.word();
            m_streams.insert(num, afterEol(p.pos()));
        }
        return o;
    }

    /// `at` past one end of line (CR LF, LF or CR).
    qsizetype afterEol(qsizetype at) const
    {
        if (at < m_data.size() && m_data[at] == '\r')
            ++at;
        if (at < m_data.size() && m_data[at] == '\n')
            ++at;
        return at;
    }

    void scanOnce()
    {
        if (m_scannedDone)
            return;
        m_scannedDone = true;
        // "n g obj" at the start of a line (or the file): the last one of a number wins.
        for (qsizetype at = m_data.indexOf("obj"); at >= 0 && m_scanned.size() <= m_limits.maxObjects;
             at = m_data.indexOf("obj", at + 3)) {
            if (const auto [num, start] = objectHeaderBefore(at); start >= 0)
                m_scanned.insert(num, start);
        }
        if (!m_trailer.dict())
            scanTrailer();
    }

    /// Back from the "obj" at `at` over "num gen ": the number and where it starts (−1: none).
    std::pair<int, qsizetype> objectHeaderBefore(qsizetype at) const
    {
        const auto back = [this](qsizetype s, bool (*what)(char)) {
            while (s >= 0 && what(m_data[s]))
                --s;
            return s;
        };
        qsizetype s = back(back(back(at - 1, isSpace), isDigit), isSpace); // spaces, the generation, spaces
        const qsizetype numEnd = s + 1;
        s = back(s, isDigit);
        bool ok = false;
        const int num = m_data.sliced(s + 1, numEnd - s - 1).toByteArray().toInt(&ok);
        return ok && (s < 0 || isSpace(m_data[s])) ? std::pair(num, s + 1) : std::pair(0, qsizetype(-1));
    }

    void scanTrailer()
    {
        const qsizetype at = m_data.lastIndexOf("trailer");
        if (at >= 0) {
            Parser p(m_data, at + 7);
            if (auto o = p.object(); o && o->dict())
                m_trailer = *o;
        }
    }

public:
    /// The decoded data of stream object `num` (its /Filter FlateDecode or none, a PNG predictor);
    /// nullopt when it cannot be read.
    std::optional<QByteArray> streamData(int num)
    {
        const Object o = objectNumber(num);
        const Dict *d = o.dict();
        const auto start = m_streams.constFind(num);
        if (!d || start == m_streams.constEnd())
            return std::nullopt;
        const qsizetype length = streamLength(d, *start);
        if (length < 0)
            return std::nullopt;
        const auto raw = decoded(m_data.sliced(*start, length).toByteArray(), resolve(get(d, "Filter")));
        if (!raw)
            return std::nullopt;
        return unpredicted(*raw, resolve(get(d, "DecodeParms")).dict());
    }

private:
    /// A stream's length: its /Length, else up to "endstream" (−1: neither fits the file).
    qsizetype streamLength(const Dict *d, qsizetype start)
    {
        const qsizetype length = qsizetype(resolve(get(d, "Length")).number().value_or(-1));
        if (length >= 0 && start + length <= m_data.size())
            return length;
        const qsizetype end = m_data.indexOf("endstream", start);
        return end < 0 ? -1 : end - start;
    }

    /// `raw` through `filter` (none, or FlateDecode alone); nullopt for any other filter.
    std::optional<QByteArray> decoded(const QByteArray &raw, const Object &filter) const
    {
        const QByteArray *f = filter.name();
        if (const Array *list = filter.array(); list && list->size() == 1)
            f = list->first().name();
        if (f && *f == "FlateDecode")
            return io::gunzip(raw, m_limits.maxStreamBytes);
        return filter.isNull() ? std::optional<QByteArray>(raw) : std::nullopt;
    }

    /// `data` without its PNG predictor (/Predictor 10…15, /Columns).
    static std::optional<QByteArray> unpredicted(const QByteArray &data, const Dict *parms)
    {
        const int predictor = int(get(parms, "Predictor").number().value_or(1));
        if (predictor < 10)
            return data;
        const int columns = std::clamp(int(get(parms, "Columns").number().value_or(1)), 1, 1 << 16);
        QByteArray out;
        QByteArray above(columns, '\0');
        for (qsizetype at = 0; at < data.size(); at += columns + 1) {
            QByteArray row = data.mid(at + 1, columns);
            row.resize(columns, '\0');
            unpredictRow(row, above, quint8(data[at]));
            out += row;
            above = row;
        }
        return out;
    }

    /// One row of PNG filter `type` (0 None, 1 Sub, 2 Up, 3 Average, 4 Paeth) back to its bytes.
    static void unpredictRow(QByteArray &row, const QByteArray &above, int type)
    {
        for (qsizetype i = 0; i < row.size(); ++i) {
            const int left = i > 0 ? quint8(row[i - 1]) : 0;
            const int upLeft = i > 0 ? quint8(above[i - 1]) : 0;
            row[i] = char(quint8(row[i]) + predicted(type, left, quint8(above[i]), upLeft));
        }
    }

    static int predicted(int type, int left, int up, int upLeft)
    {
        switch (type) {
        case 1: return left;
        case 2: return up;
        case 3: return (left + up) / 2;
        case 4: return paeth(left, up, upLeft);
        default: return 0;
        }
    }

    static int paeth(int left, int up, int upLeft)
    {
        const int p = left + up - upLeft;
        const int pa = std::abs(p - left), pb = std::abs(p - up), pc = std::abs(p - upLeft);
        if (pa <= pb && pa <= pc)
            return left;
        return pb <= pc ? up : upLeft;
    }

    Object fromObjectStream(int stream, int num)
    {
        const auto data = streamData(stream);
        const Dict *d = objectNumber(stream).dict();
        if (!data || !d)
            return {};
        const qsizetype at = offsetInObjectStream(*data, int(get(d, "N").number().value_or(0)), num);
        if (at < 0)
            return {};
        Parser p(*data, qsizetype(get(d, "First").number().value_or(0)) + at);
        return p.object().value_or(Object{});
    }

    /// Where object `num` starts among the `count` objects of an object stream's `data` (its header
    /// of "number offset" pairs; −1: not there).
    static qsizetype offsetInObjectStream(const QByteArray &data, int count, int num)
    {
        Parser header(data, 0);
        for (int i = 0; i < count; ++i) {
            bool okNum = false, okAt = false;
            const int n = header.word().toInt(&okNum);
            const qsizetype at = header.word().toLongLong(&okAt);
            if (!okNum || !okAt)
                return -1;
            if (n == num)
                return at;
        }
        return -1;
    }

    void readXref()
    {
        const qsizetype tail = std::max<qsizetype>(0, m_data.size() - 1024);
        const qsizetype at = m_data.lastIndexOf("startxref");
        QSet<qsizetype> seen;
        if (at >= tail && at >= 0) {
            Parser p(m_data, at + 9);
            bool ok = false;
            qsizetype offset = p.word().toLongLong(&ok);
            while (ok && offset >= 0 && offset < m_data.size() && !seen.contains(offset) && seen.size() < 64) {
                seen.insert(offset);
                const auto prev = readSection(offset);
                ok = prev.has_value();
                offset = prev.value_or(-1);
            }
        }
        if (!m_trailer.dict())
            scanOnce();
    }

    /// The table or stream at `offset` into m_xref (entries already known stay: newer first); its
    /// /Prev (nullopt: none or unreadable).
    std::optional<qsizetype> readSection(qsizetype offset)
    {
        Parser p(m_data, offset);
        const auto read = p.word(true) == "xref" ? tableSection(p) : readStreamAt(offset);
        if (!read)
            return std::nullopt;
        const Object &dict = *read;
        if (!m_trailer.dict())
            m_trailer = dict;
        const auto prev = get(dict.dict(), "Prev").number();
        return prev ? std::optional<qsizetype>(qsizetype(*prev)) : std::nullopt;
    }

    /// A classic table and its trailer (whose /XRefStm, a hybrid file's stream, is read too).
    std::optional<Object> tableSection(Parser &p)
    {
        p.word();
        if (!readTable(p) || p.word() != "trailer")
            return std::nullopt;
        auto t = p.object();
        if (!t || !t->dict())
            return std::nullopt;
        if (const auto stm = get(t->dict(), "XRefStm").number())
            readStreamAt(qsizetype(*stm));
        return t;
    }

    bool readTable(Parser &p)
    {
        for (;;) {
            bool okStart = false, okCount = false;
            const int start = p.word(true).toInt(&okStart);
            if (!okStart)
                return true; // "trailer"
            p.word();
            const int count = p.word().toInt(&okCount);
            if (!okCount || count < 0 || count > m_limits.maxObjects || !readTableRows(p, start, count))
                return false;
        }
    }

    /// `count` rows "offset generation n|f" of a table section from object `start` on.
    bool readTableRows(Parser &p, int start, int count)
    {
        for (int i = 0; i < count; ++i) {
            bool okOff = false;
            const qsizetype off = p.word().toLongLong(&okOff);
            p.word(); // generation
            const QByteArray type = p.word();
            if (!okOff)
                return false;
            if (type == "n" && !m_xref.contains(start + i))
                m_xref.insert(start + i, Location{off, 0});
        }
        return true;
    }

    /// The cross-reference stream at `offset`: its entries into m_xref, its dictionary.
    std::optional<Object> readStreamAt(qsizetype offset)
    {
        const auto found = xrefStreamObject(offset);
        if (!found)
            return std::nullopt;
        const auto &[num, o] = *found;
        const auto data = streamData(num);
        const auto widths = xrefWidths(o.dict());
        if (!data || !widths)
            return std::nullopt;
        qsizetype at = 0;
        const QList<int> index = xrefIndex(o.dict());
        for (qsizetype k = 0; k + 1 < index.size(); k += 2) {
            for (int i = 0; i < index.at(k + 1) && at + widths->row <= data->size(); ++i, at += widths->row)
                addXrefRow(index.at(k) + i, *data, at, *widths);
        }
        return o;
    }

    /// The object at `offset` when it is a cross-reference stream (/Type /XRef): its number and
    /// dictionary, cached.
    std::optional<std::pair<int, Object>> xrefStreamObject(qsizetype offset)
    {
        Parser p(m_data, offset);
        bool ok = false;
        const int num = p.word(true).toInt(&ok);
        const auto o = ok ? objectAt(offset, num) : std::nullopt;
        const QByteArray *type = o ? get(o->dict(), "Type").name() : nullptr;
        if (!type || *type != "XRef")
            return std::nullopt;
        m_cache.insert(num, *o);
        return std::pair(num, *o);
    }

    struct XrefWidths {
        int w[3];
        int row;
    };

    /// /W of a cross-reference stream (each field 0…8 bytes); nullopt when it is none.
    static std::optional<XrefWidths> xrefWidths(const Dict *d)
    {
        const Array *w = get(d, "W").array();
        if (!w || w->size() != 3)
            return std::nullopt;
        XrefWidths out{};
        for (int i = 0; i < 3; ++i) {
            out.w[i] = std::clamp(int(w->at(i).number().value_or(0)), 0, 8);
            out.row += out.w[i];
        }
        return out.row > 0 ? std::optional(out) : std::nullopt;
    }

    /// /Index of a cross-reference stream: pairs of first number and count (default: 0 and /Size).
    static QList<int> xrefIndex(const Dict *d)
    {
        QList<int> index;
        const Array *ix = get(d, "Index").array();
        if (!ix)
            return {0, int(get(d, "Size").number().value_or(0))};
        for (const Object &v : *ix)
            index.append(int(v.number().value_or(0)));
        return index;
    }

    /// Field `which` of the row at `at` (big-endian; a field of no bytes: `fallback`).
    static qint64 xrefField(const QByteArray &data, qsizetype at, const XrefWidths &w, int which, qint64 fallback)
    {
        if (w.w[which] == 0)
            return fallback;
        qsizetype from = at;
        for (int j = 0; j < which; ++j)
            from += w.w[j];
        qint64 v = 0;
        for (int j = 0; j < w.w[which]; ++j)
            v = (v << 8) | quint8(data.at(from + j));
        return v;
    }

    /// The row of object `n` at `at` into m_xref (an entry already known stays: newer first).
    void addXrefRow(int n, const QByteArray &data, qsizetype at, const XrefWidths &w)
    {
        const qint64 type = xrefField(data, at, w, 0, 1);
        if (m_xref.contains(n))
            return;
        if (type == 1)
            m_xref.insert(n, Location{qsizetype(xrefField(data, at, w, 1, 0)), 0});
        else if (type == 2)
            m_xref.insert(n, Location{-1, int(xrefField(data, at, w, 1, 0))});
    }

    QByteArrayView m_data;
    Limits m_limits;
    QHash<int, Location> m_xref;
    QHash<int, qsizetype> m_scanned;
    bool m_scannedDone = false;
    QHash<int, Object> m_cache;
    QHash<int, qsizetype> m_streams; ///< stream object → its data's offset
    QSet<int> m_loading;
    Object m_trailer;
};

// ---- titles ---------------------------------------------------------------------------------------

/// PDFDocEncoding's codes 0x80…0xA0 that are not Latin-1 (ISO 32000-1 Annex D), in their order.
constexpr QStringView PdfDocHigh = u"•†‡…—–ƒ⁄‹›−‰„“”‘’‚™ﬁﬂŁŒŠŸŽıłœšž\uFFFD€";

QChar pdfDocChar(quint8 c)
{
    return c >= 0x80 && c - 0x80 < PdfDocHigh.size() ? PdfDocHigh[c - 0x80] : QChar(char16_t(c));
}

/// UTF-16BE code units (a text string after its BOM) as a QString, two bytes each, read as bytes
/// (never through a QStringDecoder: on the aarch64 AppImage, GCC 13 Release, it gave empty titles);
/// an odd last byte is dropped.
QString utf16be(QByteArrayView bytes)
{
    QString out;
    out.reserve(bytes.size() / 2);
    for (qsizetype i = 0; i + 1 < bytes.size(); i += 2)
        out += QChar(char16_t((quint8(bytes[i]) << 8) | quint8(bytes[i + 1])));
    return out;
}

QString textString(const QByteArray &bytes)
{
    if (bytes.size() >= 2 && quint8(bytes[0]) == 0xFE && quint8(bytes[1]) == 0xFF)
        return utf16be(QByteArrayView(bytes).sliced(2));
    if (bytes.size() >= 3 && quint8(bytes[0]) == 0xEF && quint8(bytes[1]) == 0xBB && quint8(bytes[2]) == 0xBF)
        return QString::fromUtf8(bytes.mid(3));
    QString out;
    out.reserve(bytes.size());
    for (const char c : bytes)
        out += pdfDocChar(quint8(c));
    return out;
}

// ---- the outline ----------------------------------------------------------------------------------

struct PageInfo {
    int index = 0; ///< 1-based
    double height = 0;
};

class Reader {
public:
    Reader(QByteArrayView data, const Limits &limits) : m_doc(data, limits), m_limits(limits) { }

    QList<Entry> run()
    {
        const Dict *trailer = m_doc.trailer();
        if (!trailer || !get(trailer, "Encrypt").isNull())
            return {};
        m_catalog = m_doc.resolve(get(trailer, "Root"));
        if (!m_catalog.dict())
            return {};
        readPages(get(m_catalog.dict(), "Pages"), 0);
        const Object outlines = m_doc.resolve(get(m_catalog.dict(), "Outlines"));
        walk(get(outlines.dict(), "First"), 0);
        return m_out;
    }

private:
    void readPages(const Object &node, double inheritedHeight)
    {
        const Ref *r = node.ref();
        if (!r || m_seenPages.contains(r->num) || m_pages.size() >= m_limits.maxPages)
            return;
        m_seenPages.insert(r->num);
        const Object o = m_doc.resolve(node);
        const Dict *d = o.dict();
        if (!d)
            return;
        double height = inheritedHeight;
        // (Each resolved object kept while its array is read: an array is a part of it.)
        const Object mediaBox = m_doc.resolve(get(d, "MediaBox"));
        if (const Array *box = mediaBox.array(); box && box->size() == 4)
            height = std::abs(box->at(3).number().value_or(0) - box->at(1).number().value_or(0));
        const Object kidsObject = m_doc.resolve(get(d, "Kids"));
        if (const Array *kids = kidsObject.array()) {
            for (const Object &kid : *kids)
                readPages(kid, height);
        } else {
            m_pages.insert(r->num, PageInfo{int(m_pages.size()) + 1, height});
            m_order.append(r->num);
        }
    }

    void walk(Object item, int level)
    {
        while (const Ref *r = item.ref()) {
            if (m_seen.contains(r->num) || int(m_out.size()) >= m_limits.maxItems || level >= m_limits.maxDepth)
                return;
            m_seen.insert(r->num);
            const Object o = m_doc.resolve(item);
            const Dict *d = o.dict();
            if (!d)
                return;
            Entry e;
            const Object titleObject = m_doc.resolve(get(d, "Title"));
            const QByteArray *title = titleObject.string();
            e.title = title ? textString(*title) : QString();
            e.level = level;
            place(e, destinationOf(d));
            m_out.append(e);
            walk(get(d, "First"), level + 1);
            item = get(d, "Next");
        }
    }

    /// The explicit destination an entry leads to (an array), or null.
    Object destinationOf(const Dict *d)
    {
        Object dest = m_doc.resolve(get(d, "Dest"));
        if (dest.isNull()) {
            const Object action = m_doc.resolve(get(d, "A"));
            const QByteArray *kind = get(action.dict(), "S").name();
            if (!kind || *kind != "GoTo")
                return {};
            dest = m_doc.resolve(get(action.dict(), "D"));
        }
        if (dest.name() || dest.string())
            dest = named(dest.name() ? *dest.name() : *dest.string());
        if (const Dict *wrapped = dest.dict())
            dest = m_doc.resolve(get(wrapped, "D"));
        return dest;
    }

    /// A named destination: the catalog's /Dests, else its /Names /Dests tree.
    Object named(const QByteArray &name)
    {
        const Object old = m_doc.resolve(get(m_catalog.dict(), "Dests"));
        if (const Dict *d = old.dict(); d && d->contains(name))
            return m_doc.resolve(d->value(name));
        const Object names = m_doc.resolve(get(m_catalog.dict(), "Names"));
        QSet<int> seen;
        return inTree(get(names.dict(), "Dests"), name, seen, 0);
    }

    Object inTree(const Object &node, const QByteArray &name, QSet<int> &seen, int depth)
    {
        if (const Ref *r = node.ref()) {
            if (seen.contains(r->num))
                return {};
            seen.insert(r->num);
        }
        const Object o = m_doc.resolve(node);
        const Dict *d = o.dict();
        if (!d || depth > m_limits.maxDepth)
            return {};
        if (const Object found = inNames(m_doc.resolve(get(d, "Names")).array(), name); !found.isNull())
            return found;
        const Object kidsObject = m_doc.resolve(get(d, "Kids"));
        if (const Array *kids = kidsObject.array()) {
            for (const Object &kid : *kids) {
                const Object found = inTree(kid, name, seen, depth + 1);
                if (!found.isNull())
                    return found;
            }
        }
        return {};
    }

    /// The value of `name` in a name tree node's /Names [key value …] (null: not there).
    Object inNames(const Array *pairs, const QByteArray &name)
    {
        for (qsizetype i = 0; pairs && i + 1 < pairs->size(); i += 2) {
            const QByteArray *key = pairs->at(i).string();
            if (key && *key == name)
                return m_doc.resolve(pairs->at(i + 1));
        }
        return {};
    }

    /// The page and top of the explicit destination `dest` into `e`.
    void place(Entry &e, const Object &dest)
    {
        const Array *a = dest.array();
        const PageInfo *page = a && !a->isEmpty() ? pageOf(a->first()) : nullptr;
        if (!page)
            return;
        e.page = page->index;
        const std::optional<double> top = topOf(*a);
        if (top && page->height > 0)
            e.top = std::clamp(1.0 - *top / page->height, 0.0, 1.0);
    }

    /// The page a destination names: a page object, or its 0-based number.
    const PageInfo *pageOf(const Object &target) const
    {
        if (const Ref *r = target.ref()) {
            const auto it = m_pages.constFind(r->num);
            return it == m_pages.constEnd() ? nullptr : &*it;
        }
        const auto n = target.number();
        if (!n || *n < 0 || *n >= m_order.size())
            return nullptr;
        return &*m_pages.constFind(m_order.at(int(*n)));
    }

    /// The top (in points from the bottom) an explicit destination asks for: /XYZ left top zoom,
    /// /FitH top, /FitBH top, /FitR left bottom right top; nullopt for the others or none.
    static std::optional<double> topOf(const Array &a)
    {
        static const QHash<QByteArray, int> where{{"XYZ", 3}, {"FitH", 2}, {"FitBH", 2}, {"FitR", 5}};
        const QByteArray *kind = a.size() > 1 ? a.at(1).name() : nullptr;
        const int at = kind ? where.value(*kind, -1) : -1;
        return at > 0 && at < a.size() ? a.at(at).number() : std::nullopt;
    }

    Document m_doc;
    Limits m_limits;
    Object m_catalog;
    QHash<int, PageInfo> m_pages;
    QList<int> m_order;
    QSet<int> m_seenPages;
    QSet<int> m_seen;
    QList<Entry> m_out;
};

// ---- annotations: written as an incremental update, read back ------------------------------------

/// A number as PDF writes it: no exponent, at most four decimals, no trailing zeros.
QByteArray numberText(double v)
{
    QByteArray t = QByteArray::number(std::isfinite(v) ? v : 0.0, 'f', 4);
    while (t.contains('.') && (t.endsWith('0') || t.endsWith('.')))
        t.chop(1);
    return t == "-0" ? QByteArray("0") : t;
}

/// A name with every byte outside the regular characters as #xx.
QByteArray nameText(const QByteArray &name)
{
    QByteArray out = "/";
    for (const char c : name) {
        const auto b = quint8(c);
        if (b < 0x21 || b > 0x7e || c == '#' || isDelimiter(c))
            out += '#' + QByteArray::number(b, 16).rightJustified(2, '0');
        else
            out += c;
    }
    return out;
}

QByteArray serialized(const Object &o, int depth = 0);

/// An array or a dictionary written as PDF syntax ("" when `o` is neither).
QByteArray serializedContainer(const Object &o, int depth)
{
    if (const Array *a = o.array()) {
        QByteArray out = "[";
        for (const Object &item : *a)
            out += (out.size() > 1 ? " " : "") + serialized(item, depth + 1);
        return out + ']';
    }
    if (const Dict *d = o.dict()) {
        QByteArray out = "<<";
        for (auto it = d->cbegin(); it != d->cend(); ++it)
            out += nameText(it.key()) + ' ' + serialized(*it, depth + 1) + ' ';
        return out + ">>";
    }
    return {};
}

/// `o` written as PDF syntax (strings in hex: no escaping to get wrong); nesting bounded.
QByteArray serialized(const Object &o, int depth)
{
    if (depth > MaxNesting)
        return "null";
    if (const auto *b = std::get_if<bool>(&o.value))
        return *b ? "true" : "false";
    if (const auto n = o.number())
        return numberText(*n);
    if (const QByteArray *str = o.string())
        return '<' + str->toHex() + '>';
    if (const QByteArray *name = o.name())
        return nameText(*name);
    if (const Ref *r = o.ref())
        return QByteArray::number(r->num) + ' ' + QByteArray::number(r->gen) + " R";
    const QByteArray container = serializedContainer(o, depth);
    return container.isEmpty() ? QByteArray("null") : container;
}

Object number(double v)
{
    return Object{v};
}
Object nameObject(const char *name)
{
    return Object{Name{QByteArray(name)}};
}
/// A text string: UTF-16BE with its byte order mark.
Object textObject(const QString &text)
{
    QByteArray bytes("\xFE\xFF", 2);
    for (const QChar c : text) {
        bytes += char(c.unicode() >> 8);
        bytes += char(c.unicode() & 0xff);
    }
    return Object{String{bytes}};
}
Object arrayObject(Array items)
{
    return Object{std::make_shared<Array>(std::move(items))};
}

/// A page: its reference, its dictionary and its /MediaBox (inherited).
struct PageRef {
    Ref ref;
    Object dict;
    QRectF box; ///< in PDF units, y up
};

/// The pages of `doc` in order (bounded as the outline's reader is).
class PageList {
public:
    PageList(Document &doc, const Limits &limits) : m_doc(doc), m_limits(limits) { }

    QList<PageRef> read(const Object &root)
    {
        add(get(root.dict(), "Pages"), QRectF(0, 0, 612, 792));
        return m_out;
    }

private:
    void add(const Object &node, QRectF box)
    {
        const Ref *r = node.ref();
        if (!r || m_seen.contains(r->num) || m_out.size() >= m_limits.maxPages)
            return;
        m_seen.insert(r->num);
        const Object o = m_doc.resolve(node);
        if (!o.dict())
            return;
        box = mediaBox(o, box);
        const Object kids = m_doc.resolve(get(o.dict(), "Kids"));
        if (const Array *list = kids.array()) {
            for (const Object &kid : *list)
                add(kid, box);
        } else {
            m_out.append({*r, o, box});
        }
    }

    /// The /MediaBox of node `o`, else `inherited`.
    QRectF mediaBox(const Object &o, const QRectF &inherited)
    {
        const Object media = m_doc.resolve(get(o.dict(), "MediaBox"));
        const Array *b = media.array();
        if (!b || b->size() != 4)
            return inherited;
        const double x0 = b->at(0).number().value_or(0), y0 = b->at(1).number().value_or(0);
        const double x1 = b->at(2).number().value_or(0), y1 = b->at(3).number().value_or(0);
        if (x1 == x0 || y1 == y0)
            return inherited;
        return QRectF(QPointF(std::min(x0, x1), std::min(y0, y1)), QPointF(std::max(x0, x1), std::max(y0, y1)));
    }

    Document &m_doc;
    const Limits &m_limits;
    QSet<int> m_seen;
    QList<PageRef> m_out;
};

/// A fraction of `box` from its top-left as PDF's rectangle [x0 y0 x1 y1].
std::array<double, 4> pdfRect(const QRectF &f, const QRectF &box)
{
    const double x0 = box.left() + f.left() * box.width(), x1 = box.left() + f.right() * box.width();
    const double y1 = box.bottom() - f.top() * box.height(), y0 = box.bottom() - f.bottom() * box.height();
    return {x0, y0, x1, y1};
}

/// PDF's rectangle [x0 y0 x1 y1] as a fraction of `box` from its top-left.
QRectF fractionOf(const Array &rect, const QRectF &box)
{
    if (rect.size() != 4 || box.width() <= 0 || box.height() <= 0)
        return {};
    const double x0 = rect[0].number().value_or(0), y0 = rect[1].number().value_or(0);
    const double x1 = rect[2].number().value_or(0), y1 = rect[3].number().value_or(0);
    const double left = (std::min(x0, x1) - box.left()) / box.width();
    const double top = (box.bottom() - std::max(y0, y1)) / box.height();
    return QRectF(left, top, std::abs(x1 - x0) / box.width(), std::abs(y1 - y0) / box.height());
}

Array rectArray(const std::array<double, 4> &r)
{
    return {number(r[0]), number(r[1]), number(r[2]), number(r[3])};
}

/// The dictionary of a new annotation on `page`.
Object annotationDict(const NewAnnotation &a, const PageRef &page, int serial)
{
    auto d = std::make_shared<Dict>();
    const bool note = a.kind == NewAnnotation::Kind::Note;
    (*d)["Type"] = nameObject("Annot");
    (*d)["Subtype"] = nameObject(note ? "Text" : "Highlight");
    QRectF all;
    Array quads;
    for (const QRectF &area : a.areas) {
        all = all.isNull() ? area : all.united(area);
        const auto r = pdfRect(area, page.box); // (QuadPoints: top-left, top-right, bottom-left, bottom-right)
        quads += Array{number(r[0]), number(r[3]), number(r[2]), number(r[3]), number(r[0]), number(r[1]), number(r[2]), number(r[1])};
    }
    if (note) {
        const auto r = pdfRect(QRectF(all.topLeft(), QSizeF()), page.box);
        (*d)["Rect"] = arrayObject({number(r[0]), number(r[3] - 20), number(r[0] + 20), number(r[3])});
        (*d)["Name"] = nameObject("Comment");
    } else {
        (*d)["Rect"] = arrayObject(rectArray(pdfRect(all, page.box)));
        (*d)["QuadPoints"] = arrayObject(quads);
    }
    (*d)["C"] = arrayObject({number(a.red), number(a.green), number(a.blue)});
    (*d)["F"] = number(4); // print
    (*d)["P"] = Object{page.ref};
    (*d)["NM"] = textObject(u"brulion-"_s + QString::number(serial));
    if (!a.text.isEmpty())
        (*d)["Contents"] = textObject(a.text);
    if (!a.author.isEmpty())
        (*d)["T"] = textObject(a.author);
    if (a.when.isValid())
        (*d)["M"] = Object{String{"D:" + a.when.toString(u"yyyyMMddHHmmss"_s).toLatin1()}};
    return Object{d};
}

/// The offset after "startxref" at the file's end (where its last cross-reference section is).
std::optional<qsizetype> lastXref(QByteArrayView data)
{
    const qsizetype at = data.lastIndexOf("startxref");
    if (at < 0)
        return std::nullopt;
    Parser p(data, at + 9);
    bool ok = false;
    const qsizetype offset = p.word().toLongLong(&ok);
    return ok && offset >= 0 && offset < data.size() ? std::optional<qsizetype>(offset) : std::nullopt;
}

/// The cross-reference table of `written` (object number → offset; generation 0 for new
/// objects, the page's own for changed pages), consecutive numbers in one subsection.
QByteArray xrefTable(const QMap<int, std::pair<qsizetype, int>> &written)
{
    QByteArray out = "xref\n";
    auto it = written.cbegin();
    while (it != written.cend()) {
        auto end = it;
        int count = 0;
        while (end != written.cend() && end.key() == it.key() + count) {
            ++end;
            ++count;
        }
        out += QByteArray::number(it.key()) + ' ' + QByteArray::number(count) + '\n';
        for (; it != end; ++it)
            out += QByteArray::number(it->first).rightJustified(10, '0') + ' '
                   + QByteArray::number(it->second).rightJustified(5, '0') + " n\r\n";
    }
    return out;
}

/// Writes the update: the new objects after the file, each remembered for the table.
struct Update {
    QByteArray body;
    qsizetype base = 0;
    QMap<int, std::pair<qsizetype, int>> written;

    void object(int num, int gen, const QByteArray &text)
    {
        written.insert(num, {base + body.size(), gen});
        body += QByteArray::number(num) + ' ' + QByteArray::number(gen) + " obj\n" + text + "\nendobj\n";
    }
};

/// What an update needs of the file: its pages, its trailer's /Size and /Root, its last section.
struct Target {
    QList<PageRef> pages;
    int size = 0;
    qsizetype prev = 0;
};

/// The file's target, or the reason it cannot be annotated ("encrypted", "unreadable").
std::variant<Target, QString> targetOf(QByteArrayView pdf, Document &doc, const Limits &limits)
{
    if (pdf.indexOf("%PDF") < 0)
        return u"not-pdf"_s;
    const Dict *trailer = doc.trailer();
    if (trailer && !get(trailer, "Encrypt").isNull())
        return u"encrypted"_s;
    const Object root = doc.resolve(get(trailer, "Root"));
    Target t;
    t.pages = root.dict() ? PageList(doc, limits).read(root) : QList<PageRef>();
    const auto size = get(trailer, "Size").number();
    const auto prev = lastXref(pdf);
    if (t.pages.isEmpty() || !size || !prev || !get(trailer, "Root").ref())
        return u"unreadable"_s;
    t.size = int(*size);
    t.prev = *prev;
    return t;
}

/// The update's trailer: the new /Size, the file's /Root, /Info and /ID, /Prev its last section.
QByteArray trailerOf(const Dict *trailer, int size, qsizetype prev)
{
    auto d = std::make_shared<Dict>();
    (*d)["Size"] = number(size);
    (*d)["Prev"] = number(double(prev));
    for (const char *key : {"Root", "Info", "ID"}) {
        if (const Object &v = get(trailer, key); !v.isNull())
            (*d)[key] = v;
    }
    return serialized(Object{d});
}

/// `pdf` with `update` appended: its objects, their cross-reference table and the trailer.
QByteArray finished(QByteArrayView pdf, const Update &update, const Dict *trailer, int size, qsizetype prev)
{
    const qsizetype xrefAt = update.base + update.body.size();
    QByteArray out = pdf.toByteArray();
    if (!pdf.endsWith('\n'))
        out += '\n';
    return out + update.body + xrefTable(update.written) + "trailer\n" + trailerOf(trailer, size, prev)
           + "\nstartxref\n" + QByteArray::number(xrefAt) + "\n%%EOF\n";
}

/// `page` written again with its /Annots as `edit` leaves them (false from `edit`: not written).
template<typename Edit>
bool rewritePage(Update &update, Document &doc, const PageRef &page, Edit edit)
{
    Dict changed = *page.dict.dict();
    const Object own = doc.resolve(get(&changed, "Annots"));
    Array list = own.array() ? *own.array() : Array();
    if (!edit(list))
        return false;
    changed["Annots"] = arrayObject(list);
    update.object(page.ref.num, page.ref.gen, serialized(Object{std::make_shared<Dict>(changed)}));
    return true;
}

/// Each changed page written again with the references `added` (by page index) after its own.
void writePages(Update &update, Document &doc, const QList<PageRef> &pages, const QMap<int, Array> &added)
{
    for (auto it = added.cbegin(); it != added.cend(); ++it)
        rewritePage(update, doc, pages.at(it.key()), [&it](Array &list) {
            list += *it;
            return true;
        });
}

} // namespace

std::optional<QByteArray> addAnnotations(QByteArrayView pdf, const QList<NewAnnotation> &annotations, QString *error,
                                   const Limits &limits)
{
    if (annotations.isEmpty())
        return pdf.toByteArray();
    const auto fail = [error](const QString &why) {
        if (error)
            *error = why;
        return std::optional<QByteArray>();
    };
    Document doc(pdf, limits);
    const auto found = targetOf(pdf, doc, limits);
    if (const QString *why = std::get_if<QString>(&found))
        return fail(*why);
    const Target &t = std::get<Target>(found);
    if (std::ranges::any_of(annotations, [&t](const NewAnnotation &a) { return a.page < 1 || a.page > t.pages.size(); }))
        return fail(u"page"_s);
    Update update;
    update.base = pdf.size() + (pdf.endsWith('\n') ? 0 : 1);
    int next = t.size;
    QMap<int, Array> added; // page index → the references of its new annotations
    for (const NewAnnotation &a : annotations) {
        const int num = next++;
        update.object(num, 0, serialized(annotationDict(a, t.pages.at(a.page - 1), num)));
        added[a.page - 1].append(Object{Ref{num, 0}});
    }
    writePages(update, doc, t.pages, added);
    return finished(pdf, update, doc.trailer(), next, t.prev);
}

namespace {

/// A text string's text ("" when `o` is none).
QString textOf(const Object &o)
{
    return o.string() ? textString(*o.string()) : QString();
}

/// The annotation `item` of `page` (nullopt: no dictionary with a /Subtype).
std::optional<Annotation> annotationOf(Document &doc, const Object &item, const PageRef &page)
{
    const Object a = doc.resolve(item);
    const QByteArray *subtype = get(a.dict(), "Subtype").name();
    if (!subtype)
        return std::nullopt;
    const Object rect = doc.resolve(get(a.dict(), "Rect"));
    return Annotation{0, 0, QString::fromLatin1(*subtype), rect.array() ? fractionOf(*rect.array(), page.box) : QRectF(),
                      textOf(doc.resolve(get(a.dict(), "Contents"))), textOf(doc.resolve(get(a.dict(), "T")))};
}

/// `annotation` (a dictionary) with its /Contents `text` ("" none).
Object withText(const Object &annotation, const QString &text)
{
    Dict d = *annotation.dict();
    if (text.isEmpty())
        d.remove("Contents");
    else
        d["Contents"] = textObject(text);
    return Object{std::make_shared<Dict>(d)};
}

/// One page's changes applied to its /Annots `list`: texts set (an object of its own written again
/// into `update`, one written in the list changed there), removals from the last index down.
/// False when one names no annotation.
bool applyChanges(Update &update, Document &doc, Array &list, QList<AnnotationChange> changes)
{
    std::ranges::sort(changes, std::greater<>(), &AnnotationChange::index);
    for (const AnnotationChange &c : std::as_const(changes)) {
        if (c.index < 0 || c.index >= list.size() || !doc.resolve(list.at(c.index)).dict())
            return false;
        if (c.kind == AnnotationChange::Kind::Remove) {
            list.removeAt(c.index);
        } else if (const Ref *r = list.at(c.index).ref()) {
            update.object(r->num, r->gen, serialized(withText(doc.resolve(list.at(c.index)), c.text)));
        } else {
            list[c.index] = withText(list.at(c.index), c.text);
        }
    }
    return true;
}

/// Each page of `byPage` (index → its changes) written again with its /Annots changed; false when
/// a change names no annotation.
bool writeChangedPages(Update &update, Document &doc, const QList<PageRef> &pages,
                       const QMap<int, QList<AnnotationChange>> &byPage)
{
    return std::ranges::all_of(byPage.keys(), [&](int page) {
        return rewritePage(update, doc, pages.at(page),
                           [&](Array &list) { return applyChanges(update, doc, list, byPage.value(page)); });
    });
}

} // namespace

std::optional<QByteArray> changeAnnotations(QByteArrayView pdf, const QList<AnnotationChange> &changes, QString *error,
                                 const Limits &limits)
{
    if (changes.isEmpty())
        return pdf.toByteArray();
    const auto fail = [error](const QString &why) {
        if (error)
            *error = why;
        return std::optional<QByteArray>();
    };
    Document doc(pdf, limits);
    const auto found = targetOf(pdf, doc, limits);
    if (const QString *why = std::get_if<QString>(&found))
        return fail(*why);
    const Target &t = std::get<Target>(found);
    QMap<int, QList<AnnotationChange>> byPage;
    for (const AnnotationChange &c : changes) {
        if (c.page < 1 || c.page > t.pages.size())
            return fail(u"page"_s);
        byPage[c.page - 1].append(c);
    }
    Update update;
    update.base = pdf.size() + (pdf.endsWith('\n') ? 0 : 1);
    if (!writeChangedPages(update, doc, t.pages, byPage))
        return fail(u"annotation"_s);
    return finished(pdf, update, doc.trailer(), t.size, t.prev);
}

namespace {

QList<Annotation> annotationsOf(QByteArrayView pdf, const Limits &limits)
{
    Document doc(pdf, limits);
    const Dict *trailer = doc.trailer();
    if (!trailer || !get(trailer, "Encrypt").isNull())
        return {};
    const Object root = doc.resolve(get(trailer, "Root"));
    if (!root.dict())
        return {};
    QList<Annotation> out;
    const QList<PageRef> pages = PageList(doc, limits).read(root);
    for (qsizetype i = 0; i < pages.size() && out.size() < limits.maxItems; ++i) {
        const Object annots = doc.resolve(get(pages.at(i).dict.dict(), "Annots"));
        const Array list = annots.array() ? *annots.array() : Array();
        for (qsizetype k = 0; k < list.size(); ++k) {
            if (std::optional<Annotation> a = annotationOf(doc, list.at(k), pages.at(i))) {
                a->page = int(i) + 1;
                a->index = int(k);
                out.append(*a);
            }
        }
    }
    return out;
}

} // namespace

QList<Entry> readOutline(QByteArrayView pdf, const Limits &limits)
{
    if (!pdf.startsWith("%PDF") && pdf.indexOf("%PDF") < 0)
        return {};
    Reader reader(pdf, limits);
    return reader.run();
}

namespace {

// ---- a scan's text layer -----------------------------------------------------------------------

/// The text layer's font: Helvetica in WinAnsiEncoding, codes 128–143 the Polish letters it lacks.
constexpr char16_t PolishLetters[] = u"ąĄćĆęĘłŁńŃśŚźŹżŻ";
constexpr const char *PolishGlyphs[] = {"aogonek", "Aogonek", "cacute", "Cacute", "eogonek", "Eogonek",
                                        "lslash",  "Lslash",  "nacute", "Nacute", "sacute",  "Sacute",
                                        "zacute",  "Zacute",  "zdotaccent", "Zdotaccent"};

Object fontObject()
{
    Array differences{number(128)};
    for (const char *glyph : PolishGlyphs)
        differences.append(nameObject(glyph));
    auto encoding = std::make_shared<Dict>();
    (*encoding)["Type"] = nameObject("Encoding");
    (*encoding)["BaseEncoding"] = nameObject("WinAnsiEncoding");
    (*encoding)["Differences"] = arrayObject(differences);
    auto font = std::make_shared<Dict>();
    (*font)["Type"] = nameObject("Font");
    (*font)["Subtype"] = nameObject("Type1");
    (*font)["BaseFont"] = nameObject("Helvetica");
    (*font)["Encoding"] = Object{encoding};
    return Object{font};
}

/// `text` in the font's encoding as a PDF literal string: ASCII and Latin-1 as they are, the
/// Polish letters 128–143, anything else "?"; bytes from 128 and ( ) \ escaped.
/// The font's code of `c`: ASCII and Latin-1 as they are, a Polish letter 128–143, else "?".
int fontCode(QChar c)
{
    const std::size_t polish = std::u16string_view(PolishLetters).find(c.unicode());
    if (polish != std::u16string_view::npos)
        return 128 + int(polish);
    const char16_t u = c.unicode();
    return (u >= 0x20 && u < 0x7f) || (u >= 0xa0 && u <= 0xff) ? int(u) : '?';
}

QByteArray encodedString(const QString &text)
{
    QByteArray out = "(";
    for (const QChar c : text) {
        const int code = fontCode(c);
        if (code == '(' || code == ')' || code == '\\')
            out += '\\' + QByteArray(1, char(code));
        else if (code >= 128)
            out += '\\' + QByteArray::number(code, 8);
        else
            out += char(code);
    }
    return out + ')';
}

/// A stream object's text: its dictionary with /Length, then its data.
QByteArray streamText(const QByteArray &data)
{
    return "<< /Length " + QByteArray::number(data.size()) + " >>\nstream\n" + data + "\nendstream";
}

/// The invisible words of a page over its `box` (rendering mode 3, each stretched to its width by
/// Tz with Helvetica's average advance taken as half the size).
QByteArray layerContent(const QList<LayerWord> &words, const QRectF &box)
{
    QByteArray out = "Q\nBT\n3 Tr\n";
    for (const LayerWord &w : words) {
        if (w.text.isEmpty() || w.area.width() <= 0 || w.area.height() <= 0)
            continue;
        const auto r = pdfRect(w.area, box);
        const double size = std::max(1.0, r[3] - r[1]);
        const double natural = 0.5 * size * double(w.text.size());
        out += "/BrulionOcr " + numberText(size) + " Tf " + numberText(100 * (r[2] - r[0]) / natural) + " Tz 1 0 0 1 "
               + numberText(r[0]) + ' ' + numberText(r[1] + 0.2 * size) + " Tm " + encodedString(w.text) + " Tj\n";
    }
    return out + "ET\n";
}

/// The page's resources (its own, else the nearest parent's; a reference resolved), as a dictionary.
Dict resourcesOf(Document &doc, const Object &page)
{
    Object node = page;
    for (int depth = 0; depth < 32 && node.dict(); ++depth) {
        const Object resources = doc.resolve(get(node.dict(), "Resources"));
        if (resources.dict())
            return *resources.dict();
        node = doc.resolve(get(node.dict(), "Parent"));
    }
    return {};
}

/// `resources` with the layer's font named /BrulionOcr in its /Font.
Object withLayerFont(Document &doc, Dict resources, const Ref &font)
{
    const Object fonts = doc.resolve(get(&resources, "Font"));
    Dict f = fonts.dict() ? *fonts.dict() : Dict();
    f["BrulionOcr"] = Object{font};
    resources["Font"] = Object{std::make_shared<Dict>(f)};
    return Object{std::make_shared<Dict>(resources)};
}

/// The page's content as an array with `before` first and `after` last.
Object contentsAround(Document &doc, const Dict &page, const Ref &before, const Ref &after)
{
    Array contents{Object{before}};
    const Object &own = get(&page, "Contents");
    if (const Object resolved = doc.resolve(own); resolved.array())
        contents += *resolved.array();
    else if (!own.isNull())
        contents.append(own);
    contents.append(Object{after});
    return arrayObject(contents);
}

} // namespace

std::optional<QByteArray> addTextLayer(QByteArrayView pdf, const QList<PageText> &pages, QString *error,
                                       const Limits &limits)
{
    const auto fail = [error](const QString &why) {
        if (error)
            *error = why;
        return std::optional<QByteArray>();
    };
    if (pages.isEmpty())
        return pdf.toByteArray();
    Document doc(pdf, limits);
    const auto found = targetOf(pdf, doc, limits);
    if (const QString *why = std::get_if<QString>(&found))
        return fail(*why);
    const Target &t = std::get<Target>(found);
    if (std::ranges::any_of(pages, [&t](const PageText &p) { return p.page < 1 || p.page > t.pages.size(); }))
        return fail(u"page"_s);
    Update update;
    update.base = pdf.size() + (pdf.endsWith('\n') ? 0 : 1);
    int next = t.size;
    const Ref font{next++, 0};
    update.object(font.num, 0, serialized(fontObject()));
    const Ref open{next++, 0};
    update.object(open.num, 0, streamText("q"));
    for (const PageText &text : pages) {
        const PageRef &page = t.pages.at(text.page - 1);
        const Ref words{next++, 0};
        update.object(words.num, 0, streamText(layerContent(text.words, page.box)));
        Dict changed = *page.dict.dict();
        changed["Resources"] = withLayerFont(doc, resourcesOf(doc, page.dict), font);
        changed["Contents"] = contentsAround(doc, changed, open, words);
        update.object(page.ref.num, page.ref.gen, serialized(Object{std::make_shared<Dict>(changed)}));
    }
    return finished(pdf, update, doc.trailer(), next, t.prev);
}

QList<Annotation> readAnnotations(QByteArrayView pdf, const Limits &limits)
{
    return pdf.indexOf("%PDF") < 0 ? QList<Annotation>() : annotationsOf(pdf, limits);
}

} // namespace brulion::pdfoutline
