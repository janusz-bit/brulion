#include "markdown/inlinerenderer.h"

#include "markdown/cloze.h"
#include "text/find.h"

#include "dates/format.h"
#include "dates/recurrence.h"
#include "markdown/blockclipboard.h"
#include "markdown/encrypted.h"
#include "markdown/highlight.h"
#include "markdown/inline_p.h"
#include "markdown/journal.h"
#include "markdown/lines_p.h"
#include "markdown/logbook.h"
#include "markdown/math.h"
#include "markdown/properties.h"
#include "markdown/structure_p.h"
#include "markdown/tasks.h"
#include "markdown/tokenedit.h"
#include "markdown/tokens.h"
#include "markdown/tokens_p.h"

#include <QHash>
#include <QRegularExpression>
#include <QStringList>
#include <QTextBoundaryFinder>
#include <QUrl>

#include <algorithm>
#include <array>
#include <atomic>

namespace brulion::markdown {

using namespace detail;
using namespace Qt::StringLiterals;

namespace {

/// InlineRenderer::setRenderObserver() (tests).
std::atomic<InlineRenderer::RenderObserver> g_observer = nullptr;

/// Labels of links are rendered with the inline renderer again (emphasis, code); deeper nesting
/// is shown as text.
constexpr int MaxDepth = 2;

/// The block's text a `[[Page#^id]]` link shows after the page name, at most (… when cut).
constexpr qsizetype MaxBlockLinkText = 60;

/// The task's text a `⛔ id` chip shows, at most (… when cut).
constexpr qsizetype MaxDependencyText = 40;

/// `text` cut to at most `max` characters with "…" — never inside a character: not between a
/// surrogate pair (📅), a letter and its combining mark, an emoji's ZWJ sequence.
QString elided(const QString &text, qsizetype max)
{
    if (text.size() <= max)
        return text;
    QTextBoundaryFinder graphemes(QTextBoundaryFinder::Grapheme, text);
    graphemes.setPosition(max - 1);
    const qsizetype cut = graphemes.isAtBoundary() ? max - 1 : graphemes.toPreviousBoundary();
    return text.first(std::max<qsizetype>(cut, 0)).trimmed() + u'…';
}

/// A rendered construct covering [from, to) of the text; an empty html hides the range.
struct Atom {
    qsizetype from = 0;
    qsizetype to = 0;
    QString html = {};
    /// The tags of a `<mark>` pair share a number (≥ 0): shown only when both are kept.
    int pair = -1;
    /// A footnote reference `[^1]`: its html is made once it is kept (they may overlap a lot).
    bool footnote = false;
    /// A part shown as written (a link's plain label): its html range (from the atom's html start)
    /// and its range in the text — traced apart, so spell checking sees its words. -1: none.
    qsizetype innerHtmlFrom = -1;
    qsizetype innerHtmlTo = -1;
    qsizetype innerFrom = -1;
    qsizetype innerTo = -1;
};

QString esc(QStringView s)
{
    return s.toString().toHtmlEscaped();
}

/// A colour from the palette, restricted to characters of CSS colour values.
QString safeColor(const QString &c)
{
    QString out;
    for (const QChar ch : c) {
        if (ch.isLetterOrNumber() || ch == u'#' || ch == u'(' || ch == u')' || ch == u',' || ch == u'.' || ch == u'%'
            || ch == u' ')
            out += ch;
    }
    return out;
}

QString percentEncoded(QStringView s)
{
    return QString::fromLatin1(QUrl::toPercentEncoding(s.toString()));
}

/// Chips up to this many UTF-16 code units never wrap; longer ones (long recurrence rules)
/// may wrap between words, so a chip wider than the line is never broken inside a word.
constexpr qsizetype MaxUnbreakableChip = 32;

/// Escaped chip text. Spaces become &nbsp; (a short chip never wraps inside); in a long chip only
/// the space after the leading emoji and after one- or two-letter words ("co", "w", "2") stay
/// non-breaking, the others are break opportunities at word boundaries.
QString chipText(const QString &text)
{
    if (text.size() <= MaxUnbreakableChip)
        return esc(text).replace(u' ', u"&nbsp;"_s);
    QString out;
    const QList<QStringView> words = QStringView(text).split(u' ');
    for (qsizetype k = 0; k < words.size(); ++k) {
        out += esc(words[k]);
        if (k + 1 < words.size())
            out += k == 0 || words[k].size() <= 2 ? u"&nbsp;"_s : u" "_s;
    }
    return out;
}

QString chipStyle(const ChipColors &c)
{
    return u"background-color:"_s + safeColor(c.background) + u";color:"_s + safeColor(c.foreground);
}

QString chip(const ChipColors &c, const QString &text)
{
    return u"<span style=\""_s + chipStyle(c) + u"\">&nbsp;"_s + chipText(text) + u"&nbsp;</span>"_s;
}

/// A clickable chip: the <span> chip inside an anchor without decoration.
QString linkChip(const QString &href, const ChipColors &c, const QString &text)
{
    return u"<a href=\""_s + href.toHtmlEscaped() + u"\" style=\"text-decoration:none\">"_s + chip(c, text) + u"</a>"_s;
}

QString link(const QString &href, const QString &color, const QString &labelHtml)
{
    return u"<a href=\""_s + href.toHtmlEscaped() + u"\" style=\"color:"_s + safeColor(color)
           + u";text-decoration:none\">"_s + labelHtml + u"</a>"_s;
}

/// A Markdown link's label shown as written — one line without markup, the <a> of `html` ending
/// with it —: `inner` gets its ranges (traced apart: spell checking sees its words).
void plainLabel(Atom &inner, const QString &html, const QString &label, QStringView labelText, const InlineItem &item)
{
    // (A no-break space after a one-letter word is the renderer's own: the text is still as written.)
    const auto spaced = [](QString t) { return t.replace(u"&nbsp;"_s, u" "_s).replace(QChar(0xA0), u' '); };
    if (item.kind != InlineKind::Markdown || labelText.isEmpty() || labelText.contains(u'\n')
        || spaced(label) != esc(labelText) || !html.endsWith(label + u"</a>"_s))
        return;
    inner.innerHtmlTo = html.size() - 4;
    inner.innerHtmlFrom = inner.innerHtmlTo - label.size();
    inner.innerFrom = item.md.textFrom;
    inner.innerTo = item.md.textTo;
}

/// A page's icon in front of a link to it (RenderContext::pageIcon), a link to `href` of its own: an
/// emoji as text; an app icon as three no-break spaces in an anchor named `brulion-icon:<name>` with a
/// transparent tint — RichTextPills draws the icon there (docs/UI.md "Page icon and cover"). A
/// no-break space keeps it with the link's text.
QString iconLink(const QString &href, const QString &color, const PageIcon &icon)
{
    switch (icon.kind) {
    case PageIcon::Kind::None: return {};
    case PageIcon::Kind::Emoji: return link(href, color, esc(icon.name)) + u"&nbsp;"_s;
    case PageIcon::Kind::App:
        return u"<a href=\""_s + href.toHtmlEscaped() + u"\" name=\"brulion-icon:"_s + esc(icon.name)
               + u"\" style=\"color:"_s + safeColor(color)
               + u";text-decoration:none;background-color:transparent\">&nbsp;&nbsp;&nbsp;</a>&nbsp;"_s;
    }
    return {};
}

QString muted(const Palette &p, const QString &html)
{
    return u"<span style=\"color:"_s + safeColor(p.muted) + u"\">"_s + html + u"</span>"_s;
}

/// What a macro shows (RenderContext::macro): its pieces, or a placeholder. `href` ("" none): the
/// macro: link of a placeholder.
QString macroHtml(const MacroView &view, const MacroSpan &span, const Palette &pal, dates::UiLocale locale,
                  const QString &href, const std::function<std::optional<QString>(const QString &)> &resolvePage)
{
    const bool english = locale == dates::UiLocale::English;
    // (A word joiner after the slash: a line never breaks inside "extension/name".)
    const QString name = span.extension + u"/\u2060"_s + span.name;
    const auto placeholder = [&](const ChipColors &c, const QString &text) {
        return href.isEmpty() ? chip(c, text) : linkChip(href, c, text);
    };
    switch (view.state) {
    case MacroView::State::Ok: break;
    case MacroView::State::Pending: return muted(pal, u"…"_s);
    case MacroView::State::Unapproved:
        return placeholder(pal.reminder, u"🔒 "_s + name + u" · "_s + (english ? u"run?"_s : u"uruchomić?"_s));
    case MacroView::State::Off:
        return placeholder(pal.neutral, name + u" · "_s + (english ? u"off"_s : u"wyłączone"_s));
    case MacroView::State::Unknown: return placeholder(pal.neutral, name + u'?');
    case MacroView::State::Error:
        return placeholder(pal.overdue, name + u": "_s + elided(view.message.simplified(), 60));
    case MacroView::State::TooMany: return placeholder(pal.neutral, u"… "_s + view.message);
    }
    QString html;
    for (const MacroPiece &p : view.pieces) {
        QString piece;
        switch (p.kind) {
        case MacroPiece::Kind::Text: {
            piece = esc(p.text).replace(u'\n', u' ');
            const QString color = p.tone == u"muted"     ? pal.muted
                                  : p.tone == u"success" ? pal.recurrence.foreground
                                  : p.tone == u"danger"  ? pal.overdue.foreground
                                  : p.tone == u"accent"  ? pal.link
                                                         : QString();
            if (!color.isEmpty())
                piece = u"<span style=\"color:"_s + safeColor(color) + u"\">"_s + piece + u"</span>"_s;
            break;
        }
        case MacroPiece::Kind::Link: {
            const bool resolved = p.page.isEmpty() || !resolvePage || resolvePage(p.page).has_value();
            piece = link(u"page:"_s + percentEncoded(p.page), resolved ? pal.link : pal.unresolved,
                         esc(p.text.isEmpty() ? p.page : p.text));
            break;
        }
        case MacroPiece::Kind::Code:
            piece = u"<code style=\"background-color:"_s + safeColor(pal.codeBackground) + u"\">"_s + esc(p.text)
                    + u"</code>"_s;
            break;
        }
        html += p.bold ? u"<b>"_s + piece + u"</b>"_s : piece;
    }
    return html.isEmpty() ? muted(pal, u"—"_s) : html;
}

/// Text outside atoms: escaped, line breaks as <br/>.
QString escapeText(QStringView s)
{
    QString out = esc(s);
    if (out.contains(u'\r')) {
        out.replace(u"\r\n"_s, u"\n"_s);
        out.replace(u'\r', u'\n');
    }
    return out.replace(u'\n', u"<br/>"_s);
}

/// The ext: href of an http(s), mailto or brulion:// URL (docs/UI.md "Automation": the app checks
/// those as any link's); "" for other schemes (such a URL stays text).
QString externalHref(QStringView url)
{
    const qsizetype colon = url.indexOf(u':');
    if (colon <= 0)
        return {};
    const QString scheme = url.first(colon).toString().toLower();
    if (scheme != u"http" && scheme != u"https" && scheme != u"mailto" && scheme != u"brulion"
        && scheme != u"web+brulion")
        return {};
    return u"ext:"_s + url.toString().replace(u' ', u"%20"_s);
}

/// "#Heading" / "#^id" part of a page: href.
QString fragment(const QString &heading, const QString &blockId)
{
    if (!heading.isEmpty())
        return u'#' + percentEncoded(heading);
    if (!blockId.isEmpty())
        return u"#^"_s + percentEncoded(blockId);
    return {};
}

QString pageHref(const QString &target, const QString &heading, const QString &blockId)
{
    return u"page:"_s + percentEncoded(target) + fragment(heading, blockId);
}

QString tagHref(QStringView name)
{
    return u"tag:"_s + percentEncoded(name);
}

/// What a page link without an alias shows of its target (RenderContext::linkTitle).
QString shownTarget(const RenderContext &ctx, const QString &target)
{
    if (target.isEmpty() || !ctx.linkTitle)
        return target;
    return ctx.linkTitle(target).value_or(target);
}

/// A wiki link to a day of the journal is a day: link with RenderContext::dayLinks; a fragment
/// keeps it a page link.
bool isDayLink(const RenderContext &ctx, const WikiParts &w)
{
    return ctx.dayLinks && w.heading.isEmpty() && w.blockId.isEmpty()
           && journalDateFromLinkTarget(w.target, ctx.journalConfig).has_value();
}

QString taskGlyph(TaskStatus s)
{
    switch (s) {
    case TaskStatus::Todo: return u"☐"_s;
    case TaskStatus::Doing: return u"◐"_s;
    case TaskStatus::Done: return u"☑"_s;
    case TaskStatus::Cancelled: return u"☒"_s;
    case TaskStatus::Deferred: return u"▷"_s;
    }
    return u"☐"_s;
}

bool isPunctuation(QChar c)
{
    return c.isPunct() || c.isSymbol();
}

// --- emphasis ---------------------------------------------------------------------------------

struct Piece {
    enum class Type { Text, Html, Delim };
    Type type = Type::Text;
    qsizetype from = 0; ///< Text: range in the text
    qsizetype to = 0;
    QString html = {}; ///< Html
    QChar ch = {};     ///< Delim: '*', '_', '~', '='
    int remaining = 0;
    bool canOpen = false;
    bool canClose = false;
    QString openTags = {};
    QString closeTags = {};
    qsizetype innerHtmlFrom = -1; ///< Html: Atom's
    qsizetype innerHtmlTo = -1;
    qsizetype innerFrom = -1;
    qsizetype innerTo = -1;
};

bool isDelimChar(QChar c)
{
    return c == u'*' || c == u'_' || c == u'~' || c == u'=';
}

/// Split the gaps between atoms into text and delimiter runs.
QList<Piece> buildPieces(QStringView text, const QList<Atom> &atoms)
{
    QList<Piece> pieces;
    // Character before / after a gap: atoms count as letters (hidden ones as whitespace).
    const auto addGap = [&](qsizetype a, qsizetype b, QChar before, QChar after) {
        qsizetype textStart = a;
        qsizetype i = a;
        while (i < b) {
            const QChar c = text[i];
            if (!isDelimChar(c)) {
                ++i;
                continue;
            }
            qsizetype j = i;
            while (j < b && text[j] == c)
                ++j;
            const qsizetype len = j - i;
            if ((c == u'~' || c == u'=') && len != 2) {
                i = j;
                continue;
            }
            if (i > textStart)
                pieces.append(Piece{.from = textStart, .to = i});
            const QChar prev = i > a ? text[i - 1] : before;
            const QChar next = j < b ? text[j] : after;
            const bool prevSpace = prev.isSpace();
            const bool nextSpace = next.isSpace();
            const bool left = !nextSpace && (!isPunctuation(next) || prevSpace || isPunctuation(prev));
            const bool right = !prevSpace && (!isPunctuation(prev) || nextSpace || isPunctuation(next));
            // Inside a word '_' opens or closes only next to punctuation (CommonMark).
            const bool underscore = c == u'_';
            pieces.append(Piece{.type = Piece::Type::Delim,
                                .from = i,
                                .to = j,
                                .ch = c,
                                .remaining = int(len),
                                .canOpen = left && (!underscore || !right || isPunctuation(prev)),
                                .canClose = right && (!underscore || !left || isPunctuation(next))});
            i = j;
            textStart = j;
        }
        if (b > textStart)
            pieces.append(Piece{.from = textStart, .to = b});
    };
    const QChar space(u' ');
    const QChar letter(u'a');
    qsizetype pos = 0;
    QChar before = space;
    for (const Atom &atom : atoms) {
        addGap(pos, atom.from, before, atom.html.isEmpty() ? space : letter);
        pieces.append(Piece{.type = Piece::Type::Html,
                            .from = atom.from,
                            .to = atom.to,
                            .html = atom.html,
                            .innerHtmlFrom = atom.innerHtmlFrom,
                            .innerHtmlTo = atom.innerHtmlTo,
                            .innerFrom = atom.innerFrom,
                            .innerTo = atom.innerTo});
        pos = atom.to;
        before = atom.html.isEmpty() ? space : letter;
    }
    addGap(pos, text.size(), before, space);
    return pieces;
}

int delimSlot(QChar c)
{
    return c == u'*' ? 0 : c == u'_' ? 1 : c == u'~' ? 2 : 3;
}

/// CommonMark-style delimiter matching (without the "rule of 3"); tags nest properly. A failed
/// search for an opener of some character remembers how far down it looked ("openers bottom"),
/// so hostile input with thousands of unmatched delimiters stays linear.
void processEmphasis(QList<Piece> &pieces, const Palette &palette)
{
    QList<int> openers;
    std::array<qsizetype, 4> bottom{0, 0, 0, 0};
    const auto shrink = [&](qsizetype size) {
        openers.resize(size);
        for (qsizetype &b : bottom)
            b = std::min(b, size);
    };
    for (int k = 0; k < pieces.size(); ++k) {
        if (pieces[k].type != Piece::Type::Delim)
            continue;
        if (pieces[k].canClose) {
            const int slot = delimSlot(pieces[k].ch);
            while (pieces[k].remaining > 0) {
                qsizetype found = -1;
                for (qsizetype s = openers.size() - 1; s >= bottom[slot]; --s) {
                    if (pieces[openers[s]].ch == pieces[k].ch) {
                        found = s;
                        break;
                    }
                }
                if (found < 0) {
                    bottom[slot] = openers.size();
                    break;
                }
                Piece &o = pieces[openers[found]];
                Piece &d = pieces[k];
                const bool emphasis = d.ch == u'*' || d.ch == u'_';
                const int use = emphasis ? (o.remaining >= 2 && d.remaining >= 2 ? 2 : 1) : 2;
                QString open;
                QString close;
                if (emphasis) {
                    open = use == 2 ? u"<b>"_s : u"<i>"_s;
                    close = use == 2 ? u"</b>"_s : u"</i>"_s;
                } else if (d.ch == u'~') {
                    open = u"<s>"_s;
                    close = u"</s>"_s;
                } else {
                    open = u"<span style=\"background-color:"_s + safeColor(palette.highlightBackground) + u"\">"_s;
                    close = u"</span>"_s;
                }
                o.openTags.prepend(open);
                d.closeTags.append(close);
                o.remaining -= use;
                d.remaining -= use;
                shrink(found + (o.remaining > 0 ? 1 : 0));
            }
        }
        if (pieces[k].canOpen && pieces[k].remaining > 0)
            openers.append(k);
    }
}

bool isOpening(QChar c)
{
    const auto cat = c.category();
    return cat == QChar::Punctuation_Open || cat == QChar::Punctuation_InitialQuote || c == u'"' || c == u'\'';
}

/// Polish typography: a one-letter word (a, i, o, u, w, z) never ends a line — the space after
/// it becomes a no-break space when a word follows (a letter, a digit, an opening bracket or
/// quote, a link, emphasis or a formula: "w [[Domu]]", "i **dalej**", "i $x$"; not "a = b").
/// `i` is the position of a space in `text`.
bool joinsNextWord(QStringView text, qsizetype i)
{
    if (i < 1 || i + 1 >= text.size() || text[i] != u' ')
        return false;
    static const QString letters = QStringLiteral("aiouwzAIOUWZ");
    if (!letters.contains(text[i - 1]))
        return false;
    // A word of its own: at the start, after a space or an opening bracket / quote.
    if (i >= 2 && !text[i - 2].isSpace() && !isOpening(text[i - 2]))
        return false;
    const QChar next = text[i + 1];
    static const QString markup = QStringLiteral("*_[`!#$");
    return next.isLetterOrNumber() || isOpening(next) || markup.contains(next);
}

/// Text piece [from, to) of `text`: escaped, line breaks as <br/>, no-break spaces after
/// one-letter words (joinsNextWord()). `nextShown`: what follows the piece is visible (not
/// hidden syntax such as an embed shown in a frame), so a space at its end may join it.
QString textPiece(QStringView text, qsizetype from, qsizetype to, bool nextShown)
{
    const QStringView piece = text.sliced(from, to - from);
    if (!piece.contains(u' '))
        return escapeText(piece);
    QString joined = piece.toString();
    for (qsizetype i = from; i < to; ++i) {
        if ((i + 1 < to || nextShown) && joinsNextWord(text, i))
            joined[i - from] = QChar(0x00A0);
    }
    return escapeText(joined);
}

/// Where the source anchors of a traced rendering go (InlineRenderer::renderTraced()), and the
/// runs mapping the rendered text back to the body.
struct Trace {
    QList<HtmlSourceAnchor> *anchors = nullptr;
    const QList<Range> *runs = nullptr;
};

/// Position in the block body of position `p` of a text built from verbatim runs of it.
qsizetype toBody(const QList<Range> &runs, qsizetype p)
{
    if (runs.isEmpty())
        return p;
    auto it = std::ranges::upper_bound(runs, p, {}, &Range::first);
    if (it != runs.begin())
        --it;
    return it->second + (p - it->first);
}

/// The length of escapeText() of one character that is not a line break.
qsizetype escapedLength(QChar c)
{
    switch (c.unicode()) {
    case u'&': return 5;
    case u'<':
    case u'>': return 4;
    case u'"': return 6;
    default: return 1;
    }
}

/// The anchors of text [from, to) of `text` written by escapeText() at `htmlAt`: one per stretch
/// without a line break inside one run, one per line break (its `<br/>`).
void traceText(QStringView text, qsizetype from, qsizetype to, qsizetype htmlAt, const Trace &trace)
{
    const QList<Range> &runs = *trace.runs;
    const auto runStart = [&](qsizetype i) {
        return std::ranges::any_of(runs, [i](const Range &r) { return r.first == i; });
    };
    qsizetype segment = from;
    qsizetype segmentHtml = htmlAt;
    qsizetype h = htmlAt;
    const auto close = [&](qsizetype end) {
        if (end > segment) {
            const qsizetype body = toBody(runs, segment);
            trace.anchors->append({segmentHtml, h, body, body + (end - segment)});
        }
    };
    for (qsizetype i = from; i < to;) {
        if (i > segment && runStart(i)) {
            close(i);
            segment = i;
            segmentHtml = h;
        }
        const QChar c = text[i];
        if (c == u'\r' || c == u'\n') {
            close(i);
            const qsizetype length = c == u'\r' && i + 1 < to && text[i + 1] == u'\n' ? 2 : 1;
            const qsizetype body = toBody(runs, i);
            trace.anchors->append({h, h + 5, body, body + length});
            h += 5;
            i += length;
            segment = i;
            segmentHtml = h;
            continue;
        }
        h += escapedLength(c);
        ++i;
    }
    close(to);
}

/// The anchors of an HTML piece at `at` of the output: one, or three around a part shown as
/// written (before it, it, after it).
template<typename Anchor>
void htmlAnchors(const Piece &p, qsizetype at, const Anchor &anchor)
{
    if (p.innerHtmlFrom < 0) {
        anchor(at, at + p.html.size(), p.from, p.to);
        return;
    }
    anchor(at, at + p.innerHtmlFrom, p.from, p.innerFrom);
    anchor(at + p.innerHtmlFrom, at + p.innerHtmlTo, p.innerFrom, p.innerTo);
    anchor(at + p.innerHtmlTo, at + p.html.size(), p.innerTo, p.to);
}

QString assemble(QStringView text, const QList<Piece> &pieces, const Trace &trace)
{
    QString out;
    const auto anchor = [&](qsizetype htmlFrom, qsizetype htmlTo, qsizetype from, qsizetype to) {
        if (trace.anchors && htmlTo > htmlFrom)
            trace.anchors->append({htmlFrom, htmlTo, toBody(*trace.runs, from), toBody(*trace.runs, to)});
    };
    const qsizetype first = trace.anchors ? trace.anchors->size() : 0;
    for (qsizetype k = 0; k < pieces.size(); ++k) {
        const Piece &p = pieces[k];
        switch (p.type) {
        case Piece::Type::Text: {
            const bool nextShown =
                    k + 1 < pieces.size() && !(pieces[k + 1].type == Piece::Type::Html && pieces[k + 1].html.isEmpty());
            const QString html = textPiece(text, p.from, p.to, nextShown);
            if (trace.anchors)
                traceText(text, p.from, p.to, out.size(), trace);
            out += html;
            break;
        }
        case Piece::Type::Html:
            htmlAnchors(p, out.size(), anchor);
            out += p.html;
            break;
        case Piece::Type::Delim:
            anchor(out.size() + p.closeTags.size(), out.size() + p.closeTags.size() + p.remaining, p.from, p.to);
            out += p.closeTags + QString(p.remaining, p.ch) + p.openTags;
            break;
        }
    }
    qsizetype chopped = 0;
    while (out.endsWith(u"<br/>"))
        out.chop(5);
    while (out.startsWith(u"<br/>")) {
        out.remove(0, 5);
        chopped += 5;
    }
    if (trace.anchors) {
        // The anchors of what the line breaks taken off the ends leave.
        QList<HtmlSourceAnchor> &anchors = *trace.anchors;
        QList<HtmlSourceAnchor> kept;
        for (qsizetype k = first; k < anchors.size(); ++k) {
            HtmlSourceAnchor a = anchors[k];
            a.htmlFrom = std::clamp<qsizetype>(a.htmlFrom - chopped, 0, out.size());
            a.htmlTo = std::clamp<qsizetype>(a.htmlTo - chopped, 0, out.size());
            if (a.htmlTo > a.htmlFrom)
                kept.append(a);
        }
        anchors.resize(first);
        anchors.append(kept);
    }
    return out;
}

} // namespace

std::function<std::optional<QString>(const QString &)> journalLinkTitle(const VaultConfig &config,
                                                                        dates::UiLocale locale, QDate today)
{
    // An invalid `today`: the year is always shown (0, a year no date has).
    const int year = today.isValid() ? today.year() : 0;
    return [config, locale, year](const QString &target) -> std::optional<QString> {
        const auto day = journalDateFromLinkTarget(target, config);
        if (!day)
            return std::nullopt;
        // A date never breaks across lines: no-break spaces.
        return dates::formatDateShort(*day, locale, year).replace(u' ', QChar(0x00A0));
    };
}

QString linkPartUrl(QStringView target, int part)
{
    return u"part:"_s + QString::number(part) + u':' + percentEncoded(target);
}

std::optional<LinkPartUrl> parseLinkPartUrl(QStringView url)
{
    constexpr QStringView scheme = u"part:";
    if (!url.startsWith(scheme))
        return std::nullopt;
    const QStringView rest = url.sliced(scheme.size());
    const qsizetype colon = rest.indexOf(u':');
    // 1 … 9999, no sign, no leading zero.
    if (colon < 1 || colon > 4 || rest[0] == u'0')
        return std::nullopt;
    int part = 0;
    for (const QChar c : rest.first(colon)) {
        if (c < u'0' || c > u'9')
            return std::nullopt;
        part = part * 10 + (c.unicode() - u'0');
    }
    LinkPartUrl out;
    out.target = QUrl::fromPercentEncoding(rest.sliced(colon + 1).toUtf8());
    const QList<LinkPathPart> parts = linkPathParts(out.target);
    if (part >= parts.size())
        return std::nullopt;
    out.part = part;
    out.prefix = out.target.left(parts[part - 1].to);
    return out;
}

InlineRenderer::InlineRenderer(RenderContext context) : m_ctx(std::move(context)) { }

QString InlineRenderer::withHoveredLink(QStringView html, QStringView href)
{
    if (href.isEmpty())
        return html.toString();
    const QString open = u"<a href=\""_s + href.toString().toHtmlEscaped() + u"\" style=\"color:"_s;
    constexpr QStringView plain = u";text-decoration:none\">";
    // A part of a nested tag: the decoration comes before its tint (a whole tag's stays as it is).
    constexpr QStringView tagPart = u";text-decoration:none;background-color:";
    QString out;
    qsizetype done = 0;
    for (qsizetype at = html.indexOf(open); at >= 0; at = html.indexOf(open, at + open.size())) {
        // The colour value: up to the first ';' (safeColor() keeps none in it), then exactly the
        // end of a link()'s style — a tag's background or anything else does not follow.
        const qsizetype colour = at + open.size();
        const qsizetype semicolon = html.indexOf(u';', colour);
        if (semicolon < 0)
            break;
        if (html.sliced(colour, semicolon - colour).contains(u'"'))
            continue;
        const QStringView rest = html.sliced(semicolon);
        const bool part = rest.startsWith(tagPart);
        if (!part && !rest.startsWith(plain))
            continue;
        out += html.sliced(done, semicolon - done);
        out += part ? u";text-decoration:underline;background-color:"_s : u";text-decoration:underline\">"_s;
        done = semicolon + (part ? tagPart.size() : plain.size());
    }
    if (done == 0)
        return html.toString();
    out += html.sliced(done);
    return out;
}

namespace {

/// The character an entity of rendered text shows (`end`: past the ';'), QChar::Null when `html`
/// has no entity at `at`.
char32_t entityAt(QStringView html, qsizetype at, qsizetype &end)
{
    const qsizetype semicolon = html.sliced(at, std::min<qsizetype>(html.size() - at, 12)).indexOf(u';');
    if (semicolon < 2)
        return 0;
    end = at + semicolon + 1;
    const QStringView name = html.sliced(at + 1, semicolon - 1);
    struct Named {
        QStringView name;
        char32_t character;
    };
    static constexpr Named entities[] = {{u"amp", u'&'},  {u"lt", u'<'},    {u"gt", u'>'},
                                         {u"quot", u'"'}, {u"apos", u'\''}, {u"nbsp", 0xA0}};
    if (const Named *e = std::ranges::find(entities, name, &Named::name); e != std::end(entities))
        return e->character;
    if (name.startsWith(u'#')) {
        bool ok = false;
        const bool hex = name.size() > 1 && (name.at(1) == u'x' || name.at(1) == u'X');
        const uint code = (hex ? name.sliced(2) : name.sliced(1)).toUInt(&ok, hex ? 16 : 10);
        if (ok && code > 0 && code <= 0x10FFFF)
            return code;
    }
    return 0;
}

} // namespace

QString InlineRenderer::withFindHighlight(QStringView html, QStringView query, bool matchCase, bool matchDiacritics,
                                          bool wholeWord, QStringView color, QStringView textColor)
{
    if (query.isEmpty())
        return html.toString();
    // The shown text and, per unit of it, where it is in the HTML.
    QString shown;
    shown.reserve(html.size());
    QList<qsizetype> from;
    QList<qsizetype> to;
    from.reserve(html.size());
    to.reserve(html.size());
    const auto add = [&](QChar c, qsizetype start, qsizetype end) {
        shown += c;
        from.append(start);
        to.append(end);
    };
    for (qsizetype i = 0; i < html.size();) {
        const QChar c = html.at(i);
        if (c == u'<') {
            qsizetype end = i + 1;
            QChar quote;
            for (; end < html.size(); ++end) {
                const QChar t = html.at(end);
                if (!quote.isNull()) {
                    if (t == quote)
                        quote = QChar();
                } else if (t == u'"' || t == u'\'') {
                    quote = t;
                } else if (t == u'>') {
                    break;
                }
            }
            end = std::min(end + 1, html.size());
            if (html.sliced(i, end - i).startsWith(u"<br"))
                add(u'\n', end, end);
            i = end;
            continue;
        }
        if (c == u'&') {
            qsizetype end = i;
            if (const char32_t entity = entityAt(html, i, end)) {
                if (QChar::requiresSurrogates(entity)) {
                    add(QChar(QChar::highSurrogate(entity)), i, end);
                    add(QChar(QChar::lowSurrogate(entity)), end, end);
                } else {
                    add(QChar(char16_t(entity)), i, end);
                }
                i = end;
                continue;
            }
        }
        add(c, i, i + 1);
        ++i;
    }
    const QList<text::TextRange> matches = text::findMatches(shown, query, {matchCase, matchDiacritics, wholeWord});
    if (matches.isEmpty())
        return html.toString();
    const QString open = u"<span style=\"background-color:"_s + safeColor(color.toString())
                         + (textColor.isEmpty() ? QString() : u";color:"_s + safeColor(textColor.toString())) + u"\">"_s;
    const QString close = u"</span>"_s;
    QString out;
    out.reserve(html.size() + matches.size() * (open.size() + close.size()));
    qsizetype done = 0;
    for (const text::TextRange &match : matches) {
        // One span per piece of the HTML without a tag in between.
        qsizetype first = match.start;
        while (first < match.end()) {
            qsizetype last = first;
            while (last + 1 < match.end() && to.at(last) == from.at(last + 1))
                ++last;
            const qsizetype start = from.at(first);
            const qsizetype end = to.at(last);
            if (end > start) {
                out += html.sliced(done, start - done);
                out += open;
                out += html.sliced(start, end - start);
                out += close;
                done = end;
            }
            first = last + 1;
        }
    }
    out += html.sliced(done);
    return out;
}

QString InlineRenderer::escape(QStringView text)
{
    return escapeText(text);
}

QString InlineRenderer::render(QStringView text) const
{
    QString html = renderInline(text, true, 0);
    if (const RenderObserver observer = g_observer.load(std::memory_order_relaxed))
        observer(*this, text, std::nullopt, html);
    return html;
}

void InlineRenderer::setRenderObserver(RenderObserver observer)
{
    g_observer.store(observer, std::memory_order_relaxed);
}

TracedHtml InlineRenderer::renderTraced(QStringView text) const
{
    TracedHtml out;
    out.html = renderInline(text, true, 0, {}, true, &out.anchors);
    return out;
}

TracedHtml InlineRenderer::renderBlockTraced(QStringView body, BlockKind kind) const
{
    TracedHtml out;
    out.html = renderBlockImpl(body, kind, &out.anchors);
    return out;
}

RenderedText InlineRenderer::renderRuns(QStringView text) const
{
    const TracedHtml traced = renderTraced(text);
    return renderedTextFromHtml(traced.html, traced.anchors);
}

RenderedText InlineRenderer::renderBlockRuns(QStringView body, BlockKind kind) const
{
    const TracedHtml traced = renderBlockTraced(body, kind);
    return renderedTextFromHtml(traced.html, traced.anchors);
}

QString InlineRenderer::renderInline(QStringView text, bool topLevel, int depth, const SourceRuns &runs,
                                     bool taskMarker, QList<HtmlSourceAnchor> *trace) const
{
    if (text.isEmpty())
        return {};
    if (depth > MaxDepth)
        return escapeText(text);
    const Palette &pal = m_ctx.palette;
    QList<Atom> atoms;

    // Encrypted text (docs/SYNTAX.md §11 "Encrypted text"): a locked chip, never its ciphertext — at
    // the top level an `encrypted:<from>-<to>` link naming its range in the body (the editor unlocks
    // it), in a link's label plain. Its hint, if any, is the chip's label.
    const bool english = m_ctx.locale == dates::UiLocale::English;
    const auto encryptedChip = [&](const EncryptedSpan &e) {
        const QString label =
                u"\U0001F512 "_s
                + (e.hint.isEmpty() ? (english ? u"Encrypted"_s : u"Zaszyfrowane"_s) : elided(e.hint, 40));
        if (!topLevel)
            return chip(pal.neutral, label);
        return linkChip(u"encrypted:"_s + QString::number(toBody(runs, e.from)) + u'-'
                                + QString::number(toBody(runs, e.to)),
                        pal.neutral, label);
    };
    const bool mayEncrypt = mayContainEncrypted(text);

    // Code spans and comments.
    const QList<InlineSpan> spans = inlineSpans(text);
    QString masked = text.toString();
    for (const InlineSpan &span : spans) {
        for (qsizetype i = span.from; i < span.to; ++i) {
            if (!isLineBreak(masked[i]))
                masked[i] = u' ';
        }
        if (span.kind != InlineSpan::Kind::Code) {
            // A hidden encrypted fragment is a `%%…%%` comment: shown as its chip.
            const auto fragment = mayEncrypt && span.kind == InlineSpan::Kind::Comment
                                          ? encryptedFragmentAt(text, span.from, span.to)
                                          : std::nullopt;
            atoms.append({span.from, span.to, fragment ? encryptedChip(*fragment) : QString()});
            continue;
        }
        QString content = text.sliced(span.from + span.fence, span.to - span.from - 2 * span.fence).toString();
        content.replace(u"\r\n"_s, u" "_s).replace(u'\n', u' ').replace(u'\r', u' ');
        if (content.size() >= 2 && content.startsWith(u' ') && content.endsWith(u' ') && !content.trimmed().isEmpty())
            content = content.sliced(1, content.size() - 2);
        const QString trimmed = content.trimmed();
        if ((m_ctx.inlineCalc || m_ctx.inlineQuery) && trimmed.startsWith(u'=')) {
            // The calculator first, then Dataview (docs/SYNTAX.md §9 "Inline calculations").
            const QString expr = trimmed.sliced(1).trimmed();
            const QString result = expr.isEmpty() || !m_ctx.inlineCalc ? QString() : m_ctx.inlineCalc(expr);
            const auto query = (result.isEmpty() || result == InlineCalcError) && !expr.isEmpty() && m_ctx.inlineQuery
                                       ? m_ctx.inlineQuery(expr)
                                       : std::nullopt;
            if (query && !query->error.isEmpty()) {
                const ChipColors muted{pal.overdue.foreground, pal.neutral.background};
                atoms.append({span.from, span.to, chip(muted, u"\u26A0 "_s + query->error)});
                continue;
            }
            if (query && !query->markdown.isEmpty()) {
                // Plain text in a chip, as a result; links, tags and other Markdown rendered.
                RenderContext inner = m_ctx;
                inner.inlineCalc = nullptr;
                inner.inlineQuery = nullptr;
                inner.macro = nullptr;
                inner.dateLinks = false;
                inner.dayLinks = false;
                QString html = InlineRenderer(std::move(inner)).renderInline(query->markdown, true, depth + 1, {}, false);
                // Links naming a range of the text (a reminder's, an encrypted fragment's) would name
                // one of the value's, not of the block: their chips stay, without the link.
                static const QRegularExpression rangeLink(
                        u"<a href=\"(?:reminder|encrypted|task|date|recur|prio|macro|day):[^\"]*\"[^>]*>(.*?)</a>"_s);
                html.replace(rangeLink, u"\\1"_s);
                atoms.append({span.from, span.to, html.contains(u'<') ? html : chip(pal.neutral, query->text)});
                continue;
            }
            if (!result.isEmpty()) {
                atoms.append({span.from, span.to, chip(pal.neutral, result)});
                continue;
            }
        }
        atoms.append({span.from, span.to,
                      u"<code style=\"background-color:"_s + safeColor(pal.codeBackground) + u"\">"_s + esc(content)
                              + u"</code>"_s});
    }

    // Visible encrypted fragments (`🔐γ … 🔐`), outside code and comments: their chips, and nothing
    // of them (a hint's #tag or link) read by the scanners below.
    if (mayEncrypt && mayContainEncrypted(masked)) {
        for (const EncryptedSpan &e : findEncryptedFragments(masked)) {
            atoms.append({e.from, e.to, encryptedChip(e)});
            for (qsizetype i = e.from; i < e.to; ++i)
                masked[i] = u' ';
        }
    }

    // Coloured highlights: `<mark …>` … `</mark>` pairs (docs/SYNTAX.md §11, markdown/highlight.h).
    // The colour is the palette's nearest, never the note's CSS.
    {
        int pair = 0;
        for (const MarkPair &p : findMarkPairs(masked)) {
            const QString tint =
                    p.open.color == HighlightColor::Default ? pal.highlightBackground : highlightTint(p.open.color);
            atoms.append(
                    {p.open.from, p.open.to, u"<span style=\"background-color:"_s + safeColor(tint) + u"\">"_s, pair});
            atoms.append({p.close.from, p.close.to, u"</span>"_s, pair});
            ++pair;
        }
    }

    // Clozes (docs/SYNTAX.md "Flashcards", markdown/cloze.h): the answer tinted as a highlight, the
    // braces, its number and its hint hidden.
    if (masked.contains(u"{{")) {
        int pair = 1 << 20; // apart from the <mark> pairs' numbers
        for (const ClozeSpan &c : findClozes(masked)) {
            atoms.append({c.from, c.textFrom,
                          u"<span style=\"background-color:"_s + safeColor(pal.highlightBackground) + u"\">"_s, pair});
            atoms.append({c.textTo, c.to, u"</span>"_s, pair});
            ++pair;
        }
    }

    // Formulas: $…$ and $$…$$ (docs/SYNTAX.md §11, markdown/math.h). The scan runs
    // on the masked text, so a formula inside a code span or a comment is not one; like emphasis,
    // a formula works in a link label too.
    for (const MathSpan &span : findMathSpans(masked)) {
        atoms.append({span.from, span.to,
                      renderMath(text.sliced(span.contentFrom, span.contentTo - span.contentFrom), span.display)});
    }

    // Macros of extensions: {{ext:silownia/rekord Przysiad}} (docs/SYNTAX.md §13 "Macros",
    // markdown/macros.h) — what the app says they show, escaped; unset, the macro as written. Found
    // in the masked text: never in code or comments; in a link's label too.
    if (m_ctx.macro) {
        for (const MacroSpan &span : findMacros(masked)) {
            const QString href = topLevel ? u"macro:"_s + QString::number(toBody(runs, span.from)) + u'-'
                                                    + QString::number(toBody(runs, span.to))
                                          : QString();
            atoms.append({span.from, span.to,
                          macroHtml(m_ctx.macro(span), span, pal, m_ctx.locale, href, m_ctx.resolvePage)});
        }
    }

    std::optional<TaskStatus> taskStatus;
    if (topLevel) {
        // Line-level syntax: hidden lines (`id::`, `collapsed::`, drawers), property keys, block ids.
        const QList<text::Line> lines = text::splitLines(masked);
        bool inDrawer = false;
        for (qsizetype k = 0; k < lines.size(); ++k) {
            const text::Line &line = lines[k];
            const qsizetype indent = indentOf(line.text).chars;
            const QStringView content = QStringView(line.text).sliced(indent);
            bool hidden = false;
            if (inDrawer) {
                hidden = true;
                inDrawer = !isDrawerEnd(content);
            } else if (k > 0 && isDrawerStart(content) && !isDrawerEnd(content)) {
                hidden = true;
                inDrawer = true;
            } else if (const auto pm = matchPropertyLine(content)) {
                const QString key = pm->key.toLower();
                if (key == u"id" || key == u"collapsed") {
                    hidden = true;
                } else {
                    atoms.append(
                            {line.start + indent, line.start + indent + pm->valueFrom,
                             muted(pal, esc(pm->key) + u':') + (pm->valueFrom == pm->valueTo ? QString() : u" "_s)});
                }
            }
            if (hidden) {
                atoms.append({line.start, line.start + line.text.size() + line.eol.size(), QString()});
                continue;
            }
            if (const auto id = blockIdAtEnd(line.text))
                atoms.append({line.start + id->from, line.start + id->to, QString()});
        }

        // Leading task marker.
        if (const auto marker = taskMarker ? matchTaskMarker(text, masked, 0) : std::nullopt) {
            taskStatus = marker->status;
            QString html;
            if (m_ctx.taskCheckbox) {
                const bool closed = marker->status == TaskStatus::Done || marker->status == TaskStatus::Cancelled;
                html = link(u"task:toggle"_s, closed ? pal.done.foreground : pal.link, taskGlyph(marker->status))
                       + u"&nbsp;"_s;
            }
            atoms.append({marker->from, marker->contentStart, html});
        }

        // "<from>-<to>": the UTF-16 range in the body that a link names (its menu changes it).
        const auto bodyRange = [&](qsizetype from, qsizetype to) -> QString {
            return QString::number(toBody(runs, from)) + u'-' + QString::number(toBody(runs, to));
        };
        // A page link's target exists (RenderContext::resolvePage; unset or no target: it does).
        const auto resolves = [this](const QString &target) {
            return target.isEmpty() || !m_ctx.resolvePage || m_ctx.resolvePage(target).has_value();
        };
        // Links, embeds, block references, URLs, tags. A page link shows its target as written,
        // or what RenderContext::linkTitle makes of it (daily notes by their date).
        lexInline(text, masked, [&](const InlineItem &item) {
            const QStringView source = text.sliced(item.from, item.to - item.from);
            QString html;
            Atom inner; // (a link's plain label: its ranges)
            switch (item.kind) {
            case InlineKind::Wiki: {
                const WikiParts &w = item.wiki;
                QString label = w.display;
                QString fragLabel;
                QString page;
                if (label.isEmpty()) {
                    fragLabel = !w.heading.isEmpty() ? w.heading : !w.blockId.isEmpty() ? u'^' + w.blockId : QString();
                    // [[Page#^id]] reads like ((id)): "Page › the block's text…" — the block of
                    // that page (ids are per page in Obsidian).
                    if (w.heading.isEmpty() && !w.blockId.isEmpty() && m_ctx.linkedBlockText) {
                        if (const auto blockText = m_ctx.linkedBlockText(w.target, w.blockId)) {
                            const QString shown = stripInlineMarkup(*blockText).simplified();
                            if (!shown.isEmpty())
                                fragLabel = elided(shown, MaxBlockLinkText);
                        }
                    }
                    page = shownTarget(m_ctx, w.target);
                    label = page.isEmpty() ? fragLabel : fragLabel.isEmpty() ? page : page + u" › "_s + fragLabel;
                }
                const bool resolved = resolves(w.target);
                // A day of the journal: a day: link naming its range (its menu changes the date).
                const bool day = isDayLink(m_ctx, w);
                const QString href = day ? QString(u"day:"_s + bodyRange(item.from, item.to))
                                         : pageHref(w.target, w.heading, w.blockId);
                // A page in a folder ([[Firma/Adam]]): every path part a link of its own, the
                // parent parts part: links (docs/SYNTAX.md §2 "Path parts").
                const QList<LinkPathPart> parts =
                        m_ctx.resolveLinkPart && !day && w.display.isEmpty() && !w.target.isEmpty() && page == w.target
                                ? linkPathParts(w.target)
                                : QList<LinkPathPart>();
                // The page's icon in front (docs/SYNTAX.md §4 "Page icon and cover").
                if (resolved && !day && !w.target.isEmpty() && m_ctx.pageIcon)
                    html = iconLink(href, pal.link, m_ctx.pageIcon(w.target));
                if (parts.size() < 2) {
                    html += link(href, resolved ? pal.link : pal.unresolved, esc(label));
                    break;
                }
                const QStringView target(w.target);
                for (qsizetype k = 0; k + 1 < parts.size(); ++k) {
                    const LinkPartTarget::Kind kind = m_ctx.resolveLinkPart(w.target, int(k + 1));
                    html += link(linkPartUrl(target, int(k + 1)),
                                 kind == LinkPartTarget::Kind::New ? pal.unresolved : pal.link,
                                 esc(target.sliced(parts[k].from, parts[k].to - parts[k].from)));
                    html += muted(pal, esc(target.sliced(parts[k].to, parts[k + 1].from - parts[k].to)));
                }
                const LinkPathPart &last = parts.constLast();
                QString lastLabel = target.sliced(last.from, last.to - last.from).toString();
                if (!fragLabel.isEmpty())
                    lastLabel += u" › "_s + fragLabel;
                html += link(href, resolved ? pal.link : pal.unresolved, esc(lastLabel));
                break;
            }
            case InlineKind::Embed: {
                const WikiParts &w = item.wiki;
                const QString ext =
                        w.target.contains(u'.') ? w.target.sliced(w.target.lastIndexOf(u'.')).toLower() : QString();
                const bool attachment = !ext.isEmpty() && ext != u".md" && !ext.contains(u'/');
                if (!attachment && m_ctx.hideTransclusions
                    && (!w.target.isEmpty() || !w.heading.isEmpty() || !w.blockId.isEmpty()))
                    break; // shown next to the text by the caller
                QString name = attachment ? w.target : shownTarget(m_ctx, w.target);
                if (!w.heading.isEmpty())
                    name += u" › "_s + w.heading;
                else if (!w.blockId.isEmpty())
                    name += u" › ^"_s + w.blockId;
                html = link(pageHref(w.target, w.heading, w.blockId), resolves(w.target) ? pal.link : pal.unresolved,
                            esc(QString((attachment ? u"📎 "_s : u"⧉ "_s) + name)));
                break;
            }
            case InlineKind::Markdown:
            case InlineKind::Image: {
                const MdDestination &dest = item.dest;
                const QStringView labelText = text.sliced(item.md.textFrom, item.md.textTo - item.md.textFrom);
                QString label = renderInline(labelText, false, depth + 1);
                if (label.isEmpty())
                    label = esc(dest.target);
                if (item.kind == InlineKind::Image)
                    label = u"🖼&nbsp;"_s + label;
                if (hasUrlScheme(dest.target)) {
                    const QString href = externalHref(dest.target);
                    html = href.isEmpty() ? escapeText(source) : link(href, pal.link, label);
                    if (!href.isEmpty())
                        plainLabel(inner, html, label, labelText, item);
                    break;
                }
                const bool resolved = resolves(dest.target);
                const QString href = pageHref(dest.target, dest.heading, dest.blockId);
                if (resolved && item.kind == InlineKind::Markdown && !dest.target.isEmpty() && m_ctx.pageIcon)
                    html = iconLink(href, pal.link, m_ctx.pageIcon(dest.target));
                html += link(href, resolved ? pal.link : pal.unresolved, label);
                plainLabel(inner, html, label, labelText, item);
                break;
            }
            case InlineKind::BlockRef:
            case InlineKind::BlockEmbed: {
                if (item.kind == InlineKind::BlockEmbed && m_ctx.hideTransclusions)
                    break; // shown next to the text by the caller
                auto blockText = m_ctx.blockText ? m_ctx.blockText(item.target) : std::nullopt;
                if (blockText) // the block as the text it shows (a link by its label, no emphasis marks)
                    blockText = stripInlineMarkup(*blockText);
                const QString prefix = item.kind == InlineKind::BlockEmbed ? u"⧉ "_s : QString();
                html = link(u"block:"_s + item.target, blockText ? pal.link : pal.unresolved,
                            esc(QString(prefix + (blockText ? *blockText : u"(("_s + item.target + u"))"_s))));
                break;
            }
            case InlineKind::Url:
            case InlineKind::Autolink: {
                const QString href = externalHref(item.target);
                const QStringView shown =
                        item.kind == InlineKind::Url ? QStringView(item.target) : source.sliced(1, source.size() - 2);
                html = href.isEmpty() ? escapeText(source) : link(href, pal.link, esc(shown));
                break;
            }
            case InlineKind::Tag:
                // A no-break space inside the tint on both sides (as the chips have): the tag reads
                // as a chip, not as highlighted letters, two tags next to each other stay apart, and
                // it never wraps away from its padding. (Qt's HTML parser turns a narrow no-break
                // space, U+202F, into a plain space that collapses, even written as an entity.)
                // A nested tag (#praca/raporty): one chip, every path part a tag: link of its own
                // naming the tag up to it (docs/SYNTAX.md §3 "Tags as page links"). The tint
                // joins them: adjacent spans of one background are one pill (RichTextPills).
                if (const QList<LinkPathPart> parts = linkPathParts(item.target); parts.size() >= 2) {
                    const QString tint = u"style=\"color:"_s + safeColor(pal.tag.foreground)
                                         + u";text-decoration:none;background-color:"_s + safeColor(pal.tag.background)
                                         + u"\">"_s;
                    const QStringView target(item.target);
                    for (qsizetype k = 0; k < parts.size(); ++k) {
                        const bool last = k + 1 == parts.size();
                        html += u"<a href=\""_s + tagHref(target.left(parts[k].to)) + u"\" "_s + tint
                                + (k == 0 ? u"&nbsp;#"_s : QString())
                                + esc(target.sliced(parts[k].from, parts[k].to - parts[k].from))
                                + (last ? u"&nbsp;"_s : QString()) + u"</a>"_s;
                        if (!last) {
                            html += u"<span "_s + tint
                                    + esc(target.sliced(parts[k].to, parts[k + 1].from - parts[k].to)) + u"</span>"_s;
                        }
                    }
                    break;
                }
                html = u"<a href=\""_s + tagHref(item.target) + u"\" style=\"color:"_s + safeColor(pal.tag.foreground)
                       + u";background-color:"_s + safeColor(pal.tag.background) + u";text-decoration:none\">&nbsp;#"_s
                       + esc(item.target) + u"&nbsp;</a>"_s;
                break;
            }
            atoms.append({item.from, item.to, html, -1, false, inner.innerHtmlFrom, inner.innerHtmlTo, inner.innerFrom,
                          inner.innerTo});
        });

        // Metadata tokens as chips.
        const auto human = [&](const Token &t) { return dates::formatHuman(t.spec(), m_ctx.locale, m_ctx.today); };
        const bool open = taskStatus && isOpenStatus(*taskStatus);
        const auto overdue = [&](QDate date) { return open && m_ctx.today.isValid() && date < m_ctx.today; };
        // With RenderContext::dateLinks a chip is a <scheme><from>-<to> link: its menu changes the token.
        const auto menuChip = [&](QStringView scheme, qsizetype from, qsizetype to, const ChipColors &c,
                                  const QString &label) {
            return m_ctx.dateLinks ? linkChip(scheme + bodyRange(from, to), c, label) : chip(c, label);
        };
        // A date token's own chip: a date: link with RenderContext::dateLinks.
        const auto dateChip = [&](const Token &tok, const ChipColors &c, QStringView emoji) {
            return menuChip(u"date:", tok.from, tok.to, c, emoji + u' ' + human(tok));
        };
        for (const Token &tok : findTokens(masked)) {
            const QStringView source = text.sliced(tok.from, tok.to - tok.from);
            QString html;
            qsizetype to = tok.to;
            switch (tok.kind) {
            case TokenKind::Due: html = dateChip(tok, overdue(tok.date) ? pal.overdue : pal.due, u"📅"); break;
            case TokenKind::Scheduled: html = dateChip(tok, pal.scheduled, u"⏳"); break;
            case TokenKind::Start: html = dateChip(tok, pal.neutral, u"🛫"); break;
            case TokenKind::Created: html = dateChip(tok, pal.neutral, u"➕"); break;
            case TokenKind::Done: html = dateChip(tok, pal.done, u"✅"); break;
            case TokenKind::Cancelled: html = dateChip(tok, pal.done, u"❌"); break;
            case TokenKind::Recurrence: {
                // Only a rule that parses is a chip (the longest one at the start of the text
                // after 🔁: "🔁 co tydzień kupić mleko" -> chip + text); anything else stays text.
                // Its recur: link names the rule's range.
                const auto rule = recurrencePrefix(masked, tok);
                if (!rule)
                    continue;
                html = menuChip(u"recur:", tok.from, rule->second, pal.recurrence,
                                u"🔁 "_s + dates::formatRecurrence(rule->first, m_ctx.locale));
                to = rule->second;
                break;
            }
            case TokenKind::Reminder:
            case TokenKind::ReminderCompat:
                // docs/UI.md: ⏰ reminders, a bell for alarms.
                html = linkChip(u"reminder:"_s + bodyRange(tok.from, tok.to), tok.alarm ? pal.alarm : pal.reminder,
                                reminderChipLabel(tok.spec(), tok.alarm, m_ctx.locale, m_ctx.today));
                break;
            case TokenKind::Priority:
                // A prio: link with RenderContext::dateLinks, not underlined (the emoji looks the same).
                html = m_ctx.dateLinks ? QString(u"<a href=\"prio:"_s + bodyRange(tok.from, tok.to)
                                                 + u"\" style=\"color:"_s + safeColor(pal.muted)
                                                 + u";text-decoration:none\">"_s + esc(source) + u"</a>"_s)
                                       : esc(source);
                break;
            case TokenKind::LogseqPriority:
                html = menuChip(u"prio:", tok.from, tok.to, pal.neutral, source.sliced(2, 1).toString());
                break;
            case TokenKind::DependsOn:
                if (m_ctx.taskDependency) {
                    // One chip per id: the task it waits for, a link to it (SYNTAX §5).
                    QStringList chips;
                    for (QStringView part : QStringView(tok.value).split(u',')) {
                        const QString id = part.trimmed().toString();
                        if (id.isEmpty())
                            continue;
                        const auto dep = m_ctx.taskDependency(id);
                        const QString href = u"taskdep:"_s + id;
                        if (!dep) {
                            chips.append(linkChip(href, ChipColors{pal.unresolved, pal.neutral.background},
                                                  u"⛔ "_s + id + u'?'));
                            continue;
                        }
                        const QString label = dep->text.simplified();
                        chips.append(linkChip(href, dep->open ? pal.overdue : pal.done,
                                              u"⛔ "_s + (label.isEmpty() ? id : elided(label, MaxDependencyText))));
                    }
                    html = chips.join(u' ');
                    break;
                }
                [[fallthrough]];
            case TokenKind::TaskId:
            case TokenKind::OnCompletion: html = muted(pal, esc(source)); break;
            case TokenKind::Planning:
                if (tok.field == TokenKind::Due)
                    html = chip(overdue(tok.date) ? pal.overdue : pal.due, u"📅 "_s + human(tok));
                else
                    html = chip(pal.scheduled, u"⏳ "_s + human(tok));
                if (const auto rule = dates::repeaterToRule(tok.repeater))
                    html += u' ' + chip(pal.recurrence, u"🔁 "_s + dates::formatRecurrence(*rule, m_ctx.locale));
                break;
            }
            atoms.append({tok.from, to, html});
        }

        // Footnote references [^1]. The end found for one "[^" is the end of every later one before
        // it, and only kept references get their html: hostile "[^[^[^…" stays linear.
        qsizetype stop = 0; // the first ']' or space at or after the start of the last scan
        for (qsizetype i = masked.indexOf(u"[^"); i >= 0; i = masked.indexOf(u"[^", i + 2)) {
            if (stop < i + 2) {
                stop = i + 2;
                while (stop < masked.size() && masked.at(stop) != u']' && !masked.at(stop).isSpace())
                    ++stop;
            }
            if (stop > i + 2 && charAt(masked, stop) == u']' && charAt(masked, stop + 1) != u':')
                atoms.append({.from = i, .to = stop + 1, .footnote = true});
        }
    }

    // Backslash escapes; a backslash at the end of a line is a hard line break (hidden).
    for (qsizetype i = 0; i + 1 < masked.size(); ++i) {
        if (masked[i] == u'\\' && isAsciiPunct(masked[i + 1])) {
            atoms.append({i, i + 2, esc(QStringView(text).sliced(i + 1, 1))});
            ++i;
        } else if (masked[i] == u'\\' && isLineBreak(masked[i + 1])) {
            atoms.append({i, i + 1, QString()});
        }
    }

    // The earliest (then longest) atom wins; atoms overlapping a kept one are dropped.
    std::ranges::sort(atoms,
                      [](const Atom &a, const Atom &b) { return a.from != b.from ? a.from < b.from : a.to > b.to; });
    QList<Atom> kept;
    qsizetype end = 0;
    for (Atom &a : atoms) {
        if (a.from >= end && a.to > a.from) {
            end = a.to;
            kept.append(std::move(a));
        }
    }
    // A mark tag whose partner went with another construct (`[a <mark>b](x) c</mark>`) is text.
    QHash<int, int> markTags;
    for (const Atom &a : std::as_const(kept)) {
        if (a.pair >= 0)
            ++markTags[a.pair];
    }
    for (Atom &a : kept) {
        if (a.footnote) // [^1]: the text between "[^" and "]" as a superscript
            a.html = u"<sup>"_s + esc(text.sliced(a.from + 2, a.to - a.from - 3)) + u"</sup>"_s;
        else if (a.pair >= 0 && markTags.value(a.pair) != 2)
            a.html = escapeText(text.sliced(a.from, a.to - a.from));
    }
    QList<Piece> pieces = buildPieces(text, kept);
    processEmphasis(pieces, m_ctx.palette);
    return assemble(text, pieces, Trace{depth == 0 ? trace : nullptr, &runs});
}

namespace {

/// `body` holds HTML comments and white space only (and at least one comment).
bool onlyHtmlComments(QStringView body)
{
    qsizetype i = 0;
    bool any = false;
    while (i < body.size()) {
        if (body[i].isSpace()) {
            ++i;
            continue;
        }
        if (!body.sliced(i).startsWith(u"<!--"))
            return false;
        const qsizetype close = body.indexOf(u"-->", i + 4);
        if (close < 0)
            return false;
        i = close + 3;
        any = true;
    }
    return any;
}

} // namespace

QString InlineRenderer::renderBlock(QStringView body, BlockKind kind) const
{
    QString html = renderBlockImpl(body, kind, nullptr);
    if (const RenderObserver observer = g_observer.load(std::memory_order_relaxed))
        observer(*this, body, kind, html);
    return html;
}

QString InlineRenderer::renderBlockImpl(QStringView body, BlockKind kind, QList<HtmlSourceAnchor> *trace) const
{
    const QList<text::Line> lines = text::splitLines(body);
    // The lines from `from` on without their quote prefixes (bullets shown as "•"), plus the
    // runs mapping the result back to the body.
    const auto stripQuotes = [&](qsizetype from, SourceRuns &runs) {
        // Lines of a display formula between `$$` lines (SYNTAX §11) keep their "- " / "+ ".
        QList<bool> formula(lines.size(), false);
        const auto unquoted = [&](qsizetype k) {
            const QStringView t = QStringView(lines[k].text);
            return t.sliced(quotePrefixOf(t).length).trimmed();
        };
        for (qsizetype k = from; k < lines.size(); ++k) {
            if (unquoted(k) != u"$$")
                continue;
            qsizetype j = k + 1;
            while (j < lines.size() && !unquoted(j).isEmpty() && unquoted(j) != u"$$")
                ++j;
            if (j == lines.size() || unquoted(j) != u"$$")
                continue; // no closing line before a blank one: text
            for (qsizetype m = k + 1; m < j; ++m)
                formula[m] = true;
            k = j;
        }
        QString out;
        for (qsizetype k = from; k < lines.size(); ++k) {
            if (k > from)
                out += u'\n';
            QStringView t = QStringView(lines[k].text);
            const qsizetype q = quotePrefixOf(t).length;
            t = t.sliced(q);
            const qsizetype lineStart = lines[k].start + q;
            runs.append({out.size(), lineStart});
            if (const auto lm = formula[k] ? std::nullopt : matchListMarker(t); lm && !lm->ordered) {
                out += t.first(lm->indent.chars) + u"• "_s;
                runs.append({out.size(), lineStart + lm->contentStart});
                out += t.sliced(lm->contentStart);
            } else {
                out += t;
            }
        }
        return out;
    };
    switch (kind) {
    case BlockKind::ListItem: return renderInline(body, true, 0, {}, true, trace);
    case BlockKind::Paragraph: return renderInline(body, true, 0, {}, false, trace);
    case BlockKind::Heading: {
        const QString first = lines.first().text;
        if (const auto atx = matchAtxHeading(first)) {
            QString title = first.sliced(atx->prefixLength);
            // Closing sequence: `(?:^|[ \t]+)#+[ \t]*$`
            qsizetype e = trimEndBlanks(title).size();
            qsizetype k = e;
            while (k > 0 && title[k - 1] == u'#')
                --k;
            if (k < e && (k == 0 || isSpaceOrTab(title[k - 1])))
                title = trimEndBlanks(QStringView(title).first(k)).toString();
            return renderInline(title, true, 0, {{0, atx->prefixLength}}, false, trace);
        }
        // Setext: the lines above the underline (line breaks normalised to "\n").
        QString text;
        SourceRuns runs;
        for (qsizetype k = 0; k + 1 < lines.size(); ++k) {
            if (k > 0)
                text += u'\n';
            runs.append({text.size(), lines[k].start});
            text += lines[k].text;
        }
        return renderInline(runs.isEmpty() ? body : QStringView(text), true, 0, runs, false, trace);
    }
    case BlockKind::Quote: {
        SourceRuns runs;
        const QString text = stripQuotes(0, runs);
        return renderInline(text, true, 0, runs, false, trace);
    }
    case BlockKind::Callout: {
        QStringView first = QStringView(lines.first().text);
        const qsizetype q = quotePrefixOf(first).length;
        first = first.sliced(q);
        QString title;
        qsizetype titleStart = q;
        if (const auto header = matchCalloutHeader(first)) {
            title = first.sliced(header->titleStart).toString();
            titleStart += header->titleStart;
            if (title.trimmed().isEmpty() && !header->type.isEmpty())
                title = header->type.first(1).toUpper() + header->type.sliced(1);
        } else {
            title = first.toString();
        }
        SourceRuns runs;
        const QString rest = stripQuotes(1, runs);
        QList<HtmlSourceAnchor> restAnchors;
        QList<HtmlSourceAnchor> titleAnchors;
        const QString restHtml = renderInline(rest, true, 0, runs, false, trace ? &restAnchors : nullptr);
        const QString titleHtml =
                renderInline(title, true, 0, {{0, titleStart}}, false, trace ? &titleAnchors : nullptr);
        QString out = u"<b>"_s + titleHtml + u"</b>"_s;
        const qsizetype restAt = out.size() + 5;
        if (!restHtml.isEmpty())
            out += u"<br/>"_s + restHtml;
        if (trace) {
            for (const HtmlSourceAnchor &a : std::as_const(titleAnchors))
                trace->append({a.htmlFrom + 3, a.htmlTo + 3, a.sourceFrom, a.sourceTo});
            if (!restHtml.isEmpty()) {
                for (const HtmlSourceAnchor &a : std::as_const(restAnchors))
                    trace->append({a.htmlFrom + restAt, a.htmlTo + restAt, a.sourceFrom, a.sourceTo});
            }
        }
        return out;
    }
    case BlockKind::Rule: return u"<hr/>"_s;
    case BlockKind::Html:
        // Nothing but HTML comments — an Obsidian Spaced Repetition plugin's scheduling comment on
        // its own line (`<!--SR:!2026-11-20,3,250-->`, docs/SYNTAX.md "Flashcards") — is hidden as
        // a comment inside a line is.
        if (onlyHtmlComments(body))
            return QString();
        break;
    case BlockKind::Code:
    case BlockKind::Table:
    case BlockKind::Frontmatter: {
        const QString html = esc(body);
        if (trace && !html.isEmpty())
            trace->append({5, 5 + html.size(), 0, body.size()});
        return u"<pre>"_s + html + u"</pre>"_s;
    }
    }
    if (trace) {
        const QList<Range> none;
        traceText(body, 0, body.size(), 0, Trace{trace, &none});
    }
    return escapeText(body);
}

QString InlineRenderer::linkUrlAt(QStringView text, qsizetype position) const
{
    if (position < 0 || position > text.size())
        return {};
    // The text as renderInline() reads it: code spans and comments blanked, formulas first when
    // they start first.
    const QString masked = maskInline(text);
    const auto wikiUrl = [&](const InlineItem &item) -> QString {
        const WikiParts &w = item.wiki;
        const QString page = pageHref(w.target, w.heading, w.blockId);
        // Path parts as render() links them: a wiki link without display text whose target is
        // shown as written (not a day: link, not renamed by RenderContext::linkTitle).
        if (item.kind != InlineKind::Wiki || !m_ctx.resolveLinkPart || !w.display.isEmpty() || w.target.isEmpty()
            || isDayLink(m_ctx, w) || shownTarget(m_ctx, w.target) != w.target)
            return page;
        const QList<LinkPathPart> parts = linkPathParts(w.target);
        if (parts.size() < 2)
            return page;
        // Where the target is written: the inner text before '|' and '#', without the blanks
        // parseWikiInner() trimmed.
        qsizetype start = item.from + 2;
        while (start < item.to && text[start].isSpace())
            ++start;
        for (qsizetype k = 0; k + 1 < parts.size(); ++k) {
            if (position >= start + parts[k].from && position <= start + parts[k].to)
                return linkPartUrl(w.target, int(k + 1));
        }
        return page;
    };
    // A tag at the caret: a parent part names the tag up to it, as a click on it does; "#" and "#[["
    // belong to the first part, the rest to the whole tag.
    const auto tagUrl = [&](const InlineItem &item) -> QString {
        const QList<LinkPathPart> parts = linkPathParts(item.target);
        qsizetype start = item.from + 1;
        if (text.sliced(start).startsWith(u"[["))
            start += 2;
        while (start < item.to && text[start].isSpace())
            ++start;
        for (qsizetype k = 0; k + 1 < parts.size(); ++k) {
            if (position <= start + parts[k].to)
                return tagHref(QStringView(item.target).left(parts[k].to));
        }
        return tagHref(item.target);
    };
    QString url;
    lexInlineOutsideMath(text, masked, findMathSpans(masked), [&](const InlineItem &item) {
        if (position < item.from || position > item.to)
            return;
        QString found;
        switch (item.kind) {
        case InlineKind::Wiki:
        case InlineKind::Embed: found = wikiUrl(item); break;
        case InlineKind::Markdown:
        case InlineKind::Image:
            found = hasUrlScheme(item.dest.target) ? externalHref(item.dest.target)
                                                   : pageHref(item.dest.target, item.dest.heading, item.dest.blockId);
            break;
        case InlineKind::BlockRef:
        case InlineKind::BlockEmbed: found = u"block:"_s + item.target; break;
        case InlineKind::Url:
        case InlineKind::Autolink: found = externalHref(item.target); break;
        case InlineKind::Tag: found = tagUrl(item); break;
        }
        // In order: the construct starting at `position` comes after the one ending there.
        if (!found.isEmpty())
            url = found;
    });
    return url;
}

QString taskTimeLabel(qint64 clockedSeconds, const QDateTime &clockStart, dates::UiLocale locale)
{
    QString time;
    if (clockedSeconds > 0)
        time = formatSpentTime(clockedSeconds);
    if (clockStart.isValid()) {
        const QString since =
                (locale == dates::UiLocale::Polish ? u"od "_s : u"since "_s) + clockStart.time().toString(u"HH:mm"_s);
        time = time.isEmpty() ? since : time + u" + "_s + since;
    }
    return time;
}

QString taskChipsHtml(int done, int total, qint64 clockedSeconds, const QDateTime &clockStart, const Palette &palette,
                      dates::UiLocale locale)
{
    QStringList chips;
    if (total > 0)
        chips.append(chip(done >= total ? palette.done : palette.neutral, u"%1/%2"_s.arg(done).arg(total)));
    const QString time = taskTimeLabel(clockedSeconds, clockStart, locale);
    if (!time.isEmpty())
        chips.append(chip(clockStart.isValid() ? palette.reminder : palette.neutral, u"⏱ "_s + time));
    return chips.join(u' ');
}

} // namespace brulion::markdown
