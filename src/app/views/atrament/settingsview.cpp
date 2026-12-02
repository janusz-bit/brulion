#include "settingsview.h"
#include "keycaps.h"

#include "lookmap.h"
#include "pageicons.h"
#include "renderedspans.h"

#include <QCoreApplication>

#include <algorithm>
#include <chrono>
#include <cmath>
#include <iterator>

namespace brulion::views::atr {

namespace at = brulion::atrament;
using namespace Qt::StringLiterals;
using editor::atr::u16View;

namespace {

constexpr ColorField<SettingsLook> kColors[] = {{"text", &SettingsLook::text},
                                                {"muted", &SettingsLook::muted},
                                                {"card", &SettingsLook::card},
                                                {"border", &SettingsLook::border},
                                                {"divider", &SettingsLook::divider},
                                                {"focusRing", &SettingsLook::focusRing},
                                                {"hover", &SettingsLook::hover},
                                                {"pressed", &SettingsLook::pressed},
                                                {"buttonBorder", &SettingsLook::buttonBorder},
                                                {"field", &SettingsLook::field},
                                                {"danger", &SettingsLook::danger},
                                                {"dangerBg", &SettingsLook::dangerBg},
                                                {"checkFill", &SettingsLook::checkFill},
                                                {"checkMark", &SettingsLook::checkMark},
                                                {"successBg", &SettingsLook::successBg},
                                                {"successFg", &SettingsLook::successFg},
                                                {"warningBg", &SettingsLook::warningBg},
                                                {"warningFg", &SettingsLook::warningFg},
                                                {"primary", &SettingsLook::primary},
                                                {"primaryHover", &SettingsLook::primaryHover},
                                                {"primaryPressed", &SettingsLook::primaryPressed},
                                                {"onPrimary", &SettingsLook::onPrimary}};
constexpr SizeField<SettingsLook> kSizes[] = {
        {"textSize", &SettingsLook::textSize},         {"smallSize", &SettingsLook::smallSize},
        {"headingSize", &SettingsLook::headingSize},   {"radius", &SettingsLook::radius},
        {"cardRadius", &SettingsLook::cardRadius},     {"leading", &SettingsLook::leading},
        {"buttonHeight", &SettingsLook::buttonHeight}, {"iconSize", &SettingsLook::iconSize}};
// The controls' own colours (their ControlLook; its text and sizes are the rows').
constexpr std::pair<const char *, at::Color at::ControlLook::*> kControlColors[] = {
        {"trackOff", &at::ControlLook::trackOff},
        {"trackOn", &at::ControlLook::trackOn},
        {"knob", &at::ControlLook::knob},
        {"band", &at::ControlLook::band},
        {"bandBorder", &at::ControlLook::bandBorder},
        {"raised", &at::ControlLook::raised},
        {"raisedBorder", &at::ControlLook::raisedBorder}};

// The card: its padding, the room between two rows (a hairline halfway), a row's gaps.
constexpr float kCardPadding = 20;   // Theme.space5
constexpr float kRowGap = 32;        // Theme.space8: 16 px on each side of the hairline
constexpr float kCompactRowGap = 24; // Theme.space6
constexpr float kProgressGap = 12;   // Theme.space3: a progress bar under its row (BProgressBar)
constexpr float kProgressHeight = 4; // BProgressBar's track
constexpr float kKeyCapHeight = 18;  // BKbd's key cap
constexpr float kFieldWidth = 260;   // ConfigField's
constexpr float kMultilineHeight = 64;                 // a field of several lines, at least (BTextArea's)
constexpr std::chrono::milliseconds kSpinnerFrame{33}; // a busy row drawn again as its spinner turns
constexpr float kTextBesideGap = 16; // the text to its control (Theme.space4)
constexpr float kStackedGap = 8;     // the text above its control (Theme.space2)
// The least the text keeps beside its control: ShellSettingRow's minTextWidth, compact 40 %.
constexpr float kMinTextWidth = 180;
constexpr float kCompactTextShare = 40;
// The text's share of a row's free room against its control's: the text takes it all beside the
// control, the control all of a line of its own (a stacked choice fills the row).
constexpr float kTextGrow = 1e6f;

SettingControl switchFrom(const QVariantMap &row)
{
    return SettingSwitch{row.value(u"on"_s).toBool(), row.value(u"icon"_s).toString()};
}

SettingControl badgeFrom(const QVariantMap &row)
{
    return SettingBadge{row.value(u"text"_s).toString(), row.value(u"tone"_s).toString()};
}

SettingControl keysFrom(const QVariantMap &row)
{
    SettingKeys k;
    for (const QString &key : row.value(u"keys"_s).toStringList())
        k.keys.push_back(key);
    k.none = row.value(u"none"_s).toString();
    return k;
}

SettingControl choiceFrom(const QVariantMap &row)
{
    SettingChoice choice;
    const QVariant value = row.value(u"value"_s);
    for (const QVariant &o : row.value(u"options"_s).toList()) {
        const QVariantMap option = o.toMap();
        choice.options.push_back(option.value(u"text"_s).toString().toStdU16String());
        choice.icons.push_back(option.value(u"icon"_s).toString());
        choice.values.append(option.value(u"value"_s));
    }
    choice.selected = int(choice.values.indexOf(value));
    return choice;
}

// A button's words, icon and variant (a row's, an extra's).
SettingButton buttonOf(const QVariantMap &map)
{
    return {map.value(u"text"_s).toString(), map.value(u"icon"_s).toString(),
            buttonVariantNamed(map.value(u"variant"_s).toString())};
}

SettingControl buttonFrom(const QVariantMap &row)
{
    return buttonOf(row);
}

SettingSwatch swatchFrom(const QVariantMap &option)
{
    const QColor c = option.value(u"colour"_s).value<QColor>();
    return {option.value(u"value"_s),
            c.isValid()
                    ? std::optional(at::Color{float(c.redF()), float(c.greenF()), float(c.blueF()), float(c.alphaF())})
                    : std::nullopt,
            option.value(u"label"_s).toString(), option.value(u"icon"_s).toString()};
}

SettingControl swatchesFrom(const QVariantMap &row)
{
    SettingSwatches s{mapsAs(row.value(u"options"_s).toList(), &swatchFrom), -1};
    const QVariant value = row.value(u"value"_s);
    for (std::size_t i = 0; i < s.options.size(); ++i)
        if (s.options[i].value == value)
            s.selected = int(i);
    return s;
}

SettingControl checksFrom(const QVariantMap &row)
{
    // (Checked those `checked` names or, given `unchecked` instead, all but those: the hidden
    // entries are what the settings keep.)
    SettingChecks c;
    const bool byUnchecked = row.contains(u"unchecked"_s);
    const QVariantList listed = row.value(byUnchecked ? u"unchecked"_s : u"checked"_s).toList();
    for (const QVariant &o : row.value(u"options"_s).toList()) {
        const QVariantMap option = o.toMap();
        const QVariant value = option.value(u"value"_s);
        c.options.push_back({value, option.value(u"text"_s).toString(), listed.contains(value) != byUnchecked});
    }
    c.inLine = row.value(u"inline"_s).toBool();
    return c;
}

SettingControl orderFrom(const QVariantMap &row)
{
    return SettingOrder{mapsAs(row.value(u"items"_s).toList(), &SettingItem::fromMap)};
}

SettingControl slotsFrom(const QVariantMap &row)
{
    return SettingSlots{mapsAs(row.value(u"items"_s).toList(), &SettingItem::fromMap)};
}

// A text field's words by their keys.
constexpr std::pair<const char *, QString SettingField::*> kFieldWords[] = {{"text", &SettingField::text},
                                                                            {"placeholder", &SettingField::placeholder},
                                                                            {"icon", &SettingField::icon},
                                                                            {"error", &SettingField::error}};

SettingControl fieldFrom(const QVariantMap &row)
{
    SettingField f;
    f.multiline = row.value(u"multiline"_s).toBool();
    f.password = row.value(u"password"_s).toBool();
    return withWordsFrom(std::move(f), row, kFieldWords);
}

SettingControl wordsFrom(const QVariantMap &row)
{
    return SettingWords{row.value(u"tone"_s).toString() == u"danger"};
}

constexpr std::pair<QStringView, SettingControl (*)(const QVariantMap &)> kKinds[] = {
        {u"field", &fieldFrom},   {u"badge", &badgeFrom},       {u"switch", &switchFrom}, {u"choice", &choiceFrom},
        {u"button", &buttonFrom}, {u"swatches", &swatchesFrom}, {u"checks", &checksFrom}, {u"order", &orderFrom},
        {u"slots", &slotsFrom},   {u"text", &wordsFrom},        {u"keys", &keysFrom}};

// The control is one of these kinds.
template<class... Kinds>
bool isAnyOf(const SettingControl &c)
{
    return (std::holds_alternative<Kinds>(c) || ...);
}

// A row of words in the danger tone.
bool dangerWords(const SettingControl &c)
{
    const auto *words = std::get_if<SettingWords>(&c);
    return words && words->danger;
}

// A row without a control: a heading's or one of words.
bool wordsOnly(const SettingControl &c)
{
    return isAnyOf<SettingHeading, SettingWords>(c);
}

// A row with one control of its own, which Tab focuses (not one of words, nor a list or a grid of
// several below its words: the Layout group's).
bool oneControl(const SettingControl &c)
{
    return !isAnyOf<SettingHeading, SettingWords, SettingChecks, SettingOrder, SettingSlots>(c);
}

QString viewWords(const char *text)
{
    return QCoreApplication::translate("SettingsView", text);
}

// A swatch: BColorSwatch's 26-px circle in a 34-px button (a finger's 44).
constexpr float kSwatch = 26;
constexpr float kSwatchBox = 34;

// Black or white, whichever reads on `c` (BColorSwatch's check).
at::Color readableOn(at::Color c)
{
    const float luminance = 0.2126f * c.r + 0.7152f * c.g + 0.0722f * c.b;
    return luminance > 0.55f ? at::rgb(0x000000) : at::rgb(0xffffff);
}

// A focused control's ring (outside it: its layout stays).
void ring(at::Style &s, at::Color colour)
{
    s.addShadow(at::BoxShadow{colour, {}, 0, 2});
}

// A button variant's colours: its fill (a ghost's none), its frame, hover, press and words.
struct ButtonTone {
    std::optional<at::Color> fill;
    bool frame = false;
    at::Color hover, pressed, words;
};

// A row's button fills what its words leave (below them: the row's width) — not a ghost, and not
// one alone (a title-less row: "Connect again" with its extras after it).
bool buttonFills(const SettingRow &r, const SettingButton &b)
{
    return b.variant != ButtonVariant::Ghost && !r.title.isEmpty();
}

// Words with a mark before them (a device's icon, its connection's dot), `gap` apart — the words
// alone, as they were, without one.
at::AnyElement marked(std::optional<at::AnyElement> mark, float gap, at::AnyElement words)
{
    if (!mark)
        return words;
    return at::div()
            .flexRow()
            .itemsCenter()
            .gap(gap)
            .child(std::move(*mark))
            .child(at::div().flex1().minW(0).child(std::move(words)));
}

ButtonTone buttonTone(const SettingsLook &look, ButtonVariant variant)
{
    switch (variant) {
    case ButtonVariant::Primary: return {look.primary, false, look.primaryHover, look.primaryPressed, look.onPrimary};
    case ButtonVariant::Ghost: return {std::nullopt, false, look.hover, look.pressed, look.text};
    case ButtonVariant::Danger: return {look.dangerBg, false, look.hover, look.pressed, look.danger};
    case ButtonVariant::Secondary: break;
    }
    return {look.card, true, look.hover, look.pressed, look.text};
}

} // namespace

// The focused control's ring while the keys move the focus (focusRow, Tab); none after a press.
at::Div::StyleRefinement SettingsView::focusRingStyle() const
{
    return [self = this, c = m_look.focusRing](at::Style &s) {
        if (self->m_keysRing)
            ring(s, c);
    };
}

// A button after a row's control: its words by their keys.
constexpr std::pair<const char *, QString SettingExtra::*> kExtraWords[] = {{"key", &SettingExtra::key},
                                                                            {"label", &SettingExtra::label}};

SettingExtra SettingExtra::fromMap(const QVariantMap &extra)
{
    return withWordsFrom(SettingExtra{QString(), QString(), buttonOf(extra), extra.value(u"disabled"_s).toBool()},
                         extra, kExtraWords);
}

ButtonVariant buttonVariantNamed(const QString &word)
{
    if (word == u"ghost")
        return ButtonVariant::Ghost;
    if (word == u"danger")
        return ButtonVariant::Danger;
    return word == u"primary" ? ButtonVariant::Primary : ButtonVariant::Secondary;
}

SettingItem SettingItem::fromMap(const QVariantMap &item)
{
    return {item.value(u"value"_s), item.value(u"text"_s).toString(), item.value(u"icon"_s).toString()};
}

SettingRow SettingRow::fromMap(const QVariantMap &row)
{
    SettingRow r;
    r.key = row.value(u"key"_s).toString();
    r.title = row.value(u"title"_s).toString();
    r.description = row.value(u"description"_s).toString();
    const QString kind = row.value(u"kind"_s).toString();
    for (const auto &[name, parse] : kKinds)
        if (name == kind)
            r.control = parse(row);
    // (`extra`: one; `extras`: a list.)
    const QVariantMap extra = row.value(u"extra"_s).toMap();
    if (!extra.isEmpty())
        r.extras.push_back(SettingExtra::fromMap(extra));
    for (const SettingExtra &e : mapsAs(row.value(u"extras"_s).toList(), &SettingExtra::fromMap))
        r.extras.push_back(e);
    r.disabled = row.value(u"disabled"_s).toBool();
    r.busy = row.value(u"busy"_s).toBool();
    r.icon = row.value(u"icon"_s).toString();
    if (const QColor dot = row.value(u"dot"_s).value<QColor>(); dot.isValid())
        r.dot = at::Color{float(dot.redF()), float(dot.greenF()), float(dot.blueF()), float(dot.alphaF())};
    if (const QVariant progress = row.value(u"progress"_s); progress.isValid())
        r.progress = std::clamp(progress.toFloat(), 0.0f, 1.0f);
    return r;
}

SettingsLook SettingsLook::fromMap(const QVariantMap &look)
{
    SettingsLook t = lookFrom(look, kColors, kSizes);
    for (const auto &[key, field] : kControlColors)
        t.controls.*field = colorAt(look, QString::fromLatin1(key), t.controls.*field);
    t.controls.text = t.text;
    t.controls.muted = t.muted;
    t.controls.textSize = t.textSize;
    t.controls.smallSize = t.smallSize;
    t.controls.radius = t.radius;
    t.controls.touch = look.value(u"touch"_s).toBool();
    t.controls.controlHeight = look.value(u"controlHeight"_s, t.controls.controlHeight).toFloat();
    t.compact = look.value(u"compact"_s).toBool();
    t.heading = look.value(u"heading"_s).toString();
    t.note = look.value(u"note"_s).toString();
    t.rows = mapsAs(look.value(u"rows"_s).toList(), &SettingRow::fromMap);
    return t;
}

int swatchesPerLine(int count, float swatchWidth, float room)
{
    if (count <= 0)
        return 0;
    const int lines = std::max(1, int(std::ceil(count * swatchWidth / std::max(swatchWidth, room))));
    return int(std::ceil(double(count) / lines));
}

SettingsView::Part SettingsView::partNamed(const QString &name)
{
    return partFromNames<Part>(
            name, {{u"text"_s, Part::Text}, {u"control"_s, Part::Control}, {u"option"_s, Part::Option}}, Part::Row);
}

SettingsView::SettingsView(at::Context<SettingsView> &cx, QObject *) : m_id(cx.entityId()), m_root(cx.newFocusHandle())
{ }

void SettingsView::setLook(SettingsLook look, at::Context<SettingsView> &cx)
{
    m_look = std::move(look);
    while (m_focus.size() < m_look.rows.size())
        m_focus.push_back(cx.newFocusHandle());
    keepFields(cx);
    cx.notify();
}

void SettingsView::revealRow(int row, at::Context<SettingsView> &cx)
{
    if (row < 0 || std::size_t(row) >= m_look.rows.size() || cx.app().windows().empty())
        return;
    focusRow(row, *cx.app().windows().front(), cx);
}

// The row's control focused (Tab, the host's revealRow) and the host asked to show the row: the
// page around the group scrolls to it (the last frame's bounds: focus moves nothing).
void SettingsView::focusRow(int row, at::Window &window, at::Context<SettingsView> &cx)
{
    rowFocus(row).focus(window);
    m_focusedRow = row;
    if (const std::optional<at::Rect> b = m_parts.bounds(row, Part::Row))
        act(u"reveal"_s, {{u"top"_s, b->top()}, {u"bottom"_s, b->bottom()}});
    cx.notify();
}

// Tab / Shift+Tab: the next / previous row with a control (from none: the first / the last); past
// the ends the key is not the view's.
bool SettingsView::tabKey(const at::Keystroke &k, at::Window &window, at::Context<SettingsView> &cx)
{
    const std::u16string name = k.toString();
    const int by = name == u"tab" ? 1 : name == u"shift-tab" ? -1 : 0;
    if (by == 0)
        return false;
    const int count = int(m_look.rows.size());
    int row = m_focusedRow < 0 ? (by > 0 ? -1 : count) : m_focusedRow;
    for (row += by; row >= 0 && row < count; row += by)
        if (oneControl(m_look.rows[std::size_t(row)].control)) {
            focusRow(row, window, cx);
            return true;
        }
    return false;
}

void SettingsView::tellHeight(float height)
{
    if (std::abs(height - m_toldHeight) < 0.5f)
        return;
    m_toldHeight = height;
    if (onContentHeight)
        onContentHeight(height);
}

void SettingsView::act(const QString &action, const QVariantMap &args) const
{
    if (onAction)
        onAction(action, args);
}

// BButton's small button in its variant's tone: its fill and frame, its icon and words, hover and
// press.
at::Div SettingsView::buttonLook(const QString &text, const QString &icon, ButtonVariant variant) const
{
    const ButtonTone tone = buttonTone(m_look, variant);
    return at::div()
            .flexRow()
            .itemsCenter()
            .justifyCenter()
            .gap(5)
            .px(10)
            .h(m_look.controls.touch ? std::max(m_look.buttonHeight, 44.0f) : m_look.buttonHeight)
            .rounded(m_look.radius)
            .when(tone.fill.has_value(), [&tone](at::Div &&d) { return std::move(d).bg(*tone.fill); })
            .when(tone.frame, [this](at::Div &&d) { return std::move(d).border(1).borderColor(m_look.buttonBorder); })
            .hover([c = tone.hover](at::Style &s) { s.background = at::Background::solid(c); })
            .active([c = tone.pressed](at::Style &s) { s.background = at::Background::solid(c); })
            .textColor(tone.words)
            .textSize(m_look.smallSize)
            .fontMedium()
            .cursorPointer()
            .when(!icon.isEmpty(),
                  [&icon, &tone, this](at::Div &&d) {
                      return std::move(d).child(editor::atr::iconElement(icon, m_look.iconSize, tone.words));
                  })
            .child(at::text(u16View(text)));
}

at::Div SettingsView::button(int row, const SettingButton &b)
{
    const SettingsView *self = this;
    const SettingRow &r = m_look.rows[std::size_t(row)];
    const QString key = r.key;
    // (Disabled: faded; the framework lets no click or key press it.)
    return buttonLook(b.text, b.icon, b.variant)
            .disabled(r.disabled)
            .opacity(r.disabled ? 0.5f : 1.0f)
            .trackFocus(m_focus[std::size_t(row)])
            .focused(focusRingStyle())
            .role(at::Role::Button)
            .ariaLabel(u16View(b.text))
            .ariaDescription(u16View(r.description))
            .onClick([self, key](const at::ClickEvent &click, at::Window &w, at::App &) {
                // (With the pointer's place: a menu of the host's may open there.)
                self->act(u"click"_s,
                          {{u"key"_s, key}, {u"x"_s, click.down.position.x}, {u"y"_s, click.down.position.y}});
                w.stopPropagation();
            });
}

// The sidebar's entries: a check box each, two columns (compact: one) — or in one line (`inLine`:
// compact a column of rows with nothing between them). A checked box's fill and mark are the look's
// (the new look's ink).
at::AnyElement SettingsView::checks(int row, const SettingChecks &c, at::Context<SettingsView> &cx)
{
    const QString key = m_look.rows[std::size_t(row)].key;
    at::ControlLook boxLook = m_look.controls;
    boxLook.trackOn = m_look.checkFill;
    boxLook.knob = m_look.checkMark;
    const bool column = m_look.compact || !c.inLine;
    at::Div grid = at::div().wFull().flexRow().flexWrap().gapY(c.inLine ? 0 : 8);
    for (std::size_t i = 0; i < c.options.size(); ++i) {
        const SettingCheck &o = c.options[i];
        const QVariant value = o.value;
        std::move(grid).child(
                at::div()
                        .relative()
                        .when(column,
                              [this, &c](at::Div &&d) {
                                  return std::move(d).w(at::Length::percent(m_look.compact || c.inLine ? 100 : 50));
                              })
                        .pr(c.inLine && !column ? 24 : 8)
                        .child(m_parts.tracker(row, {Part::Option, int(i)}))
                        .child(at::checkBox(
                                at::ElementId(u"check", std::uint64_t(row * 1000 + int(i))), o.checked, u16View(o.text),
                                cx.listener([key, value](SettingsView &v, bool on, at::Window &,
                                                         at::Context<SettingsView> &) {
                                    v.act(u"toggle"_s, {{u"key"_s, key}, {u"value"_s, value}, {u"on"_s, on}});
                                }),
                                boxLook)));
    }
    return grid;
}

// ↑ or ↓ beside an item of a list in order (disabled at its end).
at::AnyElement SettingsView::moveButton(const QString &key, const SettingItem &item, int by, bool enabled)
{
    const SettingsView *self = this;
    const QVariant value = item.value;
    const QString label = viewWords(by < 0 ? "Move %1 up" : "Move %1 down").arg(item.text);
    const float side = m_look.controls.touch ? 44 : m_look.buttonHeight;
    return at::div()
            .size(side)
            .flexShrink0()
            .flexRow()
            .itemsCenter()
            .justifyCenter()
            .rounded(m_look.radius)
            .role(at::Role::Button)
            .ariaLabel(u16View(label))
            .disabled(!enabled)
            .when(enabled,
                  [this](at::Div &&d) {
                      return std::move(d).cursorPointer().hover(
                              [c = m_look.hover](at::Style &s) { s.background = at::Background::solid(c); });
                  })
            .when(!enabled, [](at::Div &&d) { return std::move(d).opacity(0.4f); })
            .onClick([self, key, value, by](const at::ClickEvent &, at::Window &, at::App &) {
                self->act(u"move"_s, {{u"key"_s, key}, {u"value"_s, value}, {u"by"_s, by}});
            })
            .child(editor::atr::iconElement(by < 0 ? u"chevron-up"_s : u"chevron-down"_s, m_look.iconSize,
                                            m_look.text));
}

// An item of a list in order: its number, icon and name, ↑ and ↓.
at::AnyElement SettingsView::orderItem(int row, int index, const SettingItem &item, int count)
{
    const QString key = m_look.rows[std::size_t(row)].key;
    return at::div()
            .w(at::Length::percent(100))
            .maxW(420)
            .flexRow()
            .itemsCenter()
            .gap(8)
            .pl(12)
            .pr(4)
            .h((m_look.controls.touch ? 44 : m_look.buttonHeight + 6) + 4)
            .rounded(m_look.radius)
            .bg(m_look.controls.band)
            .border(1)
            .borderColor(m_look.divider)
            .role(at::Role::ListItem)
            .ariaLabel(u16View(viewWords("%1. %2").arg(index + 1).arg(item.text)))
            .child(at::div()
                           .textSize(m_look.smallSize)
                           .textColor(m_look.muted)
                           .child(at::text(QString::number(index + 1).toStdU16String())))
            .when(!item.icon.isEmpty(),
                  [&item, this](at::Div &&d) {
                      return std::move(d).child(editor::atr::iconElement(item.icon, m_look.iconSize, m_look.muted));
                  })
            .child(at::div().flex1().minW(0).whitespaceNowrap().overflowHidden().child(at::text(u16View(item.text))))
            .child(moveButton(key, item, -1, index > 0))
            .child(moveButton(key, item, 1, index + 1 < count));
}

at::AnyElement SettingsView::order(int row, const SettingOrder &o)
{
    at::Div list = at::div().wFull().flexCol().gap(4);
    const int count = int(o.items.size());
    for (int i = 0; i < count; ++i)
        std::move(list).child(orderItem(row, i, o.items[std::size_t(i)], count));
    return list;
}

// A row of buttons in equal columns (five; compact three): each its view's icon and name; a click
// asks for its menu at the pointer.
at::AnyElement SettingsView::slots(int row, const SettingSlots &s)
{
    const SettingsView *self = this;
    const QString key = m_look.rows[std::size_t(row)].key;
    const int columns = m_look.compact ? 3 : 5;
    const int count = int(s.items.size());
    at::Div grid = at::div().wFull().flexCol().gap(8);
    for (int start = 0; start < count; start += columns) {
        at::Div line = at::div().wFull().flexRow().gap(8);
        for (int i = start; i < start + columns; ++i) {
            if (i >= count) {
                // (A button's room on the last line: the widths of the lines the same, its padding too.)
                std::move(line).child(at::div().flex1().px(10));
                continue;
            }
            const SettingItem &item = s.items[std::size_t(i)];
            std::move(line).child(buttonLook(item.text, item.icon, ButtonVariant::Secondary)
                                          .flex1()
                                          .minW(0)
                                          .role(at::Role::Button)
                                          .ariaLabel(u16View(viewWords("Button %1: %2").arg(i + 1).arg(item.text)))
                                          .onClick([self, key, i](const at::ClickEvent &e, at::Window &, at::App &) {
                                              self->act(u"slot"_s, {{u"key"_s, key},
                                                                    {u"index"_s, i},
                                                                    {u"x"_s, e.down.position.x},
                                                                    {u"y"_s, e.down.position.y}});
                                          })
                                          .relative()
                                          .child(m_parts.tracker(row, {Part::Option, i})));
        }
        std::move(grid).child(std::move(line));
    }
    return grid;
}

// What a row of the Layout group's kinds holds below its words (none for another kind).
std::optional<at::AnyElement> SettingsView::heldBelow(int row, at::Context<SettingsView> &cx)
{
    const SettingControl &control = m_look.rows[std::size_t(row)].control;
    if (const auto *c = std::get_if<SettingChecks>(&control))
        return checks(row, *c, cx);
    if (const auto *o = std::get_if<SettingOrder>(&control))
        return order(row, *o);
    if (const auto *s = std::get_if<SettingSlots>(&control))
        return slots(row, *s);
    return std::nullopt;
}

// A row's words: its title and, under it, its description (muted, smaller).
at::Div SettingsView::words(int row)
{
    const SettingRow &r = m_look.rows[std::size_t(row)];
    return at::div()
            .relative()
            .flexCol()
            .gap(2)
            .child(at::div()
                           .fontMedium()
                           .when(dangerWords(r.control),
                                 [this](at::Div &&d) { return std::move(d).textColor(m_look.danger); })
                           .child(marked(r.icon.isEmpty() ? std::nullopt
                                                          : std::optional<at::AnyElement>(editor::atr::iconElement(
                                                                    r.icon, m_look.iconSize + 2, m_look.text)),
                                         8, at::text(u16View(r.title)))))
            .when(!r.description.isEmpty(),
                  [this, &r](at::Div &&d) {
                      return std::move(d).child(
                              at::div()
                                      .textSize(m_look.smallSize)
                                      .textColor(m_look.muted)
                                      .child(marked(r.dot ? std::optional<at::AnyElement>(
                                                                    at::div().size(6).flexShrink0().rounded(3).bg(*r.dot))
                                                          : std::nullopt,
                                                    4, at::text(u16View(r.description)))));
                  })
            .child(m_parts.tracker(row, Part::Text, false));
}

// The least the words keep beside a control: 180 px, compact 40 % of the row; beside swatches
// none (the text keeps what they leave).
at::Length SettingsView::textBasis(const SettingControl &control) const
{
    if (m_look.compact)
        return at::Length::percent(kCompactTextShare);
    return std::holds_alternative<SettingSwatches>(control) ? at::Length::px(0) : at::Length::px(kMinTextWidth);
}

// A row whose content stands below its words (the Layout group's lists and grids), its extras
// under it (a device's Unpair under its check boxes).
at::AnyElement SettingsView::below(int row, at::AnyElement content)
{
    const SettingRow &r = m_look.rows[std::size_t(row)];
    return at::div()
            .relative()
            .flexCol()
            .gap(20) // (the QML group's rows: the words, then what they hold, apart as rows are)
            .child(words(row))
            .child(at::div().relative().child(std::move(content)).child(m_parts.tracker(row, Part::Control, false)))
            .when(!r.extras.empty(),
                  [this, &r](at::Div &&d) { return std::move(d).child(withExtras(at::div().flexRow(), r)); })
            .child(m_parts.tracker(row, Part::Row, true));
}

// A choice's segmented control (its icons; disabled: faded, asking nothing), focused by its row.
at::Div SettingsView::choiceControl(int row, const SettingChoice &choice, at::Context<SettingsView> &cx)
{
    const SettingRow &r = m_look.rows[std::size_t(row)];
    const QString key = r.key;
    const QVariantList values = choice.values;
    const bool disabled = r.disabled;
    return at::segmented(
                   at::ElementId(u"choice", std::uint64_t(row)), choice.options, choice.selected, u16View(r.title),
                   cx.listener([key, values, disabled](SettingsView &v, int index, at::Window &w,
                                                       at::Context<SettingsView> &) {
                       // (The pointer's place too: a menu of the host's may open there.)
                       const at::Point at = w.mousePosition();
                       if (!disabled)
                           v.act(u"choose"_s,
                                 {{u"key"_s, key}, {u"value"_s, values.value(index)}, {u"x"_s, at.x}, {u"y"_s, at.y}});
                   }),
                   m_look.controls, choiceIcons(choice))
            .disabled(disabled)
            .opacity(disabled ? 0.5f : 1.0f)
            .flexGrow(1)
            .trackFocus(m_focus[std::size_t(row)])
            .focused(focusRingStyle());
}

// The row's control (a heading has none): a choice of segments, a button; a switch is its row.
at::AnyElement SettingsView::control(int row, at::Context<SettingsView> &cx)
{
    const SettingRow &r = m_look.rows[std::size_t(row)];
    at::Div d = at::div().relative().flexRow().flexShrink0();
    if (const auto *choice = std::get_if<SettingChoice>(&r.control)) {
        std::move(d).flexGrow(1).child(choiceControl(row, *choice, cx));
    } else if (std::optional<at::AnyElement> shown = shownElement(r.control)) {
        std::move(d).itemsCenter().child(std::move(*shown));
    } else if (const auto *b = std::get_if<SettingButton>(&r.control)) {
        const float grow = buttonFills(r, *b) ? 1 : 0;
        std::move(d).flexGrow(grow).child(button(row, *b).flexGrow(grow));
    } else if (const auto *s = std::get_if<SettingSwatches>(&r.control)) {
        // (Compact: below the text always, as a wrapping group in ShellSettingRow.)
        std::move(d)
                .when(m_look.compact, [](at::Div &&e) { return std::move(e).wFull(); })
                .child(swatches(row, *s, cx));
    } else if (const auto *f = std::get_if<SettingField>(&r.control)) {
        // (ConfigField's 260 px; compact or of several lines: the row's width, below the words.)
        std::move(d).w(fieldWidth(*f)).child(fieldElement(row, *f));
    }
    return withExtras(std::move(d), r).child(m_parts.tracker(row, Part::Control, false));
}

// A row's control with its extras after it.
at::Div SettingsView::withExtras(at::Div control, const SettingRow &r)
{
    // (The builder changes the element in place: no assignment of it to itself.)
    for (const SettingExtra &e : r.extras)
        std::move(control).gap(8).child(extraButton(e, r.key));
    return control;
}

// A button after a row's control: BButton's small framed one with words, or an icon-only ghost
// square; a click asks with the pointer's place (a menu of the host's opens there).
at::AnyElement SettingsView::extraButton(const SettingExtra &e, const QString &rowKey)
{
    const SettingsView *self = this;
    const QString key = e.key;
    const float side = m_look.controls.touch ? std::max(m_look.buttonHeight, 44.0f) : m_look.buttonHeight;
    at::Div button =
            e.button.text.isEmpty()
                    ? at::div()
                              .size(side)
                              .flexRow()
                              .itemsCenter()
                              .justifyCenter()
                              .rounded(m_look.radius)
                              .hover([c = m_look.hover](at::Style &s) { s.background = at::Background::solid(c); })
                              .active([c = m_look.pressed](at::Style &s) { s.background = at::Background::solid(c); })
                              .cursorPointer()
                              .ariaLabel(u16View(e.label))
                              .child(editor::atr::iconElement(e.button.icon, m_look.iconSize, m_look.text))
                    : buttonLook(e.button.text, e.button.icon, e.button.variant)
                              .flexGrow(0)
                              .ariaLabel(u16View(e.button.text));
    return std::move(button)
            .flexShrink0()
            .role(at::Role::Button)
            .disabled(e.disabled)
            .opacity(e.disabled ? 0.5f : 1.0f)
            .onClick([self, key, rowKey](const at::ClickEvent &click, at::Window &w, at::App &) {
                self->act(u"click"_s, {{u"key"_s, key},
                                       {u"row"_s, rowKey},
                                       {u"x"_s, click.down.position.x},
                                       {u"y"_s, click.down.position.y}});
                w.stopPropagation();
            });
}

std::optional<at::AnyElement> SettingsView::shownElement(const SettingControl &control) const
{
    if (const auto *b = std::get_if<SettingBadge>(&control))
        return badge(*b);
    if (const auto *k = std::get_if<SettingKeys>(&control))
        return keyCaps(*k);
    return std::nullopt;
}

// BKbd: a key cap each (18 px, the card's fill, a frame, the key in the muted small words), told as
// the sequence; none: its words, muted.
at::AnyElement SettingsView::keyCaps(const SettingKeys &k) const
{
    if (k.keys.empty())
        return at::div().textSize(m_look.smallSize).textColor(m_look.muted).child(at::text(u16View(k.none)));
    return atr::keyCaps(k.keys, {m_look.card, m_look.buttonBorder, m_look.muted, kKeyCapHeight, m_look.smallSize - 2});
}

// A status at a row's end: BBadge's pill, its tone's colours.
at::AnyElement SettingsView::badge(const SettingBadge &b) const
{
    const bool success = b.tone == u"success", warning = b.tone == u"warning";
    const at::Color fill = success ? m_look.successBg : warning ? m_look.warningBg : m_look.controls.band;
    const at::Color words = success ? m_look.successFg : warning ? m_look.warningFg : m_look.muted;
    return at::div()
            .flexShrink0()
            .flexRow()
            .itemsCenter()
            .px(8)
            .h(22)
            .roundedFull()
            .bg(fill)
            .textColor(words)
            .textSize(m_look.smallSize)
            .fontMedium()
            .child(at::text(u16View(b.text)));
}

// A text field: BTextField's frame (the danger colour with an error), its leading icon, the row's
// TextInput; the error's words below it.
at::Length SettingsView::fieldWidth(const SettingField &f) const
{
    return m_look.compact || f.multiline ? at::Length::percent(100) : at::Length::px(kFieldWidth);
}

at::AnyElement SettingsView::fieldElement(int row, const SettingField &f)
{
    const auto it = m_fields.find(m_look.rows[std::size_t(row)].key);
    const bool error = !f.error.isEmpty();
    at::Div frame =
            at::div()
                    .wFull()
                    .flexRow()
                    .itemsCenter()
                    .gap(8)
                    .px(10)
                    .when(!f.multiline,
                          [this](at::Div &&d) {
                              return std::move(d).h(m_look.controls.touch ? 44 : m_look.buttonHeight + 6);
                          })
                    .when(f.multiline,
                          [](at::Div &&d) { return std::move(d).minH(kMultilineHeight).py(6).itemsStart(); })
                    .rounded(m_look.radius)
                    .bg(m_look.field)
                    .border(1)
                    .borderColor(error ? m_look.danger : m_look.buttonBorder)
                    .when(!f.icon.isEmpty(), [&f, this](at::Div &&d) {
                        return std::move(d).child(editor::atr::iconElement(f.icon, m_look.iconSize, m_look.muted));
                    });
    if (it != m_fields.end())
        std::move(frame).child(at::div().flex1().minW(0).child(it->second.input));
    return at::div().wFull().flexCol().gap(4).child(std::move(frame)).when(error, [&f, this](at::Div &&d) {
        return std::move(d).child(
                at::div().textSize(m_look.smallSize).textColor(m_look.danger).child(at::text(u16View(f.error))));
    });
}

// The icons before a choice's words (none: no function).
at::SegmentIcon SettingsView::choiceIcons(const SettingChoice &choice) const
{
    if (std::all_of(choice.icons.begin(), choice.icons.end(), [](const QString &i) { return i.isEmpty(); }))
        return {};
    const std::vector<QString> icons = choice.icons;
    const float size = m_look.iconSize;
    const at::Color colour = m_look.text;
    return [icons, size, colour](int i) -> at::AnyElement {
        // (One icon per option: `segmented` asks for the options' indexes only.)
        const QString &name = icons[std::size_t(i)];
        return name.isEmpty() ? at::AnyElement() : editor::atr::iconElement(name, size, colour);
    };
}

// A swatch: the circle in its colour (or the sunken surface with an icon), the selected one ringed
// in the text colour with a check that reads on it; a click asks for its value.
at::AnyElement SettingsView::swatch(int row, int index, const SettingSwatch &s, bool selected)
{
    const SettingsView *self = this;
    const QString key = m_look.rows[std::size_t(row)].key;
    const QVariant value = s.value;
    const at::Color fill = s.colour.value_or(m_look.controls.band);
    const QString icon = selected && s.colour ? u"check"_s : s.icon;
    const float box = m_look.controls.touch ? 44 : kSwatchBox;
    return at::div()
            .id(at::ElementId(u"swatch", std::uint64_t(index)))
            .size(box)
            .flexShrink0()
            .flexRow()
            .itemsCenter()
            .justifyCenter()
            .roundedFull()
            .border(2)
            .borderColor(selected ? m_look.text : at::transparent())
            .hover([c = m_look.buttonBorder, selected](at::Style &st) {
                if (!selected)
                    st.borderColor = c;
            })
            .cursorPointer()
            .role(at::Role::RadioButton)
            .ariaLabel(u16View(s.label))
            .checked(selected)
            .onClick([self, key, value](const at::ClickEvent &, at::Window &, at::App &) {
                self->act(u"choose"_s, {{u"key"_s, key}, {u"value"_s, value}});
            })
            .child(at::div().size(kSwatch).flexRow().itemsCenter().justifyCenter().roundedFull().bg(fill).when(
                    !icon.isEmpty(), [&icon, fill, this](at::Div &&d) {
                        return std::move(d).child(editor::atr::iconElement(
                                icon, m_look.iconSize, fill == m_look.controls.band ? m_look.text : readableOn(fill)));
                    }));
}

// The swatches: beside the text on one line (ShellSettingRow gives a wrapping group what it wants
// there: the text keeps the rest), compact below it in even lines over the row's width; a radio
// group named by the title; ← / → ask for the one beside the selected.
at::AnyElement SettingsView::swatches(int row, const SettingSwatches &s, at::Context<SettingsView> &)
{
    const SettingRow &r = m_look.rows[std::size_t(row)];
    const int count = int(s.options.size());
    const float box = m_look.controls.touch ? 44 : kSwatchBox;
    // (Compact the card is flat: the row is the window's width.)
    const float room = m_look.compact ? m_viewWidth : float(count) * box;
    const SettingsView *self = this;
    const QString key = r.key;
    std::vector<QVariant> values;
    for (const SettingSwatch &o : s.options)
        values.push_back(o.value);
    const int selected = s.selected;
    at::Div group =
            at::div()
                    .w(swatchesPerLine(count, box, room) * box)
                    .flexRow()
                    .flexWrap()
                    .role(at::Role::Group)
                    .ariaLabel(u16View(r.title))
                    .trackFocus(m_focus[std::size_t(row)])
                    .focused(focusRingStyle())
                    .onKeyDown([self, key, values, selected](const at::KeyDownEvent &e, at::Window &w, at::App &) {
                        const int to = e.keystroke.modifiers.any()
                                               ? -1
                                               : at::segmentAfterKey(e.keystroke.key, std::max(0, selected),
                                                                     int(values.size()));
                        if (to < 0)
                            return;
                        w.stopPropagation();
                        if (to != selected)
                            self->act(u"choose"_s, {{u"key"_s, key}, {u"value"_s, values[std::size_t(to)]}});
                    });
    for (int i = 0; i < count; ++i)
        std::move(group).child(swatch(row, i, s.options[std::size_t(i)], i == s.selected));
    return group;
}

// A switch row: the switch is the whole row — its text and track, its parts the row's.
at::AnyElement SettingsView::switchRow(int row, const SettingSwitch &sw, at::Context<SettingsView> &cx)
{
    const SettingRow &r = m_look.rows[std::size_t(row)];
    const QString key = r.key;
    const bool disabled = r.disabled;
    return at::switchControl(
                   at::ElementId(u"switch", std::uint64_t(row)), sw.on, u16View(r.title), u16View(r.description),
                   cx.listener([key, disabled](SettingsView &v, bool on, at::Window &, at::Context<SettingsView> &) {
                       if (!disabled)
                           v.act(u"toggle"_s, {{u"key"_s, key}, {u"on"_s, on}});
                   }),
                   m_look.controls,
                   sw.icon.isEmpty() ? at::AnyElement()
                                     : editor::atr::iconElement(sw.icon, m_look.iconSize, m_look.muted))
            .disabled(disabled)
            .opacity(disabled ? 0.5f : 1.0f)
            .relative()
            .rounded(m_look.radius)
            .trackFocus(m_focus[std::size_t(row)])
            .focused(focusRingStyle())
            .child(m_parts.tracker(row, Part::Row, true))
            .child(m_parts.tracker(row, Part::Text, false))
            .child(m_parts.tracker(row, Part::Control, false));
}

at::AnyElement SettingsView::rowElement(int row, at::Context<SettingsView> &cx)
{
    const SettingRow &r = m_look.rows[std::size_t(row)];
    if (const auto *sw = std::get_if<SettingSwitch>(&r.control))
        return switchRow(row, *sw, cx);
    if (std::optional<at::AnyElement> content = heldBelow(row, cx))
        return below(row, std::move(*content));
    if (r.title.isEmpty() && std::holds_alternative<SettingButton>(r.control))
        return at::div().relative().flexRow().child(control(row, cx)).child(m_parts.tracker(row, Part::Row, true));
    return at::div()
            .relative()
            .flexRow()
            .flexWrap()
            .itemsCenter()
            .gapX(kTextBesideGap)
            .gapY(kStackedGap)
            .child(words(row).flexGrow(kTextGrow).flexShrink(1).flexBasis(textBasis(r.control)).minW(0))
            .when(r.busy, [this](at::Div &&d) { return std::move(d).child(spinner()); })
            .when(!wordsOnly(r.control) || !r.extras.empty(),
                  [this, row, &cx](at::Div &&d) { return std::move(d).child(control(row, cx)); })
            .child(m_parts.tracker(row, Part::Row, true));
}

// A row's focus: its field's own (a TextInput has its handle), else the row's.
const at::FocusHandle &SettingsView::rowFocus(int row) const
{
    const SettingRow &r = m_look.rows[std::size_t(row)];
    if (std::holds_alternative<SettingField>(r.control))
        if (const auto it = m_fields.find(r.key); it != m_fields.end())
            return it->second.input.read(*m_app).focusHandle();
    return m_focus[std::size_t(row)];
}

// Each text field row's TextInput made (once, by the row's key), named by its title, the host's
// text put into it while it is not being edited.
void SettingsView::keepFields(at::Context<SettingsView> &cx)
{
    m_app = &cx.app();
    for (const SettingRow &r : m_look.rows) {
        const auto *f = std::get_if<SettingField>(&r.control);
        if (!f)
            continue;
        FieldInput &field = m_fields[r.key];
        if (!field.input) {
            at::TextInputOptions options;
            options.multiline = f->multiline;
            if (f->password)
                options.purpose = at::InputHandler::Purpose::Password;
            options.caretColor = m_look.focusRing;
            options.selectionColor = m_look.hover;
            field.input = cx.newEntity<at::TextInput>(std::move(options));
            const QString key = r.key;
            field.submitted = cx.subscribe<at::TextInput::Submitted>(
                    field.input, [key](SettingsView &v, const at::TextInput::Submitted &, at::Context<SettingsView> &) {
                        v.finishField(key);
                    });
        }
        const QString title = r.title, placeholder = f->placeholder;
        const std::u16string text(u16View(f->text));
        const bool edited = field.focused;
        field.input.update(cx.app(), [&](at::TextInput &t, at::Context<at::TextInput> &c) {
            t.setLabel(u16View(title), c);
            t.setPlaceholder(u16View(placeholder), c);
            if (!edited && t.text() != text)
                t.setText(text, c);
        });
        field.hostText = f->text;
    }
}

// A field's editing finished: what it holds told when it is not the host's text.
void SettingsView::finishField(const QString &key)
{
    // (Only a field's own key comes here, and fields are kept for good: at() never misses.)
    const FieldInput &field = m_fields.at(key);
    const QString text = QString::fromStdU16String(field.input.read(*m_app).text());
    if (text != field.hostText)
        act(u"edit"_s, {{u"key"_s, key}, {u"text"_s, text}});
    // (A password told once does not stay in its field.)
    if (isSecret(key) && !text.isEmpty()) {
        at::Entity<at::TextInput> input = field.input;
        input.update(*m_app, [](at::TextInput &t, at::Context<at::TextInput> &c) { t.setText(u"", c); });
    }
}

bool SettingsView::isSecret(const QString &key) const
{
    return std::any_of(m_look.rows.begin(), m_look.rows.end(), [&key](const SettingRow &r) {
        const auto *f = std::get_if<SettingField>(&r.control);
        return r.key == key && f && f->password;
    });
}

std::u16string SettingsView::fieldText(int row) const
{
    if (row < 0 || std::size_t(row) >= m_look.rows.size() || !m_app)
        return {};
    const auto it = m_fields.find(m_look.rows[std::size_t(row)].key);
    return it != m_fields.end() ? it->second.input.read(*m_app).text() : std::u16string();
}

// Esc in a field: the host's text back (the editing given up).
bool SettingsView::fieldKey(const at::Keystroke &k, at::Context<SettingsView> &cx)
{
    if (k.toString() != u"escape" || m_focusedRow < 0)
        return false;
    const SettingRow &r = m_look.rows[std::size_t(m_focusedRow)];
    const auto it = m_fields.find(r.key);
    if (it == m_fields.end())
        return false;
    const std::u16string text(u16View(it->second.hostText));
    it->second.input.update(cx.app(), [&text](at::TextInput &t, at::Context<at::TextInput> &c) { t.setText(text, c); });
    return true;
}

// Which row's control has the window's focus; none: the group's own (Tab finds the first). A field
// that had the keys and has them no longer finished its editing (told after this frame).
void SettingsView::noteFocus(at::Window &window)
{
    m_focusedRow = -1;
    for (std::size_t i = 0; i < m_look.rows.size(); ++i)
        if (rowFocus(int(i)).isFocused(window))
            m_focusedRow = int(i);
    for (auto &[key, field] : m_fields) {
        const bool now = field.input.read(*m_app).focusHandle().isFocused(window);
        if (field.focused && !now) {
            const at::EntityId id = m_id;
            m_app->defer([id, fieldKey = key](at::App &a) {
                a.updateEntity<SettingsView>(
                        id, [&fieldKey](SettingsView &v, at::Context<SettingsView> &) { v.finishField(fieldKey); });
            });
        }
        field.focused = now;
    }
    if (m_focusedRow < 0 && !m_root.isFocused(window))
        m_root.focus(window);
}

// BSpinner (a busy row's), as large as an icon, in the muted colour, as it stands at the platform's
// time.
at::AnyElement SettingsView::spinner() const
{
    return at::canvas([size = m_look.iconSize, colour = m_look.muted](at::Rect b, at::Window &w, at::App &a) {
               at::paintSpinner(w, b.center(), size, colour, a.platform().now());
           })
            .size(m_look.iconSize)
            .flexShrink0();
}

void SettingsView::keepTurning(at::Context<SettingsView> &cx)
{
    const bool busy = std::any_of(m_look.rows.begin(), m_look.rows.end(), [](const SettingRow &r) { return r.busy; });
    m_turn = busy ? cx.setTimeout(kSpinnerFrame, [](SettingsView &, at::Context<SettingsView> &c) { c.notify(); })
                  : at::Subscription();
}

// A row with its progress under it: the band as wide as the row, its share in the accent.
at::AnyElement SettingsView::withProgress(int row, at::AnyElement element) const
{
    const std::optional<float> progress = m_look.rows[std::size_t(row)].progress;
    if (!progress)
        return element;
    return at::div()
            .flexCol()
            .gap(kProgressGap)
            .child(std::move(element))
            .child(at::div()
                           .wFull()
                           .h(kProgressHeight)
                           .roundedFull()
                           .bg(m_look.controls.band)
                           .child(at::div()
                                          .w(at::Length::percent(*progress * 100))
                                          .hFull()
                                          .roundedFull()
                                          .bg(m_look.controls.trackOn)));
}

// The card of the rows, a hairline halfway between two (none below a heading row: it titles the
// rows after it); compact: flat.
at::Div SettingsView::card(at::Context<SettingsView> &cx)
{
    const float gap = m_look.compact ? kCompactRowGap : kRowGap;
    at::Div card = at::div().flexCol().leading(m_look.leading).when(!m_look.compact, [this](at::Div &&d) {
        return std::move(d)
                .p(kCardPadding)
                .bg(m_look.card)
                .border(1)
                .borderColor(m_look.border)
                .rounded(m_look.cardRadius);
    });
    const int count = int(m_look.rows.size());
    for (int row = 0; row < count; ++row) {
        std::move(card).child(withProgress(row, rowElement(row, cx)));
        if (row + 1 == count)
            break;
        const bool line = !std::holds_alternative<SettingHeading>(m_look.rows[std::size_t(row)].control);
        std::move(card).child(at::div().h(gap).flexCol().justifyCenter().when(
                line, [this](at::Div &&d) { return std::move(d).child(at::div().wFull().h(1).bg(m_look.divider)); }));
    }
    return card;
}

at::AnyElement SettingsView::render(at::Window &window, at::Context<SettingsView> &cx)
{
    m_parts.clear();
    m_viewWidth = window.viewportSize().width;
    noteFocus(window);
    keepTurning(cx);
    const at::EntityId id = m_id;
    SettingsView *self = this;
    return at::div()
            .relative()
            .wFull()
            .flexCol()
            .gap(8)
            .textSize(m_look.textSize)
            .textColor(m_look.text)
            .when(!m_look.uiFamily.empty(), [this](at::Div &&d) { return std::move(d).fontFamily(m_look.uiFamily); })
            .trackFocus(m_root)
            // (The focus ring is the keyboard's: a key shows it, a press of the mouse or a finger
            // hides it — a tap focuses the control it toggles, and it stayed ringed on a phone.)
            .captureKeyDown([self](const at::KeyDownEvent &, at::Window &, at::App &) { self->m_keysRing = true; })
            .onMouseDown(at::MouseButton::Left,
                         [self](const at::MouseDownEvent &, at::Window &, at::App &) { self->m_keysRing = false; })
            .onKeyDown([id](const at::KeyDownEvent &e, at::Window &w, at::App &a) {
                bool handled = false;
                a.updateEntity<SettingsView>(id, [&](SettingsView &v, at::Context<SettingsView> &c) {
                    handled = v.tabKey(e.keystroke, w, c) || v.fieldKey(e.keystroke, c);
                });
                if (handled)
                    w.stopPropagation();
            })
            .when(!m_look.heading.isEmpty(),
                  [this](at::Div &&d) {
                      return std::move(d).child(at::div()
                                                        .role(at::Role::Heading)
                                                        .ariaLevel(2)
                                                        .textSize(m_look.headingSize)
                                                        .fontSemibold()
                                                        .child(at::text(u16View(m_look.heading))));
                  })
            .when(!m_look.note.isEmpty(),
                  [this](at::Div &&d) {
                      return std::move(d).child(
                              at::div().textColor(m_look.muted).child(at::text(u16View(m_look.note))));
                  })
            .child(card(cx).mt(4))
            .child(at::canvas({})
                           .onPrepaint([self](at::Rect b, at::Window &, at::App &) { self->tellHeight(b.height()); })
                           .absolute()
                           .inset(0));
}

} // namespace brulion::views::atr
