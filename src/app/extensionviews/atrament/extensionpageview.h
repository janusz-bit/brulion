// ExtensionPageView — an extension's view (brulion.view, brulion.ui) drawn by Atrament (docs/EXTENSIONS.md "Views
// drawn by Atrament", docs/ATRAMENT.md "Extension views (stream 8)"), in place of
// ShellExtensionView.qml's ListView: the typed lines of an ExtensionViewModel
// (extensions/viewtree.h, read through ExtensionViewModel::typedLine) in a measured list — headings,
// texts with their icons and tones, empty states, Markdown (the model's blocks as rendered spans), numbers side by
// side, dividers, links, buttons (a key, primary, a tone, a second line), opens, runs, "⋯" menus, progress bars, and
// rows of controls (checks — the tasks' box —, texts, links, buttons, menus, progress bars); a card's lines each draw
// their part of the card. Lines of the kinds it does not draw yet are one line saying so (docs/ATRAMENT.md, the step
// that brings them).
//
// A tap goes to the model itself (activate, activateControl, activateKey: the extension's action, a
// page, another view — the model's signals, as for the QML list); only what opens over the page is
// asked of the host through `onAction`:
//
//   "menu"  {row, control, date, x, y}  a "⋯", a check's menu (a right-click, a long press): the
//                                       host's menu over the model's menuLabels() at (x, y)
//   "link"  {url}                       a link of a Markdown line: the host opens it as a note's
//   "date"  {row, control, date}        a date's button: the host's calendar on that day ("": none)
//   "tip"   {text, x, y, width, height} a heat cell's words in a tooltip over that rectangle (under
//                                       the pointer, or tapped); text "": none shows
//
// (x, y: window px.) Keys while it has the focus: Tab and Shift+Tab go through its links, buttons,
// menus, checks, fields and a page's parts in order (a ring shows the focused one; Space and Enter
// press it); another key a button names (`key`) taps that button (ExtensionViewModel::activateKey)
// — not while a field is typed into. For screen readers the view is a list named by the look's
// `label`, a heading a heading, a button a button (its hint and shortcut said), a check a check box
// named by its label, a link a link.
#pragma once

#include "chart/chart.h"
#include "diagrampaint.h"
#include "extensions/viewtree.h"
#include "extensionviewmodel.h"
#include "modelrows.h"
#include "partrecorder.h"
#include "renderedspans.h"
#include "taskbox.h"
#include "ui/atrament.h"
#include "ui/textinput.h"

#include <QPointer>
#include <QString>
#include <QVariantMap>

#include <array>
#include <functional>
#include <map>
#include <optional>
#include <string>
#include <utility>
#include <vector>

