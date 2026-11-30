// Pure helpers of the block editor (no QObject, no QML): how a block of a BlockDocument is shown
// and edited inline, token edits for reminders/dates/recurrence, slash command texts and the
// detection of autocompletion triggers while typing. Everything is "text in -> text out" and
// unit-tested in tests/app/editor/tst_editor_blocktext.cpp.
//
// Inline editing never shows the parts of a block's body that the delegate draws itself:
//   * the task marker of a list item ("[ ] ", "TODO ") — the delegate draws a checkbox;
//   * the opening and closing fence lines of code/calc/query/math blocks and the `---` lines of
//     YAML frontmatter — the delegate draws a frame with the language label; a block id line
//     (`^id`) and `key:: value` properties after a closing fence stay hidden with it.
// EditMapping describes that split: body = body.left(offset) + editText + body.right(suffix).
#pragma once

#include "dates/names.h"
#include "markdown/blockdocument.h"
#include "markdown/pageprops.h"
#include "markdown/tokenedit.h"
#include "markdown/tokens.h"
#include "types.h"

#include <QList>
#include <QString>
#include <QStringList>
#include <QStringView>
#include <QVariantList>
#include <QVariantMap>

#include <optional>

namespace brulion::editor {

/// The delegate a block is shown with.
enum class BlockView {
    Text,
    Heading,
    Code,
    Calc,
    Query,
    Math,
    Mermaid,
    Chart,
    Table,
    Quote,
    Callout,
    Rule,
    Frontmatter,
    Html,
    View ///< a ```view block: an extension's view in the page (docs/SYNTAX.md §13 "View blocks")
};

/// "text", "heading", "code", "calc", "query", "math", "mermaid", "chart", "table", "quote", "callout", "rule",
/// "frontmatter", "html", "view" (the `view` role of BlockListModel).
QString viewName(BlockView view);
/// "listItem", "paragraph", "heading", "code", "table", "quote", "callout", "rule", "html",
/// "frontmatter" (the `kind` role).
QString kindName(BlockKind kind);
/// "todo", "doing", "done", "cancelled", "deferred"; "" for none.
QString taskStatusName(std::optional<TaskStatus> status);
std::optional<TaskStatus> taskStatusFromName(QStringView name);

/// A fenced code block body (```` ```lang ```` … ```` ``` ````, also `~~~`).
struct Fence {
    QString openLine;     ///< "```calc"
    QString closeLine;    ///< the line closing the fence ("```"); empty when the fence is not closed
    QString lang;         ///< first word of the info string, lower-case ("calc", "query", "js")
    QString inner;        ///< lines between the fence lines joined by '\n' (when the fence is not
                          ///< closed: every line after the opening one)
    QString after;        ///< lines after the closing fence joined by '\n' (a block's `^id` line,
                          ///< `key:: value` properties, more text of a list item); "" when none
    int innerOffset = 0;  ///< index of `inner` in the body
    QChar marker;         ///< '`' or '~'
    int length = 3;       ///< number of markers in the opening fence
    bool closed = false;
    bool onlyMetadataAfter = true; ///< `after` holds nothing but blank lines, standalone `^id`
                                   ///< lines and `key:: value` properties

