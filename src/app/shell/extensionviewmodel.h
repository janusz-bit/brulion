#pragma once
// ExtensionViewModel — an extension's view as a list for QML (QML type `ExtensionView`, docs/UI.md
// "Extension views"): the node tree of brulion.view's render function (brulion.ui: column, row, card, heading,
// text, markdown, link, button, check, stepper, input, select, slider, date, toggle, progress,
// stats, divider, menu, month, chart, table, heatmap, pictures, empty, open, run) parsed into typed lines by
// extensions::ui::parseView (extensions/viewtree.h: the tree Atrament's drawer reads too), a row's controls in a model
// of their own; the roles are those lines' fields. A card's lines stay lines of the flat list, each with its part of
// the card (lineCard: "first", "middle", "last", "only"; "" outside cards). It renders again when its extension, view
// or params change, after Workspace.extensions.changed() (a command or an action finished) and when the index changed
// (a note written anywhere: coalesced) — and at once after an action of its own controls. The same view drawn again
// with lines of the same kinds changes them in place (dataChanged): the delegates stay, so a number being typed into a
// stepper keeps its field and the on-screen keyboard.
//
//   ExtensionView { id: today; extensions: Workspace.extensions; extension: "silownia"; view: "today" }
//   Repeater { model: today; delegate: … lineType, lineText, controls … }
//   today.activate(row) / today.activateControl(row, control, value) / today.enterValue(row, control, "82,5")
//
// Lines (role lineType): header (lineText its title, lineHint its line, its button the controls of
// lineControls), tabs (lineItems: { value — its index —, text, view, icon, selected }; activateTab()), pager
// (lineText its title, lineItems its ways — the previous, the next, the present — { label, shown }; turnPage()), timer
// (lineText its button's words; the `timer` property what it shows; stopTimer()), heading, text (lineIcon, lineTone),
// empty (lineTitle + lineText, lineIcon), markdown (lineHtml: the text rendered as a note's blocks — InlineRenderer's
// escaped rich text —, lineSize "large" | "small" | "", lineAlign "center" | "", lineMuted), stats (lineItems: { label,
// value, tone } each), divider, link, open, run, button (lineKey, linePrimary, lineTone, lineHint,
// lineIcon), menu (a "⋯": menuLabels() / activateMenuItem()), row (controls — a lone input, select,
// slider, date, toggle or progress bar is a row of its own, `lineBare`: no card), month
// (lineMonth "2026-11", lineDays — a map per day of the month { date, day, state, tappable, menu } —
// and lineTitle its label; activateDay(), a day's menu), chart (chartData + chartSource for
// ChartView), tableHead / tableRow (cells), pictures (lineItems: { src, alt, caption, web, host,
// state — "ready" (url) | "loading" | "ask" (a picture from the internet that waits for
// showPictures()) | "failed" (error) | "missing" (no such picture in the notebook) —; lineTitle its
// label, lineHint "ask" | "failed" | "" — what its pictures from the internet wait for).
//
// Menus (a menu node's items, a check's menu, a day's menu) are lists of { label, action, args } (a
// view action), { label, page, line? } (a page at its 1-based line), { label, view, params? }
// (another view of the extension: viewRequested) or { label, journal = date } (a day's journal),
// each with an optional icon.

#include "editorhost.h"
#include "extensions/viewtree.h"
#include "markdown/blockdocument.h"
#include "markdown/inlinerenderer.h"

#include <QAbstractListModel>
#include <QPointer>
#include <QStringList>
#include <QTimer>
#include <QVariantMap>

#include <optional>

namespace brulion {
class VaultIndex;
}

