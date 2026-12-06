// Differential test of syntax (docs/RUST.md R6): the C++ implementation as it was before the module
// moved (OldCpp below, a frozen copy: it stays the oracle) against the Rust one (brulion-syntax over
// the bridge, spans converted from UTF-8 byte offsets to UTF-16 positions as the facade does) and
// against syntax/luau.h — the facade — on tst_syntax_luau's kinds of code and generated Luau: lines
// of keywords, names, numbers, strings, long brackets of every level, backtick strings with
// interpolations, comments, Polish text, emoji and lone surrogates, lexed one after another with the
// state carried, and whole texts with \n, \r\n and \r.
#include "bridge/qstring.h"
#include "bridge/text.h"
#include "brulion-bridge/syntax.rs.h"
#include "differential.h"
#include "syntax/luau.h"

#include <QRandomGenerator>
#include <QSet>
#include <QTest>

#include <algorithm>

using namespace Qt::StringLiterals;
using namespace brulion;

namespace OldCpp {

using brulion::syntax::LuauSpan;
using brulion::syntax::LuauState;
using brulion::syntax::LuauToken;

namespace {

constexpr int kMaxInterpolation = 32; // braces of `{…}` inside `…{…}…` strings, nested

bool isIdentStart(QChar c)
{
    return (c >= u'a' && c <= u'z') || (c >= u'A' && c <= u'Z') || c == u'_';
}
bool isIdentPart(QChar c)
{
    return isIdentStart(c) || (c >= u'0' && c <= u'9');
}
bool isDigit(QChar c)
{
    return c >= u'0' && c <= u'9';
}
bool isHexDigit(QChar c)
{
    return isDigit(c) || (c >= u'a' && c <= u'f') || (c >= u'A' && c <= u'F');
}

const QSet<QString> &keywords()
{
    static const QSet<QString> set{u"and"_s,   u"break"_s, u"do"_s,       u"else"_s,    u"elseif"_s,
                                   u"end"_s,   u"for"_s,   u"function"_s, u"if"_s,      u"in"_s,
                                   u"local"_s, u"not"_s,   u"or"_s,       u"repeat"_s,  u"return"_s,
                                   u"then"_s,  u"until"_s, u"while"_s,    u"continue"_s};
    return set;
}

const QSet<QString> &builtins()
{
    // Luau's globals in Brulion's sandbox (docs/EXTENSIONS.md "Luau in Brulion"), and `brulion`.
    static const QSet<QString> set{
            u"brulion"_s, u"b"_s,      u"string"_s, u"table"_s,        u"math"_s,         u"utf8"_s,
            u"bit32"_s,   u"buffer"_s, u"vector"_s, u"coroutine"_s,    u"os"_s,           u"debug"_s,
            u"print"_s,   u"assert"_s, u"error"_s,  u"getmetatable"_s, u"setmetatable"_s, u"ipairs"_s,
            u"pairs"_s,   u"next"_s,   u"pcall"_s,  u"xpcall"_s,       u"rawequal"_s,     u"rawget"_s,
            u"rawset"_s,  u"rawlen"_s, u"select"_s, u"tonumber"_s,     u"tostring"_s,     u"type"_s,
            u"typeof"_s,  u"unpack"_s, u"gcinfo"_s, u"newproxy"_s,     u"self"_s};
    return set;
}

/// The length of a long bracket's opening `[==[` at `at` (its `=` count in *level), 0 when none.
int longBracketOpen(QStringView s, qsizetype at, int *level)
{
    if (at >= s.size() || s[at] != u'[')
        return 0;
    qsizetype i = at + 1;
    while (i < s.size() && s[i] == u'=')
        ++i;
    if (i >= s.size() || s[i] != u'[')
        return 0;
    *level = int(std::min<qsizetype>(i - at - 1, 255));
    return int(i - at + 1);
}

/// The end (after its last `]`) of the long bracket of `level` closing at or after `from`; -1 when
/// it does not close on this line.
qsizetype longBracketClose(QStringView s, qsizetype from, int level)
{
    for (qsizetype i = s.indexOf(u']', from); i >= 0; i = s.indexOf(u']', i + 1)) {
        qsizetype j = i + 1;
        int n = 0;
        while (j < s.size() && s[j] == u'=' && n < level) {
            ++j;
            ++n;
        }
        if (n == level && j < s.size() && s[j] == u']')
            return j + 1;
    }
    return -1;
}

class Lexer {
public:
    Lexer(QStringView line, LuauState *state) : m_s(line), m_state(state) { }

