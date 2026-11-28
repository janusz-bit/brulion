#include "attachments/rtftext.h"

#include "text/decode.h"

#include <QList>

#include <algorithm>
#include <string_view>

using namespace Qt::StringLiterals;

namespace brulion::attachments {

namespace {

constexpr int MaxDepth = 256;
constexpr int CheckEvery = 65'536;

bool is(QByteArrayView word, std::string_view name)
{
    return word == QByteArrayView(name.data(), qsizetype(name.size()));
}

/// Destinations whose text is no part of the document's.
bool skippedDestination(QByteArrayView word)
{
    static constexpr std::string_view skipped[] = {
            "fonttbl",      "colortbl",  "stylesheet", "info",      "pict",          "object",  "fldinst",
            "themedata",    "datastore", "listtable",  "listoverridetable", "rsidtbl", "generator", "xmlnstbl",
            "latentstyles", "mmathPr",   "filetbl",    "revtbl",    "bkmkstart",     "bkmkend", "header",
            "footer",       "headerl",   "headerr",    "headerf",   "footerl",       "footerr", "footerf",
            "nonshppict",   "shppict"};
    return std::ranges::any_of(skipped, [word](std::string_view s) { return is(word, s); });
}

/// Control words that are text: their characters.
struct WordText {
    std::string_view word;
    std::u16string_view text;
};
constexpr WordText WordTexts[] = {
        {"line", u"\n"},     {"tab", u"\t"},     {"cell", u"\t"},     {"emdash", u"—"},    {"endash", u"–"},
        {"bullet", u"•"},    {"lquote", u"‘"},   {"rquote", u"’"},    {"ldblquote", u"“"}, {"rdblquote", u"”"},
        {"emspace", u" "},   {"enspace", u" "},  {"qmspace", u" "},
};
/// Control words that end a paragraph.
constexpr std::string_view ParagraphEnds[] = {"par", "sect", "page", "row"};

/// The text of control word `word` ("" none: it is no text).
QString wordText(QByteArrayView word)
{
    for (const WordText &w : WordTexts) {
        if (is(word, w.word))
            return QString::fromUtf16(w.text.data(), qsizetype(w.text.size()));
    }
    return {};
}

/// One group's state: skipped or not, the \uc count.
struct Group {
    bool skip = false;
    int uc = 1;
};

class Reader {
public:
    Reader(QByteArrayView data, qsizetype maxChars) : m_data(data), m_max(maxChars) { }

    QStringList run(bool *truncated, const std::function<bool()> &cancelled)
    {
        m_groups.append(Group{});
        while (m_pos < m_data.size() && !m_full) {
            if (cancelled && m_pos % CheckEvery == 0 && cancelled())
                break;
            step();
        }
        endParagraph();
        if (truncated)
            *truncated = m_full;
        return m_out;
    }

private:
    void step()
    {
        const char c = m_data[m_pos];
        if (c == '{' || c == '}') {
            ++m_pos;
            group(c == '{');
        } else if (c == '\\') {
            control();
        } else {
            ++m_pos;
            m_groupStart = false;
            if (c != '\r' && c != '\n')
                byte(c);
        }
    }

    void group(bool opens)
    {
        if (opens && m_groups.size() < MaxDepth)
            m_groups.append(m_groups.last());
        else if (!opens && m_groups.size() > 1)
            m_groups.removeLast();
        m_groupStart = opens;
    }

    /// A control word or symbol at m_pos (its backslash).
    void control()
    {
        ++m_pos;
        if (m_pos >= m_data.size())
            return;
        const char c = m_data[m_pos];
        const bool first = m_groupStart;
        m_groupStart = false;
        if (!std::isalpha(quint8(c))) {
            ++m_pos;
            symbol(c, first);
            return;
        }
        const qsizetype start = m_pos;
        while (m_pos < m_data.size() && std::isalpha(quint8(m_data[m_pos])))
            ++m_pos;
        const QByteArrayView word = m_data.sliced(start, m_pos - start);
        const std::optional<int> param = parameter();
        if (m_pos < m_data.size() && m_data[m_pos] == ' ')
            ++m_pos;
        if (first && skippedDestination(word))
            m_groups.last().skip = true;
        else
            controlWord(word, param);
    }