namespace brulion::shell {

class WorkspaceExtensions;
class ExtensionViewModel;

/// The controls of one row (roles controlType, controlText, controlPage, controlChecked,
/// controlValue, controlStep, controlUnit, controlIndex, controlMuted, controlDisplay — a stepper's
/// number with its unit, "82,5 kg" —, controlNumber — the number alone, "82,5" —, controlState — a
/// check's "done" | "open" | "skipped" —, controlLabel — a check's or a menu's name —, controlIcon,
/// controlTone — a text's, a button's, a progress bar's —, controlHasMenu — a check with a menu, a
/// menu with items —, controlKey — a button's keyboard shortcut ("1", "space") —, controlPrimary,
/// controlHint — a button's second line —, controlStyled — an "open" drawn as a button; the controls
/// that take what is typed or chosen: an input's controlText (its value), controlPlaceholder,
/// controlMultiline, controlSubmit (its button's label), controlKeep (the text stays after a
/// submit); a select's controlText (the chosen option's label: menuLabels() lists them); a slider's
/// controlValue, controlMin, controlMax, controlStep; a date's controlText ("YYYY-MM-DD", "" none);
/// a toggle's controlChecked; a progress bar's controlValue (within 0 … controlMax), controlMax (1
/// when it has none), controlLabel, controlTone — brulion.ui.progress in a row, or on a line of its own).
class ExtensionControlsModel : public QAbstractListModel {
    Q_OBJECT
public:
    enum Role {
        TypeRole = Qt::UserRole + 1,
        TextRole,
        PageRole,
        CheckedRole,
        ValueRole,
        StepRole,
        UnitRole,
        IndexRole,
        MutedRole,
        DisplayRole,
        NumberRole,
        StateRole,
        LabelRole,
        IconRole,
        ToneRole,
        HasMenuRole,
        KeyRole,
        PrimaryRole,
        HintRole,
        StyledRole,
        PlaceholderRole,
        MultilineRole,
        SubmitRole,
        KeepRole,
        MinRole,
        MaxRole,
    };
    /// `comma`: numbers shown with a decimal comma (Polish).
    ExtensionControlsModel(QList<extensions::ui::Control> controls, bool comma, QObject *parent);

    int rowCount(const QModelIndex &parent = {}) const override;
    QVariant data(const QModelIndex &index, int role) const override;
    QHash<int, QByteArray> roleNames() const override;
    const extensions::ui::Control &control(int i) const { return m_controls[i]; }
    bool contains(int i) const { return i >= 0 && i < m_controls.size(); }
    /// The same kinds of controls in the same order: update() changes them in place.
    bool sameKinds(const QList<extensions::ui::Control> &controls) const;
    /// New controls: in place when they are of the same kinds (dataChanged with the roles that
    /// changed — a control that did not change says nothing), else a reset.
    void update(QList<extensions::ui::Control> controls, bool comma);

private:
    QVariant value(int row, int role) const;

