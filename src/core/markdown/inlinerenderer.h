// InlineRenderer — renders a block body (inline Markdown of the Brulion dialect, docs/SYNTAX.md)
// to the Qt rich-text HTML subset shown by QML `Text { textFormat: Text.RichText }`. Part of the
// markdown module — see markdown/markdown.h for the module overview.
//
// Security: notes come from anywhere, so everything that is not recognised syntax is escaped —
// raw HTML in a note is shown as text, never interpreted. The output only contains <b>, <i>,
// <s>, <code>, <sup>, <sub>, <br/>, <span style>, <a href> (and <a name> for a page's app icon)
// and <hr/> (renderBlock) with attribute values built by the renderer; a `<mark>` of the note is
// a span tinted with one of the fixed highlight colours (markdown/highlight.h), never its CSS. No
// <img> is ever emitted (embeds and images become placeholder links, the editor delegate shows
// the pictures), so rendering never loads anything.
//
// Links (handled by the QML delegate's onLinkActivated):
//   page:<target>[#<heading> | #^<id>]  wiki links, embeds, relative Markdown links
//                                        (target and fragment percent-encoded, as written)
//   part:<k>:<target>                    part k (1 … n−1) of a page link's target split into
//                                        path parts (RenderContext::resolveLinkPart): the whole
//                                        target percent-encoded as written, without its fragment
//                                        ([[Firma/Adam cośtam]] -> part:1:Firma%2FAdam%20co%C5%9Btam)
//   tag:<name>                           #tags (percent-encoded, without '#'); #a/b is one chip of
//                                        two links, tag:a and tag:a%2Fb
//   block:<id>                           ((id)) block references and !((id)) block embeds
//   ext:<url>                            http(s)/mailto URLs only (other schemes stay text)
//   task:toggle                          the leading task checkbox (RenderContext::taskCheckbox)
//   reminder:<from>-<to>                 a ⏰ / ⏰! / (@…) chip: UTF-16 range of the token in the text
//                                        passed to render() / the body passed to renderBlock()
//   date:<from>-<to>                     a 📅 ⏳ 🛫 ➕ ✅ ❌ chip, the same range (only with
//                                        RenderContext::dateLinks)
//   macro:<from>-<to>                    a macro's placeholder (RenderContext::macro: not approved,
//                                        off, unknown, failed), the macro's range in the body
#pragma once

#include "dates/names.h"
#include "markdown/inline.h"
#include "markdown/macros.h"
#include "markdown/pagelook.h"
#include "markdown/renderedtext.h"
#include "types.h"

#include <QDate>
#include <QDateTime>
#include <QString>
#include <QStringView>

#include <functional>
#include <optional>
#include <utility>