    QList<LuauSpan> run()
    {
        qsizetype pos = 0;
        const LuauState start = *m_state;
        *m_state = LuauState{};
        switch (start.kind) {
        case LuauState::LongString:
        case LuauState::LongComment: {
            const qsizetype end = longBracketClose(m_s, 0, start.level);
            const LuauToken kind = start.kind == LuauState::LongString ? LuauToken::String : LuauToken::Comment;
            if (end < 0) {
                add(0, m_s.size(), kind);
                *m_state = start;
                return m_spans;
            }
            add(0, end, kind);
            pos = end;
            break;
        }
        case LuauState::Backtick: pos = backtick(0, 0, true); break;
        case LuauState::Code: break;
        }
        code(pos, 0, false);
        return m_spans;
    }

private:
    void add(qsizetype from, qsizetype to, LuauToken kind)
    {
        if (to <= from)
            return;
        // Adjacent spans of one kind are one (a string around an escaped brace).
        if (!m_spans.isEmpty() && m_spans.last().kind == kind && m_spans.last().from + m_spans.last().length == from) {
            m_spans.last().length += int(to - from);
            return;
        }
        m_spans.append({int(from), int(to - from), kind});
    }

    QChar at(qsizetype i) const { return i < m_s.size() ? m_s[i] : QChar(); }

    /// The previous non-blank character before `i` ("" at the start).
    QChar before(qsizetype i) const
    {
        while (i > 0 && (m_s[i - 1] == u' ' || m_s[i - 1] == u'\t'))
            --i;
        return i > 0 ? m_s[i - 1] : QChar();
    }

    /// The name at `i` is a field: after a `.` (not the `..` of a concatenation) or a `:`.
    bool isField(qsizetype i) const
    {
        while (i > 0 && (m_s[i - 1] == u' ' || m_s[i - 1] == u'\t'))
            --i;
        if (i == 0)
            return false;
        if (m_s[i - 1] == u':')
            return true;
        return m_s[i - 1] == u'.' && (i < 2 || m_s[i - 2] != u'.');
    }

    /// A quoted string from its quote at `pos`: its end (after the closing quote, else the line's).
    qsizetype quoted(qsizetype pos)
    {
        const QChar quote = m_s[pos];
        qsizetype i = pos + 1;
        while (i < m_s.size()) {
            if (m_s[i] == u'\\') {
                i += 2;
                continue;
            }
            if (m_s[i] == quote) {
                ++i;
                break;
            }
            ++i;
        }
        i = std::min(i, m_s.size());
        add(pos, i, LuauToken::String);
        return i;
    }

    /// A backtick string from `pos` (its opening backtick, or the line's start when `continued`):
    /// its end. `{…}` inside is code again (`depth` interpolations deep).
    qsizetype backtick(qsizetype pos, int depth, bool continued)
    {
        qsizetype i = continued ? pos : pos + 1;
        qsizetype runStart = pos;
        while (i < m_s.size()) {
            const QChar c = m_s[i];
            if (c == u'\\') {
                if (i + 1 >= m_s.size()) { // a line break in the string: it goes on
                    add(runStart, m_s.size(), LuauToken::String);
                    if (depth == 0)
                        *m_state = LuauState{LuauState::Backtick, 0};
                    return m_s.size();
                }
                i += 2;
                continue;
            }
            if (c == u'`') {
                add(runStart, i + 1, LuauToken::String);
                return i + 1;
            }
            if (c == u'{' && depth < kMaxInterpolation) {
                add(runStart, i, LuauToken::String);
                add(i, i + 1, LuauToken::Interpolation);
                const qsizetype close = code(i + 1, depth + 1, true);
                if (close >= m_s.size())
                    return m_s.size(); // the line ended inside the interpolation
                add(close, close + 1, LuauToken::Interpolation);
                i = close + 1;
                runStart = i;
                continue;
            }
            ++i;
        }
        add(runStart, m_s.size(), LuauToken::String);
        return m_s.size();
    }