    QList<extensions::ui::Control> m_controls;
    bool m_comma = false;
};

class ExtensionViewModel : public QAbstractListModel {
    Q_OBJECT
    Q_PROPERTY(brulion::shell::WorkspaceExtensions *extensions READ extensions WRITE setExtensions NOTIFY extensionsChanged FINAL)
    Q_PROPERTY(QString extension READ extension WRITE setExtension NOTIFY extensionChanged FINAL)
    Q_PROPERTY(QString view READ view WRITE setView NOTIFY viewChanged FINAL)
    Q_PROPERTY(QVariantMap params READ params WRITE setParams NOTIFY paramsChanged FINAL)
    /// One parameter by bindings (compiled QML builds no maps): `paramKey: "exercise"; paramValue: …`.
    Q_PROPERTY(QString paramKey READ paramKey WRITE setParamKey NOTIFY paramsChanged FINAL)
    Q_PROPERTY(QString paramValue READ paramValue WRITE setParamValue NOTIFY paramsChanged FINAL)
    /// A ```view block's text (docs/SYNTAX.md §13 "View blocks"): its first line names the view,
    /// `extension/view`, the lines after it are params (`key: value`). Sets extension, view, params.
    Q_PROPERTY(QString source READ source WRITE setSource NOTIFY sourceChanged FINAL)
    /// Why `source` names no view ("" fine).
    Q_PROPERTY(QString sourceProblem READ sourceProblem NOTIFY sourceChanged FINAL)
    /// The note the view is drawn beside or in (a ```view block's page, the side panel's): its
    /// `page`, `path` and `date` (a daily note's) join the params, unless they set them.
    Q_PROPERTY(QString notePath READ notePath WRITE setNotePath NOTIFY notePathChanged FINAL)
    /// Where the view is drawn — "page" (its route), "block" (a ```view block), "panel", "sidebar" —:
    /// its params get it as `shown` (docs/EXTENSIONS.md "Views"), unless they set it.
    Q_PROPERTY(QString place READ place WRITE setPlace NOTIFY placeChanged FINAL)
    /// False: nothing is drawn again (a block off the screen, a hidden page or panel); a change
    /// meanwhile draws it when it is live again.
    Q_PROPERTY(bool live READ live WRITE setLive NOTIFY liveChanged FINAL)
    /// The lines drawn (0: nothing to show — a panel whose view shows nothing is left out).
    Q_PROPERTY(int count READ count NOTIFY renderedChanged FINAL)
    /// The view begins with its own header (brulion.ui.header): a route over it shows no title of its own.
    Q_PROPERTY(bool hasHeader READ hasHeader NOTIFY renderedChanged FINAL)
    /// The view's extension does not run: "approval" | "off" | "error" | "unknown"; "" it runs.
    Q_PROPERTY(QString extensionState READ extensionState NOTIFY renderedChanged FINAL)
    /// The view could not be drawn: the first line of the extension's error ("" = fine).
    Q_PROPERTY(QString error READ error NOTIFY renderedChanged FINAL)
    Q_PROPERTY(int revision READ revision NOTIFY renderedChanged FINAL)
    /// The view's extension's running timer — what a timer line (brulion.ui.timer) shows: the seconds
    /// left (0: none runs), its length, its label, the time left as "1:47"; every second while it runs.
    Q_PROPERTY(int timerRemaining READ timerRemaining NOTIFY timerChanged FINAL)
    Q_PROPERTY(int timerTotal READ timerTotal NOTIFY timerChanged FINAL)
    Q_PROPERTY(QString timerLabel READ timerLabel NOTIFY timerChanged FINAL)
    Q_PROPERTY(QString timerText READ timerText NOTIFY timerChanged FINAL)
    /// The colours of rendered Markdown (brulion.ui.markdown; BlockEditor.rendererPalette's keys).
    Q_PROPERTY(QVariantMap palette READ palette WRITE setPalette NOTIFY paletteChanged FINAL)

public:
    enum Role {
        TypeRole = Qt::UserRole + 1,
        TextRole,
        TitleRole,
        MutedRole,
        PageRole,
        CellsRole,
        ChartDataRole,
        ChartSourceRole,
        ControlsRole,
        HasControlsRole,
        IconRole,
        ToneRole,
        CardRole,
        MonthRole,
        DaysRole,
        HtmlRole,
        SizeRole,
        AlignRole,
        ItemsRole,
        KeyRole,
        PrimaryRole,
        HintRole,
        StyledRole,
        BareRole,
    };

    explicit ExtensionViewModel(QObject *parent = nullptr);

    int rowCount(const QModelIndex &parent = {}) const override;
    QVariant data(const QModelIndex &index, int role) const override;
    QHash<int, QByteArray> roleNames() const override;

    WorkspaceExtensions *extensions() const; // (out of line: the header needs no WorkspaceExtensions)
    void setExtensions(WorkspaceExtensions *extensions);
    QString extension() const { return m_extension; }
    void setExtension(const QString &extension);
    QString view() const { return m_view; }
    void setView(const QString &view);
    QVariantMap params() const { return m_params; }
    QString paramKey() const { return m_paramKey; }
    void setParamKey(const QString &key);
    QString paramValue() const { return m_params.value(m_paramKey).toString(); }
    void setParamValue(const QString &value);
    void setParams(const QVariantMap &params);
    QString error() const { return m_error; }
    int revision() const { return m_revision; }
    QVariantMap palette() const { return m_palette; }
    void setPalette(const QVariantMap &palette);
    QString source() const { return m_source; }
    void setSource(const QString &source);
    QString sourceProblem() const { return m_sourceProblem; }
    QString notePath() const { return m_notePath; }
    void setNotePath(const QString &path);
    bool live() const { return m_live; }
    QString place() const { return m_place; }
    void setPlace(const QString &place);
    void setLive(bool live);
    QString extensionState() const { return m_extensionState; }
    int count() const { return int(m_lines.size()); }
    bool hasHeader() const
    {
        return !m_lines.isEmpty() && std::holds_alternative<extensions::ui::Header>(m_lines.first().view.content);
    }

