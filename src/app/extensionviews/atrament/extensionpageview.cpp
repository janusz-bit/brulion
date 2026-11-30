#include "extensionpageview.h"

#include "extensionviewmodel.h"
#include "lookmap.h"
#include "pageicons.h"
#include "picturecache.h"
#include "workspaceextensions.h"

#include <QCoreApplication>
#include <QHash>

#include <algorithm>
#include <array>
#include <cmath>
#include <type_traits>

using namespace Qt::StringLiterals;
namespace at = brulion::atrament;
namespace vt = brulion::extensions::ui;
using brulion::editor::atr::u16View;

namespace brulion::extensionviews::atr {

namespace {

QString tr(const char *text)
{
    return QCoreApplication::translate("ShellExtensionView", text);
}

constexpr float kGap = 8;     // between a row's controls (Theme.space2)
constexpr float kRowPad = 12; // inside a row's own card (Theme.space3)

// The look's colours and sizes by name (AtramentView.viewLook: ShellExtensionView's Theme tokens).
const views::atr::ColorField<ExtensionPageLook> kColors[] = {
        {"fg", &ExtensionPageLook::fg},
        {"muted", &ExtensionPageLook::muted},
        {"faint", &ExtensionPageLook::faint},
        {"link", &ExtensionPageLook::link},
        {"accent", &ExtensionPageLook::accent},
        {"accentSolid", &ExtensionPageLook::accentSolid},
        {"accentBg", &ExtensionPageLook::accentBg},
        {"onAccent", &ExtensionPageLook::onAccent},
        {"background", &ExtensionPageLook::background},
        {"card", &ExtensionPageLook::card},
        {"cardBorder", &ExtensionPageLook::cardBorder},
        {"border", &ExtensionPageLook::border},
        {"focusRing", &ExtensionPageLook::focusRing},
        {"hover", &ExtensionPageLook::hover},
        {"pressed", &ExtensionPageLook::pressed},
        {"sunken", &ExtensionPageLook::sunken},
        {"segment", &ExtensionPageLook::segment},
        {"segmentBorder", &ExtensionPageLook::segmentBorder},
        {"segmentTrack", &ExtensionPageLook::segmentTrack},
        {"successText", &ExtensionPageLook::successText},
        {"successBg", &ExtensionPageLook::successBg},
        {"dangerText", &ExtensionPageLook::dangerText},
        {"dangerBg", &ExtensionPageLook::dangerBg},
        {"warningText", &ExtensionPageLook::warningText},
        {"warningBg", &ExtensionPageLook::warningBg},
        {"infoText", &ExtensionPageLook::infoText},
        {"infoBg", &ExtensionPageLook::infoBg},
        {"track", &ExtensionPageLook::track},
        {"buttonBorder", &ExtensionPageLook::buttonBorder},
        {"buttonBorderHover", &ExtensionPageLook::buttonBorderHover},
        {"switchOff", &ExtensionPageLook::switchOff},
        {"switchKnob", &ExtensionPageLook::switchKnob},
        {"skippedBg", &ExtensionPageLook::skippedBg},
};
const views::atr::SizeField<ExtensionPageLook> kSizes[] = {
        {"textSize", &ExtensionPageLook::textSize},
        {"smallSize", &ExtensionPageLook::smallSize},
        {"captionSize", &ExtensionPageLook::captionSize},
        {"titleSize", &ExtensionPageLook::titleSize},
        {"headingSize", &ExtensionPageLook::headingSize},
        {"lineHeight", &ExtensionPageLook::lineHeight},
        {"tightLineHeight", &ExtensionPageLook::tightLineHeight},
        {"radius", &ExtensionPageLook::radius},
        {"smallRadius", &ExtensionPageLook::smallRadius},
        {"cardRadius", &ExtensionPageLook::cardRadius},
        {"controlHeight", &ExtensionPageLook::controlHeight},
        {"iconSize", &ExtensionPageLook::iconSize},
        {"menuIconSize", &ExtensionPageLook::menuIconSize},
        {"smallButtonHeight", &ExtensionPageLook::smallButtonHeight},
        {"spacing", &ExtensionPageLook::spacing},
        {"cardPad", &ExtensionPageLook::cardPad},
        {"inset", &ExtensionPageLook::inset},
        {"maximumWidth", &ExtensionPageLook::maximumWidth},
};

// A button's ink and tint by its tone (ShellExtensionView's ViewButton): a primary one on the
// accent, a toned one in its tone's colours, else the card's surface.
struct ButtonInk {
    at::Color ink, tint, frame;
};
ButtonInk buttonInk(const ExtensionPageLook &l, const vt::ButtonLook &b)
{
    if (b.primary)
        return {l.onAccent, l.accentSolid, l.accentSolid};
    // Each tone's ink and tint, in the order of vt::Tone (None: the words' colour on the card).
    using C = at::Color ExtensionPageLook::*;
    static constexpr std::array<std::pair<C, C>, 6> kTones{
            {{&ExtensionPageLook::fg, &ExtensionPageLook::card},
             {&ExtensionPageLook::successText, &ExtensionPageLook::successBg},
             {&ExtensionPageLook::dangerText, &ExtensionPageLook::dangerBg},
             {&ExtensionPageLook::accent, &ExtensionPageLook::accentBg},
             {&ExtensionPageLook::warningText, &ExtensionPageLook::warningBg},
             {&ExtensionPageLook::infoText, &ExtensionPageLook::infoBg}}};
    const auto [ink, tint] = kTones[std::size_t(b.tone)];
    return {l.*ink, l.*tint, b.tone == vt::Tone::None ? l.border : (l.*ink).fadedBy(0.35f)};
}

// `top` laid over `below` (source over, both straight alpha): a hover's tint over a button's colour.
at::Color over(at::Color top, at::Color below)
{
    const float a = top.a + below.a * (1 - top.a);
    if (a <= 0)
        return at::transparent();
    const auto mixed = [&](float t, float b) { return (t * top.a + b * below.a * (1 - top.a)) / a; };
    return {mixed(top.r, below.r), mixed(top.g, below.g), mixed(top.b, below.b), a};
}

// A key's caption beside a button's label (ShellExtensionView.keyCaption): none on touch screens.
QString keyCaption(const QString &key, bool touch)
{
    if (touch || key.isEmpty())
        return {};
    static const QHash<QString, const char *> kCaptions{
            {u"space"_s, QT_TRANSLATE_NOOP("ShellExtensionView", "Space")},
            {u"enter"_s, QT_TRANSLATE_NOOP("ShellExtensionView", "Enter")},
            {u"escape"_s, QT_TRANSLATE_NOOP("ShellExtensionView", "Esc")},
            {u"backspace"_s, QT_TRANSLATE_NOOP("ShellExtensionView", "Backspace")},
            {u"ctrl+z"_s, QT_TRANSLATE_NOOP("ShellExtensionView", "Ctrl+Z")}};
    const char *caption = kCaptions.value(key);
    return caption ? tr(caption) : key.toUpper();
}

// A check's state as a screen reader is told it (ShellExtensionView.checkStateLabel) and as the
// task box draws it, in the order of vt::CheckState.
struct CheckLook {
    const char *words;
    const char16_t *box;
};
constexpr std::array<CheckLook, 3> kCheckLooks{{{QT_TRANSLATE_NOOP("ShellExtensionView", "not done"), u"todo"},
                                                {QT_TRANSLATE_NOOP("ShellExtensionView", "done"), u"done"},
                                                {QT_TRANSLATE_NOOP("ShellExtensionView", "skipped"), u"cancelled"}}};
QString checkStateWords(vt::CheckState state)
{
    return tr(kCheckLooks[std::size_t(state)].words);
}
QString boxStatus(vt::CheckState state)
{
    return QString::fromUtf16(kCheckLooks[std::size_t(state)].box);
}

} // namespace

// ---- Look and model -----------------------------------------------------------------------------

ExtensionPageLook ExtensionPageLook::fromMap(const QVariantMap &look)
{
    ExtensionPageLook l = views::atr::lookFrom(look, kColors, kSizes);
    l.touch = look.value(u"touch"_s).toBool();
    l.dark = look.value(u"dark"_s).toBool();
    l.reducedMotion = look.value(u"reducedMotion"_s).toBool();
    l.embedded = look.value(u"embedded"_s).toBool();
    l.today = look.value(u"today"_s).toString();
    l.weekStart = std::clamp(look.value(u"weekStart"_s, 1).toInt(), 1, 7);
    l.weekdays = look.value(u"weekdays"_s).toStringList();
    l.label = look.value(u"label"_s).toString();
    l.box = {views::atr::colorAt(look, u"boxOpen"_s, l.box.open),
             views::atr::colorAt(look, u"boxClosed"_s, l.box.closed),
             views::atr::colorAt(look, u"boxMark"_s, l.box.mark)};
    l.text.text = l.fg;
    l.text.muted = l.muted;
    l.text.link = l.link;
    l.text.background = l.background;
    const QString editor = look.value(u"editorFamily"_s).toString();
    if (!editor.isEmpty())
        l.text.bodyFamily = editor.toStdU16String();
    else if (!l.uiFamily.empty())
        l.text.bodyFamily = l.uiFamily;
    return l;
}

ExtensionPageView::Part ExtensionPageView::partNamed(const QString &name)
{
    const bool submit = name.startsWith(u"submit");
    if (!submit && !name.startsWith(u"control"))
        return kLine;
    bool ok = false;
    const int index = name.mid(submit ? 6 : 7).toInt(&ok);
    return !ok || index < 0 ? kLine : submit ? index + kSubmit : index;
}

ExtensionPageView::ExtensionPageView(at::Context<ExtensionPageView> &cx, shell::ExtensionViewModel *model)
    : m_model(model)
    , m_id(cx.entityId())
    , m_app(&cx.app())
    , m_rows(m_look.textSize * m_look.lineHeight + m_look.spacing)
{
    // The model's changes (a drawing, a change in place): the list follows its lines.
    m_rows.followFor(model, cx, [](ExtensionPageView &) { });
}

ExtensionPageView::~ExtensionPageView()
{
    if (m_picturesFollowed)
        editor::atr::PictureCache::shared()->unsubscribe(m_pictureSubscription);
}

void ExtensionPageView::setLook(ExtensionPageLook look, at::Context<ExtensionPageView> &cx)
{
    m_chartColors.reset(); // (the charts' palette from the new colours)
    m_charts.clear();
    m_rows.restyle(m_look, std::move(look), cx);
}

void ExtensionPageView::revealRow(int row, at::Context<ExtensionPageView> &cx)
{
    if (m_rows.reveal(row))
        cx.notify();
}

at::AnyElement ExtensionPageView::render(at::Window &window, at::Context<ExtensionPageView> &cx)
{
    m_parts.clear();
    m_viewWidth = window.viewportSize().width;
    m_scale = window.scaleFactor();
    keepFields(window, cx);
    followPictures(cx);
    keepTurning(cx);
    if (!m_focus)
        m_focus = cx.newFocusHandle();
    const QString label = m_look.label;
    const at::EntityId id = cx.entityId();
    at::Div lines = m_look.embedded ? allLines(cx)
                                    : views::atr::keyedList(this, id, m_focus, m_rows, u"extension", u16View(label));
    return std::move(lines)
            .onMouseUp(at::MouseButton::Left,
                       [id](const at::MouseUpEvent &, at::Window &, at::App &a) {
                           // A slider let go: its value to its action.
                           a.updateEntity<ExtensionPageView>(
                                   id, [](ExtensionPageView &v, at::Context<ExtensionPageView> &) {
                                       v.m_pointerHeld = false;
                                       v.commitSlide();
                                   });
                       })
            .onMouseDown(at::MouseButton::Left,
                         [id](const at::MouseDownEvent &, at::Window &, at::App &a) {
                             // A press: no ring until the keyboard moves the focus again (and a
                             // slider's value waits for the release).
                             a.updateEntity<ExtensionPageView>(
                                     id, [](ExtensionPageView &v, at::Context<ExtensionPageView> &c) {
                                         v.m_pointerHeld = true;
                                         if (std::exchange(v.m_keyboardFocus, false))
                                             c.notify();
                                     });
                         })
            .bg(m_look.background)
            .textSize(m_look.textSize)
            .textColor(m_look.fg)
            .leading(m_look.lineHeight)
            .when(!m_look.uiFamily.empty(), [this](at::Div &&d) { return std::move(d).fontFamily(m_look.uiFamily); });
}

// Embedded (a ```view block's, a side panel's section): every line at once in a column as tall as
// they are — no list of its own: the wheel and flicks are the page's —, its height told to the
// host. Its focus and keys as keyedList's.
at::Div ExtensionPageView::allLines(at::Context<ExtensionPageView> &cx)
{
    const at::EntityId id = cx.entityId();
    at::Div column = at::div()
                             .id(u"extension")
                             .wFull()
                             .relative()
                             .flexCol()
                             .trackFocus(m_focus)
                             .onKeyDown([id](const at::KeyDownEvent &e, at::Window &w, at::App &a) {
                                 a.updateEntity<ExtensionPageView>(id, [&](ExtensionPageView &v, at::Context<ExtensionPageView> &c) {
                                     if (v.keyDown(e, w, c))
                                         w.stopPropagation();
                                 });
                             })
                             .role(at::Role::List)
                             .ariaLabel(u16View(m_look.label));
    const int count = m_model ? m_model->rowCount() : 0;
    for (int row = 0; row < count; ++row)
        std::move(column).child(renderRow(std::size_t(row)));
    ExtensionPageView *self = this;
    return std::move(column).child(at::canvas({})
                                           .onPrepaint([self](at::Rect b, at::Window &, at::App &) { self->tellHeight(b.height()); })
                                           .absolute()
                                           .inset(0));
}

void ExtensionPageView::tellHeight(float height)
{
    if (std::abs(height - m_toldHeight) < 0.5f)
        return;
    m_toldHeight = height;
    if (onContentHeight)
        onContentHeight(height);
}

bool ExtensionPageView::keyDown(const at::KeyDownEvent &e, at::Window &window, at::Context<ExtensionPageView> &cx)
{
    if (tabKey(e.keystroke, window, cx))
        return true;
    if (typingInField(window))
        return false; // (what is typed into a field is its own, never a button's key)
    const QString name = shortcutName(e.keystroke);
    return m_model && !name.isEmpty() && m_model->activateKey(name);
}

// A key as a button names its shortcut (ShellExtensionView.keyName): Space, Enter, Escape,
// Backspace, a digit, a letter, Ctrl+Z; "" for any other and for keys with Alt or the platform's.
QString ExtensionPageView::shortcutName(const at::Keystroke &k)
{
    if (k.modifiers.alt || k.modifiers.platform)
        return {};
    const QString key = QString::fromStdU16String(k.key);
    if (k.modifiers.control)
        return key == u"z" ? u"ctrl+z"_s : QString();
    // (← → Page Up Page Down: a pager's.)
    static const QStringList kNamed{u"space"_s, u"enter"_s, u"escape"_s, u"backspace"_s,
                                    u"left"_s,  u"right"_s, u"pageup"_s, u"pagedown"_s};
    return kNamed.contains(key) || (key.size() == 1 && key.at(0).isLetterOrNumber()) ? key : QString();
}

// A tappable thing of the view (a link, a button, a "⋯", a check): Tab reaches it, Space and Enter
// press it once it has the focus, a ring shows it (outside it: its layout stays).
at::Div ExtensionPageView::focusable(at::Div element, int row, int control)
{
    // (The ring only after the keyboard moved the focus — a click focuses as well, and shows none.)
    return std::move(element)
            .trackFocus(focusOf(row, std::max(control, 0)))
            .when(m_keyboardFocus, [c = m_look.focusRing](at::Div &&d) {
                return std::move(d).focused([c](at::Style &s) { s.addShadow(at::BoxShadow{c, {}, 0, 2}); });
            });
}

// The focus of a thing drawn already (none: not drawn yet).
const at::FocusHandle *ExtensionPageView::drawnFocus(std::pair<int, int> at) const
{
    if (const auto field = m_fields.find(at); field != m_fields.end())
        return &field->second.input.read(*m_app).focusHandle();
    const auto handle = m_focusables.find(at);
    return handle != m_focusables.end() ? &handle->second : nullptr;
}

bool ExtensionPageView::typingInField(const at::Window &window) const
{
    return std::any_of(m_fields.cbegin(), m_fields.cend(),
                       [&](const auto &f) { return f.second.input.read(*m_app).focusHandle().isFocused(window); });
}

const at::FocusHandle &ExtensionPageView::focusOf(int row, int control)
{
    // (A text field and a stepper's number have their TextInput's.)
    if (const auto field = m_fields.find({row, control}); field != m_fields.end())
        return field->second.input.read(*m_app).focusHandle();
    at::FocusHandle &handle = m_focusables[{row, control}];
    if (!handle)
        handle = m_app->newFocusHandle();
    return handle;
}

// What Tab reaches: a link, a button (one without an action too), an open, a run, a "⋯", a check,
// each field.
template<class T, class... Kinds>
constexpr bool kOneOf = (std::is_same_v<T, Kinds> || ...);

template<class Variant>
bool reachable(const Variant &v)
{
    return std::visit(
            [](const auto &k) {
                return kOneOf<std::decay_t<decltype(k)>, vt::Link, vt::Button, vt::Open, vt::Run, vt::MenuButton,
                              vt::Check, vt::Input, vt::Stepper, vt::Select, vt::Slider, vt::DateField, vt::Toggle>;
            },
            v);
}

// A page's part Tab stops at: a header's button, the tabs, a running timer's button, the pictures'
// button while some wait.
bool ExtensionPageView::partReachable(int row, const vt::LineContent &content) const
{
    if (const auto *h = std::get_if<vt::Header>(&content))
        return h->button.has_value();
    if (std::holds_alternative<vt::Tabs>(content))
        return true;
    if (std::holds_alternative<vt::Timer>(content))
        return m_model->timerRemaining() > 0;
    if (std::holds_alternative<vt::Pictures>(content))
        return !m_model->picturesWaitingAt(row).isEmpty();
    return false;
}

namespace {

using Stops = std::vector<std::pair<int, int>>;

// A pager's ways Tab reaches, by their control: the previous 0, the next 1, the present 2.
void pagerStops(int row, const vt::Pager &pager, Stops &out)
{
    const std::array ways{&pager.previous, &pager.next, &pager.reset};
    for (std::size_t control = 0; control < ways.size(); ++control)
        if (ways[control]->has_value())
            out.emplace_back(row, int(control));
}

// A row's tappable controls (a select with nothing to choose is none), a text field's button after
// its field.
void rowStops(int row, const vt::Row &r, Stops &out)
{
    for (qsizetype i = 0; i < r.controls.size(); ++i) {
        const auto *select = std::get_if<vt::Select>(&r.controls[i]);
        if (reachable(r.controls[i]) && !(select && select->options.isEmpty()))
            out.emplace_back(row, int(i));
        if (std::holds_alternative<vt::Input>(r.controls[i]))
            out.emplace_back(row, int(i) + ExtensionPageView::kSubmit);
    }
}

} // namespace

// What Tab goes through, in the order of the lines: a line's own link or button (its control 0),
// each tappable control of a row, a page's part.
std::vector<std::pair<int, int>> ExtensionPageView::focusOrder() const
{
    Stops out;
    const int count = m_model ? m_model->rowCount() : 0;
    for (int row = 0; row < count; ++row) {
        const vt::LineContent &content = m_model->typedLine(row)->content;
        if (const auto *pager = std::get_if<vt::Pager>(&content))
            pagerStops(row, *pager, out);
        else if (const auto *r = std::get_if<vt::Row>(&content))
            rowStops(row, *r, out);
        else if (reachable(content) || partReachable(row, content))
            out.emplace_back(row, 0);
    }
    return out;
}

// The place in `order` of the thing that has the focus (−1: none of them).
std::ptrdiff_t ExtensionPageView::focusedIn(const std::vector<std::pair<int, int>> &order,
                                            const at::Window &window) const
{
    for (std::size_t i = 0; i < order.size(); ++i) {
        const at::FocusHandle *handle = drawnFocus(order[i]);
        if (handle && handle->isFocused(window))
            return std::ptrdiff_t(i);
    }
    return -1;
}

bool ExtensionPageView::tabKey(const at::Keystroke &k, at::Window &window, at::Context<ExtensionPageView> &cx)
{
    const std::u16string name = k.toString();
    const int by = name == u"tab" ? 1 : name == u"shift-tab" ? -1 : 0;
    if (by == 0)
        return false;
    const std::vector<std::pair<int, int>> order = focusOrder();
    if (order.empty())
        return false;
    // From the focused one (none: before the first, or after the last going back).
    std::ptrdiff_t index = focusedIn(order, window);
    if (index < 0)
        index = by > 0 ? -1 : std::ptrdiff_t(order.size());
    index += by;
    if (index < 0 || index >= std::ptrdiff_t(order.size()))
        return false; // (the focus leaves the view)
    const auto [row, control] = order[std::size_t(index)];
    focusOf(row, control).focus(window);
    m_keyboardFocus = true;
    revealRow(row, cx);
    cx.notify();
    return true;
}

void ExtensionPageView::tap(int row, int control, double value) const
{
    if (!m_model)
        return;
    if (control < 0)
        m_model->activate(row);
    else
        m_model->activateControl(row, control, value);
}

void ExtensionPageView::askMenu(int row, int control, const QString &date, at::Point at) const
{
    if (onAction && m_model && !m_model->menuLabels(row, control, date).isEmpty())
        onAction(u"menu"_s, views::atr::withPointer({{u"row"_s, row}, {u"control"_s, control}, {u"date"_s, date}}, at));
}

at::Color ExtensionPageView::toneColor(vt::Tone tone, bool muted) const
{
    switch (tone) {
    case vt::Tone::Success: return m_look.successText;
    case vt::Tone::Danger: return m_look.dangerText;
    case vt::Tone::Accent: return m_look.accent;
    case vt::Tone::Warning: return m_look.warningText;
    case vt::Tone::Info: return m_look.infoText;
    case vt::Tone::None: break;
    }
    return muted ? m_look.muted : m_look.fg;
}

// ---- Lines --------------------------------------------------------------------------------------

at::AnyElement ExtensionPageView::renderRow(std::size_t index)
{
    const int row = int(index);
    const vt::Line *line = m_model ? m_model->typedLine(row) : nullptr;
    if (!line)
        return at::div();
    at::AnyElement inner = content(row, line->content, line->card != vt::CardPart::None);
    return framed(row, line->card, std::move(inner));
}

// A line across the list: centred within the look's widest, inset on both sides; the gap above it
// (none above the first), the room after the last. In a card it draws its part of the card — the
// top with its corners, the sides, the bottom —, the gap above a part that is not the card's first
// inside the card.
at::AnyElement ExtensionPageView::framed(int row, vt::CardPart card, at::AnyElement inner)
{
    const bool last = m_model && row == m_model->rowCount() - 1;
    const float gap = row == 0 ? 0 : m_look.spacing;
    const bool top = card == vt::CardPart::First || card == vt::CardPart::Only;
    const bool bottom = card == vt::CardPart::Last || card == vt::CardPart::Only;
    at::Div body = at::div().relative().wFull().flexCol().child(std::move(inner)).child(tracker(row, kLine));
    if (card != vt::CardPart::None)
        body = cardPart(std::move(body), top, bottom, gap);
    return at::div()
            .wFull()
            .flexRow()
            .justifyCenter()
            .px(m_look.inset)
            .pt(card == vt::CardPart::None || top ? gap : 0)
            .pb(last && !m_look.embedded ? 2 * m_look.spacing : 0)
            .child(at::div().wFull().maxW(m_look.maximumWidth).flexCol().child(std::move(body)));
}

// A line's part of its card: the card's surface and its sides, the top with its corners and the
// card's padding on the first part, the bottom on the last; the gap above a later part inside the
// card. (Its frame inside its padding, as QML draws it: 1 px less of padding where it has one.)
at::Div ExtensionPageView::cardPart(at::Div body, bool top, bool bottom, float gap) const
{
    const float pad = m_look.cardPad;
    return at::div()
            .wFull()
            .flexCol()
            .px(pad - 1)
            .pt(top ? pad - 1 : gap)
            .pb(bottom ? pad - 1 : 0)
            .bg(m_look.card)
            .borderColor(m_look.cardBorder)
            .borderL(1)
            .borderR(1)
            .when(top, [this](at::Div &&d) { return std::move(d).borderT(1).roundedT(m_look.cardRadius); })
            .when(bottom, [this](at::Div &&d) { return std::move(d).borderB(1).roundedB(m_look.cardRadius); })
            .child(std::move(body));
}

at::AnyElement ExtensionPageView::content(int row, const vt::LineContent &line, bool inCard)
{
    return std::visit([&](const auto &kind) { return lineOf(row, inCard, kind); }, line);
}

// Each kind of line drawn (a line's link or button keeps its own width at the line's start, a run's
// is centred, a "⋯" at the line's end).
at::AnyElement ExtensionPageView::lineOf(int, bool inCard, const vt::Heading &h)
{
    return heading(h, inCard);
}
at::AnyElement ExtensionPageView::lineOf(int, bool, const vt::Text &t)
{
    return textLine(t);
}
at::AnyElement ExtensionPageView::lineOf(int, bool, const vt::Empty &e)
{
    return empty(e);
}
at::AnyElement ExtensionPageView::lineOf(int row, bool, const vt::Markdown &m)
{
    return markdown(row, m);
}
at::AnyElement ExtensionPageView::lineOf(int, bool, const vt::Stats &s)
{
    return stats(s);
}
at::AnyElement ExtensionPageView::lineOf(int, bool, const vt::Divider &)
{
    return divider();
}
at::AnyElement ExtensionPageView::lineOf(int row, bool, const vt::Link &l)
{
    return at::div().flexRow().child(linkText(row, -1, l.label.isEmpty() ? l.target.page : l.label));
}
at::AnyElement ExtensionPageView::lineOf(int row, bool, const vt::Button &b)
{
    return at::div().flexRow().child(button(row, -1, b.label, b.look));
}
at::AnyElement ExtensionPageView::lineOf(int row, bool, const vt::Open &o)
{
    return at::div().flexRow().child(o.styled ? button(row, -1, o.label, o.look) : linkText(row, -1, o.label));
}
at::AnyElement ExtensionPageView::lineOf(int row, bool, const vt::Run &r)
{
    return at::div().flexRow().justifyCenter().child(
            smallButton(row, -1, r.label, r.icon, SmallAction::Tap, {}, ButtonStyle::Primary, m_look.controlHeight));
}
at::AnyElement ExtensionPageView::lineOf(int row, bool, const vt::MenuButton &m)
{
    return at::div().flexRow().justifyEnd().child(menuButton(row, -1, m.label));
}
at::AnyElement ExtensionPageView::lineOf(int row, bool inCard, const vt::Row &r)
{
    return this->row(row, r, inCard);
}

at::AnyElement ExtensionPageView::heading(const vt::Heading &h, bool inCard) const
{
    // (BText "title": a semibold larger line; above it the room a heading has outside a card.)
    return at::div()
            .pt(inCard ? 0 : 12)
            .role(at::Role::Heading)
            .ariaLevel(2)
            .textSize(m_look.titleSize)
            .leading(m_look.tightLineHeight)
            .fontSemibold()
            .child(at::text(u16View(h.text)));
}

at::AnyElement ExtensionPageView::textLine(const vt::Text &t) const
{
    const at::Color colour = toneColor(t.tone, t.muted);
    // An icon before the words, on their first line: the text's colour with a tone, else muted.
    return at::div()
            .flexRow()
            .itemsStart()
            .gap(4)
            .textColor(colour)
            .when(!t.icon.isEmpty(),
                  [&](at::Div &&d) {
                      const float line = m_look.textSize * m_look.lineHeight;
                      return std::move(d).child(
                              at::div().flexShrink0().h(line).flexCol().justifyCenter().child(editor::atr::iconElement(
                                      t.icon, m_look.iconSize, t.tone == vt::Tone::None ? m_look.muted : colour)));
                  })
            .child(at::div().flex1().minW0().child(at::text(u16View(t.text))));
}

at::AnyElement ExtensionPageView::empty(const vt::Empty &e) const
{
    // BEmptyState: its icon (the gym's dumbbell without one) in a 64-px round badge, the title, the
    // sentence, centred, 12 px apart (and 4 more under the badge).
    return at::div().wFull().flexCol().itemsCenter().pt(16).pb(16).child(
            at::div()
                    .wFull()
                    .maxW(440)
                    .flexCol()
                    .itemsCenter()
                    .gap(12)
                    .textCenter()
                    .child(at::div()
                                   .size(64)
                                   .mb(4)
                                   .roundedFull()
                                   .bg(m_look.sunken)
                                   .border(1)
                                   .borderColor(m_look.cardBorder)
                                   .flexCol()
                                   .itemsCenter()
                                   .justifyCenter()
                                   .ariaHidden()
                                   .child(editor::atr::iconElement(e.icon.isEmpty() ? u"dumbbell"_s : e.icon, 28,
                                                                   m_look.faint)))
                    .child(at::div()
                                   .role(at::Role::Heading)
                                   .ariaLevel(2)
                                   .textSize(m_look.titleSize)
                                   .fontSemibold()
                                   .child(at::text(u16View(e.title))))
                    .when(!e.text.isEmpty(), [&](at::Div &&d) {
                        return std::move(d).child(at::div().textColor(m_look.muted).child(at::text(u16View(e.text))));
                    }));
}

// One block of a Markdown line, indented by its depth with its room after it: a rule, code or a
// table as it is in the code font, words as the renderer's rich text (a link asks the host, "link").
at::AnyElement ExtensionPageView::markdownBlock(const shell::ExtensionViewModel::MarkdownBlock &b)
{
    using Kind = shell::ExtensionViewModel::MarkdownBlock::Kind;
    at::Div block = at::div().wFull().ml(float(b.indent)).mb(float(b.below));
    if (b.kind == Kind::Rule)
        return std::move(block).h(12).flexCol().justifyCenter().ariaHidden().child(
                at::div().wFull().h(1).bg(m_look.cardBorder));
    if (b.kind == Kind::Preformatted)
        return std::move(block)
                .fontFamily(m_look.text.codeFamily)
                .textSize(m_look.smallSize)
                .child(at::text(u16View(b.html)));
    const ExtensionPageView *self = this;
    const markdown::RenderedText &rt = renderedText(b.html);
    at::Text words = at::text(u16View(rt.text)).spans(editor::atr::renderedSpans(rt, m_look.text));
    for (const editor::atr::RenderedLink &l : editor::atr::renderedLinks(rt)) {
        if (l.href.startsWith(u"task:"))
            continue; // (a task's box in the text: no link of the view)
        std::move(words).link(l.range, [self, url = l.href](const at::ClickEvent &, at::Window &, at::App &) {
            if (self->onAction)
                self->onAction(u"link"_s, {{u"url"_s, url}});
        });
    }
    return std::move(block).child(std::move(words));
}

// Markdown as a note shows it: the model's blocks — words as the renderer's rich text (links that
// open their pages: asked of the host, "link"), code and tables as they are in the code font,
// rules —, each indented by its depth with its room after it; larger or smaller, centred, muted.
// Rich text as runs, kept while the view shows it (a view's Markdown is drawn every frame).
const markdown::RenderedText &ExtensionPageView::renderedText(const QString &html)
{
    auto it = m_rendered.find(html);
    if (it == m_rendered.end()) {
        if (m_rendered.size() >= 256)
            m_rendered.clear();
        it = m_rendered.emplace(html, markdown::renderedTextFromHtml(html)).first;
    }
    return it->second;
}

at::AnyElement ExtensionPageView::markdown(int row, const vt::Markdown &m)
{
    const QList<shell::ExtensionViewModel::MarkdownBlock> *blocks = m_model ? m_model->markdownAt(row) : nullptr;
    const float size = m.size == vt::TextSize::Large   ? m_look.headingSize
                       : m.size == vt::TextSize::Small ? m_look.smallSize
                                                       : m_look.textSize;
    at::Div column = at::div()
                             .wFull()
                             .flexCol()
                             .fontFamily(m_look.text.bodyFamily)
                             .leading(m_look.tightLineHeight)
                             .textSize(size)
                             .textColor(m.muted ? m_look.muted : m_look.fg)
                             .when(m.center, [](at::Div &&d) { return std::move(d).textCenter(); });
    if (!blocks)
        return column;
    for (const shell::ExtensionViewModel::MarkdownBlock &b : *blocks)
        std::move(column).child(markdownBlock(b));
    return column;
}

at::AnyElement ExtensionPageView::stats(const vt::Stats &s) const
{
    // Tiles of one width, four to a line (two on a phone), the last line's as wide as the others:
    // each its value large and its label under it.
    const int perLine = m_look.touch ? 2 : 4;
    at::Div lines = at::div().wFull().flexCol().gap(8);
    for (qsizetype first = 0; first < s.items.size(); first += perLine) {
        at::Div line = at::div().wFull().flexRow().gap(8);
        for (int k = 0; k < perLine; ++k) {
            const qsizetype i = first + k;
            std::move(line).child(i < s.items.size() ? statTile(s.items[i]) : at::div().flex1().minW0());
        }
        std::move(lines).child(std::move(line));
    }
    return lines;
}

at::AnyElement ExtensionPageView::statTile(const vt::Stat &stat) const
{
    return at::div()
            .flex1()
            .minW0()
            .px(12 - 1) // (the frame inside the padding)
            .py(8 - 1)
            .rounded(m_look.cardRadius)
            .bg(m_look.sunken)
            .border(1)
            .borderColor(m_look.cardBorder)
            .flexCol()
            .role(at::Role::Text)
            .ariaLabel(u16View(stat.label + u": "_s + stat.value))
            .child(at::div()
                           .ariaHidden()
                           .textSize(m_look.headingSize)
                           .leading(m_look.tightLineHeight)
                           .fontSemibold()
                           .textColor(toneColor(stat.tone, false))
                           .whitespaceNowrap()
                           .lineClamp(1)
                           .child(at::text(u16View(stat.value))))
            .child(at::div()
                           .ariaHidden()
                           .textSize(m_look.smallSize)
                           .textColor(m_look.muted)
                           .whitespaceNowrap()
                           .lineClamp(1)
                           .child(at::text(u16View(stat.label))));
}

at::AnyElement ExtensionPageView::divider() const
{
    return at::div().wFull().h(12).flexCol().justifyCenter().ariaHidden().child(
            at::div().wFull().h(1).bg(m_look.cardBorder));
}

at::AnyElement ExtensionPageView::linkText(int row, int control, const QString &label)
{
    const ExtensionPageView *self = this;
    return focusable(at::div(), row, control)
            .flexRow()
            .itemsCenter()
            .minW0()
            .when(m_look.touch, [this](at::Div &&d) { return std::move(d).minH(m_look.controlHeight); })
            .rounded(4)
            .whitespaceNowrap()
            .lineClamp(1)
            .role(at::Role::Link)
            .ariaLabel(u16View(label))
            .textColor(m_look.link)
            .fontSemibold()
            .cursorPointer()
            .onClick([self, row, control](const at::ClickEvent &, at::Window &w, at::App &) {
                self->tap(row, control);
                w.stopPropagation();
            })
            .child(at::text(u16View(label)))
            .child(tracker(row, std::max(control, 0))); // (a line's own button: its control 0)
}

// A button's first line: its icon, its words (one line), its key's caption (fainter).
at::Div ExtensionPageView::buttonWords(const QString &label, const vt::ButtonLook &look, at::Color ink,
                                       const QString &caption) const
{
    return at::div()
            .flexRow()
            .itemsCenter()
            .justifyCenter()
            .gap(8)
            .when(!look.icon.isEmpty(),
                  [&](at::Div &&d) {
                      return std::move(d).child(editor::atr::iconElement(look.icon, m_look.iconSize, ink));
                  })
            .child(at::div().minW0().lineClamp(1).fontSemibold().child(at::text(u16View(label))))
            .when(!caption.isEmpty(), [&](at::Div &&d) {
                return std::move(d).child(at::div()
                                                  .textSize(m_look.smallSize)
                                                  .textColor(look.primary ? ink.fadedBy(0.75f) : m_look.faint)
                                                  .child(at::text(u16View(caption))));
            });
}

at::AnyElement ExtensionPageView::button(int row, int control, const QString &label, const vt::ButtonLook &look,
                                         ButtonWidth width)
{
    const ExtensionPageView *self = this;
    const ButtonInk ink = buttonInk(m_look, look);
    const QString caption = keyCaption(look.key, m_look.touch);
    const QString name = look.hint.isEmpty() ? label : label + u", "_s + look.hint;
    const float least = m_look.controlHeight;
    at::Div words = buttonWords(label, look, ink.ink, caption);
    return focusable(at::div(), row, control)
            .relative()
            .flexCol()
            .itemsCenter()
            .justifyCenter()
            .minW(std::max(least, width.least))
            .minH(least)
            .when(width.fill, [](at::Div &&d) { return std::move(d).flex1(); })
            .px(look.primary ? 12 : 12 - 1) // (a frame inside the padding)
            .py(look.primary ? 8 : 8 - 1)
            .rounded(m_look.radius)
            .bg(ink.tint)
            .when(!look.primary, [&ink](at::Div &&d) { return std::move(d).border(1).borderColor(ink.frame); })
            .hover([c = over(m_look.hover, ink.tint)](at::Style &s) { s.background = at::Background::solid(c); })
            .active([c = over(m_look.pressed, ink.tint)](at::Style &s) { s.background = at::Background::solid(c); })
            .textColor(ink.ink)
            .cursorPointer()
            .role(at::Role::Button)
            .ariaLabel(u16View(name))
            .when(!caption.isEmpty(),
                  [&caption](at::Div &&d) {
                      return std::move(d).ariaDescription(u16View(tr("Shortcut: %1").arg(caption)));
                  })
            .onClick([self, row, control](const at::ClickEvent &, at::Window &w, at::App &) {
                self->tap(row, control);
                w.stopPropagation();
            })
            .child(std::move(words))
            .when(!look.hint.isEmpty(),
                  [&](at::Div &&d) {
                      // (Its second line in its ink, a little fainter.)
                      return std::move(d).child(at::div()
                                                        .textSize(m_look.smallSize)
                                                        .textColor(ink.ink.fadedBy(look.primary ? 0.85f : 0.8f))
                                                        .child(at::text(u16View(look.hint))));
                  })
            .child(tracker(row, std::max(control, 0))); // (a line's own button: its control 0)
}

// A row's button without a look of its own (no key, tone, hint or primary): BButton's small
// framed one — its icon, its words; hover and press.
// BButton's surface: its padding (a frame inside it), its corners, its colour with hover and press,
// a framed one's frame darkening on hover (`bare`: none — a primary or a ghost button).
at::Div ExtensionPageView::buttonPaint(at::Div d, bool bare, bool normal, at::Color surface, bool enabled) const
{
    // (One hover: the surface, and a framed one's frame; none while it does nothing.)
    const std::optional<at::Color> frameHover = bare ? std::nullopt : std::optional(m_look.buttonBorderHover);
    at::Div painted = std::move(d) // (a new Div: a Div moved onto itself loses what it holds)
                              .px((normal ? 14 : 10) - (bare ? 0 : 1))
                              .rounded(m_look.radius)
                              .bg(surface)
                              .when(enabled, [&](at::Div &&x) {
                                  return std::move(x)
                                          .cursorPointer()
                                          .hover([c = over(m_look.hover, surface), frameHover](at::Style &s) {
                                              s.background = at::Background::solid(c);
                                              if (frameHover)
                                                  s.borderColor = *frameHover;
                                          })
                                          .active([c = over(m_look.pressed, surface)](at::Style &s) {
                                              s.background = at::Background::solid(c);
                                          });
                              });
    return bare ? std::move(painted) : std::move(painted).border(1).borderColor(m_look.buttonBorder);
}

at::AnyElement ExtensionPageView::smallButton(int row, int control, const QString &label, const QString &icon,
                                              SmallAction action, const QString &name, ButtonStyle style, float height)
{
    return touchTarget(paintedButton(row, control, label, icon, action, name, style, height), height, row, control,
                       action);
}

at::AnyElement ExtensionPageView::paintedButton(int row, int control, const QString &label, const QString &icon,
                                                SmallAction action, const QString &name, ButtonStyle style,
                                                float height)
{
    const ExtensionPageView *self = this;
    const bool enabled = action != SmallAction::None;
    const auto [surface, ink] = buttonColors(style);
    const bool framed = style == ButtonStyle::Secondary;
    const bool normal = height > m_look.smallButtonHeight;
    const float h = height > 0 ? height : m_look.smallButtonHeight;
    // (An icon alone: a square, BButton's iconOnly; the icon BButton's size — larger on a normal one.)
    const bool iconOnly = label.isEmpty() && !icon.isEmpty();
    // (A button that does nothing — a select with nothing to choose — is dimmed, takes no focus.)
    return buttonPaint(enabled ? focusable(at::div(), row, control) : at::div(), !framed, normal, surface, enabled)
            .disabled(!enabled)
            .opacity(enabled ? 1.0f : 0.5f)
            .flexRow()
            .itemsCenter()
            .justifyCenter()
            .gap(normal ? 7 : 5)
            .h(h)
            .when(iconOnly, [h](at::Div &&d) { return std::move(d).px(0).w(h); })
            .minW0()
            .textColor(ink)
            .textSize(normal ? m_look.textSize : m_look.smallSize)
            .fontMedium()
            .role(at::Role::Button)
            .ariaLabel(u16View(name.isEmpty() ? label : name))
            .onClick([self, row, control, action](const at::ClickEvent &click, at::Window &w, at::App &) {
                self->smallTap(row, control, action, click);
                w.stopPropagation();
            })
            .children(buttonFace(label, icon, normal, ink))
            .child(tracker(row, std::max(control, 0)));
}

// A button's surface and ink by its style: the accent's (a run's), none (a timer's Skip), the card's.
std::pair<at::Color, at::Color> ExtensionPageView::buttonColors(ButtonStyle style) const
{
    switch (style) {
    case ButtonStyle::Primary: return {m_look.accentSolid, m_look.onAccent};
    case ButtonStyle::Ghost: return {at::transparent(), m_look.fg};
    case ButtonStyle::Secondary: break;
    }
    return {m_look.card, m_look.fg};
}

// A button's icon (BButton's size: larger on a normal one) and its words, either may be none.
std::vector<at::AnyElement> ExtensionPageView::buttonFace(const QString &label, const QString &icon, bool normal,
                                                          at::Color ink) const
{
    std::vector<at::AnyElement> face;
    if (!icon.isEmpty())
        face.emplace_back(editor::atr::iconElement(icon, normal ? m_look.menuIconSize : m_look.iconSize, ink));
    if (!label.isEmpty())
        face.emplace_back(at::div().minW0().lineClamp(1).child(at::text(u16View(label))));
    return face;
}

// On touch screens a small button stands in a finger's target, as tall as a control (BButton's hit
// area around its frame): a tap beside its frame within it is the button's too.
at::AnyElement ExtensionPageView::touchTarget(at::AnyElement button, float height, int row, int control,
                                              SmallAction action) const
{
    const float room = m_look.controlHeight - (height > 0 ? height : m_look.smallButtonHeight);
    if (!m_look.touch || room <= 0 || action == SmallAction::None)
        return button;
    const ExtensionPageView *self = this;
    return at::div()
            .flexCol()
            .justifyCenter()
            .h(m_look.controlHeight)
            .onClick([self, row, control, action](const at::ClickEvent &click, at::Window &w, at::App &) {
                self->smallTap(row, control, action, click);
                w.stopPropagation();
            })
            .child(std::move(button));
}

// A small button's tap: its action, its menu (a select's options) or the host's calendar (a date).
void ExtensionPageView::smallTap(int row, int control, SmallAction action, const at::ClickEvent &click) const
{
    if (!m_model)
        return;
    switch (action) {
    case SmallAction::Tap: tap(row, control); break;
    case SmallAction::Menu: askMenu(row, control, QString(), menuPoint(click, row, control)); break;
    case SmallAction::Date: askDate(row, control); break;
    case SmallAction::StopTimer: m_model->stopTimer(); break;
    case SmallAction::Pictures: m_model->showPictures(row); break;
    case SmallAction::Turn: m_model->turnPage(row, kPagerSteps[std::size_t(std::clamp(control, 0, 2))]); break;
    case SmallAction::Submit:
        m_app->updateEntity<ExtensionPageView>(m_id,
                                               [row, control](ExtensionPageView &v, at::Context<ExtensionPageView> &) {
                                                   v.submitField(row, control - kSubmit);
                                               });
        break;
    case SmallAction::None: break;
    }
}

// A date's calendar asked of the host, on its day ("" none).
void ExtensionPageView::askDate(int row, int control) const
{
    const vt::Control *c = controlAt(row, control);
    const auto *date = c ? std::get_if<vt::DateField>(c) : nullptr;
    if (onAction)
        onAction(u"date"_s, {{u"row"_s, row}, {u"control"_s, control}, {u"date"_s, date ? date->value : QString()}});
}

// Where a menu opens: at the pointer, or — opened with the keyboard or by a screen reader — under
// the thing that opens it, at its left (ShellExtensionView's: the button's bottom-left).
at::Point ExtensionPageView::menuPoint(const at::ClickEvent &click, int row, int control) const
{
    if (!click.isKeyboard && !click.fromAccessibility)
        return click.down.position;
    const std::optional<at::Rect> r = m_parts.bounds(row, control);
    return r ? at::Point{r->left(), r->bottom()} : click.down.position;
}

// BIconButton (ghost): an icon on a square as tall as a control, muted, the hover's and the press's
// surface under it; named by `name` for a screen reader.
at::Div ExtensionPageView::iconButton(int row, int control, const QString &icon, const QString &name)
{
    const float side = m_look.controlHeight;
    return focusable(at::div(), row, control)
            .relative()
            .size(side)
            .flexCol()
            .itemsCenter()
            .justifyCenter()
            .rounded(m_look.radius)
            .hover([c = m_look.hover](at::Style &s) { s.background = at::Background::solid(c); })
            .active([c = m_look.pressed](at::Style &s) { s.background = at::Background::solid(c); })
            .cursorPointer()
            .role(at::Role::Button)
            .ariaLabel(u16View(name))
            .child(editor::atr::iconElement(icon, m_look.menuIconSize, m_look.muted))
            .child(tracker(row, std::max(control, 0))); // (a line's own button: its control 0)
}

at::AnyElement ExtensionPageView::menuButton(int row, int control, const QString &label)
{
    const ExtensionPageView *self = this;
    return iconButton(row, control, u"ellipsis"_s, label.isEmpty() ? tr("More") : label)
            .onClick([self, row, control](const at::ClickEvent &click, at::Window &w, at::App &) {
                self->askMenu(row, control, QString(), self->menuPoint(click, row, std::max(control, 0)));
                w.stopPropagation();
            });
}

// A row: its controls side by side, wrapping, on a sunken card of its own unless it is in a card
// or bare (a lone field).
at::AnyElement ExtensionPageView::row(int row, const vt::Row &r, bool inCard)
{
    const bool own = !r.bare && !inCard;
    // (Its room: the line's, less a card's padding and its own.)
    const float room = lineWidth(inCard) - (own ? 2 * kRowPad + 2 : 0);
    at::Div flow = at::div().wFull().flexRow().flexWrap().itemsCenter().gap(kGap);
    for (qsizetype i = 0; i < r.controls.size(); ++i)
        std::move(flow).child(control(row, int(i), r.controls[i], {r.bare, r.controls.size() == 1, room}));
    if (!own)
        return flow;
    return at::div()
            .wFull()
            .p(kRowPad - 1) // (the frame inside the padding)
            .rounded(m_look.cardRadius)
            .bg(m_look.sunken)
            .border(1)
            .borderColor(m_look.cardBorder)
            .child(std::move(flow));
}

// The width of a line's content: the window's less the insets, at most the look's widest, less a
// card's padding around it.
float ExtensionPageView::lineWidth(bool inCard) const
{
    const float line = std::min(m_viewWidth - 2 * m_look.inset, m_look.maximumWidth);
    return std::max(0.0f, line - (inCard ? 2 * m_look.cardPad + 2 : 0));
}

// A row's button (ShellExtensionView's): a primary one alone in its row takes the row; one with a
// second line (a grade with its next interval) at least a quarter of it, so four share a line.
ButtonWidth ExtensionPageView::buttonWidth(const vt::ButtonLook &look, RowPlace place) const
{
    if (look.primary && place.only)
        return {0, true};
    if (!look.hint.isEmpty())
        return {std::floor((place.room - 3 * kGap) / 4), false};
    return {};
}

at::AnyElement ExtensionPageView::control(int row, int index, const vt::Control &c, RowPlace place)
{
    return std::visit([&](const auto &kind) { return controlOf(row, index, place, kind); }, c);
}

// Each kind of control drawn in a row, centred on the row's control height.
at::AnyElement ExtensionPageView::controlOf(int row, int index, RowPlace, const vt::Check &c)
{
    return check(row, index, c);
}
at::AnyElement ExtensionPageView::controlOf(int row, int index, RowPlace, const vt::Text &t)
{
    return at::div().minH(m_look.controlHeight).flexCol().justifyCenter().child(textLine(t)).child(tracker(row, index));
}
at::AnyElement ExtensionPageView::controlOf(int row, int index, RowPlace, const vt::Link &l)
{
    return at::div()
            .minH(m_look.controlHeight)
            .flexCol()
            .justifyCenter()
            .child(linkText(row, index, l.label.isEmpty() ? l.target.page : l.label));
}
at::AnyElement ExtensionPageView::controlOf(int row, int index, RowPlace place, const vt::Button &b)
{
    // (A button with no look of its own is BButton's small one.)
    const bool styled =
            b.look.primary || b.look.tone != vt::Tone::None || !b.look.hint.isEmpty() || !b.look.key.isEmpty();
    return styled ? button(row, index, b.label, b.look, buttonWidth(b.look, place))
                  : smallButton(row, index, b.label, b.look.icon);
}
at::AnyElement ExtensionPageView::controlOf(int row, int index, RowPlace place, const vt::Open &o)
{
    return o.styled ? button(row, index, o.label, o.look, buttonWidth(o.look, place))
                    : at::div()
                              .minH(m_look.controlHeight)
                              .flexCol()
                              .justifyCenter()
                              .child(linkText(row, index, o.label));
}
at::AnyElement ExtensionPageView::controlOf(int row, int index, RowPlace, const vt::Run &r)
{
    return smallButton(row, index, r.label, r.icon, SmallAction::Tap, {}, ButtonStyle::Primary);
}
at::AnyElement ExtensionPageView::controlOf(int row, int index, RowPlace, const vt::MenuButton &m)
{
    return menuButton(row, index, m.label);
}
at::AnyElement ExtensionPageView::controlOf(int row, int index, RowPlace place, const vt::Progress &p)
{
    // (Alone on its line: as wide as the line; in a row 200 px.)
    return at::div()
            .relative()
            .when(place.alone, [](at::Div &&d) { return std::move(d).wFull(); })
            .when(!place.alone, [](at::Div &&d) { return std::move(d).w(200).flexShrink(1).minW0(); })
            .child(progress(p))
            .child(tracker(row, index));
}

at::AnyElement ExtensionPageView::check(int row, int index, const vt::Check &c)
{
    const ExtensionPageView *self = this;
    const QString name = (c.label.isEmpty() ? tr("Done") : c.label) + u": "_s + checkStateWords(c.state);
    const bool menu = !c.menu.isEmpty();
    return at::div()
            .relative()
            .minH(m_look.controlHeight)
            .flexCol()
            .justifyCenter()
            // (TaskBox.qml's hit area: 24 px around the box, a finger's target on touch screens.)
            .child(focusable(at::div(), row, index)
                           .size(m_look.touch ? m_look.controlHeight : 24)
                           .rounded(m_look.radius)
                           .flexCol()
                           .itemsCenter()
                           .justifyCenter()
                           .child(views::atr::taskBoxShape(boxStatus(c.state), m_look.box).ariaHidden())
                           .hover([h = m_look.hover](at::Style &s) { s.background = at::Background::solid(h); })
                           .role(at::Role::CheckBox)
                           .checked(c.state == vt::CheckState::Done)
                           .ariaLabel(u16View(name))
                           .when(menu,
                                 [](at::Div &&d) {
                                     return std::move(d).ariaDescription(
                                             u16View(tr("Right-click or press and hold for more")));
                                 })
                           .cursorPointer()
                           .onClick([self, row, index](const at::ClickEvent &, at::Window &w, at::App &) {
                               self->tap(row, index);
                               w.stopPropagation();
                           })
                           .when(menu,
                                 [self, row, index](at::Div &&d) {
                                     return std::move(d)
                                             .onMouseDown(at::MouseButton::Right,
                                                          [self, row, index](const at::MouseDownEvent &e, at::Window &w,
                                                                             at::App &) {
                                                              self->askMenu(row, index, QString(), e.position);
                                                              w.stopPropagation();
                                                          })
                                             .onLongPress([self, row, index](at::Point p, at::Window &, at::App &) {
                                                 self->askMenu(row, index, QString(), p);
                                             })
                                             // (The keyboard's: the Menu key, Shift+F10, under the box.)
                                             .onKeyDown([self, row, index](const at::KeyDownEvent &e, at::Window &w,
                                                                           at::App &) {
                                                 const std::u16string k = e.keystroke.toString();
                                                 if (k != u"menu" && k != u"shift-f10")
                                                     return;
                                                 at::ClickEvent keyboard;
                                                 keyboard.isKeyboard = true;
                                                 self->askMenu(row, index, QString(),
                                                               self->menuPoint(keyboard, row, index));
                                                 w.stopPropagation();
                                             });
                                 }))
            .child(tracker(row, index));
}

at::AnyElement ExtensionPageView::progress(const vt::Progress &p) const
{
    // Its label above it (muted, or its tone's colour), a bar 6 px thick filled to its share.
    const float share = p.max > 0 ? float(std::clamp(p.value / p.max, 0.0, 1.0)) : 0;
    const at::Color fill = p.tone == vt::Tone::Success   ? m_look.successText
                           : p.tone == vt::Tone::Danger  ? m_look.dangerText
                           : p.tone == vt::Tone::Warning ? m_look.warningText
                                                         : m_look.accent;
    return at::div()
            .wFull()
            .flexCol()
            .gap(4)
            .role(at::Role::ProgressBar)
            .ariaLabel(u16View(p.label))
            .rangeValue(float(p.value), 0, float(p.max))
            .when(!p.label.isEmpty(),
                  [&](at::Div &&d) {
                      return std::move(d).child(at::div()
                                                        .ariaHidden() // (the bar's name)
                                                        .textSize(m_look.smallSize)
                                                        .textColor(toneColor(p.tone, true))
                                                        .lineClamp(1)
                                                        .child(at::text(u16View(p.label))));
                  })
            .child(at::div()
                           .wFull()
                           .h(6)
                           .roundedFull()
                           .bg(m_look.track)
                           .overflowHidden()
                           .child(at::div().h(6).w(at::Length::percent(100 * share)).roundedFull().bg(fill)));
}

at::AnyElement ExtensionPageView::notYet(const QString &kind) const
{
    // (A kind a later step draws: docs/ATRAMENT.md "Extension views (stream 8)".)
    return at::div()
            .textSize(m_look.smallSize)
            .textColor(m_look.faint)
            .child(at::text(u16View(u"⟨"_s + kind + u"⟩"_s)));
}

} // namespace brulion::extensionviews::atr