    /// A number from `pos`: its end.
    qsizetype number(qsizetype pos)
    {
        qsizetype i = pos;
        if (m_s[i] == u'0' && (at(i + 1) == u'x' || at(i + 1) == u'X')) {
            i += 2;
            while (i < m_s.size() && (isHexDigit(m_s[i]) || m_s[i] == u'_'))
                ++i;
        } else if (m_s[i] == u'0' && (at(i + 1) == u'b' || at(i + 1) == u'B')) {
            i += 2;
            while (i < m_s.size() && (m_s[i] == u'0' || m_s[i] == u'1' || m_s[i] == u'_'))
                ++i;
        } else {
            while (i < m_s.size() && (isDigit(m_s[i]) || m_s[i] == u'_'))
                ++i;
            if (at(i) == u'.' && at(i + 1) != u'.') {
                ++i;
                while (i < m_s.size() && (isDigit(m_s[i]) || m_s[i] == u'_'))
                    ++i;
            }
            if ((at(i) == u'e' || at(i) == u'E')
                && (isDigit(at(i + 1)) || ((at(i + 1) == u'+' || at(i + 1) == u'-') && isDigit(at(i + 2))))) {
                i += 2;
                while (i < m_s.size() && isDigit(m_s[i]))
                    ++i;
            }
        }
        add(pos, i, LuauToken::Number);
        return i;
    }

    /// Code from `pos`; inside an interpolation (`closing`) it stops at the `}` that closes it and
    /// returns its position, else at the line's end.
    qsizetype code(qsizetype pos, int depth, bool closing)
    {
        int braces = 0;
        bool afterFunction = false; // the name a `function` statement defines comes next
        bool afterB = false;        // a field of `brulion` comes next (after its `.`)
        qsizetype i = pos;
        while (i < m_s.size()) {
            const QChar c = m_s[i];
            if (c == u' ' || c == u'\t') {
                ++i;
                continue;
            }
            if (c == u'-' && at(i + 1) == u'-') {
                int level = 0;
                if (const int open = longBracketOpen(m_s, i + 2, &level)) {
                    const qsizetype end = longBracketClose(m_s, i + 2 + open, level);
                    if (end < 0) {
                        add(i, m_s.size(), LuauToken::Comment);
                        if (depth == 0)
                            *m_state = LuauState{LuauState::LongComment, level};
                        return m_s.size();
                    }
                    add(i, end, LuauToken::Comment);
                    i = end;
                    continue;
                }
                add(i, m_s.size(), LuauToken::Comment);
                return m_s.size();
            }
            if (c == u'[') {
                int level = 0;
                if (const int open = longBracketOpen(m_s, i, &level)) {
                    const qsizetype end = longBracketClose(m_s, i + open, level);
                    if (end < 0) {
                        add(i, m_s.size(), LuauToken::String);
                        if (depth == 0)
                            *m_state = LuauState{LuauState::LongString, level};
                        return m_s.size();
                    }
                    add(i, end, LuauToken::String);
                    i = end;
                    continue;
                }
                ++i;
                afterFunction = afterB = false;
                continue;
            }
            if (c == u'"' || c == u'\'') {
                i = quoted(i);
                afterFunction = afterB = false;
                continue;
            }
            if (c == u'`') {
                i = backtick(i, depth, false);
                afterFunction = afterB = false;
                continue;
            }
            if (isDigit(c) || (c == u'.' && isDigit(at(i + 1)) && before(i) != u'.')) {
                i = number(i);
                afterFunction = afterB = false;
                continue;
            }
            if (isIdentStart(c)) {
                qsizetype j = i + 1;
                while (j < m_s.size() && isIdentPart(m_s[j]))
                    ++j;
                const QString word = m_s.sliced(i, j - i).toString();
                const bool field = isField(i);
                if (afterFunction) {
                    // The name and its fields: `function M.walk`, `function obj:method`.
                    qsizetype end = j;
                    while ((at(end) == u'.' || at(end) == u':') && isIdentStart(at(end + 1))) {
                        end += 1;
                        while (end < m_s.size() && isIdentPart(m_s[end]))
                            ++end;
                    }
                    add(i, end, LuauToken::Function);
                    i = end;
                    afterFunction = afterB = false;
                    continue;
                }
                if (field) {
                    if (afterB)
                        add(i, j, LuauToken::Api);
                } else if (keywords().contains(word)) {
                    add(i, j, LuauToken::Keyword);
                    afterFunction = word == u"function";
                    afterB = false;
                    i = j;
                    continue;
                } else if (word == u"nil" || word == u"true" || word == u"false") {
                    add(i, j, LuauToken::Constant);
                } else if (builtins().contains(word)) {
                    add(i, j, LuauToken::Builtin);
                }
                // `brulion.ui.text`: every field of the chain after `brulion` is the API's.
                afterB = ((word == u"brulion" || word == u"b") && !field) || (field && afterB);
                afterFunction = false;
                i = j;
                continue;
            }
            if (c == u'.' || c == u':') {
                // brulion.command: the dot keeps `afterB`; `..` (concatenation) ends it.
                if (at(i + 1) == u'.') {
                    afterB = false;
                    i += 2;
                    continue;
                }
                ++i;
                continue;
            }
            if (closing) {
                if (c == u'{') {
                    ++braces;
                } else if (c == u'}') {
                    if (braces == 0)
                        return i;
                    --braces;
                }
            }
            afterFunction = false;
            afterB = false;
            ++i;
        }
        return m_s.size();
    }

