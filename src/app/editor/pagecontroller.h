// PageController — one page in the block editor (docs/UI.md "The block editor"): loads the file
// through an EditorHost, owns the BlockListModel, executes every editing command on the
// BlockDocument (each command is one undo step storing only the changed blocks, a
// BlockDocument::Delta; undo / redo apply it as an operation: rows, folds and the editor of
// unchanged and changed blocks stay; typing is coalesced per block / table cell), saves
// debounced (400 ms) and immediately on focus loss / app suspend / quit / path change /
// destruction (an unresolved conflict goes to a conflict copy instead, never over the other
// version), and handles changes made outside the editor (reload when clean, three-way merge when
// dirty, a conflict that follows later changes; renames via followRename()). Saves are
// compare-and-swap (EditorHost::writeIfUnchanged): a change another program wrote a moment before
// a save — an agent's brulion-cli, Syncthing — is merged first, never overwritten.
//
// Rows are BlockListModel rows (= document block indices). Cursor positions given to and
// returned by the controller are positions in the row's *edit text* (BlockListModel role
// `editText`: the body without the task marker / fence lines the delegate draws itself).
//
// The editing state lives here so that delegates can be destroyed and recreated by the
// ListView at any time: `editingRow` + `cursorPosition`. Whenever the controller changes the
// edit text of the row being edited by anything other than typing (undo/redo, completions,
// tokens, external merges, normalisation such as "[ ] " turning into a checkbox) it emits
// editTextReset(row, text, cursor) so the delegate's TextEdit can follow.
//
// Folding is device-local: kept in memory and reported by foldStateChanged() as the lines of
// folded blocks (`foldState`) for the shell to persist; restore with setFoldState().
//
// Block selection (docs/UI.md "Selecting and copying"): `selectionAnchorRow` and `selectedRow` (the
// focus end) are the two ends of a range of visible rows; the selection is that range with the
// whole subtree of every block in it (folded children too) — a set of uids in the model
// (BlockListModel::setSelectedUids). Blocks picked one by one (toggleSelected(): Ctrl+click, the
// touch tools' "One by one") make a selection with gaps: the picked blocks with their subtrees,
// both ends on the last one picked; a range (Shift) replaces it. All of it is uids: the
// selection survives edits, undo / redo (the undo steps restore it) and external merges. It is
// copied (Markdown text/plain plus the host's text/html, or plain text), cut, deleted, indented,
// moved (without gaps only) and its tasks' statuses set as one undo step each; a paste replaces
// it. Copies never claim success the clipboard did not take, and refuse more than
// ClipboardLimit bytes (never cut short). A paste drops block ids (`^id`, `id::`) that already
// resolve elsewhere — `((id))` is vault-wide —, except right after a cut (a move).
//
// Beyond the page itself: tasks shown in ```query results and embeds are checked through
// setTaskStatusAt() (this page: an undoable edit; other files: the host's QueryHost), pictures
// and files are pasted / dropped / picked as attachments (EditorHost::saveAttachment, embedded
// as `![[name]]`), and `titleRow` names a leading "# Title" the editor shows above the page
// properties.
//
// Note mode (docs/UI.md "Note modes"): `mode` is "outline" (Logseq-like) or "document"
// (Obsidian-like), resolved by markdown::resolveNoteMode when the page is loaded (the `brulion:`
// frontmatter key, else the vault's journal / page default and the content). It stays while the
// page is open — typing a list into a document does not turn it into an outline — and follows
// only a change of the key itself (undo, source mode, another device; without the key again the
// page has the mode it had without it) and, for a mode taken from the vault's defaults, a change
// of those (refreshMode()). setMode() writes the key (one undo step, saved at once). The
// document mode changes a few commands: Enter on an empty list item and Backspace at its start
// leave the list (leaveList()), Tab never makes a list item of a paragraph, new blocks after text
// are paragraphs, and there is no zoom and no folding (folds are kept for the outline mode).
//
// Page properties (docs/UI.md "Page properties"): `pageProperties` describes the page's YAML
// frontmatter and leading `key:: value` lines as typed fields for the properties panel and the
// page header; setPageProperty() and the others edit one property each (markdown/pageprops.h:
// only that property's lines change), every edit one undo step (in source mode an edit of the
// source text, like setMode()).
#pragma once

#include "blocklistmodel.h"
#include "blockmove.h"
#include "dates/languages.h"
#include "lazyhtmlmimedata.h"
#include "markdown/pageprops.h"
#include "markdown/tokenedit.h"
#include "spellcheck.h"
#include "text/find.h"

#include <QDateTime>
#include <QObject>
#include <QPoint>
#include <QPointer>
#include <QString>
#include <QStringList>
#include <QTimer>
#include <QUrl>
#include <QVariantList>
#include <QVariantMap>

#include <functional>
#include <memory>
#include <optional>

namespace brulion::platform {
struct PickedFile; // pickedfiles.h (brulion_platform): one file of the browser's picker
}

namespace brulion::calc {
struct TableModel; // calc/table.h
}

namespace brulion {
class EditorHost;
}

namespace brulion::editor {

class UndoStack;

/// Result of a three-way merge of external changes (see PageController::setMergeFunction).
struct MergeOutcome {
    QString text;
    bool clean = true;
};

class PageController : public QObject {
    Q_OBJECT
    Q_PROPERTY(brulion::EditorHost *host READ host WRITE setHost NOTIFY hostChanged FINAL)
    Q_PROPERTY(QString path READ path WRITE setPath NOTIFY pathChanged FINAL)
    /// Page title (file base name without .md).
    Q_PROPERTY(QString title READ title NOTIFY pathChanged FINAL)
    Q_PROPERTY(brulion::editor::BlockListModel *blocks READ blocks CONSTANT FINAL)
    Q_PROPERTY(bool dirty READ dirty NOTIFY dirtyChanged FINAL)
    Q_PROPERTY(bool loading READ loading NOTIFY loadingChanged FINAL)
    /// The page was loaded (false before load()). A missing file loads as an empty new page.
    Q_PROPERTY(bool loaded READ loaded NOTIFY loadingChanged FINAL)
    /// The file exists. A new page is created by the first save with content (an empty page or
    /// a lone empty bullet never creates a file).
    Q_PROPERTY(bool exists READ exists NOTIFY existsChanged FINAL)
    /// Row of the zoomed block (-1: whole page).
    Q_PROPERTY(int zoomBlock READ zoomBlock NOTIFY zoomChanged FINAL)
    /// Zoom path: [{ row, title }] from the outermost ancestor to the zoomed block.
    Q_PROPERTY(QVariantList breadcrumb READ breadcrumb NOTIFY zoomChanged FINAL)
    Q_PROPERTY(bool sourceMode READ sourceMode WRITE setSourceMode NOTIFY sourceModeChanged FINAL)
    /// The whole file (source mode edits it; leaving source mode applies it to the blocks).
    /// Text written without any "\r" (what a TextEdit reports) keeps the file's line endings:
    /// untouched lines keep their terminators, new line breaks get the document's.
    Q_PROPERTY(QString sourceText READ sourceText WRITE setSourceText NOTIFY sourceTextChanged FINAL)
    Q_PROPERTY(int editingRow READ editingRow WRITE setEditingRow NOTIFY editingRowChanged FINAL)
    Q_PROPERTY(int cursorPosition READ cursorPosition WRITE setCursorPosition NOTIFY cursorPositionChanged FINAL)
    /// Block selected with Esc (not editing), -1 when none — the focus end of a block selection
    /// (Shift+↑/↓ move it); setting it selects that one block.
    Q_PROPERTY(int selectedRow READ selectedRow WRITE setSelectedRow NOTIFY selectedRowChanged FINAL)
    /// The other end of the block selection (-1: nothing selected).
    Q_PROPERTY(int selectionAnchorRow READ selectionAnchorRow NOTIFY selectionChanged FINAL)
    /// Visible rows selected (0: none) and the first / last of them (-1: none).
    Q_PROPERTY(int selectionCount READ selectionCount NOTIFY selectionChanged FINAL)
    Q_PROPERTY(int selectionFirstRow READ selectionFirstRow NOTIFY selectionChanged FINAL)
    Q_PROPERTY(int selectionLastRow READ selectionLastRow NOTIFY selectionChanged FINAL)
    /// More than one visible row is selected.
    Q_PROPERTY(bool multiSelection READ multiSelection NOTIFY selectionChanged FINAL)
    /// Two or more blocks were picked one by one (toggleSelected()): Ctrl+Enter, Tab, Alt+↑/↓ act
    /// on the selection, not on its focus end alone.
    Q_PROPERTY(bool selectionPicked READ selectionPicked NOTIFY selectionChanged FINAL)
    /// The selected rows are one run (no gaps between picked blocks): only such a selection is
    /// indented, outdented or moved. True with nothing selected.
    Q_PROPERTY(bool selectionContiguous READ selectionContiguous NOTIFY selectionChanged FINAL)
    Q_PROPERTY(bool canUndo READ canUndo NOTIFY undoStateChanged FINAL)
    Q_PROPERTY(bool canRedo READ canRedo NOTIFY undoStateChanged FINAL)
    /// External changes could not be merged: the local text is kept (not saved until resolved);
    /// `conflictText` holds the other version (for BMergeView).
    Q_PROPERTY(bool conflict READ conflict NOTIFY conflictChanged FINAL)
    Q_PROPERTY(QString conflictText READ conflictText NOTIFY conflictChanged FINAL)
    /// Theme colours for the renderer: { link, unresolved, muted, codeBackground,
    /// highlightBackground, tagFg, tagBg, dueFg, dueBg, overdueFg, overdueBg, scheduledFg,
    /// scheduledBg, reminderFg, reminderBg, alarmFg, alarmBg, recurrenceFg, recurrenceBg,
    /// doneFg, doneBg, neutralFg, neutralBg } (QML colors or colour strings).
    Q_PROPERTY(QVariantMap palette READ palette WRITE setPalette NOTIFY paletteChanged FINAL)
    /// UI language of rendered dates and calculations: "pl" (default) or "en".
    Q_PROPERTY(QString locale READ locale WRITE setLocale NOTIFY localeChanged FINAL)
    /// Fixed clock "YYYY-MM-DD HH:mm" (tests, screenshots); empty = the real clock.
    Q_PROPERTY(QString now READ now WRITE setNow NOTIFY nowChanged FINAL)
    /// The day "today" / "tomorrow" of the rendered dates are relative to ("YYYY-MM-DD": the fixed
    /// clock's, else the local date; it moves on at midnight) — also the edited block's chips'.
    Q_PROPERTY(QString todayDate READ todayDate NOTIFY todayChanged FINAL)
    /// Debounce of automatic saves in ms (default 400; 0 saves on every change).
    Q_PROPERTY(int saveDelay READ saveDelay WRITE setSaveDelay NOTIFY saveDelayChanged FINAL)
    /// Lines of folded blocks (for the shell to persist per device).
    Q_PROPERTY(QVariantList foldState READ foldState NOTIFY foldStateChanged FINAL)
    /// Row of a leading "# Title" heading that repeats the page title — the first block after
    /// the page properties (-1 when there is none, and while zoomed). The editor shows the
    /// properties panel right after it; the page header need not show the title again.
    Q_PROPERTY(int titleRow READ titleRow NOTIFY titleRowChanged FINAL)
    /// The host also runs queries and changes tasks in other files (an EditorHost that is a
    /// QueryHost, see queryhost.h): live ```query results, checkable tasks in results and embeds.
    Q_PROPERTY(bool queriesAvailable READ queriesAvailable NOTIFY hostChanged FINAL)
    /// Name filters for picking a picture (FilePicker.nameFilters, the browser's picker).
    Q_PROPERTY(QStringList imageNameFilters READ imageNameFilters CONSTANT FINAL)
    /// Note mode: "outline" | "document" (see the file comment).
    Q_PROPERTY(QString mode READ mode NOTIFY modeChanged FINAL)
    /// Where `mode` comes from: "frontmatter" (the note's `brulion:` key), "journal" (the vault's
    /// journal mode), "heuristic" (the page's content), "default" (the vault's page mode).
    Q_PROPERTY(QString modeSource READ modeSource NOTIFY modeChanged FINAL)
    /// mode === "document".
    Q_PROPERTY(bool documentMode READ documentMode NOTIFY modeChanged FINAL)
    /// Copying a link may write a new block id (` ^abc123`) into the page (default). The
    /// documentation notebook sets false: its guide pages stay as shipped, so they keep being
    /// brought up to date (docs/UI.md "The documentation notebook"). Links to headings and pages,
    /// and to blocks that already have an id, are copied either way.
    Q_PROPERTY(
            bool allowNewBlockIds READ allowNewBlockIds WRITE setAllowNewBlockIds NOTIFY allowNewBlockIdsChanged FINAL)
    /// Reading mode (docs/UI.md "Reading mode"; the app binds AppSettings.readingMode): the page is
    /// shown, followed and searched, folded and its blocks selected and copied, but nothing changes
    /// it — no block is edited (startEditing() refuses), and every edit (tasks, tokens, tables,
    /// properties, the mode key, pastes, drops, undo / redo, source mode, a new block id for a
    /// copied link) refuses with editRefused(). Turning it on ends the editing and source mode
    /// (their text is applied and saved as usual). Changes from outside (sync, another editor)
    /// still reload the page.
    Q_PROPERTY(bool readOnly READ readOnly WRITE setReadOnly NOTIFY readOnlyChanged FINAL)
    /// The editor is shown (default true; QML: false for an editor not visible — a day of the
    /// hidden Journal, the page of a hidden view). While inactive, a change of the host's index
    /// only marks the rendering stale; it is followed (BlockListModel::followIndex(), the page's
    /// look) once when the controller is active again — before its next frame.
    Q_PROPERTY(bool active READ active WRITE setActive NOTIFY activeChanged FINAL)
    /// The page's properties (see "Page properties" in the file comment): { items: [{ key, source
    /// ("yaml" | "logseq"), type, value (one line), raw (the typed value), items, empty, editable,
    /// multiline, linkDate }], tags: [{ name, source, property, editable }], aliases (the same; the
    /// page's tags and aliases from its properties, for the page header), canAdd, addTarget
    /// ("yaml" | "logseq": where a new property goes), hasYaml, hasLogseq, editable (the YAML block
    /// can be edited safely), problem ("" | "notMapping" | "indented"), visibleRow (the first shown
    /// properties row; -1: none), addRow (the shown row of the block new properties go to; -1:
    /// none — that block is hidden, a `brulion`-only frontmatter, or there is none: the editor's
    /// draft row adds the property) }.
    Q_PROPERTY(QVariantMap pageProperties READ pageProperties NOTIFY pagePropertiesChanged FINAL)
    /// The language the page says it is written in: its `lang` (or `language`) property, lower case,
    /// the primary part ("es-ES" → "es"); "" without one. Spelling is not checked in a language it
    /// has no dictionary for (SpellCheck.checksLanguage; docs/UI.md "Spell checking").
    Q_PROPERTY(QString noteLanguage READ noteLanguage NOTIFY pagePropertiesChanged FINAL)
    /// The page's look (docs/UI.md "Page icon and cover"), from its properties as they are now:
    /// { icon: { kind: "emoji" | "app" | "" (none), name } (an app icon only when this build has it),
    /// cover: { kind: "file" | "web" | "" (none), target (as written), position (0 top … 1 bottom),
    /// url (a file's asset URL; a web picture's cached copy once ready), state ("ready" | "missing" —
    /// no such picture in the notebook — | "ask" | "loading" | "failed": a web picture, as
    /// EditorHost::webPicture()), host (a web picture's site), error } }.
    Q_PROPERTY(QVariantMap look READ look NOTIFY lookChanged FINAL)
    /// The note's own options (docs/SYNTAX.md §4 "Note options", markdown/noteoptions.h), from its
    /// properties as they are now: { lineNumbers, pictureFrames, pictureBacking: "" (the device's
    /// setting) | "on" | "off", textWidth: "" | "narrow" | "normal" | "wide" | "full", tasks: "" |
    /// "ignore" }.
    Q_PROPERTY(QVariantMap noteOptions READ noteOptions NOTIFY noteOptionsChanged FINAL)
    /// The same typed, for the block views and the page: -1 the device's setting, 0 off, 1 on.
    Q_PROPERTY(int codeLineNumbers READ codeLineNumbers NOTIFY noteOptionsChanged FINAL)
    Q_PROPERTY(int pictureFrames READ pictureFrames NOTIFY noteOptionsChanged FINAL)
    /// The light backing under pictures in a dark theme (AppSettings.lightPictureBacking).
    Q_PROPERTY(int pictureBacking READ pictureBacking NOTIFY noteOptionsChanged FINAL)
    /// The width the note's text keeps within in pixels as Settings stores one (600, 680, 960; 0:
    /// the full width), -1: the device's setting.
    Q_PROPERTY(int textWidth READ textWidth NOTIFY noteOptionsChanged FINAL)

public:
    explicit PageController(QObject *parent = nullptr);
    ~PageController() override;
    /// The PageControllers alive in this process (the GUI thread's): the shell self-test checks
    /// that the views it leaves let theirs go.
    static int liveCount();