    friend bool operator==(const Fence &, const Fence &) = default;
};

/// The fence when the body's first line opens a fenced code block (3+ backticks or tildes at any
/// indentation; a backtick fence's info string has no backtick). It is closed by the first later
/// line that is a closing fence — the same character, at least as many, nothing else but spaces
/// and tabs around it — exactly where the core parser (markdown::parseNote) ends the block.
std::optional<Fence> parseFence(QStringView body);

/// The closing fence line `body` lacks when it ends inside a fenced code block opened in it
/// (```` ``` ```` for "Text\n```js\ncode"), found line by line like the core parser does (a
/// fence-like line inside a display formula between `$$` lines is formula); "" when every fence
/// in it is closed.
QString missingClosingFence(QStringView body);

/// The body block `entry` gets when the editor leaves it while it is only an opening fence line
/// ("```js" typed without Enter, shown as text while it is edited): that line and its closing
/// fence, so the saved page never runs the code on into the blocks after it. "" for any other
/// block (a closed or multi-line fence, a task's text "[ ] ```js", a quote).
QString loneFenceClosed(const markdown::BlockEntry &entry);

/// Whether the lone opening fence of block `row` of `doc` (loneFenceClosed()) would take the
/// blocks after it into its code when the file is read again: everything after a top-level
/// block, the children of a list item (a sibling or a block after the list ends its fence).
bool loneFenceRunsOn(const markdown::BlockDocument &doc, int row);

/// How a block is shown and which part of its body is edited inline.
struct BlockShape {
    BlockView view = BlockView::Text;
    int headingLevel = 0; ///< headings, also "# " list items (Logseq)
    QString lang;         ///< code language ("calc", "query", …)
    int editOffset = 0;   ///< body characters hidden before the edit text
    int editSuffix = 0;   ///< body characters hidden after the edit text
    QString editText;     ///< the text edited inline
    std::optional<TaskStatus> task;
    QString calloutType;  ///< "note", "tip", "warning", … (callouts)
    bool calloutFolded = false; ///< "> [!note]-"
};

/// Shape of a block entry (list items, paragraphs, headings, code, tables, quotes, …). List
/// items whose body is a fence, a table, a heading or a quote (Logseq style "- ```calc") get the
/// matching view.
BlockShape shapeOf(const markdown::BlockEntry &entry);

/// The block's text has a date that files a task (docs/SYNTAX.md §5): a 📅 due or ⏳ scheduled
/// token, or a Logseq `SCHEDULED:` / `DEADLINE:` line — tokens inside inline code do not count.
/// A task without one shows the editor's "Add date" button (BlockListModel role `taskDated`).
bool hasFilingDate(const QString &body);

/// The new body for `editText` (the inverse of shapeOf().editText): the hidden prefix and
/// suffix of the current body are kept; the unchanged edit text gives the body itself. A task
/// marker without a trailing space gets one when text follows it. The result stays one block
/// in the saved file:
///   * in a closed code block a line that would close it is code — the hidden opening and
///     closing fences are widened past it;
///   * a fence the edit leaves open at the end of the block (```` ``` ```` typed on a new line of
///     a paragraph, a closing fence deleted) is closed, so the code never runs on into the blocks
///     after it: a closing fence is appended, or the one on the last line follows its opening
///     fence (lengthened with it, removed with it). Not for a body that is just an opening fence
///     line (a code block being typed, made by Enter) or that ended inside an open fence already
///     (a file written elsewhere: a typed closing fence closes it).
QString bodyWithEditText(const markdown::BlockEntry &entry, const QString &editText);

/// Body without the leading task marker (and its spacing); unchanged when there is none.
QString withoutTaskMarker(const markdown::BlockEntry &entry);

/// The headings of `doc` in order, for markdown::findHeading / uniqueHeadingFragment: each
/// block shown as a heading ("## …", also a Logseq "- ## …" item) with its level, its heading
/// line as written (without a list item's marker or task checkbox) and its document line; `rows`
/// gets their rows.
QList<Heading> documentHeadings(const markdown::BlockDocument &doc, QList<int> *rows = nullptr);

/// Plain one-line text of a body for breadcrumbs, dialog context and accessibility: markers,
/// tokens, ids and Markdown punctuation of links removed, whitespace collapsed, at most
/// `maxLength` characters (… appended when cut).
QString plainTextOf(const markdown::BlockEntry &entry, int maxLength = 80);

// ---------------------------------------------------------------------------------------------
// Derived block data for special delegates
// ---------------------------------------------------------------------------------------------

/// `query` role: { source, filters: [{ key, value, negated }], terms: [text] }.
QVariantMap queryInfo(QStringView source);

/// One page property for QML (markdown::PageProperty): { key, value (one line to show; lists
/// joined with ", "), type (markdown::propertyTypeName), source ("yaml" | "logseq"), raw (the
/// typed value: text, number, bool, date text, the list of items), items, empty, editable,
/// multiline, linkDate }.
QVariantMap pagePropertyMap(const markdown::PageProperty &property);
/// `properties` role of frontmatter blocks: pagePropertyMap() of each property of the YAML
/// frontmatter or `key:: value` page properties in `body` (markdown::readPageProperties()). The
/// note mode key `brulion` of YAML frontmatter (markdown/notemode.h) is left out: the page
/// header's mode toggle shows it.
QVariantList frontmatterProperties(const QString &body);
/// `propertiesInfo` role of frontmatter blocks: { source ("yaml" | "logseq"), editable (keys
/// can be set and added safely), problem ("" | "notMapping" | "indented"), canAdd }.
QVariantMap frontmatterPropertiesInfo(const QString &body);
/// The YAML frontmatter `body` (with its `---` lines) holds nothing but the note mode key
/// `brulion` — one line at column 0, blank lines aside (a comment or other text keeps the block
/// visible) — a block the editor does not show (BlockListModel `noteModeOnly`).
bool onlyNoteModeKey(const QString &body);

/// One image or attachment embedded in a block body: `![[photo.png]]`, `![alt](assets/a.png)`,
/// or a picture from the internet `![alt](https://example.com/a.jpg)`, `![[https://…]]` (`web`).
struct Embed {
    QString target;  ///< as written (as the parser reads it: without a `#fragment`)
    QString alt;     ///< alt text / alias
    bool image = false;
    bool web = false; ///< an http(s) picture (webpicture::isWebUrl): always an image
    /// The fragment after '#' of an attachment's embed (`![[wykład.pdf#page=3]]`, `![s](w.pdf#page=2)`:
    /// "page=3", markdown::pdfFragmentPage); "" none.
    QString fragment;
    friend bool operator==(const Embed &, const Embed &) = default;
};
/// Attachment embeds of a body (embeds of pages and blocks are not included); Markdown pictures
/// with another URL scheme than http(s) (`![x](ftp://…)`, `data:`) are none — they stay text.
/// `![[Szkic.excalidraw.md]]` (an Obsidian Excalidraw plugin drawing) is an attachment embed, not
/// a page's (`image` false: the editor asks its host whether it is a drawing).
QList<Embed> embedsOf(QStringView body);
/// The pictures from the internet a paste brought: those written in `pasted` (its embeds' targets)
/// that the page shows now (`after`: a picture in code is none) and did not show before (`before`),
/// in the paste's order, each once. A picture that came onto the page some other way is none.
QStringList pastedWebPictures(QStringView pasted, const QStringList &before, const QStringList &after);
/// An embed's target names a drawing file by its name (docs/SYNTAX.md §2 "Drawings"): `.svg`,
/// `.excalidraw` (also a plugin file `x.excalidraw.md` the link resolves to), `.excalidraw.md`.
bool isDrawingTarget(QStringView target);
/// True when the body consists of nothing but attachment embeds (and whitespace); with
/// `transclusions` also page, section and block embeds count (transclusionsOf()).
bool onlyEmbeds(QStringView body, bool transclusions = false);
/// The Markdown pictures `![alt](url)` of `body` whose destination is the web URL `url` (as
/// written, webpicture::isWebUrl) pointed at the vault path `path` instead (a downloaded
/// picture): `![alt](assets/Mój%20kot.jpg)` — the alt text, a title and `<…>` stay; spaces,
/// parentheses, '%', '#', '<' and '>' of the path percent-encoded; an embed `![[url|alias]]`
/// becomes `![[path|alias]]`. `url` is the target as the parser reads it (Embed::target: a
/// destination written with backslash escapes, `a\_b.png`, is replaced as a whole); only the
/// destination is replaced, never the alt text or a title naming the URL. Pictures elsewhere
/// (code spans, links) and every other byte stay; `body` unchanged when it has none.
QString retargetWebPicture(const QString &body, const QString &url, const QString &path);
/// Whether a block shown as `view` shows its embeds (text, headings, quotes, callouts): in code,
/// formulas, tables and HTML a picture is text, never shown, fetched or retargeted.
bool showsEmbeds(BlockView view);

/// A page, section or block embedded in a block body (docs/SYNTAX.md §2, "transclusion"):
/// `![[Page]]`, `![[Page#Heading]]`, `![[Page#^id]]`, same-page `![[#Heading]]` / `![[#^id]]`
/// and Logseq's vault-wide `!((id))`. Attachments (`![[photo.png]]`) are Embeds instead.
struct Transclusion {
    enum class Kind { Page, Heading, Block };
    Kind kind = Kind::Page;
    QString target;  ///< page as written ("" = this page; empty for `!((id))`)
    QString heading; ///< Heading: the heading text after '#'
    QString blockId; ///< Block: the id (without '^')
    QString display; ///< alias after '|'
    bool blockRef = false; ///< written `!((id))`: the id is looked up in the whole vault
    friend bool operator==(const Transclusion &, const Transclusion &) = default;
};
/// Transclusions of a body in order (inline code and comments are skipped).
QList<Transclusion> transclusionsOf(QStringView body);

// ---------------------------------------------------------------------------------------------
// Token edits (SYNTAX §5-6): content in -> content out, first line of the body
// ---------------------------------------------------------------------------------------------

// replaceTokenRange, setFirstLineToken, dateTokenAt, setTokenDate, setReminderAlarm, shiftedSpec
// and findFirstLineToken live in markdown/tokenedit.h (the planning views and query results edit
// tokens of other files too); the editor's code uses them from here.
using markdown::dateTokenAt;
using markdown::findFirstLineToken;
using markdown::replaceTokenRange;
using markdown::setFirstLineToken;
using markdown::setReminderAlarm;
using markdown::setTokenDate;
using markdown::shiftedSpec;

/// What the menu of a token link needs (DateChipMenu): the `date:`, `reminder:`, `recur:`, `prio:`
/// or `day:` link `url` of a block's rendered text — its range plus `offset` (where the rendered
/// text starts in `body`, BlockListModel::renderOffsetAt()) — read in `body`:
///   { from, to } (body range), kind ("due" | "scheduled" | "start" | "created" | "done" |
///   "cancelled" | "reminder" | "recurrence" | "priority" | "day"), at ("YYYY-MM-DD[ HH:mm]"),
///   date, time ("" without one), alarm, rule (canonical: the 🔁 token's, for a reminder the
///   block's; "" = none), priority (name: the token's, for a reminder the block's), logseq (a
///   Logseq priority), isTask, target (a day link's target as written), ref ({ kind, value,
///   ordinal }: the token across copies of the block, markdown::TokenRef; not for day links).
/// Empty when the link names nothing there (the text changed since it was drawn).
QVariantMap tokenChip(const QString &body, const QString &url, int offset, bool isTask, const VaultConfig &config);
/// markdown::TokenRef as a QVariantMap { kind (int), value, ordinal, defaultTime ("HH:mm" or "") }
/// and back (nullopt for a malformed map).
QVariantMap tokenRefToMap(const markdown::TokenRef &ref);
std::optional<markdown::TokenRef> tokenRefFromMap(const QVariantMap &map);

/// Insert `token` at `cursor` of `text` with spaces around it as needed; returns the new text and
/// sets *newCursor to the position after the token (and its trailing space, if one was added).
QString insertTokenAt(const QString &text, int cursor, const QString &token, int *newCursor);

// ---------------------------------------------------------------------------------------------
// Autocompletion triggers
// ---------------------------------------------------------------------------------------------

/// What is being completed at a cursor position of a block's edit text.
struct CompletionTrigger {
    QString mode;    ///< "" (nothing) | "pages" | "blocks" | "tags" | "slash" | "date" | "macros"
    QString filter;  ///< text typed so far (after `[[`, `((`, `#`, `/`, or the date phrase)
    int from = -1;   ///< start of the text a completion replaces
    int to = -1;     ///< end of the text a completion replaces (>= the cursor)
    QString token;   ///< "[[", "![[", "((", "!((", "#", "/", "{{", or for dates "📅", "⏳", "🛫", "⏰", "⏰!", "@"
    QString closing; ///< pages/blocks/macros: "]]" / "))" / "|" / "}}" already present after the target