    QStringView m_s;
    LuauState *m_state;
    QList<LuauSpan> m_spans;
};

} // namespace

QList<LuauSpan> lexLuauLine(QStringView line, LuauState *state)
{
    LuauState scratch;
    return Lexer(line, state ? state : &scratch).run();
}

QList<LuauSpan> lexLuau(QStringView text)
{
    QList<LuauSpan> out;
    LuauState state;
    qsizetype start = 0;
    while (start <= text.size()) {
        qsizetype end = start;
        while (end < text.size() && text[end] != u'\n' && text[end] != u'\r')
            ++end;
        for (LuauSpan span : OldCpp::lexLuauLine(text.sliced(start, end - start), &state)) {
            span.from += int(start);
            out.append(span);
        }
        if (end >= text.size())
            break;
        start = end + (text[end] == u'\r' && end + 1 < text.size() && text[end + 1] == u'\n' ? 2 : 1);
    }
    return out;
}

QString luauTokenName(LuauToken kind)
{
    switch (kind) {
    case LuauToken::Keyword: return u"keyword"_s;
    case LuauToken::Constant: return u"constant"_s;
    case LuauToken::Builtin: return u"builtin"_s;
    case LuauToken::Api: return u"api"_s;
    case LuauToken::Function: return u"function"_s;
    case LuauToken::Number: return u"number"_s;
    case LuauToken::String: return u"string"_s;
    case LuauToken::Interpolation: return u"interpolation"_s;
    case LuauToken::Comment: return u"comment"_s;
    }
    return u"keyword"_s;
}

bool isLuauLanguage(QStringView language)
{
    return language.compare(u"luau", Qt::CaseInsensitive) == 0 || language.compare(u"lua", Qt::CaseInsensitive) == 0;
}

} // namespace OldCpp