namespace brulion::markdown {

/// Text and background colour of a chip. Colours are CSS colour strings accepted by Qt rich
/// text, e.g. QColor::name(QColor::HexArgb) ("#AARRGGBB") or "#RRGGBB".
struct ChipColors {
    QString foreground;
    QString background;
};

/// Colours used by the renderer (defaults: the light theme of docs/UI.md / Theme.qml).
struct Palette {
    QString link = QStringLiteral("#2c6aa3");
    QString unresolved = QStringLiteral("#7a5ea3"); ///< links to pages that do not exist yet
    QString muted = QStringLiteral("#535a6a");      ///< property keys, Obsidian Tasks ids
    QString codeBackground = QStringLiteral("#f3eee2");
    QString highlightBackground = QStringLiteral("#61f2b33d"); ///< ==highlight==
    ChipColors tag{QStringLiteral("#2b5f8f"), QStringLiteral("#299fc3e6")};
    ChipColors due{QStringLiteral("#2b5f8f"), QStringLiteral("#299fc3e6")};
    ChipColors overdue{QStringLiteral("#b23c31"), QStringLiteral("#1fe2574c")};
    ChipColors scheduled{QStringLiteral("#6a4f93"), QStringLiteral("#1f7a5ea3")};
    ChipColors reminder{QStringLiteral("#7a4f00"), QStringLiteral("#3df2b33d")};
    ChipColors alarm{QStringLiteral("#1f2430"), QStringLiteral("#f2b33d")};
    ChipColors recurrence{QStringLiteral("#2a6e44"), QStringLiteral("#1f3f8f5a")};
    ChipColors done{QStringLiteral("#535a6a"), QStringLiteral("#0f1f2430")};
    ChipColors neutral{QStringLiteral("#535a6a"), QStringLiteral("#0f1f2430")};
};

/// A `⛔ id` as the renderer shows it (RenderContext::taskDependency).
struct TaskDependencyView {
    QString text;      ///< plain text of the task carrying `🆔 id` (the first one)
    bool open = false; ///< it is not done or cancelled: it blocks
};

/// What RenderContext::inlineCalc gives for an expression it cannot evaluate.
inline constexpr QStringView InlineCalcError = u"#ERR";

/// What an inline Dataview query shows (RenderContext::inlineQuery).
struct InlineQueryView {
    /// The value as inline Markdown (rendered like the block's text — links, tags — without inline
    /// calculations and queries; plain text in a chip, as a calculation's result); "" with an error.
    QString markdown;
    QString text; ///< the value as plain text (the chip's)
    /// Why it has no value ("Unknown function “foo()”."): a muted error chip; "" for a value.
    QString error;
};

/// Everything the renderer needs besides the text. All callbacks are optional.
struct RenderContext {
    /// Page link target (as written, e.g. "Projekty/Dom") -> resolved vault path, or nullopt
    /// when the page does not exist (the link gets Palette::unresolved). Unset: all resolved.
    std::function<std::optional<QString>(const QString &target)> resolvePage;
    /// Block id -> the referenced block's text (shown escaped), nullopt when unknown: `((id))`
    /// shows it.
    std::function<std::optional<QString>(const QString &id)> blockText;
    /// `[[target#^id]]` -> the text of the block that link leads to: block `id` of the page
    /// `target` names ("": the page being rendered) — Obsidian ids are the page's own, another
    /// page may have the same id — else, moved to another page, the notebook's block with that id;
    /// nullopt when unknown. A link without an alias shows "Page › " and the first 60 characters
    /// (escaped); unset or unknown: "Page › ^id".
    std::function<std::optional<QString>(const QString &target, const QString &id)> linkedBlockText;
    /// Task dependencies (docs/SYNTAX.md §5): the task carrying `🆔 id`, nullopt when no task has
    /// it. Set: `⛔ a,b` is one `taskdep:<id>` link chip per id — "⛔ " and the first 40 characters
    /// of that task's text, in the overdue colours while it is open and the done ones' after;
    /// "⛔ id?" in the unresolved colour for a missing id. Unset: the token as muted text.
    std::function<std::optional<TaskDependencyView>(const QString &id)> taskDependency;
    /// Inline calculation `= expr` -> result text (InlineCalcError when it cannot be evaluated); an
    /// empty result shows the code as written.
    std::function<QString(const QString &expr)> inlineCalc;
    /// Inline Dataview query `= expr` (docs/SYNTAX.md §10 "Inline queries") -> what it shows, asked
    /// only when inlineCalc gave no value (nothing or InlineCalcError): the calculator comes first.
    /// nullopt: no Dataview expression or no value (the calculator's answer stays).
    std::function<std::optional<InlineQueryView>(const QString &expr)> inlineQuery;
    /// A macro of an extension, `{{ext:silownia/rekord Przysiad}}` (markdown/macros.h, docs/SYNTAX.md
    /// §13 "Macros") -> what it shows: its pieces (text in a tone, bold, a `page:` link, code —
    /// always escaped), "—" when it gave nothing; a placeholder while it is computed ("…"), and a
    /// `macro:<from>-<to>` chip naming its range when its extension waits for approval on this
    /// device, is off, is unknown or failed (the editor's menu on it), or the page has too many.
    /// Unset (exports, the clipboard's HTML, brulion-cli): the macro as written.
    std::function<MacroView(const MacroSpan &macro)> macro;
    /// Text shown for a wiki link or page embed without an alias, from its target as written
    /// (`[[2026-10-13]]` -> "wt 13 paź", see journalLinkTitle()); nullopt / unset: the target as
    /// written. Display only — the link and its `page:` URL keep the target.
    std::function<std::optional<QString>(const QString &target)> linkTitle;
    QDate today; ///< for "dziś"/"jutro" and overdue due dates (invalid: absolute dates)
    dates::UiLocale locale = dates::UiLocale::Polish;
    Palette palette;
    /// Render a leading task marker ("[ ] ", "TODO ") as a clickable task:toggle glyph; when
    /// false it is hidden (the delegate draws its own checkbox).
    bool taskCheckbox = true;
    /// Embedded pages, sections and blocks (`![[Page]]`, `![[Page#Heading]]`, `![[Page#^id]]`,
    /// `!((id))`) are shown by the caller next to the text (the editor's embed frames): their
    /// syntax is hidden instead of rendered as a placeholder link. Attachment embeds
    /// (`![[photo.png]]`) still render as links.
    bool hideTransclusions = false;
    /// Date chips (📅 ⏳ 🛫 ➕ ✅ ❌, not Logseq planning lines) are `date:<from>-<to>` links naming
    /// their token, as reminders are (`reminder:<from>-<to>`, always), the 🔁 chip a
    /// `recur:<from>-<to>` link (the range ends with the rule) and priorities (🔺 ⏫ 🔼 🔽 ⏬, Logseq
    /// `[#A]`) `prio:<from>-<to>` links — their menus change the token (markdown/tokenedit.h);
    /// otherwise plain chips and text. Ranges are positions in the rendered body (UTF-16).
    bool dateLinks = false;
    /// Wiki links to a daily note (`[[2026-10-20]]`, journalDateFromLinkTarget() with
    /// `journalConfig`; not with a `#heading` / `#^id`) are `day:<from>-<to>` links naming the
    /// link's range — the block editor's date menu on them — instead of `page:` links.
    bool dayLinks = false;
    /// The icon of the page a link leads to (its target as written; docs/SYNTAX.md §4 "Page icon
    /// and cover"), shown in front of a wiki link or a Markdown link to a note that resolves (not a
    /// day: link): an emoji as text, an app icon as an anchor `<a name="brulion-icon:<name>">` with
    /// three no-break spaces that RichTextPills draws the icon over. Unset or None: nothing.
    std::function<PageIcon(const QString &target)> pageIcon;
    /// The vault's journal settings for `dayLinks`.
    VaultConfig journalConfig;
    /// Path parts of page links (docs/SYNTAX.md §2 "Path parts"): what parent part `part` (1-based)
    /// of the link target `target` (as written) opens — the colour of that part (New: unresolved).
    /// Set: a wiki link without display text whose target splits (linkPathParts()) and is shown as
    /// written (not renamed by linkTitle, not a day: link) is shown as one part: link per parent
    /// part, a muted separator (the text between the parts as written), and the link itself for
    /// the last part. Unset (exports, the clipboard's HTML, brulion-cli): one link as before.
    std::function<LinkPartTarget::Kind(const QString &target, int part)> resolveLinkPart;
};

/// The chips shown after a task's text (docs/UI.md "Tasks: dependencies, subtasks and time"): its
/// subtask progress "3/5" (markdown::subtaskProgress(); the done colours once all are done; none
/// for total 0) and its clocked time "⏱ 1 h 05 min", with a running clock "⏱ od 10:00" ("since"
/// in English) after it. "" when there is nothing to show. Static: a running clock's chip names
/// its start, so it needs no redraw while it runs.
/// The time part of those chips without the ⏱: "1 h 05 min", "od 10:00", "25 min + od 10:00"; "" for
/// none.
QString taskTimeLabel(qint64 clockedSeconds, const QDateTime &clockStart,
                      dates::UiLocale locale = dates::UiLocale::Polish);
QString taskChipsHtml(int done, int total, qint64 clockedSeconds, const QDateTime &clockStart,
                      const Palette &palette = Palette(), dates::UiLocale locale = dates::UiLocale::Polish);

/// The part: URL of part `part` (1-based, a parent part) of the page-link target `target`.
QString linkPartUrl(QStringView target, int part);

/// A part: URL taken apart (parseLinkPartUrl()).
struct LinkPartUrl {
    QString target; ///< the link's target as written (decoded)
    int part = 0;   ///< 1 … linkPathParts(target).size() − 1
    QString prefix; ///< target.left(parts[part − 1].to): "Firma", "A/B"
};
/// A part: URL taken apart. nullopt for anything else and for a malformed one: no ':' after the
/// number; a number that is not 1 … 9999 written without a leading zero; a target that does not
/// split (linkPathParts() empty) or has no such parent part.
std::optional<LinkPartUrl> parseLinkPartUrl(QStringView url);

/// A RenderContext::linkTitle for daily notes: a link naming a day (journalDateFromLinkTarget():
/// `[[2026-10-13]]`, the vault's journalFileFormat) shows that date as dates::formatDateShort()
/// does — "wt 13 paź" ("Tue, Oct 13"), with the year when it is not `today`'s year ("13 paź
/// 2025"; an invalid `today`: always). Any other target: nullopt (shown as written).
std::function<std::optional<QString>(const QString &target)> journalLinkTitle(const VaultConfig &config,
                                                                              dates::UiLocale locale, QDate today);

class InlineRenderer {
public:
    InlineRenderer() = default;
    explicit InlineRenderer(RenderContext context);

