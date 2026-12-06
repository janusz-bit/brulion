// Luau syntax colours (luau.h): a facade over brulion-syntax (Rust, docs/RUST.md; the bridge is
// rust/crates/brulion-bridge/src/syntax.rs). The lexer is Rust's and counts UTF-8 bytes; the spans
// are converted to the line's UTF-16 positions here (R5), and a line of ASCII — the usual one —
// needs no conversion. tst_syntax_differential keeps a frozen copy of the C++ this replaced and
// checks both against it.
#include "syntax/luau.h"

#include "bridge/qstring.h"
#include "bridge/text.h"
#include "brulion-bridge/syntax.rs.h"

namespace brulion::syntax {

namespace {

namespace rss = rs::syntax;

/// Rust's spans as `text`'s UTF-16 spans (`utf8`: its bytes).
QList<LuauSpan> spansOf(const rust::Vec<rss::LuauSpan> &spans, const bridge::Utf8 &utf8, QStringView text)
{
    QList<LuauSpan> out;
    out.reserve(qsizetype(spans.size()));
    if (utf8.bytes().size() == text.size()) { // (all ASCII: bytes are UTF-16 units)
        for (const rss::LuauSpan &s : spans)
            out.append(LuauSpan{int(s.from), int(s.length), LuauToken(int(s.kind))});
        return out;
    }
    const rust::Box<rs::text::OffsetMap> map = rs::text::offset_map_new(utf8.str());
    for (const rss::LuauSpan &s : spans) {
        const int from = int(map->utf16(s.from));
        out.append(LuauSpan{from, int(map->utf16(s.from + s.length)) - from, LuauToken(int(s.kind))});
    }
    return out;
}

} // namespace

QList<LuauSpan> lexLuauLine(QStringView line, LuauState *state)
{
    LuauState scratch;
    LuauState *current = state ? state : &scratch;
    const bridge::Utf8 utf8(line);
    const rss::LineSpans result =
            rss::lex_luau_line(utf8.str(), rss::LuauState{rss::LuauStateKind(int(current->kind)), current->level});
    current->kind = LuauState::Kind(int(result.state.kind));
    current->level = result.state.level;
    return spansOf(result.spans, utf8, line);
}

QList<LuauSpan> lexLuau(QStringView text)
{
    const bridge::Utf8 utf8(text);
    return spansOf(rss::lex_luau(utf8.str()), utf8, text);
}

QString luauTokenName(LuauToken kind)
{
    return bridge::toQString(rss::luau_token_name(rss::LuauToken(int(kind))));
}

bool isLuauLanguage(QStringView language)
{
    const bridge::Utf8 utf8(language);
    return rss::is_luau_language(utf8.str());
}

} // namespace brulion::syntax
