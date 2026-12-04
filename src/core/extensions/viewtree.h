#pragma once
// The typed tree of an extension's view (docs/EXTENSIONS.md "Views drawn by Atrament"): what a
// view's render function returned — brulion.ui's nodes, as the engine hands them over (QVariantMaps from
// Luau tables) — parsed once, where it comes in, into the lines a view shows. Each line is one kind
// with its own fields, each control of a row one kind, each tap a typed target; whatever is none
// of them is left out here and only here (a node of a kind no one knows, a menu item without a
// target, a month that names no month, a picture without a source, the limits below). The drawers
// — the QML list over ExtensionViewModel's roles and Atrament's ExtensionPageView — read this tree
// and nothing reads the Luau tables again.
//
//   const QList<ui::Line> lines = ui::parseView(engine.render(u"silownia"_s, u"today"_s, {}).value.toMap());
//   for (const ui::Line &line : lines)
//       if (const auto *row = std::get_if<ui::Row>(&line.content)) …
//
// A column's children are lines one under another (a column in a column goes on as the outer
// one); a card's lines stay lines, each with its part of the card; a table and a heat map are a
// head line and a line per row; a row's controls are its own (a row or a column inside a row gives
// its children to it); an input, a select, a slider, a date, a toggle or a progress bar on a line of
// its own is a row of one without a card (`bare`).

#include <QList>
#include <QString>
#include <QStringList>
#include <QVariant>
#include <QVariantMap>

#include <optional>
#include <variant>