    /// The line `row` as drawn (null: no such line) — what Atrament's drawer reads
    /// (extensionviews/atrament/extensionpageview.h).
    const extensions::ui::Line *typedLine(int row) const
    {
        return row >= 0 && row < m_lines.size() ? &m_lines[row].view : nullptr;
    }
    /// A block of a Markdown line (brulion.ui.markdown) as both drawers show it: words — InlineRenderer's
    /// escaped rich text, a heading in bold, a list item after its bullet or number —, text shown as
    /// it is (code without its fences, a table), or a rule; indented by its depth, room after it
    /// (none after the last).
    struct MarkdownBlock {
        enum Kind { Words, Preformatted, Rule } kind = Words;
        QString html; ///< Words: rich text; Preformatted: the plain text
        int indent = 0;
        int below = 0;
    };
    static QList<MarkdownBlock> markdownBlocks(const QString &markdown, const markdown::RenderContext &context);
    static std::optional<MarkdownBlock> markdownBlock(const markdown::BlockEntry &b,
                                                      const markdown::InlineRenderer &renderer);
    /// The blocks as one rich text (lineHtml).
    static QString markdownHtml(const QList<MarkdownBlock> &blocks);
    /// The blocks of the Markdown line `row` (null: it is none).
    const QList<MarkdownBlock> *markdownAt(int row) const
    {
        return row >= 0 && row < m_lines.size()
                               && std::holds_alternative<extensions::ui::Markdown>(m_lines[row].view.content)
                       ? &m_lines[row].blocks
                       : nullptr;
    }
    /// Where a picture of a pictures line is shown from now.
    struct PictureShown {
        QString state; ///< "ready" (url) | "loading" | "ask" | "failed" (error) | "missing"
        QString url, error;
        bool operator==(const PictureShown &) const = default;
    };
    /// The pictures line `row`'s pictures as shown now (null: it is none) and what its pictures
    /// from the internet wait for ("ask", "failed" or "").
    const QList<PictureShown> *picturesShownAt(int row) const
    {
        return picturesAt(row) ? &m_lines[row].pictures : nullptr;
    }
    QString picturesWaitingAt(int row) const { return picturesAt(row) ? m_lines[row].waiting : QString(); }
    /// The lines are being changed (render()): taps do nothing meanwhile.
    bool updating() const { return m_updating; }