namespace brulion::extensionviews::atr {

// ShellExtensionView.qml's look (Theme): its colours by name, its sizes.
struct ExtensionPageLook {
    editor::atr::PagePalette text;                               // Markdown's runs
    atrament::Color fg = atrament::rgb(0x1f2328);                // Theme.fg
    atrament::Color muted = atrament::rgb(0x6e7781);             // Theme.fgMuted
    atrament::Color faint = atrament::rgb(0x8c959f);             // Theme.fgFaint
    atrament::Color link = atrament::rgb(0x3b5bdb);              // Theme.link
    atrament::Color accent = atrament::rgb(0x3b5bdb);            // Theme.accent
    atrament::Color accentSolid = atrament::rgb(0x3b5bdb);       // a primary button's: Theme.accentSolid
    atrament::Color accentBg = atrament::rgba(0x3b5bdb1f);       // Theme.accentBg
    atrament::Color onAccent = atrament::rgb(0xffffff);          // Theme.fgOnAccent
    atrament::Color background = atrament::rgb(0xffffff);        // Theme.bg
    atrament::Color card = atrament::rgb(0xffffff);              // Theme.bgElevated
    atrament::Color cardBorder = atrament::rgb(0xeaeef2);        // Theme.borderSubtle
    atrament::Color border = atrament::rgb(0xd0d7de);            // Theme.border
    atrament::Color focusRing = atrament::rgb(0x3b5bdb);         // Theme.focusRing
    atrament::Color hover = atrament::rgba(0x8c959f1f);          // Theme.bgHover
    atrament::Color pressed = atrament::rgba(0x8c959f33);        // Theme.bgPressed
    atrament::Color sunken = atrament::rgb(0xf0f2f4);            // Theme.bgSunken
    // brulion.ui.tabs as BSegmented: the selected tab (dark: Theme.bgElevated2 lightened by 12 % of the
    // text), its frame (dark: Theme.borderControl), the band's frame (none at night).
    atrament::Color segment = atrament::rgb(0xffffff);       // Theme.bgElevated
    atrament::Color segmentBorder = atrament::rgb(0xd0d7de); // Theme.border
    atrament::Color segmentTrack = atrament::rgb(0xeaeef2);  // Theme.borderSubtle
    atrament::Color successText = atrament::rgb(0x1a7f37);       // Theme.successText
    atrament::Color successBg = atrament::rgba(0x1a7f3726);      // Theme.successBg
    atrament::Color dangerText = atrament::rgb(0xcf222e);        // Theme.dangerText
    atrament::Color dangerBg = atrament::rgba(0xcf222e1f);       // Theme.dangerBg
    atrament::Color warningText = atrament::rgb(0x9a6700);       // Theme.warningText
    atrament::Color warningBg = atrament::rgba(0x9a670026);      // Theme.warningBg
    atrament::Color infoText = atrament::rgb(0x0969da);          // Theme.infoText
    atrament::Color infoBg = atrament::rgba(0x0969da1f);         // Theme.infoBg
    atrament::Color track = atrament::rgba(0x1f232814);          // a progress bar's: Theme.fg at 8 % (10 % dark)
    atrament::Color buttonBorder = atrament::rgb(0x8c959f);      // a small button's frame: Theme.borderStrong
    atrament::Color buttonBorderHover = atrament::rgb(0x6e7781); // hovered: Theme.borderControl
    atrament::Color switchOff = atrament::rgb(0x6e7781);         // a switch off, a slider's rail: Theme.borderControl
    atrament::Color switchKnob = atrament::rgb(0xffffff);        // Theme.switchThumb
    atrament::Color skippedBg = atrament::rgba(0x8c959f26);      // a skipped day's: Theme.chipDoneBg
    views::atr::TaskBoxInk box{atrament::rgb(0x8c959f), atrament::rgb(0x3b5bdb), atrament::rgb(0xffffff)};
    float textSize = 14;           // Theme.textBase
    float smallSize = 12;          // Theme.textSm
    float captionSize = 11;        // Theme.textXs
    float titleSize = 16;          // Theme.textLg
    float headingSize = 18;        // a heading line's
    float lineHeight = 1.5f;       // Theme.lineHeight
    float tightLineHeight = 1.25f; // headings, numbers: Theme.lineHeightTight
    float radius = 8;              // Theme.radius
    float smallRadius = 7;         // a day's cell: Theme.radiusSm
    float cardRadius = 12;         // Theme.radiusLg
    float controlHeight = 32;      // Theme.controlHeight (Theme.touchTarget on touch screens)
    float iconSize = 16;           // Theme.iconSizeSm
    float menuIconSize = 16;       // a "⋯"'s: Theme.iconSize
    float smallButtonHeight = 28;  // a small button's: Theme.controlHeightSm
    float spacing = 8;             // between lines
    float cardPad = 16;            // inside a card (Theme.space4; Theme.space3 when narrow)
    float inset = 16;              // the lines' margin on each side
    float maximumWidth = 720;      // the lines' widest (centred beyond)
    bool touch = false;            // Theme.touchUi: a finger's sizes, no key captions
    bool dark = false;             // Theme.dark (a chart's palette)
    bool reducedMotion = false;    // Theme.reducedMotion: a spinner's slower turn (BSpinner's)
    // A ```view block's or a side panel's (ShellExtensionView.embedded): every line at once, as
    // tall as they are — its height told (onContentHeight) —, no room after the last.
    bool embedded = false;
    QString today;                 // "YYYY-MM-DD" (DatesHelper.today: a month's ringed day)
    int weekStart = 1;             // the week's first day, 1 Monday … 7 Sunday (DatesHelper.weekStart)
    QStringList weekdays;          // the days' short names from it (DatesHelper.weekdayNamesFrom)
    QString label;                 // the list's name for screen readers
    std::u16string uiFamily;