    EditorHost *host() const { return m_host; }
    void setHost(EditorHost *host);
    QString path() const { return m_path; }
    void setPath(const QString &path);
    QString title() const;
    BlockListModel *blocks() const { return m_model; }
    bool dirty() const { return m_dirty; }
    bool loading() const { return m_loading; }
    bool loaded() const { return m_loaded; }
    bool exists() const { return m_exists; }
    int zoomBlock() const;
    QVariantList breadcrumb() const;
    bool sourceMode() const { return m_sourceMode; }
    void setSourceMode(bool on);
    QString sourceText() const;
    void setSourceText(const QString &text);
    /// What editSourceText() did with an edit.
    enum class SourceEditResult {
        Applied,   ///< applied: sourceTextChanged emitted once
        Unchanged, ///< the range already holds that text (a change of formats only)
        Refused,   ///< the page is read-only (editRefused emitted, as setSourceText does)
        Unfit,     ///< not in source mode, or the range is not in the text
    };
    /// Source mode: `removed` characters at `from` of the text the source editor shows (sourceText
    /// with every line break "\n") replaced by `inserted` — one keystroke without the whole text
    /// (SourceTextSync; the line endings as setSourceText keeps them, sourceEditOf()). After
    /// Refused or Unfit the caller hands over whole texts instead (setSourceText).
    SourceEditResult editSourceText(qsizetype from, qsizetype removed, const QString &inserted);
    int editingRow() const;
    void setEditingRow(int row);
    int cursorPosition() const { return m_cursor; }
    void setCursorPosition(int cursor);
    int selectedRow() const;
    void setSelectedRow(int row);
    int selectionAnchorRow() const;
    int selectionCount() const { return m_selectionCount; }
    int selectionFirstRow() const { return m_selectionFirst; }
    int selectionLastRow() const { return m_selectionLast; }
    bool multiSelection() const { return m_selectionCount > 1; }
    bool selectionPicked() const { return !m_pickedUids.isEmpty(); }
    bool selectionContiguous() const { return m_selectionContiguous; }
    /// The most a copy puts on the clipboard (UTF-8 bytes): Android's clipboard takes about 1 MB
    /// per transaction. A larger copy is refused ("tooLarge"), never cut short.
    static constexpr qsizetype ClipboardLimit = 800 * 1024;
    /// Put `text` on the clipboard (refused over ClipboardLimit; on Linux the primary selection too;
    /// read back: { ok, reason: "tooLarge" | "noClipboard" }) with a text/html flavour that `html`
    /// renders when an application asks for it (LazyHtmlMimeData; none without `html`). Android and
    /// the browser take the data at once (the clipboard's readsAtOnce()): rendered here, kept only while
    /// both flavours fit ClipboardLimit. Also the journal stream's copy (StreamSelection).
    static QVariantMap writeClipboard(const QString &text, const LazyHtmlMimeData::Render &html);
    bool canUndo() const;
    bool canRedo() const;
    bool conflict() const { return m_conflict; }
    QString conflictText() const { return m_conflictText; }
    QVariantMap palette() const { return m_palette; }
    void setPalette(const QVariantMap &palette);
    QString locale() const { return dates::languageCode(m_locale); }
    void setLocale(const QString &locale);
    QString now() const { return m_fixedNow; }
    QString todayDate() const { return m_model->today().toString(u"yyyy-MM-dd"); }
    void setNow(const QString &now);
    int saveDelay() const { return m_saveTimer.interval(); }
    void setSaveDelay(int ms);
    QVariantList foldState() const;
    int titleRow() const { return m_titleRow; }
    bool queriesAvailable() const;
    QStringList imageNameFilters() const;
    QString mode() const;
    QString modeSource() const;
    bool documentMode() const { return m_mode == NoteMode::Document; }
    NoteMode noteMode() const { return m_mode; }
    bool allowNewBlockIds() const { return m_allowNewBlockIds; }
    bool readOnly() const { return m_readOnly; }
    void setReadOnly(bool on);
    bool active() const { return m_active; }
    void setActive(bool active);
    /// An index change is waiting for the rows to be shown again (the controller active again,
    /// source mode left).
    bool indexStale() const { return m_indexStale; }
    void setAllowNewBlockIds(bool allow);
    /// Colours the renderer uses (from `palette`).
    const markdown::Palette &rendererPalette() const { return m_model->palette(); }
    /// The status a checkbox click gives: todo/doing/deferred -> "done", done/cancelled -> "todo".
    static QString toggledStatus(const QString &status);
    /// The status a task slash command sets ("task" -> "todo", "taskDoing" -> "doing", "taskDone",
    /// "taskWaiting" -> "deferred", "taskCancelled", "taskNone" -> "" = no status); nullopt for
    /// other commands.
    static std::optional<QString> slashTaskStatus(const QString &command);

    /// Three-way merge used for external changes while dirty (base, local, remote). Defaults to
    /// sync::merge3 when the sync module is available; without one, conflicts keep local.
    using MergeFunction = std::function<MergeOutcome(const QString &, const QString &, const QString &)>;
    void setMergeFunction(MergeFunction merge) { m_merge = std::move(merge); }
    /// Current document text.
    QString text() const { return m_model->text(); }
    /// Replace the page's text (the source text in source mode) by `edit(text)` as one undo step —
    /// a database view's cell or card that is on this page (views/edits.h). False when the page
    /// refuses edits or nothing changed.
    bool applyContentEdit(const std::function<QString(const QString &)> &edit);
    /// The text last read from / written to the file (merge base).
    QString savedText() const { return m_savedText; }
    /// Characters held by the undo history (diagnostics, tests).
    qsizetype undoHistorySize() const;
    QDateTime currentDateTime() const;

    // --- Loading and saving ------------------------------------------------------------------------
    /// The day changed (midnight: DayClock, connected by the constructor): "today"/"tomorrow" chips
    /// and overdue colours are rendered again for the new date and todayChanged() tells the
    /// ```query results. Nothing happens on the same day.
    Q_INVOKABLE void refreshToday();
    /// (Re)load the page from the host (discards unsaved changes: save() first).
    Q_INVOKABLE void load();
    /// Write now when dirty (also flushes a pending debounced save). False when the write failed
    /// or a conflict with another program's change waits for the user. The write only replaces
    /// the text this editor last read or wrote; a newer one on disk is taken in first (reload or
    /// three-way merge) and the result saved.
    Q_INVOKABLE bool save();
    /// The autosave (the save timer): like save(), but the host's write runs in the background
    /// (EditorHost::writeIfUnchangedAsync()); savedText() becomes the text sent once the write
    /// is done, edits made meanwhile keep the page dirty and are saved next. While a write is in
    /// flight nothing else is sent; save() (and everything that saves before the page's text
    /// goes) waits for it first.
    Q_INVOKABLE void saveInBackground();
    /// A write of saveInBackground() is in flight (tests, diagnostics).
    bool writeInFlight() const { return m_writeInFlight; }
    /// save(), then the file line where `row`'s block starts (-1 for an invalid row): an extension's
    /// command on the block under the caret reads the line as it is shown.
    Q_INVOKABLE int savedLineAt(int row);
    /// The file was renamed/moved (the shell's rename, sync): connect the host's rename signal
    /// here (Workspace.pathRenamed). The page follows to `newPath` keeping edits, undo and the
    /// caret; unsaved edits are saved there — the old path is never written again (setting
    /// `path` instead would first save to the old path and bring the page back as a duplicate).
    Q_INVOKABLE void followRename(const QString &oldPath, const QString &newPath);

    // --- Note mode -------------------------------------------------------------------------------
    /// Switch to "outline" or "document": writes the frontmatter key `brulion` (always — an explicit
    /// choice; markdown::setNoteModeKey changes nothing else in the file) as one undo step and
    /// saves. Also in source mode (the source text gets the key). False for an unknown mode, before
    /// loading, or when the note's frontmatter cannot be edited safely (nothing changed then).
    Q_INVOKABLE bool setMode(const QString &mode);
    /// setMode() with the other mode.
    Q_INVOKABLE bool toggleMode();
    /// The vault's journal / page mode may have changed (Workspace.configChanged): a page whose
    /// mode came from that default follows it. The content is not resolved again — a page never
    /// flips because of what was written since it was opened.
    Q_INVOKABLE void refreshMode();

    // --- Page properties (docs/UI.md "Page properties") ------------------------------------------------
    QVariantMap pageProperties() const { return m_pageProperties; }
    QString noteLanguage() const;
    /// Set property `key` to `value` written as `type` (a markdown::propertyTypeName) — added when
    /// the page has no such key. `source` "yaml" | "logseq", "" — where the key is, else where new
    /// properties go (pageProperties.addTarget). One undo step. Returns { ok (changed or already
    /// so), status (markdown::propertyEditStatusName), reason (a sentence for a toast or a field's
    /// error; "" when ok) }.
    Q_INVOKABLE QVariantMap setPageProperty(const QString &source, const QString &key, const QVariant &value,
                                            const QString &type);
    /// "Add property": the new property `key` with `value` (empty: the type's empty value) —
    /// refused { status: "keyExists" } when the page has the key already (either block, any case),
    /// so adding never overwrites a value. `source` as in setPageProperty().
    Q_INVOKABLE QVariantMap addPageProperty(const QString &source, const QString &key, const QVariant &value,
                                            const QString &type);
    Q_INVOKABLE QVariantMap removePageProperty(const QString &source, const QString &key);
    Q_INVOKABLE QVariantMap renamePageProperty(const QString &source, const QString &oldKey, const QString &newKey);
    /// The type menu: the value converted to `type` (markdown::convertPropertyValue); a value that
    /// cannot be kept is cleared and the result says { lost: true } (the panel's toast offers
    /// "Undo").
    Q_INVOKABLE QVariantMap setPagePropertyType(const QString &source, const QString &key, const QString &type);
    // --- Page icon and cover (docs/UI.md "Page icon and cover", markdown/pagelook.h) -------------
    QVariantMap look() const { return m_look; }
    /// The page icon: `kind` "emoji" | "app" with its `name` (an emoji; an icon name of the app,
    /// Lucide's "book-open"), written as the property `icon` (Iconize's form for app icons:
    /// `LiBookOpen`); `kind` "" removes the icon (`icon` and the Banners plugin's `banner_icon`).
    /// One undo step; { ok, status, reason } as setPageProperty().
    Q_INVOKABLE QVariantMap setPageIcon(const QString &kind, const QString &name);
    /// The cover: `target` a notebook file's vault path (written `banner: "![[link]]"` with the
    /// shortest link to it) or an http(s) URL; "" removes it (`banner` and `banner_y`). One undo
    /// step; { ok, status, reason }.
    Q_INVOKABLE QVariantMap setPageCover(const QString &target);
    /// The cover's vertical position: 0 top … 1 bottom (`banner_y`, two decimals). One undo step.
    Q_INVOKABLE QVariantMap setPageCoverPosition(double position);
    // --- The note's own options (docs/SYNTAX.md §4 "Note options", markdown/noteoptions.h) --------
    QVariantMap noteOptions() const { return m_noteOptions; }
    int codeLineNumbers() const;
    int pictureFrames() const;
    int pictureBacking() const;
    int textWidth() const;
    /// Set option `option` ("lineNumbers" | "pictureFrames" | "pictureBacking" | "textWidth" |
    /// "tasks") to `value` as
    /// in `noteOptions` ("on" / "off"; a width's name; "ignore"); "" removes every key of the
    /// option, so the device's setting holds again. The key the note has (the first of the
    /// option's keys, any case) keeps its place and its language; a new one is the interface's
    /// (`numery-linii` with a Polish interface, else `line-numbers`). One undo step; { ok, status,
    /// reason } as setPageProperty().
    Q_INVOKABLE QVariantMap setNoteOption(const QString &option, const QString &value);
    /// The page header's tags and aliases: `kind` "tags" | "aliases" (markdown::addPageListItem).
    Q_INVOKABLE QVariantMap addPageListItem(const QString &kind, const QString &item);
    Q_INVOKABLE QVariantMap removePageListItem(const QString &kind, const QString &item);
    /// Key suggestions: the notebook's property keys (EditorHost::propertyKeys()) whose folded
    /// text starts with / contains `prefix`, without the page's own keys and `brulion`:
    /// [{ key, count, type }].
    Q_INVOKABLE QVariantList suggestPropertyKeys(const QString &prefix, int limit = 12) const;
    /// Value suggestions for property `key`: after "[[" pages (written "[[<link target>]]"); tags
    /// for tags / tag; none for aliases; else the values the notebook has for the key
    /// (EditorHost::propertyValues()). Values the property holds already are left out:
    /// [{ value, count, kind: "value" | "page" | "tag", title and path (a page) }].
    Q_INVOKABLE QVariantList suggestPropertyValues(const QString &key, const QString &prefix, int limit = 12) const;
    /// The type `key` has in the notebook ("" unknown) — the type of an empty value. Cached until
    /// the host's index changes.
    Q_INVOKABLE QString notebookPropertyType(const QString &key) const;