namespace {

namespace rss = brulion::rs::syntax;
using brulion::syntax::LuauSpan;
using brulion::syntax::LuauState;
using brulion::syntax::LuauToken;

/// The text as the bridge carries it (a lone surrogate as U+FFFD).
QString carried(const QString &text)
{
    return QString::fromUtf8(bridge::utf8Of(text));
}

LuauToken toQt(rss::LuauToken kind)
{
    return LuauToken(int(kind));
}

rss::LuauToken toRust(LuauToken kind)
{
    return rss::LuauToken(int(kind));
}

QString describe(const QList<LuauSpan> &spans)
{
    QString out;
    for (const LuauSpan &s : spans)
        out += QStringLiteral("[%1+%2 %3]").arg(s.from).arg(s.length).arg(int(s.kind));
    return out;
}

QString describe(const LuauState &state)
{
    return QStringLiteral("(state %1 %2)").arg(int(state.kind)).arg(state.level);
}

/// Rust's spans of one line as the facade gives them: UTF-16 positions.
QList<LuauSpan> viaRustLine(const QString &line, LuauState *state)
{
    const bridge::Utf8Text text(line);
    const rss::LuauState in{rss::LuauStateKind(int(state->kind)), state->level};
    const rss::LineSpans result = rss::lex_luau_line(text.str(), in);
    state->kind = LuauState::Kind(int(result.state.kind));
    state->level = result.state.level;
    QList<LuauSpan> out;
    for (const rss::LuauSpan &s : result.spans) {
        const int from = int(text.toUtf16(s.from));
        out.append(LuauSpan{from, int(text.toUtf16(s.from + s.length)) - from, toQt(s.kind)});
    }
    return out;
}

QList<LuauSpan> viaRustText(const QString &textIn)
{
    const bridge::Utf8Text text(textIn);
    QList<LuauSpan> out;
    for (const rss::LuauSpan &s : rss::lex_luau(text.str())) {
        const int from = int(text.toUtf16(s.from));
        out.append(LuauSpan{from, int(text.toUtf16(s.from + s.length)) - from, toQt(s.kind)});
    }
    return out;
}

/// One piece of Luau, or of what is not.
const QStringList &pieces()
{
    static const QStringList list = {
            u"local"_s,
            u"function"_s,
            u"local function"_s,
            u"if"_s,
            u"then"_s,
            u"else"_s,
            u"elseif"_s,
            u"end"_s,
            u"for"_s,
            u"in"_s,
            u"while"_s,
            u"do"_s,
            u"repeat"_s,
            u"until"_s,
            u"return"_s,
            u"break"_s,
            u"continue"_s,
            u"and"_s,
            u"or"_s,
            u"not"_s,
            u"nil"_s,
            u"true"_s,
            u"false"_s,
            u"x"_s,
            u"walk"_s,
            u"M.go:run"_s,
            u"M.go"_s,
            u"brulion"_s,
            u"b"_s,
            u"brulion.command"_s,
            u"brulion.ui.text"_s,
            u"b.today"_s,
            u"t.b.command"_s,
            u"a .. brulion.today"_s,
            u"string.format"_s,
            u"math"_s,
            u"print"_s,
            u"self"_s,
            u"typeof"_s,
            u"Brulion"_s,
            u"42"_s,
            u"0x1F"_s,
            u"0b1010"_s,
            u"1_000"_s,
            u"2.5e-3"_s,
            u".5"_s,
            u"5."_s,
            u"1e"_s,
            u"0x"_s,
            u"1..2"_s,
            u"3e+"_s,
            u"0xg"_s,
            u"12abc"_s,
            u"\"tekst\""_s,
            u"\"Żółw\""_s,
            u"'single'"_s,
            u"\"escaped \\\" quote\""_s,
            u"\"unclosed"_s,
            u"'unclosed"_s,
            u"\"ends with backslash\\"_s,
            u"[["_s,
            u"]]"_s,
            u"[=["_s,
            u"]=]"_s,
            u"[==["_s,
            u"]==]"_s,
            u"[[long]]"_s,
            u"[=[long]=]"_s,
            u"[==[long]]"_s,
            u"[=x"_s,
            u"[=="_s,
            u"]="_s,
            u"--"_s,
            u"-- komentarz"_s,
            u"--[["_s,
            u"--[=["_s,
            u"--[[ long ]]"_s,
            u"--[==[ long ]==]"_s,
            u"--[ no"_s,
            u"`"_s,
            u"`tekst`"_s,
            u"`a{b.c}d`"_s,
            u"`{x}`"_s,
            u"`{`nested {y}`}`"_s,
            u"`{"_s,
            u"}"_s,
            u"{"_s,
            u"`line\\"_s,
            u"`\\`escaped`"_s,
            u"`{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{x"_s,
            u"`{`{`{x}`}`}`"_s,
            u"("_s,
            u")"_s,
            u"="_s,
            u"=="_s,
            u"~="_s,
            u"+"_s,
            u"-"_s,
            u"."_s,
            u".."_s,
            u":"_s,
            u","_s,
            u";"_s,
            u"#"_s,
            u"Zażółć"_s,
            u"gęślą jaźń"_s,
            u"😀"_s,
            u"👩‍💻"_s,
            u"é"_s,
            u"ą́"_s,
            u"\t"_s,
            u" "_s,
            u"\U0010FFFF"_s,
            QString(QChar(0)),
            QString(QChar(0xD83D)),
            QString(QChar(0xDC00)),
            u"﻿"_s,
            u"\\"_s,
            u"@"_s,
            u"$"_s,
    };
    return list;
}

QString lineOf(QRandomGenerator &random)
{
    QString line;
    const int count = random.bounded(0, 14);
    for (int i = 0; i < count; ++i) {
        line += pieces().at(random.bounded(qsizetype(pieces().size())));
        if (random.bounded(4) != 0)
            line += u' ';
    }
    return line;
}

struct Script {
    QStringList lines;
    LuauState start;
};

QList<Script> scripts(int count)
{
    QList<Script> out;
    // tst_syntax_luau's kinds of code, one line each.
    for (const QString &line : {u""_s,
                                u"local x = 1 if x then return end"_s,
                                u"x = nil or true and false"_s,
                                u"brulion.command(\"hi\", fn)"_s,
                                u"return brulion.ui.text(\"Żółw\")"_s,
                                u"t.b.command()"_s,
                                u"x = a .. brulion.today()"_s,
                                u"b.today()"_s,
                                u"local n = string.len(s) + math.floor(2.5)"_s,
                                u"local function walk(blocks, depth)"_s,
                                u"function M.go:run() end"_s,
                                u"f = function(a) return a end"_s,
                                u"x = 0x1F + 0b1010 + 1_000 + 2.5e-3 + .5"_s,
                                u"s = \"a\\\"b\" .. 'c'"_s,
                                u"s = \"unclosed"_s,
                                u"x = [[ a ]] y"_s,
                                u"x = [==[ a ]] ]==] y"_s,
                                u"-- komentarz: Zażółć gęślą jaźń 😀"_s,
                                u"--[[ a ]] x --[==[ b ]==]"_s,
                                u"s = `a{b.c}d` .. `{`{x}`}`"_s,
                                u"`a{`b{`c`}`}`"_s,
                                QString(u"x = `{"_s + QString(40, u'{') + u"`"_s)})
        out.append(Script{{line}, {}});
    out.append(Script{{u"local s = [["_s, u"w środku"_s, u"]] .. 1"_s}, {}});
    out.append(Script{{u"--[==["_s, u"komentarz ]] ]=]"_s, u"]==] x = 1"_s}, {}});
    out.append(Script{{u"s = `a\\"_s, u"b` .. x"_s}, {}});
    out.append(Script{{u"s = `a{b}\\"_s, u"{c}`"_s}, {}});
    out.append(Script{{u"x"_s}, {LuauState::LongString, 0}});
    out.append(Script{{u"x ]] y"_s}, {LuauState::LongString, 0}});
    out.append(Script{{u"x ]=] y"_s}, {LuauState::LongString, 1}});
    out.append(Script{{u"x ]] ]=] ]==] y"_s}, {LuauState::LongComment, 2}});
    out.append(Script{{u"x `y` z"_s}, {LuauState::Backtick, 0}});
    out.append(Script{{u"x ]] y"_s}, {LuauState::LongString, 255}});
    QRandomGenerator random(20261206);
    while (out.size() < count) {
        Script script;
        const int lineCount = random.bounded(1, 8);
        for (int i = 0; i < lineCount; ++i)
            script.lines.append(lineOf(random));
        if (random.bounded(4) == 0) {
            script.start.kind = LuauState::Kind(random.bounded(4));
            script.start.level = random.bounded(3) == 0 ? 255 : random.bounded(4);
        }
        out.append(script);
    }
    // Very long lines of one kind.
    out.append(Script{{u"x = [[ ]] y "_s.repeated(5000)}, {}});
    out.append(Script{{u"`{"_s.repeated(3000)}, {}});
    out.append(Script{{u"local x = `a{b.c}` .. \"s\" -- "_s + u"x = [[ ]] y "_s.repeated(3000)}, {}});
    out.append(Script{{u"Żółw 😀 \"zażółć\" -- "_s.repeated(500)}, {}});
    return out;
}

} // namespace