    // From AtramentView.viewLook: the fields above by name (colours as QColor or names), `box` as
    // boxOpen, boxClosed, boxMark; text, muted and link are also the Markdown palette's.
    static ExtensionPageLook fromMap(const QVariantMap &look);
};

// A button's width beside the controls of its row: at least `least`, or the row's rest (`fill`).
struct ButtonWidth {
    float least = 0;
    bool fill = false;
};
// Where a control stands: `alone`, the control of a bare row (a field on a line of its own: as wide
// as the line); `only`, its row's one control; `room`, its row's width.
struct RowPlace {
    bool alone = false;
    bool only = false;
    float room = 0;
};

class ExtensionPageView {
public:
    using Look = ExtensionPageLook;
    // A part of a line the last frame drew (partBounds()): the line itself, or a row's control by
    // its index (0, 1 …) — a line that is one link or button (a link, a button, an open, a run, a
    // "⋯") has it as its control 0.
    using Part = int;
    static constexpr Part kLine = -1;
    // A text field's button: the field's control + kSubmit ("submit<n>" by name).
    static constexpr Part kSubmit = 1 << 16;
    // "line", "control<n>" for a row's n-th control ("control0"), "submit<n>" for its text field's
    // button; anything else: the line.
    static Part partNamed(const QString &name);

    ExtensionPageView(atrament::Context<ExtensionPageView> &cx, shell::ExtensionViewModel *model);
    ~ExtensionPageView();
    ExtensionPageView(const ExtensionPageView &) = delete;
    ExtensionPageView &operator=(const ExtensionPageView &) = delete;

    atrament::AnyElement render(atrament::Window &window, atrament::Context<ExtensionPageView> &cx);
    void setLook(ExtensionPageLook look, atrament::Context<ExtensionPageView> &cx);
    const ExtensionPageLook &look() const { return m_look; }

    // What opens over the page (above).
    std::function<void(const QString &action, const QVariantMap &args)> onAction;
    // Embedded: the lines' height, told when it changes (the host's item as tall).
    std::function<void(float height)> onContentHeight;
    // A day in the app's short words ("Sat, Nov 21": DatesHelper.formatShort); none: the date as it is.
    std::function<QString(const QString &date)> formatDate;

    std::optional<atrament::Rect> partBounds(int row, Part part) const { return m_parts.bounds(row, part); }
    int drawnRows() const { return m_parts.rows(); }
    int currentRow() const { return -1; }
    // The next frame shows `row` (the least scroll that does).
    void revealRow(int row, atrament::Context<ExtensionPageView> &cx);

private:
    template<class V>
    friend atrament::Div views::atr::keyedList(V *, atrament::EntityId, const atrament::FocusHandle &,
                                               views::atr::ModelRows &, std::u16string_view, std::u16string_view);
    atrament::AnyElement renderRow(std::size_t row);
    bool keyDown(const atrament::KeyDownEvent &e, atrament::Window &window, atrament::Context<ExtensionPageView> &cx);
    bool tabKey(const atrament::Keystroke &k, atrament::Window &window, atrament::Context<ExtensionPageView> &cx);
    atrament::Div focusable(atrament::Div element, int row, int control);
    const atrament::FocusHandle &focusOf(int row, int control);
    const atrament::FocusHandle *drawnFocus(std::pair<int, int> at) const;
    bool typingInField(const atrament::Window &window) const;
    atrament::Div allLines(atrament::Context<ExtensionPageView> &cx);
    void tellHeight(float height);
    bool partReachable(int row, const extensions::ui::LineContent &content) const;
    std::vector<std::pair<int, int>> focusOrder() const;
    std::ptrdiff_t focusedIn(const std::vector<std::pair<int, int>> &order, const atrament::Window &window) const;
    static QString shortcutName(const atrament::Keystroke &k);
    atrament::Div cardPart(atrament::Div body, bool top, bool bottom, float gap) const;
    atrament::AnyElement markdownBlock(const shell::ExtensionViewModel::MarkdownBlock &b);