    // --- Editing ---------------------------------------------------------------------------------
    Q_INVOKABLE void startEditing(int row, int cursor = -1);
    Q_INVOKABLE void stopEditing();
    /// Replace the whole body of a row (raw Markdown).
    Q_INVOKABLE void setBody(int row, const QString &body);
    /// Typing: replace the edit text of a row; `cursor` (edit text position) is remembered.
    Q_INVOKABLE void setEditText(int row, const QString &text, int cursor = -1);
    /// Enter: split at `cursor`. Returns { row, cursor } of the block that gets the caret.
    Q_INVOKABLE QVariantMap split(int row, int cursor);
    /// Backspace at the start: merge with the previous visible block. Returns { row, cursor }
    /// (row -1 when nothing happened).
    Q_INVOKABLE QVariantMap mergeWithPrevious(int row);
    /// Delete at the end: merge the next visible block into this one. Returns { row, cursor }.
    Q_INVOKABLE QVariantMap mergeNext(int row);
    /// Leave the list from list item `row` (document mode: Backspace at its start, Enter on an
    /// empty one): a nested item moves one level out, a top-level one becomes a paragraph in its
    /// place (BlockDocument::convertToParagraph: its marker and checkbox go, its children move out).
    /// Returns { row, cursor } of the caret (row -1 when nothing changed).
    Q_INVOKABLE QVariantMap leaveList(int row);
    /// The document mode's list button (touch toolbar): a paragraph becomes a list item "- …"
    /// (BlockDocument::convertToList; the caret keeps its place in the text), a list item leaves
    /// the list (leaveList()). Returns { row, cursor } (row -1 when nothing changed).
    Q_INVOKABLE QVariantMap toggleList(int row);
    Q_INVOKABLE bool indent(int row);
    Q_INVOKABLE bool outdent(int row);
    Q_INVOKABLE bool moveUp(int row);
    Q_INVOKABLE bool moveDown(int row);
    /// Checkbox click: todo/doing/deferred -> done, done/cancelled -> todo (recurring tasks get
    /// their next occurrence inserted above).
    Q_INVOKABLE void toggleTask(int row);
    /// Ctrl+Enter: none -> todo -> doing -> done -> none.
    Q_INVOKABLE void cycleTask(int row);
    /// Set a task status ("todo", "doing", "done", "cancelled", "deferred"; "" removes the marker)
    /// as one undo step: the status menu, Ctrl+Enter. A block that is no task becomes one. The
    /// caret of the block being edited stays in its words.
    Q_INVOKABLE void setTaskStatus(int row, const QString &status);
    /// Remove the task marker (the block stays a plain bullet).
    Q_INVOKABLE void removeTaskMarker(int row);

    // --- Task dependencies and time (docs/SYNTAX.md §5, docs/UI.md "Tasks: dependencies, subtasks
    // and time") ----------------------------------------------------------------------------------
    /// What the task menu and its hint show of the task at `row`: notebook::taskRelations() from
    /// the index (the tasks it waits for, those waiting for it, cycles, missing ids) with the
    /// clock and the subtask progress as this page has them now; {isTask: false} for a block that
    /// is no task.
    Q_INVOKABLE QVariantMap taskInfo(int row) const;
    /// Start the task's clock (`CLOCK: [now]` in its `:LOGBOOK:`), or stop it when it runs — one
    /// undo step; starting stops the clock running on another task (this page in the same step,
    /// other files written through the host). False for a block that is no task.
    Q_INVOKABLE bool toggleTaskClock(int row);
    /// The dependency picker's tasks (notebook::dependencyCandidates(); this task left out).
    Q_INVOKABLE QVariantList dependencyCandidates(int row, const QString &text, int limit = 30) const;
    /// The task at `row` waits for the task at `line` of `path`: that one gets a `🆔` when it has
    /// none (this page: the same undo step; another file: written through the host), this one a
    /// `⛔ id` (Obsidian Tasks' order). False when nothing was written.
    Q_INVOKABLE bool addTaskDependency(int row, const QString &path, int line);
    /// `id` taken out of the task's `⛔` list.
    Q_INVOKABLE bool removeTaskDependency(int row, const QString &id);
    /// Delete a block with its children. Returns the row that should get focus (-1: none).
    Q_INVOKABLE int deleteBlock(int row);
    /// Insert a new list item after `row` (its subtree) at the same depth; -1 = at the start.
    /// Document mode: after a block that is not a list item (and at the start) a paragraph.
    /// Returns the new row.
    Q_INVOKABLE int insertBlockAfter(int row, const QString &text = QString());
    /// Insert Markdown (templates, pasted text): replaces `row` when it is empty, else goes after
    /// its top-level block. Returns the first new row.
    Q_INVOKABLE int insertMarkdown(int row, const QString &markdown);
    /// `markdown`'s blocks after `row` with its subtree, at the depth of `depthRow` (-1: `row`'s;
    /// a selection's first block: after the selection's last top block) — their nesting kept below
    /// it; list items in an outline, and after a list item; paragraphs after a paragraph of the
    /// document mode — the AI in the editor's summary and continuation of blocks (docs/UI.md "AI in
    /// the editor"). One undo step. Returns the first new row (-1: nothing inserted).
    Q_INVOKABLE int insertAfterBlock(int row, const QString &markdown, int depthRow = -1);
    /// Fill the template at vault path `templatePath` ({{date}}, {{title}}, …) and insert it
    /// like insertMarkdown(). Returns the first new row (-1 when the template cannot be read).
    Q_INVOKABLE int insertTemplate(int row, const QString &templatePath);
    /// Make sure the page ends with an empty block to type into (click below the last block): a
    /// list item, in document mode a paragraph (an empty list item at the end is used as it is).
    /// Returns its row.
    Q_INVOKABLE int appendEmptyBlock();
    /// Start writing in a page that does not exist yet (a day without a note): the template at
    /// vault path `templatePath` (filled for this page — a daily note for its own day; "" or
    /// unreadable: none) becomes the page's starting text. That is no edit: the file is created
    /// by the first change, with the template, and a page left untouched writes nothing — never
    /// a note just for looking at a day. Returns the row to edit: the template's first empty
    /// bullet, else an empty one added at the end. A page that exists or has text:
    /// appendEmptyBlock().
    Q_INVOKABLE int startNewPage(const QString &templatePath);

    // --- Zoom and folding -------------------------------------------------------------------------
    Q_INVOKABLE void zoomInto(int row);
    Q_INVOKABLE void zoomOut();
    /// Zoom to the breadcrumb entry `row` (-1: whole page). The block being edited stays shown
    /// (the folds over it open); a zoom that does not hold it stops editing.
    Q_INVOKABLE void zoomTo(int row);
    Q_INVOKABLE void toggleFold(int row);
    Q_INVOKABLE void setFolded(int row, bool folded);
    /// Fold everything with children (true) or unfold all (false).
    Q_INVOKABLE void foldAll(bool folded);
    /// Restore folds from lines (foldState of an earlier session).
    Q_INVOKABLE void setFoldState(const QVariantList &lines);
    /// Make a row visible: leave a zoom that does not contain it, unfold its ancestors.
    Q_INVOKABLE void reveal(int row);
    /// Row of the block containing document line `line` (-1 when none) — routes with `line`.
    Q_INVOKABLE int rowOfLine(int line) const;
    /// Row of the block with id `blockId` (-1 when none) — routes with `blockId`.
    Q_INVOKABLE int rowOfBlockId(const QString &blockId) const;
    /// Remember a block for something that acts on it later (a dialog): rows shift when the page
    /// changes meanwhile (sync, undo, edits). Returns a handle for trackedRow(); untrack() it.
    Q_INVOKABLE int trackBlock(int row);
    /// Current row of a tracked block; -1 when it is gone (removed, or itself changed by an
    /// external change — it is not guessed which block it became). Undo and redo keep the blocks
    /// they change; a block they bring back is tracked again.
    Q_INVOKABLE int trackedRow(int handle) const;
    Q_INVOKABLE void untrack(int handle);
    Q_INVOKABLE int nextVisibleRow(int row) const;
    Q_INVOKABLE int previousVisibleRow(int row) const;
    Q_INVOKABLE int lastVisibleRow() const;

    // --- Inline insertions --------------------------------------------------------------------------
    /// Insert a token (e.g. "📅 2026-10-15") at `cursor` of the row's edit text with spacing.
    /// Returns the new cursor.
    Q_INVOKABLE int insertToken(int row, int cursor, const QString &token);
    /// Replace [from, to) of the row's edit text. Returns the new cursor (end of `text`).
    Q_INVOKABLE int replaceRange(int row, int from, int to, const QString &text);

    // --- Spell checking in rendered blocks (docs/UI.md "Spell checking") -----------------------
    /// `html` (the row's html role, as the binding read it) with the block's misspelled words
    /// underlined in `color` (BlockListModel::spellMarkedHtml over the app's SpellCheck, or
    /// setSpellCheck()'s); `revision` (SpellCheck.revision) only makes a binding follow new
    /// verdicts. `html` itself when it is no longer the row's rendering.
    Q_INVOKABLE QString spellMarkedHtml(int row, const QString &html, int revision, const QVariant &color) const;
    /// The misspelled word at `position` of the row's rendered text ({from, to — its range in the
    /// block's body —, word, text}; {} when none: BlockListModel::misspelledInRendered).
    Q_INVOKABLE QVariantMap misspelledInRendered(int row, int position) const;
    /// A correction in a block that is not edited: [from, to) of the row's body — still `text` —
    /// replaced by `replacement`, one undo step. False (nothing changed) when the body no longer
    /// has `text` there or the page is read-only.
    Q_INVOKABLE bool replaceInBody(int row, int from, int to, const QString &text, const QString &replacement);
    /// The SpellCheck of the methods above (tests; null: SpellCheck::instance()).
    void setSpellCheck(SpellCheck *spell) { m_spell = spell; }
    /// "Highlight" (docs/UI.md "Coloured highlights"): highlight [from, to) of the row's edit text in
    /// `color` (a palette name, markdown::parseHighlightColorName: "default" writes `==…==`,
    /// another `<mark style="background: …;">…</mark>`), recolour the highlight around it, or
    /// with "" remove that highlight (markdown::setHighlight). One undo step. { changed, from, to
    /// (the highlighted text in the new edit text, to select), refused (a selection over several
    /// lines or one cutting a highlight's marker: nothing changed) }; nothing changes for an
    /// unknown colour either.
    Q_INVOKABLE QVariantMap setHighlight(int row, int from, int to, const QString &color);
    /// Text with line breaks pasted / dropped / committed into [from, to) of a row's edit text
    /// (text and heading blocks): several Markdown blocks (a list, paragraphs) become blocks
    /// after this one (the first joins the text before the caret, relative nesting kept, the
    /// text after the caret goes to the end of the last one); a single multi-line block is
    /// inserted as is. One undo step. Returns { row, cursor } of the caret.
    Q_INVOKABLE QVariantMap pasteText(int row, int from, int to, const QString &text);
    /// pasteText() of the AI in the editor's change (docs/UI.md "AI in the editor"), then editing
    /// at its end. Returns the row edited (-1: nothing changed).
    Q_INVOKABLE int pasteAndEdit(int row, int from, int to, const QString &text);
    /// The block id of a row, adding ` ^id` when missing as one undo step (ids any block of the
    /// vault has — EditorHost::blockIdTaken() — are avoided). "" when the block cannot carry an id.
    Q_INVOKABLE QString ensureBlockRef(int row);
    /// copyLink(row, "blockRef"). Returns the id ("" when nothing was copied).
    Q_INVOKABLE QString copyBlockRef(int row);