    /// Renders now (also what the model does by itself after a change).
    Q_INVOKABLE void refresh();
    /// One parameter of the view ("" removes it).
    Q_INVOKABLE void setParam(const QString &key, const QString &value);
    /// The params from a route of the view "extension" ({extension, name, title, …}): every key
    /// but those four (ExtensionRouteView).
    Q_INVOKABLE void setRouteParams(const QVariantMap &route);
    /// The route that shows `view` of this extension with `params` (an "open" node's request).
    Q_INVOKABLE QVariantMap routeFor(const QString &view, const QVariantMap &params) const;
    /// The route of a built-in's own view (`routeView`: "flashcards") that shows the extension's
    /// view `view` as its `tab`, with `params` as the route's other keys.
    Q_INVOKABLE QVariantMap tabRoute(const QString &routeView, const QString &view, const QVariantMap &params) const;
    /// A line's own action: open (another view of the extension), run (a command), link (the page).
    Q_INVOKABLE void activate(int row);
    /// A control of a row: a button, a check, a stepper (`value`: the stepper's new value), open,
    /// run, link. The view is drawn again at once: in place when its lines keep their kinds — the
    /// next tap acts on the lines as they are now —, else after the timer.
    Q_INVOKABLE void activateControl(int row, int control, double value = 0);
    /// A stepper's next value one step up (direction 1) or down (-1) — extensions::ui::stepNumber().
    Q_INVOKABLE double stepped(int row, int control, int direction) const;
    /// A number typed into a stepper ("82,5", "82.5", "82,5 kg" — extensions::ui::parseNumber()): its
    /// action gets it as the new value, as from activateControl(). False, and nothing done, for
    /// text that is no such number, the value the stepper shows (at its two decimals), a control
    /// that is no stepper, and while the lines are being changed (a field that loses the focus
    /// because its delegate goes says nothing to another line).
    Q_INVOKABLE bool enterValue(int row, int control, const QString &text);
    /// The keyboard shortcut `key` ("space", "enter", "1" … "9", a letter, "ctrl+z" — what a node's
    /// `key` says, lower case): the first line or row control with it is activated as a tap would;
    /// false when none has it (the key goes on to whatever else handles it).
    Q_INVOKABLE bool activateKey(const QString &key);
    /// What was typed into an input (Enter, its button) or picked in a date ("YYYY-MM-DD", "" for
    /// none): its action gets it as `value`. False when the control is neither, while the lines
    /// change, and for a date that is none.
    Q_INVOKABLE bool submitText(int row, int control, const QString &text);
    /// A slider's value snapped onto its step within its min and max (what activateControl() gets).
    Q_INVOKABLE double snapped(int row, int control, double value) const;
    /// A number as the view shows it: at most two decimals, a decimal comma in Polish.
    Q_INVOKABLE QString formatNumber(double value) const;
    /// The tab `index` of a tabs line tapped: its view (viewRequested). (A QVariant: what
    /// BSegmented's activated gives, the tab's index.)
    Q_INVOKABLE void activateTab(int row, const QVariant &index);
    /// The running timer as WorkspaceExtensions::timers() has it ({} none).
    QVariantMap timer() const;
    int timerRemaining() const { return timer().value(QStringLiteral("remaining")).toInt(); }
    int timerTotal() const { return timer().value(QStringLiteral("total")).toInt(); }
    QString timerLabel() const { return timer().value(QStringLiteral("label")).toString(); }
    QString timerText() const { return timer().value(QStringLiteral("text")).toString(); }
    /// The raised tab of a tabs line (its index; −1 none).
    Q_INVOKABLE int selectedTab(int row) const;
    /// A pager's way taken — −1 the previous, 1 the next, 0 back to the present —: its view drawn
    /// again with its params (viewRequested). (← / Page Up and → / Page Down take them too:
    /// activateKey "left", "pageup", "right", "pagedown".)
    Q_INVOKABLE void turnPage(int row, int step);
    /// The view's extension's timer stopped (a timer line's button).
    Q_INVOKABLE void stopTimer();
    /// A day of a month line tapped: its action with its args (nothing for a day without one).
    Q_INVOKABLE void activateDay(int row, const QString &date);
    /// The labels of a menu: of the control `control` of a row (a menu, a check's menu), else of the
    /// day `date` of a month line, else of a menu line.
    Q_INVOKABLE QStringList menuLabels(int row, int control, const QString &date) const;
    /// The icons of that menu's items ("" none): the item's own, else a journal's or a page's.
    Q_INVOKABLE QStringList menuIcons(int row, int control, const QString &date) const;
    /// That menu's item `item` chosen: its view action, its page (pageRequested) or its day's
    /// journal (journalRequested).
    Q_INVOKABLE void activateMenuItem(int row, int control, const QString &date, int item);
    /// The pictures from the internet of a pictures line that wait ("ask") or failed: the user
    /// wants to see them — fetched as a note's "Show" fetches its picture. How many were asked for.
    Q_INVOKABLE int showPictures(int row);

Q_SIGNALS:
    void extensionsChanged();
    void extensionChanged();
    void viewChanged();
    void paramsChanged();
    void renderedChanged();
    void paletteChanged();
    void sourceChanged();
    void notePathChanged();
    void liveChanged();
    void placeChanged();
    void timerChanged();
    /// A link of the view, a menu's page: the page to open (its name, a [[link]] target), at the
    /// 0-based `line` when ≥ 0 (the node's 1-based line).
    void pageRequested(const QString &page, int line);
    /// A menu's journal item: the daily note of "YYYY-MM-DD".
    void journalRequested(const QString &date);
    /// An "open" node: the view and params the extension asks for.
    void viewRequested(const QString &view, const QVariantMap &params);

private:
    struct Line {
        extensions::ui::Line view;
        QList<MarkdownBlock> blocks;  // a markdown line's blocks,
        QString html, plain;          // as one rich text, and as plain words
        QList<PictureShown> pictures; // a pictures line's, one per picture
        QString waiting;              // what its pictures from the internet wait for
        ExtensionControlsModel *controls = nullptr;
    };
    void scheduleRefresh();
    /// Draws the view again. `reshape`: lines of other kinds may replace the shown ones (a reset);
    /// without it only a change in place is made, anything else waits for the timer.
    void render(bool reshape);
    /// Whether to draw now: not while the lines change (soon after), not while it is not live
    /// (when it is again), not while a question waits (after it).
    bool readyToDraw();
    /// Why a drawing is empty: the extension's state ("approval", "off" …), "" when it runs.
    QString whyNothing(const QVariantMap &root) const;
    static bool sameKindAs(const Line &shown, const Line &next, bool reshape);
    /// A picture of the notebook: its file's address ("ready"), or "missing".
    QVariantMap notebookPicture(const QString &src, const VaultIndex *index) const;
    /// The addresses of a pictures line's pictures from the internet that wait or failed.
    static QStringList waitingPictures(const extensions::ui::Pictures &pictures, const QList<PictureShown> &shown);
    /// The params the view is drawn with: its own and its note's.
    QVariantMap renderParams() const;
    markdown::RenderContext markdownContext() const;
    /// The lines of a drawing: parsed, their Markdown rendered, their pictures found.
    QList<Line> linesOf(const QVariantMap &root) const;
    /// `lines` may replace the shown ones in place (the same view, lines of the same kinds).
    bool sameShape(const QList<Line> &lines, bool reshape) const;
    void changeInPlace(QList<Line> lines, bool comma);
    void replaceLines(QList<Line> lines, bool comma);
    /// The control `control` of row `row` (null: none).
    const extensions::ui::Control *controlAt(int row, int control) const;
    /// A line's role as QML reads it.
    QVariant roleOf(const Line &line, int role) const;
    /// A control's tap with `value` (a stepper's number, a slider's, a toggle's 0 / 1); false when
    /// it has nothing to do.
    bool runControl(const extensions::ui::Control &control, double value);
    std::optional<bool> keyOn(const Line &l, const QString &wanted, int turn);
    /// What a tap asks for: the view's action, another view, a command, a page, a day's journal.
    bool go(const extensions::ui::Target &target);
    void timerTicked();
    /// The view's action `action` with `args`, then the view drawn again in place.
    bool runAction(const QString &action, const QVariantMap &args);
    /// The items of a menu (menuLabels()).
    extensions::ui::Menu menuItems(int row, int control, const QString &date) const;
    QList<int> changedRoles(const Line &before, const Line &after) const;
    /// Where each picture of a pictures line is shown from now.
    QList<PictureShown> resolvePictures(const QList<extensions::ui::Picture> &items) const;
    /// What a pictures line's pictures from the internet wait for (its lineHint): "ask" — one
    /// waits to be allowed —, "failed" — none waits, one could not be fetched —, else "".
    static QString picturesWaiting(const QList<extensions::ui::Picture> &items, const QList<PictureShown> &shown);
    /// A picture from the internet changed state ("" any): the lines that show it, in place.
    void webPictureChanged(const QString &url);
    /// The pictures of line `row` (null: it is no pictures line).
    const extensions::ui::Pictures *picturesAt(int row) const;

    QPointer<WorkspaceExtensions> m_extensions;
    QPointer<EditorHost> m_pictureHost; // the extensions' (WorkspaceExtensions::pictureHost())
    QString m_extension, m_view, m_paramKey;
    QVariantMap m_params;
    /// What the shown lines are a drawing of: only the same view is changed in place.
    QString m_shownExtension, m_shownView;
    QVariantMap m_shownParams;
    bool m_shown = false;
    /// The lines are being changed (render()): controls do nothing.
    bool m_updating = false;
    QString m_error;
    int m_revision = 0;
    QVariantMap m_palette;
    QList<Line> m_lines;
    QTimer m_refreshTimer;
    QString m_source, m_sourceProblem, m_notePath, m_extensionState;
    bool m_live = true;
    QString m_place;
    bool m_stale = false; // asked to draw while not live
};

} // namespace brulion::shell