    const RenderContext &context() const { return m_ctx; }
    void setContext(RenderContext context) { m_ctx = std::move(context); }

    /// Render inline Markdown (one or more lines, e.g. BlockEntry::body of a list item or a
    /// paragraph): **bold**, *italic*, ~~strike~~, ==highlight==, `code`, links, tags, block
    /// references, embeds (placeholders), task tokens as chips, reminders as amber chips,
    /// `key:: value` with a muted key; formulas (`$…$`, `$$…$$`; `\(` and `\[` are escaped brackets)
    /// as rich text (markdown/math.h); block ids, `id::`/`collapsed::` lines, Logseq drawers and
    /// %%comments%% are hidden; line breaks become <br/>. Polish typography: the space after a
    /// one-letter word (a, i, o, u, w, z — "w domu", "i dalej") is a no-break space (U+00A0) in
    /// the output, so such a word never ends a line (display only; the note keeps its spaces).
    QString render(QStringView text) const;

    /// Render a whole block body of the given kind: heading markers, quote prefixes and the
    /// callout header syntax are removed first (callout title in bold); code, tables, HTML and
    /// frontmatter are shown as escaped preformatted text; a rule is <hr/>. Only a list item's
    /// leading `[ ]` / `TODO` is a task marker (SYNTAX §5, like parseNote()); in a paragraph,
    /// heading, quote or callout it is shown as text. render() always treats it as a marker, so
    /// paragraphs should go through renderBlock().
    QString renderBlock(QStringView body, BlockKind kind) const;