class TestSyntaxDifferential : public QObject {
    Q_OBJECT

private Q_SLOTS:
    void lines();
    void texts();
    void tokenNames();
    void languages();
};

void TestSyntaxDifferential::lines()
{
    const QList<Script> inputs = scripts(1200);
    const auto show = [](const Script &s) -> QString {
        return test::shown(s.lines.join(u'\n')) + u' ' + describe(s.start);
    };
    const auto run = [](const Script &script, auto lexer, bool carry) {
        QString trace;
        LuauState state = script.start;
        for (const QString &line : script.lines) {
            const QString text = carry ? carried(line) : line;
            trace += describe(lexer(text, &state)) + describe(state) + u'\n';
        }
        return trace;
    };
    const auto oracle = [&](const Script &s) {
        return run(s, [](const QString &line, LuauState *state) { return OldCpp::lexLuauLine(line, state); }, true);
    };
    QVERIFY(test::agree(
            "C++ / Rust", inputs, oracle, [&](const Script &s) { return run(s, viaRustLine, false); }, show));
    QVERIFY(test::agree(
            "C++ / lexLuauLine", inputs, oracle,
            [&](const Script &s) {
                return run(
                        s,
                        [](const QString &line, LuauState *state) { return brulion::syntax::lexLuauLine(line, state); },
                        false);
            },
            show));
    // (No state to carry out: the lexer takes a null pointer.)
    QCOMPARE(describe(brulion::syntax::lexLuauLine(u"local x = 1 -- c"_s, nullptr)),
             describe(OldCpp::lexLuauLine(u"local x = 1 -- c"_s, nullptr)));
}