    // --- Block selection (docs/UI.md "Selecting and copying") --------------------------------------
    /// Select the visible rows from `anchor` to `focus` (in either order) with their subtrees;
    /// editing stops. The frontmatter / page properties are never part of a range (a lone one can
    /// be selected). Invalid rows clear the selection.
    Q_INVOKABLE void selectRange(int anchor, int focus);
    /// Move the focus end to `row` (Shift+click, a drag, a tap in the touch selection mode): from
    /// the anchor, or from the block being edited, else `row` alone.
    Q_INVOKABLE void extendSelectionTo(int row);
    /// Ctrl+click (a tap with the touch tools' "One by one"): `row` with its subtree into the
    /// selection or out of it, the rest stays — the selection may get gaps. A range becomes its
    /// top blocks first; the block being edited joins (editing stops). A row selected only as part
    /// of a selected block's subtree stays (it goes with that block). Both ends move to `row` when
    /// it was added, else to the block picked last before it. The page properties are never
    /// picked. Returns "added", "removed", "inParent" (nothing changed) or "" (not a row).
    Q_INVOKABLE QString toggleSelected(int row);
    /// Shift+↓ (`step` 1) / Shift+↑ (-1): the focus end goes to the next / previous visible row
    /// that changes the selection (it jumps over rows already inside the selected subtrees); with
    /// nothing selected the block being edited is the anchor. False when nothing changed.
    Q_INVOKABLE bool extendSelection(int step);
    /// Ctrl+A: every visible block (no frontmatter, no hidden note-mode row), in a zoom the zoomed
    /// block's subtree. Editing stops.
    Q_INVOKABLE void selectAll();
    Q_INVOKABLE void clearSelection();
    /// The selected rows (subtrees included, ascending).
    Q_INVOKABLE QVariantList selectedRows() const;
    /// The selection as Markdown (markdown::blocksMarkdown) / plain text (blocksPlainText): its
    /// top blocks in document order, each with its subtree (a selection with gaps too).
    Q_INVOKABLE QString selectionMarkdown() const;
    Q_INVOKABLE QString selectionPlainText() const;
    /// Word and character counts and the reading time of the page as it is now (its source in
    /// source mode; stats/textstats.h): { words, characters, charactersNoSpaces, readingMinutes,
    /// length } — length is the text's size, for a caller that waits longer after typing in a
    /// long page —; {} before it is loaded. (docs/UI.md "Statistics and focus mode".)
    Q_INVOKABLE QVariantMap pageStats() const;
    /// pageStats() counted on a worker thread (the text taken now; counting a 5000-block page
    /// takes the GUI thread some 100 ms — docs/PERFORMANCE.md "L7"): pageStatsCounted() follows
    /// from the event loop with the counts of the last request — an earlier one still counting, a
    /// request before another page was loaded, gives nothing. {} before the page is loaded.
    /// (Single-threaded builds count from the event loop.)
    Q_INVOKABLE void countPageStats();
    /// The same of a selection: `editSelection` (the Markdown selected in the block being edited)
    /// when it is not empty, else the selected blocks; {} when nothing is selected.
    Q_INVOKABLE QVariantMap selectionStats(const QString &editSelection = QString()) const;
    /// Copy the selection: Markdown as text/plain plus the host's text/html (EditorHost::renderHtml,
    /// rendered when another application asks for it: writeClipboard()), or `plainText`; on Linux
    /// also the primary selection. Returns { ok, count (visible blocks), reason: "empty" |
    /// "tooLarge" | "noClipboard" }.
    Q_INVOKABLE QVariantMap copySelection(bool plainText = false);
    /// Copy, then delete the selection (one undo step). The cut blocks' ids are kept by the next
    /// paste of this text (a move). copySelection()'s result plus { row } (selected afterwards).
    Q_INVOKABLE QVariantMap cutSelection();
    /// Delete the selection with its subtrees (one undo step, which restores the selection); the
    /// block before it is selected. Returns its row (-1: none).
    Q_INVOKABLE int deleteSelection();
    /// Tab / Shift+Tab on the selection (BlockDocument::indentRange — all or nothing — /
    /// outdentRange). The document mode indents only when every top block is a list item. A
    /// selection with gaps is neither indented nor moved (selectionContiguous).
    Q_INVOKABLE bool indentSelection();
    /// The selection could be indented / outdented at all: not the zoomed block, and in the
    /// document mode only list items (its paragraphs and headings have no outline). The
    /// selection tools offer "Indent" / "Outdent" only then. (Gaps are not asked about
    /// here: the tools say why such a selection does not move.)
    Q_INVOKABLE bool canIndentSelection() const;
    Q_INVOKABLE bool outdentSelection();
    /// Alt+↑ / Alt+↓: the selected sibling blocks move together (BlockDocument::moveRangeUp/Down).
    Q_INVOKABLE bool moveSelectionUp();
    Q_INVOKABLE bool moveSelectionDown();
    /// Drag to move (the page drawn by Atrament, docs/ATRAMENT.md M2 step 4): the selected blocks
    /// (consecutive siblings, each with its subtree) go to `place` — between any two rows, as deep as
    /// it says: a child of the block above, out of their parent, into another one (blockmove.h) — as
    /// one undo step, a folded new parent opened; they stay selected. False when nothing moved (no
    /// selection, gaps in it, a place planBlockMove() refuses or where they are, outside the zoomed
    /// block or the zoomed block itself, reading mode).
    bool moveSelectionTo(BlockPlace place);
    bool canMoveSelectionTo(BlockPlace place) const;
    /// Blocks moved here from another page (the journal stream's days, docs/ATRAMENT.md M2 step 4):
    /// `markdown`'s blocks (blocksMarkdown(): its first block at column 0) inserted at `place`, their
    /// nesting kept below its depth, their block ids kept — a move: the page they leave deletes them
    /// (an id this page has already is left out) — as one undo step. The rows inserted (none: count
    /// 0 — nothing to insert, a place placeTarget() refuses or outside the zoom, a block that is no
    /// list item below the top level, reading mode).
    markdown::RowRange insertBlocksAt(BlockPlace place, const QString &markdown);
    bool canInsertBlocksAt(BlockPlace place) const;
    /// Ctrl+Enter: every visible list item and paragraph the selection spans gets the status that
    /// follows the first one's (none → todo → doing → done → none). One undo step. The rows from
    /// one end to the other — the picked blocks of a selection with gaps: a parent selected alone
    /// changes, not the children it brings along (they are copied, moved and deleted with it).
    Q_INVOKABLE void cycleSelectionTasks();
    /// Set the task status of those blocks ("" removes it).
    Q_INVOKABLE void setSelectionTaskStatus(const QString &status);
    /// Ctrl+V with blocks selected: the selection is replaced by `text` (Markdown, split into
    /// blocks like pasteText(); the selection's own ids are kept; a pasted note's YAML
    /// frontmatter is left out, Logseq page properties become a block). The page's own properties
    /// are never replaced: selected, the paste goes in below them. One undo step; the pasted
    /// blocks are selected. Returns { row, count } (row -1: nothing pasted, nothing changed).
    Q_INVOKABLE QVariantMap replaceSelection(const QString &text);
    /// replaceSelection() with the clipboard's text (clipboardText()); pictures from the internet
    /// new on the page add { webPictures } as pasteClipboard() does.
    Q_INVOKABLE QVariantMap pasteOverSelection();
    /// Copy [from, to) of a row's edit text exactly (no-break spaces kept — a TextEdit's own copy
    /// turns them into spaces): in-block Ctrl+C / Ctrl+X. { ok, reason } like copySelection().
    /// `cut`: the caller removes the text next (Ctrl+X) — its block ids go with it (a move, like
    /// cutSelection()).
    Q_INVOKABLE QVariantMap copyEditText(int row, int from, int to, bool cut = false);
    /// What a paste inserts: the clipboard's text, or — when the clipboard has HTML (a browser,
    /// an office app) and its text does not look like Markdown — that HTML as Markdown
    /// (EditorHost::htmlToMarkdown). This app's own copies (its last one, or HTML marked as made
    /// by Brulion — EditorHost::renderHtml — also after a restart) are their text: the Markdown.
    /// "" when there is no text.
    Q_INVOKABLE QString clipboardText() const;
    /// In-block Ctrl+V: pasteText() of clipboardText() into [from, to). { row, cursor }, row -1
    /// when the clipboard has no text. Pictures from the internet the paste brought (not this
    /// app's own copy): the address of one alone (a browser's "Copy image address":
    /// isPictureAddress(), pasted as a bare URL into a block showing pictures) adds
    /// { pictureUrl, pictureFrom, pictureTo } (where it is in the row's edit text, for
    /// urlToPicture()); else `![](https://…)` new on the page (HTML of a web page) add
    /// { webPictures: [url as written] } (for downloadWebPictures()).
    Q_INVOKABLE QVariantMap pasteClipboard(int row, int from, int to);
    /// The bare address `url` at [from, to) of the row's edit text (pasteClipboard()'s
    /// pictureUrl) as the picture `![](url)` — one undo step —, with `download` stored in the
    /// notebook right away (insertWebPicture()). { row, cursor }; row -1 when that text is no
    /// longer there (edited since) or `url` is no web address: nothing changes.
    Q_INVOKABLE QVariantMap urlToPicture(int row, int from, int to, const QString &url, bool download);
    /// `text` is an http(s) address without blanks whose path names a picture file
    /// (paths::isPicturePath: ".jpg", ".png", ".webp"…): a picture's address by its form alone.
    static bool isPictureAddress(const QString &text);