    /// HTML-escape plain text for rich text (& < > " escaped, line breaks as <br/>).
    static QString escape(QStringView text);

    /// render() / renderBlock() with the source range of each piece of the HTML (positions in
    /// `text` / `body`): verbatim text character by character, every construct (a link, a chip, an
    /// escape, a delimiter left as text) as a whole; hidden syntax has none. The HTML is exactly
    /// render()'s / renderBlock()'s.
    TracedHtml renderTraced(QStringView text) const;
    TracedHtml renderBlockTraced(QStringView body, BlockKind kind) const;
    /// render() / renderBlock() as RenderedText (markdown/renderedtext.h) with its source map:
    /// runsToHtml() of it is render()'s HTML.
    RenderedText renderRuns(QStringView text) const;
    RenderedText renderBlockRuns(QStringView body, BlockKind kind) const;

    /// Called with every render() and renderBlock() (`kind` nullopt for render()) and its HTML —
    /// for tests only (the parity test checks renderRuns against every rendering of the renderer
    /// tests). nullptr (the default): none.
    using RenderObserver = void (*)(const InlineRenderer &renderer, QStringView text, std::optional<BlockKind> kind,
                                    const QString &html);
    static void setRenderObserver(RenderObserver observer);

    /// `html` (this renderer's output) with the links whose href is `href` underlined: anchors as
    /// links are written — `<a href="H" style="color:C;text-decoration:none">`, the colour value
    /// without ';' — get `text-decoration:underline`. Chips (no colour), tags (a background) and
    /// everything else stay as they are; "" or an href not in the text: `html` unchanged. The hover
    /// and press feedback of rendered text (docs/UI.md "Links in rendered text").
    static QString withHoveredLink(QStringView html, QStringView href);