    // The line's own element (inside its frame: a card's part, the margins).
    atrament::AnyElement content(int row, const extensions::ui::LineContent &line, bool inCard);
    // Each kind of line it draws; the others a "not yet" line.
    atrament::AnyElement lineOf(int row, bool inCard, const extensions::ui::Heading &h);
    atrament::AnyElement lineOf(int row, bool inCard, const extensions::ui::Text &t);
    atrament::AnyElement lineOf(int row, bool inCard, const extensions::ui::Empty &e);
    atrament::AnyElement lineOf(int row, bool inCard, const extensions::ui::Markdown &m);
    atrament::AnyElement lineOf(int row, bool inCard, const extensions::ui::Stats &s);
    atrament::AnyElement lineOf(int row, bool inCard, const extensions::ui::Divider &d);
    atrament::AnyElement lineOf(int row, bool inCard, const extensions::ui::Link &l);
    atrament::AnyElement lineOf(int row, bool inCard, const extensions::ui::Button &b);
    atrament::AnyElement lineOf(int row, bool inCard, const extensions::ui::Open &o);
    atrament::AnyElement lineOf(int row, bool inCard, const extensions::ui::Run &r);
    atrament::AnyElement lineOf(int row, bool inCard, const extensions::ui::MenuButton &m);
    atrament::AnyElement lineOf(int row, bool inCard, const extensions::ui::Row &r);
    // (extensioncharts.cpp)
    atrament::AnyElement lineOf(int row, bool inCard, const extensions::ui::TableHead &h);
    atrament::AnyElement lineOf(int row, bool inCard, const extensions::ui::TableRow &r);
    atrament::AnyElement lineOf(int row, bool inCard, const extensions::ui::Chart &c);
    atrament::AnyElement lineOf(int row, bool inCard, const extensions::ui::HeatmapHead &h);
    atrament::AnyElement lineOf(int row, bool inCard, const extensions::ui::HeatmapRow &r);
    atrament::AnyElement lineOf(int row, bool inCard, const extensions::ui::Month &m);
    atrament::AnyElement tableLine(const QStringList &cells, bool head, bool inCard) const;
    struct HeatColumns {
        float label = 0, note = 0, step = 25;
    };
    HeatColumns heatColumns(int columns, bool notes, bool inCard) const;
    std::pair<int, int> heatTip() const;
    void hoverHeat(int row, int column, bool on, atrament::Context<ExtensionPageView> &cx);
    void tapHeat(int row, int column, atrament::Context<ExtensionPageView> &cx);
    void tellHeatTip(atrament::Context<ExtensionPageView> &cx);
    atrament::AnyElement dayCell(int row, const extensions::ui::Day &d, float side) const;
    // (extensionparts.cpp)
    atrament::AnyElement lineOf(int row, bool inCard, const extensions::ui::Header &h);
    atrament::AnyElement lineOf(int row, bool inCard, const extensions::ui::Tabs &t);
    atrament::AnyElement lineOf(int row, bool inCard, const extensions::ui::Timer &t);
    atrament::AnyElement lineOf(int row, bool inCard, const extensions::ui::Pager &p);
    atrament::Div iconButton(int row, int control, const QString &icon, const QString &name);
    // (extensionpictures.cpp)
    atrament::AnyElement lineOf(int row, bool inCard, const extensions::ui::Pictures &p);
    void followPictures(atrament::Context<ExtensionPageView> &cx);
    void keepTurning(atrament::Context<ExtensionPageView> &cx);
    atrament::AnyElement pictureBox(const extensions::ui::Picture &p,
                                    const shell::ExtensionViewModel::PictureShown &shown, float width, float height);
    atrament::AnyElement boxMessage(const QString &text) const;
    atrament::AnyElement pictureTile(const extensions::ui::Picture &p, const shell::ExtensionViewModel::PictureShown &s,
                                     float width, float height);
    static QString pictureName(const extensions::ui::Picture &p);
    static QString pictureProblem(const extensions::ui::Picture &p,
                                  const shell::ExtensionViewModel::PictureShown &shown);
    atrament::AnyElement spinnerElement() const;
    struct DayInk {
        atrament::Color fill, number;
    };
    DayInk dayInk(extensions::ui::DayState state, bool today) const;
    static std::pair<chart::Spec, chart::Data> chartOf(const extensions::ui::Chart &c);
    std::shared_ptr<const editor::atr::DiagramColors> chartColors() const;
    template<class Kind>
    atrament::AnyElement lineOf(int, bool, const Kind &kind)
    {
        return notYet(extensions::ui::kindName(extensions::ui::LineContent(kind)));
    }
    atrament::AnyElement framed(int row, extensions::ui::CardPart card, atrament::AnyElement content);
    atrament::AnyElement heading(const extensions::ui::Heading &h, bool inCard) const;
    atrament::AnyElement textLine(const extensions::ui::Text &t) const;
    atrament::AnyElement empty(const extensions::ui::Empty &e) const;
    atrament::AnyElement markdown(int row, const extensions::ui::Markdown &m);
    atrament::AnyElement stats(const extensions::ui::Stats &s) const;
    atrament::AnyElement statTile(const extensions::ui::Stat &stat) const;
    atrament::AnyElement divider() const;
    atrament::AnyElement linkText(int row, int control, const QString &label);
    atrament::AnyElement button(int row, int control, const QString &label, const extensions::ui::ButtonLook &look,
                                ButtonWidth width = {});
    atrament::AnyElement menuButton(int row, int control, const QString &label);
    // What a small button does: its action, its menu (a select's options), the host's calendar (a
    // date); nothing (faded).
    enum class SmallAction { Tap, Menu, Date, Pictures, StopTimer, Submit, Turn, None };
    // A pager's ways by their control: 0 the previous, 1 the next, 2 back to the present.
    static constexpr std::array<int, 3> kPagerSteps{-1, 1, 0};
    // BButton's look: framed on the card, on the accent (a run's), or bare (a timer's Skip).
    enum class ButtonStyle { Secondary, Primary, Ghost };
    std::pair<atrament::Color, atrament::Color> buttonColors(ButtonStyle style) const;
    std::vector<atrament::AnyElement> buttonFace(const QString &label, const QString &icon, bool normal,
                                                 atrament::Color ink) const;
    // BButton (small, or as tall as `height`: normal) with its icon and words.
    atrament::AnyElement smallButton(int row, int control, const QString &label, const QString &icon,
                                     SmallAction action = SmallAction::Tap, const QString &name = {},
                                     ButtonStyle style = ButtonStyle::Secondary, float height = 0);
    void smallTap(int row, int control, SmallAction action, const atrament::ClickEvent &click) const;
    void askDate(int row, int control) const;
    atrament::AnyElement paintedButton(int row, int control, const QString &label, const QString &icon,
                                       SmallAction action, const QString &name, ButtonStyle style, float height);
    atrament::AnyElement touchTarget(atrament::AnyElement button, float height, int row, int control,
                                     SmallAction action) const;
    atrament::Div buttonWords(const QString &label, const extensions::ui::ButtonLook &look, atrament::Color ink,
                              const QString &caption) const;
    atrament::Point menuPoint(const atrament::ClickEvent &click, int row, int control) const;
    const markdown::RenderedText &renderedText(const QString &html);
    atrament::AnyElement row(int row, const extensions::ui::Row &r, bool inCard);
    atrament::AnyElement control(int row, int index, const extensions::ui::Control &c, RowPlace place);
    // Each kind of control it draws in a row; the others a "not yet".
    atrament::AnyElement controlOf(int row, int index, RowPlace place, const extensions::ui::Check &c);
    atrament::AnyElement controlOf(int row, int index, RowPlace place, const extensions::ui::Text &t);
    atrament::AnyElement controlOf(int row, int index, RowPlace place, const extensions::ui::Link &l);
    atrament::AnyElement controlOf(int row, int index, RowPlace place, const extensions::ui::Button &b);
    atrament::AnyElement controlOf(int row, int index, RowPlace place, const extensions::ui::Open &o);
    atrament::AnyElement controlOf(int row, int index, RowPlace place, const extensions::ui::Run &r);
    atrament::AnyElement controlOf(int row, int index, RowPlace place, const extensions::ui::MenuButton &m);
    atrament::AnyElement controlOf(int row, int index, RowPlace place, const extensions::ui::Progress &p);
    // The fields (extensionfields.cpp).
    atrament::AnyElement controlOf(int row, int index, RowPlace place, const extensions::ui::Input &in);
    atrament::AnyElement controlOf(int row, int index, RowPlace place, const extensions::ui::Stepper &s);
    atrament::AnyElement controlOf(int row, int index, RowPlace place, const extensions::ui::Select &s);
    atrament::AnyElement controlOf(int row, int index, RowPlace place, const extensions::ui::DateField &d);
    atrament::AnyElement controlOf(int row, int index, RowPlace place, const extensions::ui::Toggle &t);
    atrament::AnyElement controlOf(int row, int index, RowPlace place, const extensions::ui::Slider &s);
    atrament::AnyElement caption(const QString &text) const;
    atrament::Div fieldFrame(atrament::Div content, const atrament::FocusHandle &focus) const;
    struct Field {
        atrament::Entity<atrament::TextInput> input;
        atrament::Subscription submitted;
        QString shown; // the text the script gave it last
    };
    Field &field(int row, int control, bool multiline, atrament::Context<ExtensionPageView> &cx);
    struct FieldWords {
        QString text, placeholder, label;
        bool multiline = false;
    };
    std::optional<FieldWords> fieldWords(const extensions::ui::Control &c) const;
    bool keepField(int row, int control, const FieldWords &words, atrament::Window &window,
                   atrament::Context<ExtensionPageView> &cx);
    void later(std::function<void(shell::ExtensionViewModel &)> f) const;
    atrament::AnyElement stepButton(int row, int index, const QString &icon, const QString &name, int direction) const;
    atrament::AnyElement submitButton(int row, int index, const QString &label);
    atrament::Div inputFrame(int row, int index, const atrament::Entity<atrament::TextInput> &input,
                             bool multiline) const;
    atrament::Div buttonPaint(atrament::Div d, bool bare, bool normal, atrament::Color surface, bool enabled) const;
    void keepFields(atrament::Window &window, atrament::Context<ExtensionPageView> &cx);
    QString fieldText(int row, int control) const;
    void setFieldText(int row, int control, const QString &text);
    void submitField(int row, int control);
    void enterLater(int row, int control);
    void step(int row, int control, int direction);
    void commitSlide();
    void slideTo(int row, int control, double value, atrament::Context<ExtensionPageView> &cx);
    const extensions::ui::Control *controlAt(int row, int control) const;
    QString formatNumber(double value) const;
    template<class Kind>
    atrament::AnyElement controlOf(int, int, RowPlace, const Kind &kind)
    {
        return notYet(extensions::ui::kindName(extensions::ui::Control(kind)));
    }
    float lineWidth(bool inCard) const;
    ButtonWidth buttonWidth(const extensions::ui::ButtonLook &look, RowPlace place) const;
    atrament::AnyElement check(int row, int index, const extensions::ui::Check &c);
    atrament::AnyElement progress(const extensions::ui::Progress &p) const;
    atrament::AnyElement notYet(const QString &kind) const;
    atrament::AnyElement tracker(int row, Part part) { return m_parts.tracker(row, part, part == kLine); }
    // A tap of the line `row` (control −1) or its control (a switch's: `value` the state asked for):
    // the model's.
    void tap(int row, int control, double value = 0) const;
    void askMenu(int row, int control, const QString &date, atrament::Point at) const;
    atrament::Color toneColor(extensions::ui::Tone tone, bool muted) const;