    // --- Links to this page, its headings and blocks (docs/SYNTAX.md §2 "Copied links") -----------
    /// The text of a link of `kind` to `row`:
    ///   "blockRef"  ((id))           — Logseq style, resolved in the whole notebook;
    ///   "blockLink" [[Page#^id]]     — Obsidian style;
    ///   "heading"   [[Page#Heading]] — `row` is a heading; a name another heading has too: an
    ///                                  Obsidian heading path [[Page#Parent#Heading]] when that is
    ///                                  unique (markdown::uniqueHeadingFragment), else [[Page#^id]];
    ///   "embed"     a heading's section ![[Page#Heading]] (the same fallbacks: ![[Page#^id]]),
    ///               any other block !((id));
    ///   "page"      [[Page]] (`row` is ignored).
    /// "Page" is linkTarget(). The block id kinds add an id when the block has none (one undo
    /// step, ensureBlockRef()); the heading and page kinds change nothing. Returns { ok, text,
    /// reason }; reason when not ok: "noPage" (no path), "noRow", "notHeading", "sourceMode" (the
    /// blocks are not being edited), "readOnly" (a new id is needed but allowNewBlockIds is
    /// false), "readingMode" (a new id is needed but the page is readOnly), "noId" (the block
    /// cannot carry an id: frontmatter, an unclosed code fence).
    Q_INVOKABLE QVariantMap linkText(int row, const QString &kind);
    /// linkText() put on the clipboard. Not ok with reason "noClipboard" (and the text) when the
    /// platform has no clipboard or it did not take the text — success is never claimed then.
    Q_INVOKABLE QVariantMap copyLink(int row, const QString &kind);
    /// The page as every copied link names it (notebook::pageLinkTarget(), the same text as the
    /// page menu and `brulion-cli block link`): a daily note by its file name, else the host's
    /// shortest link target (EditorHost::linkTarget(): the title, or the shortest folder path
    /// that tells it from a page of the same name, "Projekty/Dom").
    Q_INVOKABLE QString linkTarget() const;
    /// The row of the heading `fragment` names ([[Page#Heading]], an Obsidian heading path
    /// [[Page#A#B]], a fragment written by hand; markdown::findHeading — the matcher embeds use
    /// too); -1 when none.
    Q_INVOKABLE int rowOfHeading(const QString &fragment) const;
    /// A block of this page embeds the attachment at vault path `path` (`![[x.m4a]]`, `![](…)`).
    bool embedsAttachment(const QString &path) const;
    /// The row of the heading whose section holds `row`: the last heading at or above it (the
    /// side panel's outline marks the same one, OutlineModel::entryForSourceRow); -1 when none.
    Q_INVOKABLE int headingRowFor(int row) const;
    /// `row` is a heading ("## …", also a Logseq "- ## …" item).
    Q_INVOKABLE bool isHeading(int row) const;
    /// Add a reminder (`⏰`/`⏰!` at `at`, "YYYY-MM-DD HH:mm"), or replace the reminder token at
    /// body range [from, to) (a clicked chip). `recurrence` sets the block's 🔁 rule
    /// (markdown::setBlockRecurrence(): only the rule's text, unchanged when it is the same rule);
    /// an empty rule removes it when editing an existing reminder. A caret at the end of
    /// the edited text that what was written reaches stays at the end, after an added space
    /// (never saved while nothing follows it: rememberEditorSpace()).
    Q_INVOKABLE void setReminder(int row, const QString &at, bool alarm, const QString &recurrence,
                                 int from = -1, int to = -1);
    /// The date dialog switched to "Reminder" / "Alarm": the date token of `field` ("due",
    /// "scheduled", "start") on the row's first line, if any, becomes a reminder (`⏰`, `⏰!` with
    /// `alarm`) at `at` ("YYYY-MM-DD HH:mm") — added as setReminder() adds one, the block's 🔁 rule
    /// kept. One undo step; nothing when `at` is no date.
    Q_INVOKABLE void setReminderFor(int row, const QString &field, const QString &at, bool alarm);
    /// Remove the token at body range [from, to).
    Q_INVOKABLE void removeToken(int row, int from, int to);
    /// Set (or remove with an empty spec) the date token of `field` ("due" 📅, "scheduled" ⏳,
    /// "start" 🛫) on the row's first line.
    Q_INVOKABLE void setDateToken(int row, const QString &field, const QString &spec);
    /// Set (or remove with "") the 🔁 rule of a row (any phrasing; written canonical): only the
    /// rule's text changes, words after it stay (markdown::setBlockRecurrence()).
    Q_INVOKABLE void setRecurrence(int row, const QString &rule);
    /// The reminder at body range [from, to): { at, alarm, recurrence, context } for
    /// BReminderDialog.edit(); empty when there is no reminder there.
    Q_INVOKABLE QVariantMap reminderAt(int row, int from, int to) const;
    /// The body characters before the row's edit text (the task marker…): a range of the edited
    /// text plus this is the same range of the body (reminderAt(), a reminder chip of the edited
    /// block). 0 for a row that is not there.
    Q_INVOKABLE int editOffsetAt(int row) const;
    /// The token a `date:FROM-TO`, `reminder:FROM-TO`, `recur:FROM-TO`, `prio:FROM-TO` or
    /// `day:FROM-TO` link of the row's rendered text names (its menu, DateChipMenu: a right-click or
    /// long press on it): { from, to } (body range), kind ("due" | "scheduled" | "start" | "created"
    /// | "done" | "cancelled" | "reminder" | "recurrence" | "priority" | "day"), at ("YYYY-MM-DD
    /// [HH:mm]"), date, time ("" without one), alarm, rule, priority, logseq, isTask (editor::
    /// tokenChip()); a day link also url (its page: link, what a click opens) and copyText; empty
    /// when the link names no token.
    Q_INVOKABLE QVariantMap dateChip(int row, const QString &url) const;
    /// dateChip(row, url)'s "url" ("" without one): typed, for QML compiled ahead of time.
    Q_INVOKABLE QString dateChipUrl(int row, const QString &url) const;
    /// The reminder chip at range [from, to) of the row's edit text (a right-click or a long press
    /// on a chip of the edited block, InlineEditor): what dateChip() returns for it (body ranges);
    /// empty when no reminder is there.
    Q_INVOKABLE QVariantMap editTextChip(int row, int from, int to) const;
    /// The zoom breadcrumb's entries for BBreadcrumb (ZoomBreadcrumb): [{ title }] — the page
    /// `pageTitle`, then each entry of `crumbs` (breadcrumb()), "…" for one without a title.
    Q_INVOKABLE QVariantList breadcrumbItems(const QString &pageTitle, const QVariantList &crumbs) const;
    /// The row of breadcrumb() entry `i` (-1 out of range).
    Q_INVOKABLE int breadcrumbRow(int i) const;
    /// One edit of a token menu on body range [from, to) of a row (markdown::applyTokenAction():
    /// "set", "move", "shift", "alarm", "reminder", "remove", "recurrence", "priority",
    /// "blockRecurrence", "blockPriority"; on a [[day]] link "set", "move", "shift") — only the
    /// token's bytes change. One undo step; false when nothing changed. In the edited row a caret
    /// after the token keeps its place in the text (one inside it goes to its start).
    Q_INVOKABLE bool applyTokenAction(int row, int from, int to, const QString &action, const QVariant &a = {},
                                      const QVariant &b = {});
    /// The token a link of a block copy's rendered text names: `raw` is the block's Markdown as a
    /// query result or an embed has it (an item of another page, rendered with renderContextFor())
    /// — what dateChip() returns, with `ref` naming the token for editTokenIn(); empty when there is
    /// none (day links are no tokens there: they are page links).
    Q_INVOKABLE QVariantMap tokenChipIn(const QString &raw, const QString &url) const;
    /// A token menu's edit (applyTokenAction()'s actions) on the token `ref` (tokenChipIn()) of the
    /// block on `line` of `path` whose Markdown the copy has as `raw` (a block with another text
    /// there: the nearest one with that text; none: nothing is written, "gone"): on this page an
    /// undoable edit of that block; in another file the
    /// edit is written like a hand edit (markdown::editBlockToken(), only if the file did not change
    /// meanwhile: EditorHost::writeIfUnchanged()) and can be undone with undoTokenEdit(undo).
    /// Returns { ok, undo (0: this page's undo, or nothing to undo), reason ("gone": the block or
    /// its token is not there any more, "changed", "failed", "unchanged") }.
    Q_INVOKABLE QVariantMap editTokenIn(const QString &path, int line, const QString &raw, const QVariantMap &ref,
                                        const QString &action, const QVariant &a = {}, const QVariant &b = {});
    /// Put back what editTokenIn() changed in another file (`undo`: its handle) — only while the
    /// file still holds what that edit wrote. False when it changed, was renamed or deleted since,
    /// or the handle is gone (a missing file is never written anew).
    Q_INVOKABLE bool undoTokenEdit(int undo);
    /// A token link of a table cell's rendered text (`url`, its range in the cell's text): as
    /// dateChip() with the range in the cell (tableRow -1 = header). Empty when there is none.
    Q_INVOKABLE QVariantMap tableCellChip(int row, int tableRow, int column, const QString &url) const;
    /// applyTokenAction() on range [from, to) of a table cell's text: only that cell's text changes
    /// in its row as written (the other cells, padding and pipes stay; a row that would read
    /// differently then is written anew with setTableCell()). One undo step; false when nothing
    /// changed.
    Q_INVOKABLE bool applyTableCellToken(int row, int tableRow, int column, int from, int to, const QString &action,
                                         const QVariant &a = {}, const QVariant &b = {});
    /// The token at [from, to) of a line of Markdown as written (source mode's chips: a line of
    /// the file): as dateChip() with the range in that text. Empty when there is none.
    Q_INVOKABLE QVariantMap textChip(const QString &text, int from, int to) const;
    /// applyTokenAction() on range [from, to) of `text` (a line of source mode): the text it
    /// becomes, `text` itself when the action changes nothing. Pure: source mode writes it.
    Q_INVOKABLE QString textTokenAction(const QString &text, int from, int to, const QString &action,
                                        const QVariant &a = {}, const QVariant &b = {}) const;
    /// The date token at body range [from, to) gets `spec` ("YYYY-MM-DD [HH:mm]") — only its value
    /// changes; an empty spec removes the token. One undo step.
    Q_INVOKABLE void setDateTokenAt(int row, int from, int to, const QString &spec);
    /// The date token at [from, to) moved by `days` and `minutes` from its own date (shiftedSpec;
    /// a reminder without a time starts from the default reminder time).
    Q_INVOKABLE void shiftDateTokenAt(int row, int from, int to, int days, int minutes = 0);
    /// The date token at [from, to) moved to today + `days`, its time kept.
    Q_INVOKABLE void moveDateTokenTo(int row, int from, int to, int days);
    /// The reminder at [from, to) becomes an alarm (`⏰!`) or a plain reminder (`⏰`).
    Q_INVOKABLE void setReminderAlarmAt(int row, int from, int to, bool alarm);
    /// Text of a row for dialog context (tokens and markers stripped).
    Q_INVOKABLE QString blockContext(int row) const;
    /// Current values of a row's date tokens: { due, scheduled, start, recurrence }.
    Q_INVOKABLE QVariantMap blockDates(int row) const;
    /// Journal page link for a date "YYYY-MM-DD": "[[2026-10-15]]" (journal file format of the vault).
    Q_INVOKABLE QString journalLink(const QString &date) const;

    /// Accept a completion: `trigger` from SuggestionModel.detect(), `item` from
    /// SuggestionModel.get(). Returns { cursor, action } — action "" or, for slash commands
    /// that need a dialog: "reminder", "alarm", "due", "scheduled", "recurrence", "date",
    /// "template", or "complete" (a new completion should be started, e.g. after "![[").
    Q_INVOKABLE QVariantMap applyCompletion(int row, const QVariantMap &trigger, const QVariantMap &item);
    /// Run a slash command on [from, to) (the "/query" text) of the row's edit text.
    Q_INVOKABLE QVariantMap applySlashCommand(int row, int from, int to, const QString &command);
    /// An extension's slash item (SuggestionModel: command "ext:<extension>/<id>") on [from, to):
    /// its Markdown (`insertText`) in place of the typed "/query" — one line at the caret, as /today
    /// writes its link; blocks in place of the block when nothing else is in it, else after it —, or,
    /// without Markdown, the typed text removed and { action: "extension", extension, itemId }: the
    /// editor runs the item on the block (AppScripting.activate("slash", …)). One undo step.
    QVariantMap applySlashContribution(int row, int from, int to, const QVariantMap &item);

    // --- Tables -----------------------------------------------------------------------------------
    /// Set a cell (tableRow -1 = header) and rewrite the table. `typing`: the cell editor calls
    /// this on every change, so nothing typed waits for the cell to be left (suspend, close);
    /// consecutive typing in one cell is one undo step.
    Q_INVOKABLE void setTableCell(int row, int tableRow, int column, const QString &text, bool typing = false);
    /// Esc in a cell editor: undo that cell's typing (its one undo step), so the table is back to
    /// its exact previous text; nothing happens when the cell was not changed.
    Q_INVOKABLE void cancelTableCell(int row, int tableRow, int column);
    Q_INVOKABLE void addTableRow(int row);
    Q_INVOKABLE void addTableColumn(int row);
    Q_INVOKABLE void removeTableRow(int row, int tableRow);
    // Rows and columns in place, one undo step each; the formulas' references follow their cells
    // (calc/table.h). Out of range: nothing.
    /// A new row at `at` (0 = under the header).
    Q_INVOKABLE void insertTableRow(int row, int at);
    Q_INVOKABLE void moveTableRow(int row, int from, int to);
    /// A new column at `at`, called "Column N" ("Kolumna N" in Polish; a name no other column has).
    Q_INVOKABLE void insertTableColumn(int row, int at);
    /// Not the only column.
    Q_INVOKABLE void removeTableColumn(int row, int column);
    Q_INVOKABLE void moveTableColumn(int row, int from, int to);
    /// `align`: "left", "center", "right", "" = none (the delimiter row's colons).
    Q_INVOKABLE void setTableColumnAlign(int row, int column, const QString &align);
    // Sorting, filters and CSV (docs/SYNTAX.md §9 "Sorting and filtering tables", "CSV").
    /// Sort the table's rows by `column` (calc::sortTableText(): numbers, dates, Polish order,
    /// stable, empty cells last, summary rows in place; each row keeps its line byte for byte unless
    /// A1 references follow it). One undo step; false when the rows are in that order already, the
    /// column is out of range or the table is too long.
    Q_INVOKABLE bool sortTable(int row, int column, bool descending);
    /// The view's filter of a column ("> 100", "!tekst", "zolw"; "" none): rows that do not match
    /// are hidden, nothing is written (BlockListModel::setTableFilter()).
    Q_INVOKABLE void setTableFilter(int row, int column, const QString &text);
    /// Show the table's filter row (`open`) or hide it, clearing every filter.
    Q_INVOKABLE void setTableFilterOpen(int row, bool open);
    /// The table as CSV (io::tableToCsv(): formulas as their results); "" when `row` is no table.
    Q_INVOKABLE QString tableCsv(int row) const;
    /// tableCsv() on the clipboard; false when there is none or `row` is no table.
    Q_INVOKABLE bool copyTableCsv(int row);
    // Cell ranges (the table's cell selection, io/tablecells.h): `rows` are the table's row indexes
    // as shown, in order (-1 the header), the columns `firstColumn`..`lastColumn`.
    /// The cells as "tsv" (spreadsheets: formulas as results) or "markdown" (a table of its own);
    /// "" when `row` is no table or the range names no cell.
    Q_INVOKABLE QString tableCellsText(int row, const QList<int> &rows, int firstColumn, int lastColumn,
                                       const QString &format) const;
    /// tableCellsText() on the clipboard; `cut` empties the cells too (one undo step). { ok, reason }
    /// as copyText(), with `ok` false and reason "" when there was nothing to copy.
    Q_INVOKABLE QVariantMap copyTableCells(int row, const QList<int> &rows, int firstColumn, int lastColumn,
                                           const QString &format, bool cut = false);
    /// Empty the cells (one undo step); how many had text.
    Q_INVOKABLE int clearTableCells(int row, const QList<int> &rows, int firstColumn, int lastColumn);
    /// How many cells `text` holds as a grid (io::parsePastedCells()): more than one is a paste
    /// into several cells, one a text for the cell's own field.
    Q_INVOKABLE int pastedCellCount(const QString &text) const;
    /// Paste `text` (a Markdown table, TSV, CSV or lines: io::parsePastedCells()) with its top-left
    /// cell at (`rows.first()`, `column`): `rows` are the rows from there down as shown, the
    /// selection the paste is made over `selectedRows` x `selectedColumns` (one value fills it).
    /// One undo step. { ok, cells, rowsAdded, columnsCut, rows, columns (the rectangle filled), truncated, readOnly }; ok false when
    /// nothing changed.
    Q_INVOKABLE QVariantMap pasteTableCells(int row, const QList<int> &rows, int column, int selectedRows,
                                            int selectedColumns, const QString &text);
    /// pasteTableCells() of the clipboard's text (clipboardText()).
    Q_INVOKABLE QVariantMap pasteClipboardCells(int row, const QList<int> &rows, int column, int selectedRows,
                                                int selectedColumns);
    /// pastedCellCount() of the clipboard's text.
    Q_INVOKABLE int clipboardCellCount() const;
    /// "<page title>.csv" for the save picker.
    Q_INVOKABLE QString tableCsvFileName(int row) const;
    /// Write tableCsv() (with a UTF-8 BOM, which spreadsheets need to read Polish letters) to a
    /// picked file (local or an Android content:// document). False when it could not be written.
    Q_INVOKABLE bool saveTableCsv(int row, const QUrl &url);
    /// Browser (WebAssembly): the browser's save picker or a download of the CSV; false elsewhere.
    Q_INVOKABLE bool downloadTableCsv(int row);
    /// "/Table from CSV…": the CSV text `text` as a table block (io::tableFromCsv()) in place of the
    /// empty block `row` (the command's own), else after it. One undo step. Returns { row, truncated }
    /// (row -1: nothing read — not a CSV with text, or too large).
    Q_INVOKABLE QVariantMap insertCsvTable(int row, const QString &text);
    /// The same for a picked file (desktop and Android: FilePicker), read as text (UTF-8, else
    /// windows-1250/1252: text::decodeText); { row: -1 } when it cannot be read or is too large.
    Q_INVOKABLE QVariantMap insertCsvFile(int row, const QUrl &url);
    /// Browser: the browser's file picker for a CSV file, inserted as insertCsvTable() does
    /// (asynchronously: csvTableInserted() / csvTableFailed()). False elsewhere.
    Q_INVOKABLE bool pickCsvInBrowser(int row);