    bool active() const { return !mode.isEmpty(); }
    QVariantMap toMap() const;
    static CompletionTrigger fromMap(const QVariantMap &map);
};

/// Detect the completion context at `cursor` (only the current line before the cursor matters).
/// Nothing is detected inside inline code. Rules (docs/UI.md "Autocomplete popup"):
///   pages  `[[query` / `![[query` without a closing `]]` before the cursor
///   blocks `((query` / `!((query` (not right after a word character)
///   tags   `#query` after start/whitespace/`(` (a bare `#` at the very start is a heading)
///   slash  `/query` after start/whitespace
///   macros `{{query` / `{{ext:query` (a macro of an extension; not after a backslash)
///   date   `📅 `, `⏳ `, `🛫 `, `⏰ `, `⏰! ` + phrase (not a canonical date yet), or `@phrase`
///          (not the `@` of a written `(@2026-10-15 09:00)` reminder)
CompletionTrigger completionTriggerAt(QStringView text, int cursor);

/// VaultConfig from EditorHost::vaultConfig() (missing keys keep the defaults; journalMode /
/// pageMode as "outline" | "document").
VaultConfig vaultConfigFromMap(const QVariantMap &map);

// ---------------------------------------------------------------------------------------------
// Slash commands
// ---------------------------------------------------------------------------------------------

/// A slash command of the `/` menu.
struct SlashCommand {
    QString id;          ///< "task", "reminder", "alarm", "due", "scheduled", "recurrence", …
    QString namePl;      ///< Polish name ("Przypomnienie…")
    QString nameEn;      ///< English name ("Reminder…")
    QString nameDe;      ///< German name ("Erinnerung…")
    QString icon;        ///< Lucide icon name
    QString hint;        ///< syntax preview ("⏰", "```calc")
    QString syntaxPl;    ///< the menu's subtitle: what the command writes, in words ("⏰ data godzina")
    QString syntaxEn;    ///< the same in English ("⏰ date time")
    QString syntaxDe;    ///< and in German ("⏰ Datum Uhrzeit")
    QStringList keywords; ///< extra search words (any language, folded when matching)