namespace brulion::extensions::ui {

inline constexpr int kMaxLines = 2000;      ///< a view showing more is cut (notes come from sync)
inline constexpr int kMaxControls = 24;     ///< a row's
inline constexpr int kMaxHeatColumns = 104; ///< a heat map's columns (two years of weeks)
inline constexpr int kMaxPictures = 8;      ///< a pictures line's
inline constexpr int kMaxStats = 8;         ///< a stats line's numbers
inline constexpr int kMaxOptions = 200;     ///< a select's
inline constexpr int kMaxInput = 20000;     ///< the characters an input gives its action
inline constexpr int kMaxDepth = 32;        ///< columns and cards inside each other

/// A text's, a button's, a stat's, a progress bar's colour.
enum class Tone : quint8 { None, Success, Danger, Accent, Warning, Info };
/// "success", "danger", "accent", "warning", "info"; anything else: None.
Tone toneNamed(const QString &name);
/// The word of a tone ("" for None).
QString toneName(Tone tone);

/// A line's part of the card around it (None: in no card).
enum class CardPart : quint8 { None, First, Middle, Last, Only };
/// "" | "first" | "middle" | "last" | "only".
QString cardPartName(CardPart part);

// ---- What a tap does ----------------------------------------------------------------------------

/// One of the view's actions with its args (plain data stored with the drawn view).
struct ViewAction {
    QString name;
    QVariantMap args;
};
/// Another view of the extension with its params ("" for the view drawn).
struct OpenView {
    QString view;
    QVariantMap params;
};
/// One of the extension's commands.
struct RunCommand {
    QString command;
};
/// A page of the notebook (made when it does not exist), at its 0-based line (-1: its top).
struct OpenPage {
    QString page;
    int line = -1;
};
/// A day's daily note ("YYYY-MM-DD").
struct OpenJournal {
    QString date;
};
using Target = std::variant<ViewAction, OpenView, RunCommand, OpenPage, OpenJournal>;

/// An item of a menu: what a "⋯", a check's or a day's menu lists, a select's options.
struct MenuItem {
    QString label;
    QString icon; ///< its own ("" none)
    Target target;
};
using Menu = QList<MenuItem>;
/// The icon an item is shown with: its own, else a day's journal's "book-open", a page's "file-text".
QString menuIcon(const MenuItem &item);

/// How a button is drawn (brulion.ui.button's options, brulion.ui.open's).
struct ButtonLook {
    QString icon;
    QString key;  ///< its keyboard shortcut, lower case ("space", "1", "ctrl+z"); "" none
    QString hint; ///< a second line under its label
    Tone tone = Tone::None;
    bool primary = false;
};

// ---- Lines and controls -------------------------------------------------------------------------

struct Heading {
    QString text;
};
/// A paragraph (a line of its own, or a row's text).
struct Text {
    QString text;
    QString icon;
    Tone tone = Tone::None;
    bool muted = false;
};
struct Empty {
    QString title, text, icon;
};
enum class TextSize : quint8 { Normal, Large, Small };
struct Markdown {
    QString text;
    TextSize size = TextSize::Normal;
    bool center = false;
    bool muted = false;
};
struct Stat {
    QString label, value; ///< value as shown: a number with at most two decimals
    Tone tone = Tone::None;
};
struct Stats {
    QList<Stat> items; ///< 1 … kMaxStats
};
struct Divider { };
struct Link {
    QString label; ///< the node's own ("": the page's name is shown)
    OpenPage target;
};
/// brulion.ui.button: one of the view's actions (an action without a name does nothing).
struct Button {
    QString label;
    ViewAction action;
    ButtonLook look;
};
/// brulion.ui.open: another view; with options (`styled`) drawn as a button.
struct Open {
    QString label;
    OpenView target;
    ButtonLook look;
    bool styled = false;
};
/// brulion.ui.run: one of the extension's commands.
struct Run {
    QString label;
    RunCommand target;
    QString icon; ///< beside its label ("": none — a page's header gives it "play")
};
/// brulion.ui.menu: a "⋯" whose menu lists `items`; `label` names it.
struct MenuButton {
    QString label;
    Menu items;
};

enum class CheckState : quint8 { Open, Done, Skipped };
/// "open" | "done" | "skipped".
QString checkStateName(CheckState state);
struct Check {
    CheckState state = CheckState::Open;
    QString label;
    ViewAction action;
    Menu menu;
};
/// − value +: the action gets the new value.
struct Stepper {
    double value = 0;
    double step = 1; ///< > 0
    QString unit;
    ViewAction action;
};
struct Input {
    QString value, placeholder, label, submit;
    bool multiline = false;
    bool keep = false;
    ViewAction action;
};
struct SelectOption {
    QString label;
    QVariant value; ///< what the action gets (the label when the option has none)
};
struct Select {
    QList<SelectOption> options; ///< 0 … kMaxOptions
    int selected = -1;           ///< the option whose value is the node's (-1: none)
    QString label;
    ViewAction action;
};
struct Slider {
    double value = 0; ///< as the node says (snapped() puts a new one on the grid)
    double min = 0;
    double max = 10; ///< ≥ min
    double step = 1; ///< > 0
    QString unit, label;
    ViewAction action;
};
struct DateField {
    QString value; ///< "YYYY-MM-DD" or "" (none)
    QString label;
    ViewAction action;
};
struct Toggle {
    bool on = false;
    QString label;
    ViewAction action;
};
struct Progress {
    double value = 0; ///< within 0 … max
    double max = 1;   ///< > 0
    QString label;
    Tone tone = Tone::None;
};
using Control = std::variant<Check, Stepper, Text, Link, Button, Open, Run, MenuButton, Input, Select, Slider, DateField,
                             Toggle, Progress>;
/// A card of controls side by side, wrapping (bare: one control on a line of its own, no card).
struct Row {
    QList<Control> controls; ///< 0 … kMaxControls (a row's of no kind are left out)
    bool bare = false;
};

enum class DayState : quint8 { Rest, Outside, Future, Due, Done, Skipped, Missed };
/// "rest" | "outside" | "future" | "due" | "done" | "skipped" | "missed".
QString dayStateName(DayState state);
struct Day {
    QString date; ///< "YYYY-MM-DD"
    int day = 1;
    DayState state = DayState::Rest;
    std::optional<ViewAction> action; ///< a tap's (none: not a button)
    Menu menu;
};
struct Month {
    QString month; ///< "YYYY-MM"
    QString label;
    QList<Day> days; ///< every day of the month in order
};

enum class ChartKind : quint8 { Line, Bar };
struct Series {
    QString name;
    QList<std::optional<double>> values; ///< one per label (none: a gap)
};
struct Chart {
    ChartKind kind = ChartKind::Line;
    QString title;
    QStringList labels;
    QList<Series> series;
};

struct TableHead {
    QStringList cells;
};
struct TableRow {
    QStringList cells;
};

struct HeatCell {
    int level = 0; ///< 0 (nothing) … 4 (the most), against its row's largest value or the map's
    QString text;  ///< what it says (a tooltip, a screen reader's): its own, else its number
};
struct HeatmapHead {
    QStringList columns; ///< 1 … kMaxHeatColumns
    QString label;
    bool notes = false; ///< a row has a note: every line keeps its column
};
struct HeatmapRow {
    QString label, note;
    QList<HeatCell> cells; ///< one per column
    bool notes = false;
};

struct Picture {
    QString src; ///< a path of the notebook or an http(s) address
    QString alt, caption;
    bool web = false; ///< from the internet
    QString host;     ///< its host (web)
};
struct Pictures {
    QString label;
    QList<Picture> items; ///< 1 … kMaxPictures
};

/// A page's header: its title, a muted line under it, a button at its end (a button, a run or an open).
struct Header {
    QString title, text;
    std::optional<Control> button;
};
/// A tab: one of the extension's views (with its params) under a label and an icon; `selected`:
/// raised whatever view it opens (tabs of one view with other params: the flashcards' groups).
struct Tab {
    QString label, icon;
    OpenView target;
    bool selected = false;
};
/// Views of the extension as tabs; `selected` names the raised one's view ("": the view drawn) —
/// unless a tab says it is the raised one itself.
struct Tabs {
    QList<Tab> items; ///< 1 … kMaxTabs
    QString selected, label;
};
/// The extension's running timer (brulion.timer), with a button that stops it (`stop`: its words).
struct Timer {
    QString stop;
};
inline constexpr int kMaxTabs = 8;
/// One way of a pager: its words (a screen reader's for ‹ and ›, the button's for the present) and
/// the view drawn again with these params.
struct PagerStep {
    QString label;
    OpenView target; ///< its view "" (the view drawn)
};
/// A period's pager (the habits' month): its title between ‹ and ›, a button back to the present.
struct Pager {
    QString title;
    std::optional<PagerStep> previous, next, reset;
};

using LineContent =
        std::variant<Heading, Text, Empty, Markdown, Stats, Divider, Link, Button, Open, Run, MenuButton, Row, Month,
                     Chart, TableHead, TableRow, HeatmapHead, HeatmapRow, Pictures, Header, Tabs, Timer, Pager>;
struct Line {
    LineContent content;
    CardPart card = CardPart::None;
};

/// The lines of a view's node tree (empty for an empty map or a node of no known kind).
QList<Line> parseView(const QVariantMap &root);

/// The kind's word as the QML list names it ("heading", "row", "tableHead" …; a control's "check",
/// "stepper" …).
QString kindName(const LineContent &content);
QString kindName(const Control &control);

/// What a line's or a control's tap does (none: it does nothing — a heading, a field, a button
/// whose action has no name). A field's action is its ViewAction; what it gets as `value` is added
/// by valueArgs().
std::optional<Target> targetOf(const LineContent &content);
std::optional<Target> targetOf(const Control &control);
/// A line's or a control's keyboard shortcut ("" none).
QString keyOf(const LineContent &content);
QString keyOf(const Control &control);
/// The words a control shows: an input's or a date's value, a select's chosen option, a link's
/// label or page, a button's, a check's or a menu's label, a text's text.
QString shownText(const Control &control);
/// The menu a control opens: a check's, a "⋯"'s items, a select's options (each the action with
/// the option's value; the chosen one ticked: "check").
Menu menuOf(const Control &control);
/// A slider's value on its step's grid from its min, within min and max.
double snapped(const Slider &slider, double value);

// ---- Numbers ------------------------------------------------------------------------------------

/// A number as a view shows it: at most two decimals, a decimal comma when `comma` ("82,5").
QString formatNumber(double value, bool comma);
/// A number typed into a stepper or a form's field: digits with one decimal comma or point
/// ("82,5", "82.5", ",5", "100."), spaces anywhere, the field's own `unit` after it ("82,5 kg",
/// "82,5KG"). nullopt for anything else: empty text, a sign, an exponent, "inf", other words.
std::optional<double> parseNumber(const QString &text, const QString &unit = QString());
/// One step up (direction > 0) or down from `value` onto the step's grid, never below 0: 31 with
/// a step of 2,5 goes to 32,5 or 30, 30 to 32,5 or 27,5. A step of 0 or less (or not finite) is 1.
double stepNumber(double value, double step, int direction);

} // namespace brulion::extensions::ui