    QPointer<shell::ExtensionViewModel> m_model;
    atrament::EntityId m_id;
    atrament::App *m_app = nullptr;
    // Each tappable thing's focus by (line, control), made as they are first drawn.
    std::map<std::pair<int, int>, atrament::FocusHandle> m_focusables;
    ExtensionPageLook m_look;
    views::atr::ModelRows m_rows;
    atrament::FocusHandle m_focus;
    views::atr::PartRecorder<Part> m_parts;
    float m_viewWidth = 0;        // the window's, as the last frame laid it out
    bool m_keyboardFocus = false; // the keyboard moved the focus last (its ring shows)
    float m_scale = 1;            // the window's (pictures decoded in device pixels)
    bool m_picturesFollowed = false;
    int m_pictureSubscription = 0;                        // the picture cache's "a picture came"
    atrament::Subscription m_turn;                        // the next frame while a picture loads
    std::map<QString, markdown::RenderedText> m_rendered; // Markdown's runs by their rich text
    std::map<std::pair<int, int>, Field> m_fields;        // the text fields and steppers' numbers
    // A chart line's scenes by the widths it was laid out at, while its numbers stay.
    struct ChartScenes {
        chart::Spec spec;
        chart::Data data;
        std::map<float, std::shared_ptr<const diagram::Scene>> byWidth;
    };
    std::map<int, ChartScenes> m_charts;
    // How a chart is laid out: the fonts' app, its family and size, the numbers' locale, the line's width.
    struct ChartLayout {
        atrament::App *app = nullptr;
        std::u16string family;
        float fontSize = 12;
        calc::CalcLocale locale = calc::CalcLocale::Polish;
        float lineWidth = 0;
    };
    static std::shared_ptr<const diagram::Scene> chartScene(ChartScenes &scenes, const ChartLayout &layout,
                                                            float width);
    std::shared_ptr<const editor::atr::DiagramColors> m_chartColors; // from the look
    std::pair<int, int> m_editing{-1, -1};                           // the field typed into in the last frame
    // A slider being dragged: the value under the finger until it is let go.
    struct Slide {
        int row = -1;
        int control = -1;
        double value = 0;
    };
    std::optional<Slide> m_slide;
    bool m_pointerHeld = false; // a press in the view not let go yet (a slider dragged)
    float m_toldHeight = -1;    // embedded: the height told last
    // A heat map's cells by (line, column): the one under the pointer, the one tapped, the one
    // whose tooltip the host was told of last ({-1, -1}: none).
    std::pair<int, int> m_heatHovered{-1, -1}, m_heatTapped{-1, -1}, m_heatTold{-1, -1};
};

} // namespace brulion::extensionviews::atr