    // --- Links ----------------------------------------------------------------------------------
    /// A link of the rendered text was activated (page:, tag:, block:, ext:, task:, reminder:;
    /// date: chips do nothing here — a click on them edits the text, their menu is dateChip()).
    /// Returns {} when handled; { action: "reminder", from, to } for the reminder dialog;
    /// { action: "scrollTo", row } for a block or heading of this page — `((id))`, `[[#^id]]`,
    /// `[[#Heading]]` and links naming this page (`[[ThisPage#^id]]`, `[[ThisPage#A#B]]`), every
    /// time, also when the route would not change; { action: "notFound", kind: "block" |
    /// "heading" | "ref" (a `((id))`), name } when that block or heading is nowhere (a block moved
    /// to another page is opened there: EditorHost::blockIdTaken once the index is complete, the
    /// shell's route resolution).
    /// A path part of a link (part:, docs/SYNTAX.md §2 "Path parts") navigates to
    /// {view: "page", target: the part's prefix, linkTarget, linkPart, from: this page} — the host
    /// resolves it to the page, the folder's pages or a new page; a malformed one does nothing.
    /// An encrypted fragment's chip (`encrypted:<from>-<to>`, docs/UI.md "Encrypted notes") gives
    /// {action: "encrypted", from, to (the fragment's range in the block's body), fragment (its
    /// text), hint}: the editor's unlock dialog takes it from there. A link to a moment of a sound
    /// this page embeds (`[[x.m4a#t=83|1:23]]`: a transcript's) gives {action: "playMedia", path,
    /// start (ms)}: the editor plays it there (MediaPlayback.playAt), the page stays.
    Q_INVOKABLE QVariantMap activateLink(int row, const QString &url, bool newPane = false);
    /// The encrypted fragment `fragment` of row `row` — at [from, to) of its body, else wherever the
    /// block now holds it (typed around meanwhile) — replaced by `text` (the fragment saved again,
    /// with a new password, or its plaintext: "Decrypt permanently"), one undo step. False when the
    /// block no longer holds that fragment or refuses edits (reading mode).
    Q_INVOKABLE bool replaceEncryptedFragment(int row, int from, int to, const QString &fragment, const QString &text);
    /// The URL Alt+Enter follows at `position` of block `row`'s edit text (InlineEditor positions,
    /// mapped onto the body past the hidden task marker): InlineRenderer::linkUrlAt() with the
    /// row's render context — part: on a path part of a link, page: elsewhere in it, tag:, block:,
    /// ext:; "" when no link is there (also in a code, table or frontmatter block).
    Q_INVOKABLE QString linkAtCursor(int row, int position) const;
    /// The same for a text that is not a block's body (a table cell being edited): `text` read
    /// with block `row`'s render context.
    Q_INVOKABLE QString linkInText(int row, const QString &text, int position) const;
    /// What the menu of a link (LinkMenu: a right-click or long press on a page:, tag:, block: or
    /// ext: link) needs — `fromPath`: the page the link is written on ("" = this one; query
    /// results and embeds of other pages): { kind ("page" | "tag" | "block" | "ext"), unresolved
    /// (a page that does not exist yet), path (the page it opens), tag, copyText (what "Copy"
    /// puts on the clipboard: `[[Page#Heading]]` by the page's shortest link target — it works
    /// pasted on any page —, as written when it does not exist; `#tag` / `#[[tag with spaces]]`;
    /// `((id))`; the address) }; empty for other links. A path part of a link (part:): { kind:
    /// "page", part: true, target: "page" | "folder" | "new", unresolved (target "new"), path (the
    /// page or the folder), folder (the folder's path, "" else), copyText ([[Page]], "Folder/",
    /// [[prefix]]) }; {} for a malformed one.
    Q_INVOKABLE QVariantMap linkMenu(const QString &url, const QString &fromPath = QString()) const;
    /// Put `text` on the clipboard: { ok, text, reason ("noClipboard" when the platform has none
    /// or it did not take the text) } — as copyLink() reports it.
    Q_INVOKABLE QVariantMap copyText(const QString &text);
    /// Open a route through the host (the shell's navigation; `newPane`: the side panel).
    Q_INVOKABLE void navigate(const QVariantMap &route, bool newPane = false);

    // --- Tasks and blocks elsewhere (query results, embeds) ------------------------------------------
    /// Set the status of the task on `line` (0-based) of `path` ("" = no status: the marker goes):
    /// on this page as an editing command (undo), in other files through the host's QueryHost.
    /// False when nothing changed or the host cannot edit other files.
    Q_INVOKABLE bool setTaskStatusAt(const QString &path, int line, const QString &status);
    /// A checkbox click on a task shown elsewhere: toggledStatus(currentStatus) at path:line.
    Q_INVOKABLE bool toggleTaskAt(const QString &path, int line, const QString &currentStatus);
    /// Open `path` at `line` (-1: the page): this page gives { action: "scrollTo", row } for the
    /// editor, other pages are opened through the host (route { view: "page", path, line }).
    Q_INVOKABLE QVariantMap openLocation(const QString &path, int line, bool newPane = false);

    // --- Attachments (pasted / dropped / picked pictures and files) ----------------------------------
    /// The clipboard holds a picture (a screenshot, a copied image) or copied files to paste as
    /// attachments instead of text.
    Q_INVOKABLE bool clipboardHasImage() const;
    /// Paste the clipboard's picture (PNG "Pasted image <yyyyMMddHHmmss>.png") or copied files as
    /// attachments into [from, to) of the row's edit text. Returns { row, cursor } of the caret
    /// (row -1 when there was nothing to paste or saving failed).
    Q_INVOKABLE QVariantMap pasteImage(int row, int from, int to);
    /// Store `data` as the attachment `fileName` (EditorHost::saveAttachment) and insert its embed
    /// `![[name]]` into [from, to) of the row's edit text — or, for row -1 or a block that is not
    /// text, as a new block after the row (at the end). Returns { row, cursor } (row -1: failed).
    Q_INVOKABLE QVariantMap insertAttachment(int row, int from, int to, const QString &fileName, const QByteArray &data);
    /// Dropped or picked files (file:// URLs, Android content:// documents): each is stored as an
    /// attachment and embedded like insertAttachment(). Returns { row, cursor, count }.
    Q_INVOKABLE QVariantMap insertFiles(int row, int from, int to, const QList<QUrl> &urls);
    /// Like insertFiles(), always as a new block after `row` (-1: at the end of the page) — files
    /// dropped on a block that is not being edited.
    Q_INVOKABLE QVariantMap insertFilesAfter(int row, const QList<QUrl> &urls);
    /// A new drawing (docs/SYNTAX.md §2 "Drawings"): an empty drawing stored as the attachment
    /// "Drawing <yyyy-MM-dd HH.mm>.svg" (a free name: " 2", " 3" …) and embedded like
    /// insertAttachment(). Returns { row, cursor, path } (row -1: it could not be stored).
    Q_INVOKABLE QVariantMap insertDrawing(int row, int from, int to);
    /// A voice note just recorded (docs/UI.md "Voice notes"): the file `file` (VoiceRecorder's, in
    /// the cache folder, named "Recording <yyyy-MM-dd HH.mm>.m4a") moved into the attachments folder
    /// (a free name: " 2", …) and embedded like insertAttachment() — at [from, to) of the row's text,
    /// else in a block of its own after it (row -1: at the end of the page). Returns { row, cursor,
    /// path, target (the embed's as written), line (where its block starts in the file, saved) }
    /// (row -1: it could not be stored).
    Q_INVOKABLE QVariantMap insertRecording(int row, int from, int to, const QString &file);
    /// Open the drawing editor on the drawing at vault path `path` (route "drawing"); the page is
    /// saved first.
    Q_INVOKABLE void openDrawing(const QString &path);
    /// A PDF embed clicked (EmbedView.pdfClicked; docs/UI.md "PDF viewer"): its viewer — route
    /// {view: "page", path, pdfPage (when > 1), from: this page, fromLine: the row's first line}, the
    /// page saved first; where PDFs cannot be shown (the browser, a build without a renderer) the PDF
    /// handed to another app / a new tab at once (EditorHost::openInOtherApp: this call runs inside
    /// the click, the browser's user gesture).
    Q_INVOKABLE void openPdf(int row, const QString &path, int page = 0, bool newPane = false);
    /// The file name of a drawing on page `page` of `name` ("Lecture 3 p. 4"), or on a picture
    /// ("… (drawing)"): EditorHost::drawingFileNameOn (insertDrawingsOn() and the PDF viewer's
    /// Workspace::addDrawingOnPdfPage() name them alike).
    static QString drawingFileNameOn(const QString &name, int page);
    /// A file picked for drawings on a picture or a PDF ("Drawing on a picture or PDF…", docs/UI.md
    /// "Drawing editor"): its vault path through the host (EditorHost::importAttachment: a file of
    /// the notebook where it is, the same file in the attachments folder reused, else copied
    /// there). "" and attachmentFailed() when it cannot be read or stored.
    Q_INVOKABLE QString importBackdropSource(const QUrl &file);
    /// The pick of importBackdropSource() (or the browser's) that stored `path` was abandoned: no
    /// drawing was made (cancelled, a locked or unreadable PDF, a picture this device cannot
    /// decode) — the copy it stored is removed again (EditorHost::discardImport: never a file of
    /// the notebook or one reused).
    Q_INVOKABLE void discardBackdropSource(const QString &path);
    /// New drawings on prepared backdrops (DrawingBackdrops.prepare(): { svg — the drawing's file,
    /// made by the job when asked for —, or bytes, mimeType, width, height; path, page, name,
    /// error }; an item with an error or bad data is attachmentFailed()): each a drawing with that
    /// backdrop (core drawing/backdrop.h newDrawingOnBackdrop(): on a picture light ("Light"), on
    /// a PDF page as the app ("Like the app")), stored as "<name> p. <page>.svg" or "<name>
    /// (drawing).svg" (free names: " 2", …). The first is embedded at [from, to) of the row's edit
    /// text (as insertAttachment()), every further one in a block of its own after it, in order —
    /// one undo step (the files stay, as with insertDrawing()). Returns { row, cursor, paths } (row
    /// -1: none stored).
    Q_INVOKABLE QVariantMap insertDrawingsOn(int row, int from, int to, const QVariantList &prepared);
    /// Browser (WebAssembly): the browser's file picker for pictures (several at once,
    /// platform/wasm/wasmfiles.h; 200 MB per picture, 512 MB in all, checked before reading),
    /// inserted asynchronously like insertFiles() by pictureReceiver(). False elsewhere — QML uses
    /// FilePicker and insertFiles().
    Q_INVOKABLE bool pickImageInBrowser(int row, int from, int to);
    /// What a browser pick of pictures into `row` (`from`, `to` as for insertFiles()) does with the
    /// picked files (pickImageInBrowser(); tests): the block is tracked from now on, so they land
    /// where it is then — after the last block when it is gone; each read one is stored as an
    /// attachment, each skipped (too large, over the total), empty or failing one is
    /// attachmentFailed() and the others still come; then one insertEmbeds() of all stored. An
    /// empty list (cancelled) inserts nothing.
    std::function<void(const QList<platform::PickedFile> &)> pictureReceiver(int row, int from, int to);
    /// The embed for an attachment at vault path `path`: "![[name]]" when the name finds it,
    /// else "![[path]]".
    Q_INVOKABLE QString embedFor(const QString &path) const;
    /// A link to the file at vault path `path`: `[[target]]` by the shortest target that reaches it
    /// (EditorHost::linkTarget), or `[name](path)` percent-encoded when a wiki link cannot hold its
    /// name (a file of the notebook named "C#.pdf").
    Q_INVOKABLE QString linkToFile(const QString &path) const;
    /// "/File…" (docs/UI.md "The block editor", "Files as links"): picked files of any type (file:// URLs, Android
    /// content:// documents), imported like importBackdropSource() — a file of the notebook where it
    /// is, the same file in the attachments folder reused, else copied there; one that cannot be
    /// read or stored is attachmentFailed() — and linked, separated by spaces, into [from, to) of
    /// the row's edit text (row -1 or a block that is not text: a new block, as
    /// insertAttachment()). One undo step. Returns { row, cursor, count }.
    Q_INVOKABLE QVariantMap insertFileLinks(int row, int from, int to, const QList<QUrl> &urls);
    /// Browser (WebAssembly): the browser's file picker for any files (several at once, the limits
    /// of pickImageInBrowser()), linked asynchronously by fileLinkReceiver(). False elsewhere — QML
    /// uses FilePicker and insertFileLinks().
    Q_INVOKABLE bool pickFileLinksInBrowser(int row, int from, int to);
    /// What a browser pick for "/File…" does with the picked files (pickFileLinksInBrowser();
    /// tests): as pictureReceiver(), each read one imported (the same file reused) and all linked.
    std::function<void(const QList<platform::PickedFile> &)> fileLinkReceiver(int row, int from, int to);

    // --- Pictures from the internet (`![alt](https://…)`, docs/SYNTAX.md §2) --------------------
    /// `url` is the address of a picture from the internet (http or https with a host).
    Q_INVOKABLE bool isWebPictureUrl(const QString &url) const;
    /// Insert the picture from the internet `url` as `![](url)` into [from, to) of the row's edit
    /// text — or a block of its own after a block that is not text, like insertAttachment() — and,
    /// with `download`, store it in the notebook right away (downloadWebPictures()). Returns
    /// { row, cursor } (row -1: no web address).
    Q_INVOKABLE QVariantMap insertWebPicture(int row, int from, int to, const QString &url, bool download);
    /// Put a picture's address on the clipboard; false when the platform has none.
    Q_INVOKABLE bool copyWebPictureUrl(const QString &url);
    /// Show the picture from the internet `url` (as written): the user's "Show" while pictures
    /// from the internet are shown only when asked (EditorHost::loadWebPicture).
    Q_INVOKABLE void showWebPicture(const QString &url);
    /// Store pictures from the internet as attachments of the notebook and point the page's
    /// `![alt](url)` at them (retargetWebPicture(), one undo step per picture): the picture
    /// `url`, or — "" — every picture from the internet on the page. Fetched first when not
    /// cached (also while pictures are not shown); webPicturesDownloaded() once all are done.
    /// Returns how many pictures are being stored, those already on their way included (0:
    /// none; -1: refused, the page is in source mode). A picture whose fetch ends in source mode, or that
    /// no longer is on the page in a block showing pictures, is not stored (named as failed).
    Q_INVOKABLE int downloadWebPictures(const QString &url = QString());
    /// The pictures from the internet on the page: their URLs as written, each once.
    Q_INVOKABLE QStringList webPictureUrls() const;
    /// Pictures being stored by downloadWebPictures().
    Q_INVOKABLE int webPictureDownloads() const { return int(m_webDownloads.size()); }