    /// A control word's number (-?digits, at most ten of them), nullopt none.
    std::optional<int> parameter()
    {
        const qsizetype start = m_pos;
        if (m_pos >= m_data.size() || (m_data[m_pos] != '-' && !std::isdigit(quint8(m_data[m_pos]))))
            return std::nullopt;
        ++m_pos;
        while (m_pos < m_data.size() && std::isdigit(quint8(m_data[m_pos])) && m_pos - start < 11)
            ++m_pos;
        return m_data.sliced(start, m_pos - start).toByteArray().toInt();
    }

    void symbol(char c, bool first)
    {
        if (c == '*' && first)
            m_groups.last().skip = true;
        else if (c == '\'')
            hexByte();
        else
            plainSymbol(c);
    }

    /// \~ \_ \{ \} \\ and a backslash before a line break (\par); \- and others: nothing.
    void plainSymbol(char c)
    {
        if (c == '~' || c == '_')
            text(c == '~' ? u"\u00A0"_s : u"\u2011"_s);
        else if (c == '{' || c == '}' || c == '\\')
            byte(c);
        else if (c == '\n' || c == '\r')
            endParagraph();
    }

    void hexByte()
    {
        if (m_pos + 2 > m_data.size())
            return;
        bool ok = false;
        const int value = m_data.sliced(m_pos, 2).toByteArray().toInt(&ok, 16);
        m_pos += 2;
        if (ok)
            byte(char(value));
    }

    void controlWord(QByteArrayView word, std::optional<int> param)
    {
        if (const QString t = wordText(word); !t.isEmpty())
            text(t);
        else if (std::ranges::any_of(ParagraphEnds, [word](std::string_view end) { return is(word, end); }))
            endParagraph();
        else if (word == "ansicpg")
            m_codePage = param.value_or(1252);
        else if (word == "uc")
            m_groups.last().uc = std::clamp(param.value_or(1), 0, 8);
        else if (word == "u" && param)
            unicode(*param);
    }

    /// \uN, then its \ucN fallback characters skipped.
    void unicode(int value)
    {
        flushBytes();
        if (!m_groups.last().skip)
            m_paragraph += QChar(char16_t(value < 0 ? value + 65536 : value));
        skipFallback(m_groups.last().uc);
    }

    /// The `count` characters a reader without Unicode shows instead (a \'hh is one).
    void skipFallback(int count)
    {
        for (; count > 0 && m_pos < m_data.size(); --count) {
            const char c = m_data[m_pos];
            if (c == '{' || c == '}')
                return;
            const bool hex = c == '\\' && m_pos + 1 < m_data.size() && m_data[m_pos + 1] == '\'';
            m_pos += hex ? 4 : 1;
        }
    }

    void byte(char c)
    {
        if (!m_groups.last().skip)
            m_bytes += c;
    }

    void text(const QString &t)
    {
        flushBytes();
        if (!m_groups.last().skip)
            m_paragraph += t;
    }

    void flushBytes()
    {
        if (m_bytes.isEmpty())
            return;
        m_paragraph += text::decodeTextAs(m_bytes, m_codePage == 1250 ? text::TextEncoding::Windows1250
                                                                       : text::TextEncoding::Windows1252);
        m_bytes.clear();
        m_full = m_chars + m_paragraph.size() >= m_max;
    }

    void endParagraph()
    {
        flushBytes();
        const QString t = m_paragraph.trimmed();
        m_paragraph.clear();
        if (t.isEmpty() || m_chars >= m_max)
            return;
        m_out.append(t.left(m_max - m_chars));
        m_chars += m_out.last().size() + 1;
        m_full = m_chars >= m_max;
    }

    QByteArrayView m_data;
    qsizetype m_max;
    qsizetype m_pos = 0;
    QList<Group> m_groups;
    bool m_groupStart = false;
    int m_codePage = 1252;
    QByteArray m_bytes;
    QString m_paragraph;
    QStringList m_out;
    qsizetype m_chars = 0;
    bool m_full = false;
};

} // namespace

std::optional<QStringList> rtfParagraphs(QByteArrayView rtf, qsizetype maxChars, bool *truncated,
                                         const std::function<bool()> &cancelled)
{
    if (!rtf.startsWith("{\\rtf"))
        return std::nullopt;
    return Reader(rtf, maxChars).run(truncated, cancelled);
}

} // namespace brulion::attachments