    /// `html` (this renderer's output) with each occurrence of `query` (text/find.h, the three
    /// options as FindOptions) in its shown text on a tinted
    /// span (`background-color:<color>`, kind "box" for RichTextPills): the find bar's highlights
    /// (docs/UI.md "Find and replace"). Text only: tags and their attributes are never looked at, an
    /// entity counts as the character it shows and is never cut, a `<br/>` is a line break (nothing
    /// matches across it); a match across inline tags ("**a** b") gets a span per piece. Empty query
    /// or no match: `html` unchanged. `textColor` (optional): the matched words' own ink on that
    /// tint (`;color:<textColor>`) — a search result's excerpt is in a muted ink that falls under
    /// 4.5:1 on the tint (UX benchmark round 5: #A9A9B1 on #5A4723, 3.8:1).
    static QString withFindHighlight(QStringView html, QStringView query, bool matchCase, bool matchDiacritics,
                                     bool wholeWord, QStringView color, QStringView textColor = {});

    /// The URL a click on the construct at `position` (UTF-16, 0 … size) of `text` follows, as
    /// render() links it: a parent part of a page link (`part:`, when resolveLinkPart splits it —
    /// the caret on the part's text or right after it, before its '/'); `page:` for the rest of a
    /// wiki link (brackets, the last part, the fragment, a display text), an embed, a Markdown link
    /// to a note, and a link to a day (its page: link here, never day:); tag:, block:, ext:
    /// (allowed schemes only); "" outside links and in inline code, comments and formulas.
    /// Positions are inclusive at both ends of a construct; the one that starts at `position`
    /// wins over one that ends there. The keyboard's "follow the link at the caret" (Alt+Enter).
    QString linkUrlAt(QStringView text, qsizetype position) const;

private:
    /// Verbatim runs of a text derived from a block body: {position in the text, position in the
    /// body} in increasing order (empty: the text is the body). Maps `reminder:` ranges back.
    using SourceRuns = QList<std::pair<qsizetype, qsizetype>>;

    /// `taskMarker`: a leading task marker is recognised (list item bodies only). `trace`: the
    /// source anchors of the top-level HTML (positions in the body, through `runs`).
    QString renderInline(QStringView text, bool topLevel, int depth, const SourceRuns &runs = {},
                         bool taskMarker = true, QList<HtmlSourceAnchor> *trace = nullptr) const;
    QString renderBlockImpl(QStringView body, BlockKind kind, QList<HtmlSourceAnchor> *trace) const;

    RenderContext m_ctx;
};

} // namespace brulion::markdown