    // --- Find and replace (NoteFind, pagecontroller_find.cpp) -----------------------------------------
    /// Where [start, start + length) of text() is shown: its row and range in that row's edit text;
    /// `editable` false when the block's inline editor cannot select it (a list or task marker, a
    /// fence line, a table: the row alone is known).
    struct TextLocation {
        int row = -1;
        int from = -1;
        int to = -1;
        bool editable = false;
        /// A match in a table's cell: its row (-1 the header, 0… the body's rows as written) and
        /// column; cellRow -2 elsewhere (the find bar marks the cell, not the whole table).
        int cellRow = -2;
        int cellColumn = -1;
    };
    TextLocation locateText(qsizetype start, qsizetype length) const;
    /// Offset in text() of the first line of `row`.
    qsizetype textOffsetOfRow(int row) const;
    /// `ranges` of text() replaced as one undo step, in any block (also list markers: the text is
    /// read again, what changed is what the ranges cover). False in source mode (the TextEdit holds
    /// the text there) or when nothing changes.
    bool replaceTextRanges(const QList<text::TextRange> &ranges, const QString &replacement);

    // --- Vim keys (docs/UI.md "Vim mode"; VimPageBuffer drives these, pagecontroller_vim.cpp) --------
    // Rows and positions as everywhere here: rows of the model, positions in a row's edit text.
    /// The caret to `cursor` of `row` (a motion): the block being edited gets it where it is
    /// (editTextReset()), another block is edited from there.
    Q_INVOKABLE void placeCaret(int row, int cursor);
    /// The undo steps made since `token` (undoToken() taken before them) joined into one step: one
    /// change of Vim is one step. False when the history went another way since (an undo, a reload,
    /// another page), when the steps do not chain, or in source mode; true also for one step or none.
    bool joinUndoSteps(const QString &token);
    /// [`fromRow`:`from`, `toRow`:`to`) replaced by `text`, as one step: the rows between them go
    /// (with the children a fold hides), the children of `toRow` stay. A line break in `text` makes
    /// new blocks after a text block (list items in a list; a line in code, quotes, callouts).
    /// False when refused (read-only, a table or the frontmatter, an invalid range).
    bool replaceAcross(int fromRow, int from, int toRow, int to, const QString &text);
    /// Lines [`firstLine` of `firstRow`, `lastLine` of `lastRow`] removed, as one step: blocks whose
    /// every line goes are removed (a folded one with its children; an open one's children move up),
    /// the others lose those lines. A page left without a block gets an empty one.
    bool removeLines(int firstRow, int firstLine, int lastRow, int lastLine);
    /// Vim's linewise put, as one step: `lines` (or the blocks of `markdown`, when given) as new
    /// blocks after `row` and its children (`below`) or before it — into the text of a code block,
    /// quote… below / above its line `line` instead. `freedIds`: block ids the text may keep (it
    /// was deleted from this page: a move). The first new row (the row itself for lines put into
    /// its text), -1 when refused.
    int putLines(int row, int line, bool below, const QStringList &lines, const QString &markdown,
                 const QSet<QString> &freedIds = {});
    /// o / O: a new line to type into below / above line `line` of `row` — a new block on a text
    /// block's last / first line (Enter at its end / start), a line in the text otherwise.
    /// {row, cursor}: where the caret goes; row -1 when refused.
    QVariantMap openLine(int row, int line, bool below);
    /// > / <: rows [firstRow, lastRow] indented (`levels` > 0) or outdented `levels` times as Tab
    /// does (with their children; a document indents list items only); lines [firstLine, lastLine]
    /// of a code block, quote… (firstRow == lastRow) get or lose tabs instead. One step.
    bool shiftLines(int firstRow, int firstLine, int lastRow, int lastLine, int levels);
    /// The Markdown of rows [first, last] (each with the children a fold hides), as a block copy
    /// writes it — what a linewise yank of whole blocks keeps.
    QString rowsMarkdown(int first, int last) const;
    /// The block ids of rows [first, last] (what a delete frees for a put elsewhere on the page).
    QSet<QString> rowsBlockIds(int first, int last) const;
    /// A row Vim's lines come from: every visible row but the frontmatter, in order; a table is one
    /// line of no text (`opaque`: its cells are edited in the table).
    struct TextRow {
        int row = -1;
        QString text; ///< the edit text
        bool opaque = false;
        bool collapsed = false;
    };
    QList<TextRow> textRows() const;
    /// `row` as textRows() has it; row -1 for a row that is none of them (hidden, the frontmatter).
    TextRow textRow(int row) const;
    /// `row`'s edit text ("" for an invalid row).
    QString editTextOf(int row) const;
    /// Vim's visual selection over blocks: `rows` drawn as selected while the caret's block stays
    /// edited — the model's selected rows only, no block selection of the controller (empty: none).
    void showLineSelection(const QList<int> &rows);

    // --- Undo -------------------------------------------------------------------------------------
    Q_INVOKABLE void undo();
    Q_INVOKABLE void redo();
    /// Where the undo history stands — taken right after an edit, it names that edit for a
    /// toast's "Undo" (undoStep()).
    Q_INVOKABLE QString undoToken() const;
    /// Undo the edit `token` (undoToken() right after it) while it is still the last step of the
    /// history: false — nothing undone — when other edits came after it, it was undone already,
    /// the history was reset (another page, a reload) or the page is in source mode.
    Q_INVOKABLE bool undoStep(const QString &token);

    // --- Conflicts --------------------------------------------------------------------------------
    /// Use `text` (e.g. from BMergeView) and save it.
    Q_INVOKABLE void resolveConflict(const QString &text);
    Q_INVOKABLE void keepLocal();
    Q_INVOKABLE void takeRemote();

Q_SIGNALS:
    void hostChanged();
    void pathChanged();
    /// setPath() is about to show another page: fields that hold a typed value write it now (to
    /// this page), before it is saved and the other one is read.
    void pathAboutToChange();
    void dirtyChanged();
    void loadingChanged();
    void existsChanged();
    void zoomChanged();
    void sourceModeChanged();
    void sourceTextChanged();
    /// Source mode's text is about to be saved or applied to the blocks: a SourceTextSync compares
    /// it with its TextEdit's first (SourceTextSync::verify(), which may set sourceText).
    void sourceTextWanted();
    void editingRowChanged();
    void cursorPositionChanged();
    void selectedRowChanged();
    /// The block selection changed (its ends, its rows, how many are shown).
    void selectionChanged();
    void undoStateChanged();
    void conflictChanged();
    void paletteChanged();
    void localeChanged();
    void nowChanged();
    /// The date the page is rendered for changed (midnight, or a new fixed clock `now`).
    void todayChanged();
    void saveDelayChanged();
    void foldStateChanged();
    void titleRowChanged();
    void modeChanged();
    void allowNewBlockIdsChanged();
    void readOnlyChanged();
    void activeChanged();
    /// An edit was asked for while readOnly (a click on text, a checkbox, a menu's change, a key)
    /// and nothing was changed: the editor says so (once in a while) and offers to leave the mode.
    void editRefused();
    void pagePropertiesChanged();
    void lookChanged();
    void noteOptionsChanged();
    /// An attachment could not be read or stored (file name for the message).
    void attachmentFailed(const QString &name);
    /// A CSV picked in the browser became a table (pickCsvInBrowser(); `truncated`: rows, columns
    /// or text left out) — or could not be read (`name`: the file's).
    void csvTableInserted(int row, bool truncated);
    void csvTableFailed(const QString &name);
    /// downloadWebPictures() finished: `stored` pictures are attachments now, `failed` names the
    /// ones that could not be fetched or stored (webpicture::displayName()).
    void webPicturesDownloaded(int stored, const QStringList &failed);
    /// The edit text of `row` changed by something other than typing in it.
    void editTextReset(int row, const QString &text, int cursor);
    void saved();
    void saveFailed();
    /// saveInBackground() sent the page's text to the host (diagnostics: the bench probe).
    void saveStarted();
    /// countPageStats()'s result (pageStats()'s map).
    void pageStatsCounted(const QVariantMap &stats);
    /// The file changed outside and was reloaded / merged.
    void externallyChanged(bool merged);
    /// The file was deleted outside the editor: reloaded as a page not written yet, or — with
    /// unsaved edits — the text is kept, unsaved.
    void fileRemoved();

private:
    friend class EditCommand;
    enum class StepDirection { Undo, Redo };
    struct Focus {
        /// `zoom` of a version whose step left the zoom as it was: undo / redo keep the zoom of
        /// the moment (it follows its block) while it shows the restored caret or selection
        /// (applyStep()).
        static constexpr int KeepZoom = -2;
        int row = -1;
        int cursor = -1;
        /// The block selection (anchor, focus rows; the picked rows of one with gaps), restored
        /// when no row is being edited.
        int selectionAnchor = -1;
        int selectionFocus = -1;
        QList<int> selectionPicks = {};
        /// The zoomed row of this version (-1: the whole page), restored by undo / redo — set only
        /// by Enter made in a zoom (split(): a zoomed heading or paragraph ends it, a zoomed block
        /// whose own text changed would lose it).
        int zoom = KeepZoom;
    };