    /// The name and the syntax line in the UI language `locale`.
    const QString &name(dates::UiLocale locale) const;
    const QString &syntax(dates::UiLocale locale) const;
};

/// All slash commands in menu order.
const QList<SlashCommand> &slashCommands();
/// The command with `id`, or nullptr.
const SlashCommand *slashCommand(QStringView id);
/// Commands matching `filter` (diacritic- and case-insensitive; names in every language and
/// keywords), best first: name prefix, then word prefix, then substring; menu order otherwise.
QList<const SlashCommand *> filterSlashCommands(QStringView filter);
/// How `name` matches `filter` as filterSlashCommands() ranks it (both folded): 0 at its start
/// (and for an empty filter), 1 at a word's start, 2 anywhere, -1 not at all.
int slashMatchRank(QStringView name, QStringView filter);
/// The rank of command `c` for `filter` in filterSlashCommands(): its names' best
/// slashMatchRank(), a keyword's + 3; -1 when it does not match.
int slashCommandRank(const SlashCommand &c, QStringView filter);
/// Commands this build cannot run, left out of filterSlashCommands() (the app sets them at start:
/// "voiceNote" without a recorder, docs/UI.md "Voice notes").
void setUnavailableSlashCommands(const QStringList &ids);
QStringList &unavailableSlashCommands();

/// Markdown inserted by text-only slash commands for a new/empty block ("calc" -> "```calc\n\n```").
/// `cursor` receives the caret offset inside the returned text. Empty for commands that open a
/// dialog or are not text templates.
QString slashTemplate(QStringView id, dates::UiLocale locale, int *cursor);

// ---------------------------------------------------------------------------------------------
// Text coming back from QML TextEdits; undo steps
// ---------------------------------------------------------------------------------------------

/// `pos` clamped to [0, text.size()] and moved off the middle of a UTF-16 surrogate pair (after
/// the pair): an emoji is never cut in two by a stale or computed caret position.
int snapToCharacter(QStringView text, int pos);

/// A QML TextEdit (QTextDocument) turns every "\r\n" and "\r" into "\n". Given the text the
/// TextEdit was filled with (`original`) and the text it reports after an edit (`edited`), returns
/// `edited` with the original line terminators: the unchanged text before and after the edited
/// range keeps its exact bytes, line breaks inside the edited range get `eol`. Returns `original`
/// itself when nothing but the terminators differs.
QString restoreLineEndings(const QString &original, const QString &edited, const QString &eol);

/// One edit of a text in `original`'s own terms (sourceEditOf()): `removed` characters at `from`
/// replaced by `inserted`.
struct SourceEdit {
    qsizetype from = 0;
    qsizetype removed = 0;
    QString inserted;
};

/// restoreLineEndings() for one edit, without the whole text: `original` as a TextEdit shows it
/// (every "\r\n" and "\r" one "\n") had `removed` characters at `from` replaced by `inserted` (a
/// TextEdit's text: line breaks "\n"). Returns that edit of `original` itself — its untouched line
/// terminators kept, the inserted line breaks as `eol` — in O(from + removed) and no copy of the
/// text (source mode's keystroke, SourceTextSync). A lone "\r" never becomes one line break with
/// a "\n" placed after it (it is written "\r\n" then). nullopt when the range is not in `original`.
std::optional<SourceEdit> sourceEditOf(QStringView original, qsizetype from, qsizetype removed, QStringView inserted,
                                       QStringView eol);

/// `text` as a TextEdit shows it: every "\r\n" and lone "\r" a "\n" (`text` itself without "\r").
QString shownText(const QString &text);

/// The difference between two versions of a text as one replaced range (common prefix and suffix
/// left out): where an edit happened — for the fence lines typed in a block (blocktext.cpp) and a
/// caret carried through an edit. Undo steps hold markdown::BlockDocument::Delta, not these.
struct TextDelta {
    qsizetype from = 0; ///< start of the replaced range (the same in both versions)
    QString removed;    ///< the range in the older version
    QString inserted;   ///< the range in the newer version

    static TextDelta between(const QString &before, const QString &after);
};

/// A table cell's lines: its text split at `<br>` (also `<br/>`, `<br />`, any case) — the line
/// break of GFM tables, which Obsidian draws and Brulion's CSV import writes (docs/SYNTAX.md §9).
/// A cell without one is its one line.
QStringList tableCellLines(const QString &cell);

} // namespace brulion::editor