void TestSyntaxDifferential::texts()
{
    QList<QString> inputs;
    QRandomGenerator random(20261207);
    for (const Script &script : scripts(300))
        for (const QString &separator : {u"\n"_s, u"\r\n"_s, u"\r"_s})
            inputs.append(script.lines.join(separator));
    inputs.append({QString(), u"\n"_s, u"\r\n"_s, u"\r"_s, u"\n\n"_s, u"\r\r\n\n"_s, u"x\n"_s, u"x\r\n"_s,
                   u"x = 1\ny = [[\nz\n]]\nw"_s, u"\n--[[\n\n]]\n\"s\"\r\n`a\\\r\nb`"_s});
    while (inputs.size() < 800) {
        QString text;
        const int count = random.bounded(1, 6);
        for (int i = 0; i < count; ++i) {
            text += lineOf(random);
            static const QStringList separators = {u"\n"_s, u"\r\n"_s, u"\r"_s, u"\n\n"_s};
            text += separators.at(random.bounded(qsizetype(separators.size())));
        }
        inputs.append(text);
    }
    const auto show = [](const QString &in) -> QString { return test::shown(in); };
    const auto oracle = [](const QString &in) { return describe(OldCpp::lexLuau(carried(in))); };
    QVERIFY(test::agree(
            "C++ / Rust", inputs, oracle, [](const QString &in) { return describe(viaRustText(in)); }, show));
    QVERIFY(test::agree(
            "C++ / lexLuau", inputs, oracle, [](const QString &in) { return describe(brulion::syntax::lexLuau(in)); },
            show));
}

void TestSyntaxDifferential::tokenNames()
{
    for (int kind = int(LuauToken::Keyword); kind <= int(LuauToken::Comment); ++kind) {
        const QString expected = OldCpp::luauTokenName(LuauToken(kind));
        QCOMPARE(brulion::syntax::luauTokenName(LuauToken(kind)), expected);
        QCOMPARE(bridge::toQString(rss::luau_token_name(toRust(LuauToken(kind)))), expected);
    }
}

void TestSyntaxDifferential::languages()
{
    QList<QString> inputs = test::differentialTexts(20261206, 60);
    inputs.append({u"luau"_s, u"lua"_s, u"LUAU"_s, u"Lua"_s, u"lUaU"_s, u"luau "_s, u" lua"_s, u"lu"_s, u"luaus"_s,
                   u"lua\n"_s, u"ʟuau"_s, u"LUAU"_s, u"ǅ"_s, u"İ"_s, u"ſ"_s, u"K"_s, u"luaŭ"_s, u"ｌｕａ"_s,
                   QString()});
    const auto show = [](const QString &in) -> QString { return test::shown(in); };
    const auto oracle = [](const QString &in) { return OldCpp::isLuauLanguage(carried(in)); };
    QVERIFY(test::agree(
            "C++ / Rust", inputs, oracle,
            [](const QString &in) {
                const bridge::Utf8 utf8(in);
                return rss::is_luau_language(utf8.str());
            },
            show));
    QVERIFY(test::agree(
            "C++ / isLuauLanguage", inputs, oracle,
            [](const QString &in) { return brulion::syntax::isLuauLanguage(in); }, show));
}

QTEST_GUILESS_MAIN(TestSyntaxDifferential)
#include "tst_syntax_differential.moc"