    /// readOnly: editRefused() and true — the caller changes nothing.
    bool refusesEdit();
    /// What a refused edit returning a map gives: { ok: false, reason: "readingMode", row: -1 }.
    static QVariantMap readOnlyResult();
    void onFileChanged(const QString &path);
    void onEditsDiscarded(const QString &path);
    void onWebPictureChanged(const QString &url);
    /// EditorHost::indexChanged: followed now while the rows are shown (active, not in source
    /// mode), else when they are again.
    void onIndexChanged();
    /// EditorHost::macrosChanged: the rows that show a macro ask what it shows now (when shown).
    /// After typing (setEditText): the host's input rules (EditorHost::inputRules) on the text
    /// typed before the caret — a replacement as an undo step of its own.
    void applyInputRule(int row, const QString &previous, const QString &edit, int cursor);
    void onMacrosChanged();
    /// What onIndexChanged() / onMacrosChanged() left for later, now that the rows may be shown.
    void followStaleRows();
    /// TemplateVars::variable for a template filled on this page: the host's templateVariable()
    /// with {page, path, date, template}.
    std::function<std::optional<QString>(const QString &, const QString &, const QString &)>
    templateVariables(const QString &templatePath, QDate date) const;
    /// Tell the hosts which file this editor shows (EditorHost::editorOpened/editorClosed).
    void showFile(EditorHost *host, const QString &path);
    /// Compare the text to save with the file's (dirty or not) and start or stop the autosave.
    /// `typedUid`: the edit changed the text of that block only (typing, setEditText()); then the
    /// comparison usually costs the block, not the page (m_typingSave). `firstRowTouched`: the edit
    /// may have changed the frontmatter (the note mode key: resolveMode()).
    void markDirty(quint64 typedUid = 0, bool firstRowTouched = true);
    /// markDirty() for typing in `uid` from what m_typingSave knows: true when the page is dirty
    /// for certain; false when the whole text has to be compared.
    bool typedStillDirty(quint64 uid) const;
    /// After a whole comparison of `current` (the text to save) with the file's: what typing in
    /// `uid` can still change (m_typingSave).
    void rememberTypingSave(quint64 uid, const QString &current, int line);
    void setDirty(bool dirty);
    void setConflict(bool conflict, const QString &remote = QString());
    QDate today() const;
    /// What the token edits need besides the text (today, the default reminder time, journals).
    markdown::TokenEditContext tokenEditContext() const;
    Focus currentFocus() const;
    /// Start/finish a compound command (one undo step).
    void beginCommand();
    void endCommand(const Focus &after);
    bool inCommand() const { return m_commandDepth > 0; }
    /// setTaskStatus() inside the current command (also the task slash commands).
    void applyTaskStatus(int row, const QString &status);
    /// Zoom to `row` (-1: the whole page) — zoomTo() without keeping the edited block shown.
    void setZoomRow(int row);
    /// Undo / redo of a step: turn the document into the other version of `delta` (no change and a
    /// warning when it is not the version the step expects), then the caret or selection `focus`
    /// of that version.
    void applyStep(const markdown::BlockDocument::Delta &delta, StepDirection direction, const Focus &focus);
    /// Forget the editing, selected and editor-space blocks that are gone (an undo step removed
    /// them).
    void dropStaleUids();
    markdown::EditResult applyOp(const std::function<markdown::EditResult(markdown::BlockDocument &)> &op);
    /// Body edit of one row as one command.
    void editBody(int row, const QString &body, int focusCursor = -2);
    /// setReminder() (`keepRule`: an empty `recurrence` leaves the block's rule also when the
    /// token at [from, to) is replaced — setReminderFor()).
    void writeReminder(int row, const QString &oldBody, const QString &at, bool alarm, const QString &recurrence,
                       int from, int to, bool keepRule = false);
    template<typename Edit>
    void editTable(int row, Edit edit);
    QString newColumnHeader(const calc::TableModel &model) const;
    /// Apply a whole new document text as one command (keeps unchanged rows).
    void applyText(const QString &text, const Focus &after);
    /// Inside a command: the page's text becomes `text` (only the changed blocks).
    void replaceTextInCommand(const QString &text);
    /// The status history (EditorHost::taskStatusHistory()) of a status change of the task with
    /// block uid `uid` from `before` to `after`, inside the command that changed it.
    void logTaskStatus(quint64 uid, TaskStatus before, TaskStatus after);
    /// Move the caret to a document index + body cursor from an EditResult.
    Focus focusFromResult(const markdown::EditResult &r, int fallbackRow) const;
    void setFocus(const Focus &focus, bool resetText);
    void emitEditTextReset();
    void closeTypingSession() { m_typingOpen = false; }
    bool validRow(int row) const;
    int toBodyCursor(int row, int editCursor) const;
    int toEditCursor(int row, int bodyCursor) const;
    void rebuildPalette();
    void writeConflictCopy();
    /// Follow kept blocks after BlockListModel::replaceContent (editing, selection, tracked).
    void remapBlocks(const QHash<quint64, quint64> &mapping);
    /// The selected rows [first, first + count) as one run: the rows from the anchor to the focus
    /// with their subtrees, or the picked blocks when they leave no gap; empty when nothing is
    /// selected or the picked blocks have gaps between them.
    markdown::RowRange selectionRange() const;
    /// moveSelectionTo()'s steps (nothing: it would not move).
    std::optional<QList<MoveStep>> selectionMovePlan(BlockPlace place) const;
    /// Whether `place` is inside the zoomed block, below it (always without a zoom).
    bool placeInZoom(BlockPlace place) const;
    /// insertBlocksAt()'s blocks: `markdown` parsed (blocksMarkdown()'s: "\n" line breaks), its block
    /// ids kept but one this page has already; nothing when `depth` > 0 and one is no list item.
    std::optional<markdown::BlockDocument> movedBlocks(const QString &markdown, int depth);
    /// Block `k` of `blocks` inserted after row `after`, `depth` deeper than its own: its row.
    int insertMovedBlock(int after, const markdown::BlockDocument &blocks, int k, int depth);
    markdown::RowRange rangeOf(int anchor, int focus) const;
    /// The top blocks of the selection (each stands for its subtree), ascending.
    QList<int> selectionTops() const;
    /// Every selected row (subtrees included), ascending.
    QList<int> selectionRowList() const;
    /// Recompute the selection after the document, folds or ends changed: the model's uid set,
    /// the counts; signals when something changed.
    void updateSelection();
    /// Drop the selection's state (no signals: updateSelection() follows).
    void resetSelection()
    {
        m_selectedUid = m_anchorUid = 0;
        m_pickedUids.clear();
    }
    /// `text` (pasted Markdown) without the block ids that already resolve elsewhere; ids in
    /// `freed` (blocks cut or replaced) are kept unless this page still has them. Completes the
    /// host's index first unless `indexed` (it signals: not inside a command).
    QString withoutTakenIds(const QString &text, const QSet<QString> &freed, bool indexed = false);
    /// The ids freed by the last cut when `text` is what it copied (a move), else none — and not
    /// those the cut page has again (the cut undone: a paste would duplicate them).
    QSet<QString> cutIdsFor(const QString &text) const;
    /// `text` is what this app put on the clipboard last (line breaks aside).
    bool isOwnCopy(const QString &text) const;
    /// { webPictures }: the pictures from the internet `pasted` wrote that the page shows now and
    /// not in `before` (blocktext.h pastedWebPictures), unless `pasted` is this app's own copy.
    void notePastedPictures(QVariantMap &out, const QStringList &before, const QString &pasted) const;
    /// Remember a cut of `text` from this page that took `ids` with it (cutIdsFor()).
    void recordCut(const QString &text, const QSet<QString> &ids);
    /// A block of this page has `id`.
    bool hasBlockId(const QString &id) const;
    /// The visible rows from one end of the selection to the other (the picked blocks of one with
    /// gaps) that can have a task status (list items, paragraphs).
    QList<quint64> selectedTaskUids() const;
    /// Save now; while a conflict is unresolved (also one this save found) write the conflict
    /// copy instead — before the page's text goes (another page, another host, destruction).
    void flush();
    /// Wait until the host finished the write in flight (its result taken in).
    void waitForOwnWrite();
    /// The result (an EditorHost::WriteResult) of saveInBackground()'s write `generation` of `content`.
    void backgroundWriteDone(quint64 generation, const QString &content, int result);
    void updateTitleRow();
    /// Recompute `pageProperties` from the leading frontmatter rows (or the source text in source
    /// mode) when their text changed; `visibleRow` always.
    void updatePageProperties();
    /// `look` from m_lookProperties and the host (the cover's file, a web picture's state).
    void updateLook();
    /// `noteOptions` from m_lookProperties.
    void updateNoteOptions();
    /// Run a pure property edit on the page's text (the source text in source mode) as one undo
    /// step.
    markdown::PropertyEditStatus
    applyPropertyEdit(const std::function<markdown::PropertyEditResult(const QString &)> &edit);
    /// The text written to the file: text() with the lone opening fences of text blocks that
    /// would run on over the blocks after them closed (loneFenceClosed(), loneFenceRunsOn()) —
    /// "```js" being typed is saved as a closed, empty code block — and without the space the
    /// editor wrote after a token at the end of the edited block (rememberEditorSpace()).
    QString textToSave() const;
    /// textToSave(), and the line where block `lineOf` (a row) starts in it (-1 for none).
    QString textToSave(int lineOf, int *line) const;
    /// The edited block at `row` is to end with `tail`: a token the editor wrote (a completed date or
    /// tag, a reminder from the dialog) and the space it added after it, so that the caret does
    /// not stick to the token. The space is not saved while the block still ends with `tail`
    /// (textToSave()) and goes when the caret leaves the block (dropEditorSpace()).
    void rememberEditorSpace(int row, const QString &tail);
    /// The body of `entry` without the remembered editor's space, or empty when it has none.
    QString bodyWithoutEditorSpace(const markdown::BlockEntry &entry) const;
    /// Leaving block `uid`: the editor's space after its last token goes (in the undo step that
    /// wrote it when that is the last one, else in the enclosing command or one of its own).
    void dropEditorSpace(quint64 uid);
    /// Leaving block `uid` (the caret moves to another block, editing stops): a body that is only
    /// an opening fence line gets its closing fence (in the undo step of the typing that wrote
    /// it, else in one of its own) when it was edited since the block got the caret or would run
    /// on over the blocks after it.
    void closeLoneFence(quint64 uid);
    /// Insert embeds of stored attachments (see insertAttachment()).
    QVariantMap insertEmbeds(int row, int from, int to, const QStringList &paths, bool newBlock = false);
    /// Insert `inserted` (embeds) into [from, to) of a text row with blanks around it, else as a
    /// block of its own after the row (at the end for -1); { row, cursor }.
    QVariantMap insertEmbedText(int row, int from, int to, const QString &inserted, bool newBlock);
    /// insertWebPicture(); `inPlace`: [from, to) holds the address already (urlToPicture()), it is
    /// replaced in any block showing pictures (a quote, a callout too), never moved to a new block.
    QVariantMap placeWebPicture(int row, int from, int to, const QString &url, bool download, bool inPlace);
    /// Store the ready (or failed) picture `url` of m_webDownloads.
    void finishWebDownload(const QString &url, bool ready);
    /// Read and store files as attachments (attachmentFailed() for each one that fails).
    QStringList storeFiles(const QList<QUrl> &urls);
    /// Insert links to stored files (see insertFileLinks()).
    QVariantMap insertLinks(int row, int from, int to, const QStringList &paths);
    /// A picked file's vault path through the host (EditorHost::importAttachment); "" and
    /// attachmentFailed() when it cannot be read or stored.
    QString importPickedFile(const QUrl &file);
    /// pictureReceiver() / fileLinkReceiver(): `links` imports the files and links them, else they
    /// are stored and embedded.
    std::function<void(const QList<platform::PickedFile> &)> pickReceiver(int row, int from, int to, bool links);
    /// Resolve the note mode: `force` from scratch (loading), else only when the frontmatter key
    /// changed since the last resolution (edits, undo, source mode, external changes); without
    /// the key the page gets the mode it had without it in this session. `current`: the page's
    /// text when the caller has it.
    void resolveMode(bool force, const QString *current = nullptr);
    void applyMode(NoteMode mode, int source);

    QPointer<EditorHost> m_host;
    QPointer<SpellCheck> m_spell;
    QString m_path;
    QPointer<EditorHost> m_shownHost; ///< told by showFile() that this editor shows m_shownPath
    QString m_shownPath;
    BlockListModel *m_model = nullptr;
    UndoStack *m_undo = nullptr;
    int m_undoGeneration = 0; ///< bumped whenever m_undo is cleared (undoToken())
    /// countPageStats(): its last request (a result of an earlier one is dropped) and the page
    /// loads (a result for a page loaded before is dropped too).
    quint64 m_statsRequest = 0;
    quint64 m_loadGeneration = 0;
    QTimer m_saveTimer;
    bool m_saving = false; ///< save() is inside the host's compare-and-swap write
    /// saveInBackground(): a write in flight, the text sent, its generation (a result of an older
    /// one — the page moved on — is ignored), whether the page was edited since it was sent, and
    /// how often the file was found changed by another program in a row.
    bool m_writeInFlight = false;
    QString m_inFlightText;
    quint64 m_writeGeneration = 0;
    bool m_editedSinceSent = false;
    int m_saveAttempts = 0;
    /// Background saves that failed in a row (disk full, the storage gone, a locked file): tried
    /// again after 2, 4, 8 … s (at most 30 s, 6 times), not only at the next edit or flush.
    int m_failedSaves = 0;
    QTimer m_retryTimer;
    bool m_editsDiscarded = false; ///< a restore took this page away: nothing is written until load()
    QString m_savedText;
    /// What markDirty() worked out about typing in one block (typedStillDirty()): with block `uid`'s
    /// own text cut out, the text to save is the file's text `saved` (cleanPossible, cleanOwn: the
    /// block's own text that makes the page clean) or not (dirty whatever the block holds). Only
    /// the block's text changes while it is typed in; another edit, a block written otherwise
    /// when saved, or another file text forgets it. `saved` keeps the file text it was worked out
    /// for (its data cannot be reused for another text while held).
    struct TypingSave {
        quint64 uid = 0;
        QString saved;
        bool cleanPossible = false;
        QString cleanOwn;
    };
    TypingSave m_typingSave;
    bool m_dirty = false;
    bool m_loading = false;
    bool m_loaded = false;
    bool m_exists = false;
    bool m_sourceMode = false;
    QString m_sourceText;
    QString m_sourceBefore;
    bool m_sourceEdited = false;
    quint64 m_editingUid = 0;
    int m_cursor = -1;
    quint64 m_selectedUid = 0; ///< focus end of the block selection
    quint64 m_anchorUid = 0;   ///< anchor end
    int m_selectionCount = 0;
    int m_selectionFirst = -1;
    int m_selectionLast = -1;
    int m_selectionAnchorRow = -1; ///< at the last updateSelection() (signals when rows shift)
    int m_selectionFocusRow = -1;
    /// Blocks picked one by one (toggleSelected()), in the order picked, none inside another's
    /// subtree; empty: the selection is the range from the anchor to the focus. Never just one
    /// (that is a range of one block).
    QList<quint64> m_pickedUids;
    bool m_selectionContiguous = true;
    QHash<int, quint64> m_tracked; ///< trackBlock() handles
    /// editTokenIn() edits of other files, for undoTokenEdit(): handle -> { path, before, after }.
    struct ForeignEdit {
        QString path;
        QString before;
        QString after;
    };
    QHash<int, ForeignEdit> m_foreignEdits;
    int m_nextForeignEdit = 1;
    int m_nextTrackHandle = 1;
    bool m_conflict = false;
    QString m_conflictText;
    QString m_conflictCopyPath; ///< conflict copy written for the current conflict
    QString m_conflictCopyText;
    QVariantMap m_palette;
    dates::UiLocale m_locale = dates::UiLocale::Polish;
    QString m_fixedNow;
    MergeFunction m_merge;
    int m_titleRow = -1;
    NoteMode m_mode = NoteMode::Outline;
    int m_modeSource = -1;             ///< markdown::NoteModeSource; -1 before loading
    std::optional<NoteMode> m_modeKey; ///< the frontmatter key at the last resolution
    /// The mode without the key in this session (resolved from the content once, the first time
    /// the page has no key; the defaults follow refreshMode()); source -1: not resolved yet.
    NoteMode m_keylessMode = NoteMode::Outline;
    int m_keylessSource = -1;
    bool m_allowNewBlockIds = true;
    bool m_readOnly = false;
    bool m_active = true;
    bool m_indexStale = false;  ///< an index change not followed yet (inactive, source mode)
    bool m_macrosStale = false; ///< macrosChanged() while hidden or in source mode: followed when shown
    QVariantMap m_pageProperties;
    QString m_pagePropertiesText; ///< the text pageProperties was read from
    Properties m_lookProperties;  ///< the page properties `look` is read from (keys lower case)
    QVariantMap m_look;
    QVariantMap m_noteOptions;
    bool m_pagePropertiesRead = false;
    /// Folded key -> type of the notebook's page properties (notebookPropertyType()); reset when
    /// the host's index changes.
    mutable std::optional<QHash<QString, QString>> m_notebookTypes;

    // Command bookkeeping.
    int m_commandDepth = 0;
    /// downloadWebPictures(): the URLs still to store, the results so far.
    QStringList m_webDownloads;
    int m_webStored = 0;
    QStringList m_webFailed;
    markdown::BlockDocument::Version m_commandBefore;
    Focus m_commandFocusBefore;
    bool m_typingOpen = false;
    quint64 m_typingUid = 0;
    QPoint m_typingCell{-1, -2}; ///< table cell (column, table row) of a table typing session
    bool m_undoing = false;      ///< applyStep() runs (undo/redo): moving the caret changes no text
    bool m_joiningSteps = false; ///< joinUndoSteps(): stepping back over the steps it joins changes nothing
    /// > 0: a selection command runs — updateSelection() waits for its end (no empty selection in
    /// between: the touch selection mode would end).
    int m_selectionHold = 0;
    /// The block that got the caret last and its body then (closeLoneFence()).
    quint64 m_focusedUid = 0;
    QString m_focusedBody;
    /// The block with the editor's space and the token with that space (rememberEditorSpace()).
    quint64 m_editorSpaceUid = 0;
    QString m_editorSpaceTail;
};

} // namespace brulion::editor
