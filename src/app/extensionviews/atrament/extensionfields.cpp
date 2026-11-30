// ExtensionPageView's fields (docs/ATRAMENT.md "Extension views (stream 8)", step 3): what takes what
// is typed or chosen — a text field, a stepper's number, a select, a slider, a date, a switch —, as
// ShellExtensionView's controls look and act: BTextField's frame (its hover, its focus ring), BButton's
// small one, BSwitch, BSlider. Their action gets what was chosen through the model, as the QML
// list's do: submitText, enterValue / stepped, snapped, activateControl.
#include "extensionpageview.h"

#include "pageicons.h"
#include "ui/controls.h"
#include "workspaceextensions.h"

#include <QCoreApplication>
#include <QDate>
#include <QTimer>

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

constexpr float kInputWidth = 260; // a text field in a row

// `f` on the view entity `id` (a listener's way to its view: it holds no pointer to change it by).
template<class F>
void withView(at::App &app, at::EntityId id, F f)
{
    app.updateEntity<ExtensionPageView>(id, [&f](ExtensionPageView &v, at::Context<ExtensionPageView> &) { f(v); });
}
constexpr float kSliderWidth = 240; // a slider in a row

} // namespace

// ---- The fields' state --------------------------------------------------------------------------

// Each text field and stepper of the view has a TextInput of its own by its line and control, kept
// while the view is drawn again: what is typed, its caret and the touch keyboard stay; the text
// the script gives replaces it only while it is not being edited.
void ExtensionPageView::keepFields(at::Window &window, at::Context<ExtensionPageView> &cx)
{
    const int count = m_model ? m_model->rowCount() : 0;
    std::pair<int, int> focused{-1, -1};
    for (int row = 0; row < count; ++row) {
        const auto *r = std::get_if<vt::Row>(&m_model->typedLine(row)->content);
        for (qsizetype i = 0; r && i < r->controls.size(); ++i) {
            const std::optional<FieldWords> words = fieldWords(r->controls[i]);
            if (words && keepField(row, int(i), *words, window, cx))
                focused = {row, int(i)};
        }
    }
    // A stepper's number left: what was typed goes to its action (after this drawing).
    if (m_editing != focused && m_editing.first >= 0)
        enterLater(m_editing.first, m_editing.second);
    m_editing = focused;
}

// What a text field or a stepper's number shows (none: the control is neither).
std::optional<ExtensionPageView::FieldWords> ExtensionPageView::fieldWords(const vt::Control &c) const
{
    if (const auto *input = std::get_if<vt::Input>(&c))
        return FieldWords{input->value, input->placeholder, input->label.isEmpty() ? input->placeholder : input->label,
                          input->multiline};
    if (const auto *stepper = std::get_if<vt::Stepper>(&c))
        return FieldWords{formatNumber(stepper->value),
                          {},
                          stepper->unit.isEmpty() ? tr("Number") : tr("Number (%1)").arg(stepper->unit),
                          false};
    return std::nullopt;
}

// One field kept: made the first time, what the script gives it set while it is not being typed
// into — only what changed (each change of a field asks for a frame, and this runs in one).
// Whether it has the focus.
bool ExtensionPageView::keepField(int row, int control, const FieldWords &words, at::Window &window,
                                  at::Context<ExtensionPageView> &cx)
{
    Field &f = field(row, control, words.multiline, cx);
    const at::TextInput &current = f.input.read(cx.app());
    const bool editing = current.focusHandle().isFocused(window);
    const bool text = !editing && f.shown != words.text;
    if (text || current.options().placeholder != u16View(words.placeholder)
        || current.options().label != u16View(words.label)) {
        f.input.update(cx.app(), [&](at::TextInput &t, at::Context<at::TextInput> &c) {
            t.setPlaceholder(u16View(words.placeholder), c);
            if (t.options().label != u16View(words.label))
                t.setLabel(u16View(words.label), c);
            if (text)
                t.setText(u16View(words.text), c);
        });
    }
    f.shown = words.text;
    return editing;
}

ExtensionPageView::Field &ExtensionPageView::field(int row, int control, bool multiline,
                                                   at::Context<ExtensionPageView> &cx)
{
    Field &f = m_fields[{row, control}];
    if (!f.input || f.input.read(cx.app()).multiline() != multiline) {
        at::TextInputOptions options;
        options.multiline = multiline;
        options.caretColor = m_look.focusRing;
        options.selectionColor = m_look.focusRing.fadedBy(0.3f);
        f.input = cx.newEntity<at::TextInput>(std::move(options));
        f.shown.clear();
        f.submitted = cx.subscribe<at::TextInput::Submitted>(
                f.input, [row, control](ExtensionPageView &v, const at::TextInput::Submitted &,
                                        at::Context<ExtensionPageView> &) { v.submitField(row, control); });
    }
    return f;
}

QString ExtensionPageView::fieldText(int row, int control) const
{
    const auto it = m_fields.find({row, control});
    return it != m_fields.end() && m_app ? QString::fromStdU16String(it->second.input.read(*m_app).text()) : QString();
}

void ExtensionPageView::setFieldText(int row, int control, const QString &text)
{
    const auto it = m_fields.find({row, control});
    if (it == m_fields.end() || !m_app)
        return;
    it->second.input.update(*m_app,
                            [&](at::TextInput &t, at::Context<at::TextInput> &c) { t.setText(u16View(text), c); });
}

// Enter in a text field (Ctrl+Enter in one of several lines), its button: its text to its action —
// none for blank text —, the field emptied then unless it keeps it. In a stepper: the number typed.
void ExtensionPageView::submitField(int row, int control)
{
    const vt::Control *c = controlAt(row, control);
    if (!c || !m_model)
        return;
    const QString text = fieldText(row, control);
    if (std::holds_alternative<vt::Stepper>(*c)) {
        enterLater(row, control);
        return;
    }
    const auto *input = std::get_if<vt::Input>(c);
    if (!input || text.trimmed().isEmpty())
        return;
    const bool keep = input->keep;
    later([self = this, row, control, text, keep](shell::ExtensionViewModel &m) {
        if (m.submitText(row, control, text) && !keep)
            self->setFieldText(row, control, QString());
    });
}

// The model's call `f` after the event or the drawing that asked for it (it draws the view again).
void ExtensionPageView::later(std::function<void(shell::ExtensionViewModel &)> f) const
{
    if (!m_model)
        return;
    QTimer::singleShot(0, m_model.data(), [model = m_model, f = std::move(f)] {
        if (model)
            f(*model);
    });
}

// A stepper's typed number to its action.
void ExtensionPageView::enterLater(int row, int control)
{
    later([row, control, text = fieldText(row, control)](shell::ExtensionViewModel &m) {
        m.enterValue(row, control, text);
    });
}

// − / + (or ↑ / ↓ in the number): what is typed first, then a step from it — the number then shows
// the step's value, also while it keeps the focus (the next step goes on from there).
void ExtensionPageView::step(int row, int control, int direction)
{
    later([self = this, row, control, direction, text = fieldText(row, control)](shell::ExtensionViewModel &m) {
        m.enterValue(row, control, text);
        const double next = m.stepped(row, control, direction);
        m.activateControl(row, control, next);
        self->setFieldText(row, control, self->formatNumber(next));
    });
}

// A slider's value asked for: shown at once; its action gets it once the press that drags it is let
// go — at once from a key or a screen reader's step (no press held after the event: the view's
// press listener runs after the slider's).
void ExtensionPageView::slideTo(int row, int control, double value, at::Context<ExtensionPageView> &cx)
{
    m_slide = Slide{row, control, value};
    cx.notify();
    if (!m_model)
        return;
    QTimer::singleShot(0, m_model.data(), [app = m_app, id = m_id] {
        withView(*app, id, [](ExtensionPageView &v) {
            if (!v.m_pointerHeld)
                v.commitSlide();
        });
    });
}

// A slider let go (or moved by a key): its value on its grid to its action, if it is another.
void ExtensionPageView::commitSlide()
{
    const std::optional<Slide> s = std::exchange(m_slide, std::nullopt);
    const vt::Control *c = s ? controlAt(s->row, s->control) : nullptr;
    const auto *slider = c ? std::get_if<vt::Slider>(c) : nullptr;
    if (!slider || !m_model)
        return;
    const double value = vt::snapped(*slider, s->value);
    if (value != slider->value)
        later([row = s->row, control = s->control, value](shell::ExtensionViewModel &m) {
            m.activateControl(row, control, value);
        });
}

const vt::Control *ExtensionPageView::controlAt(int row, int control) const
{
    const vt::Line *line = m_model ? m_model->typedLine(row) : nullptr;
    const auto *r = line ? std::get_if<vt::Row>(&line->content) : nullptr;
    return r && control >= 0 && control < r->controls.size() ? &r->controls[control] : nullptr;
}

QString ExtensionPageView::formatNumber(double value) const
{
    return m_model ? m_model->formatNumber(value) : vt::formatNumber(value, false);
}

// ---- The fields drawn ---------------------------------------------------------------------------

// A caption above a field (a select's, a slider's, a date's, a text field's label).
at::AnyElement ExtensionPageView::caption(const QString &text) const
{
    if (text.isEmpty())
        return {};
    // (Its field is named by it: a screen reader hears it once, as the field's name.)
    return at::div()
            .textSize(m_look.smallSize)
            .textColor(m_look.muted)
            .lineClamp(1)
            .whitespaceNowrap()
            .ariaHidden()
            .child(at::text(u16View(text)));
}

// BTextField's frame around what is typed: its surface, a frame that darkens on hover, the focus
// ring's colour and a soft ring outside while it is being typed into.
at::Div ExtensionPageView::fieldFrame(at::Div content, const at::FocusHandle &focus) const
{
    return std::move(content)
            .rounded(m_look.radius)
            .bg(m_look.card)
            .border(1)
            .borderColor(m_look.buttonBorder)
            .hover([c = m_look.buttonBorderHover](at::Style &s) { s.borderColor = c; })
            .trackFocus(focus)
            .focused([ring = m_look.focusRing](at::Style &s) {
                s.borderColor = ring;
                s.addShadow(at::BoxShadow{ring.fadedBy(0.28f), {}, 0, 3});
            });
}

// A text field's button (BButton's small primary one: "Add" unless it names its own), a thing of
// its own for Tab and its part (its field's control + kSubmit).
at::AnyElement ExtensionPageView::submitButton(int row, int index, const QString &label)
{
    return smallButton(row, index + kSubmit, label.isEmpty() ? tr("Add") : label, {}, SmallAction::Submit, {},
                       ButtonStyle::Primary);
}

// What is typed, in BTextField's frame: one line as tall as a control, or several (Ctrl+Enter gives
// the text: Enter is a new line there).
at::Div ExtensionPageView::inputFrame(int row, int index, const at::Entity<at::TextInput> &input, bool multiline) const
{
    at::Div frame = fieldFrame(at::div().flex1().minW0().px(10).child(input), input.read(*m_app).focusHandle());
    if (!multiline)
        return std::move(frame).h(m_look.controlHeight).flexCol().justifyCenter();
    return std::move(frame)
            .minH(1.5f * m_look.controlHeight)
            .py(6)
            .onKeyDown([id = m_id, row, index](const at::KeyDownEvent &e, at::Window &w, at::App &a) {
                if (e.keystroke.toString() != u"ctrl-enter")
                    return;
                withView(a, id, [row, index](ExtensionPageView &v) { v.submitField(row, index); });
                w.stopPropagation();
            });
}

at::AnyElement ExtensionPageView::controlOf(int row, int index, RowPlace place, const vt::Input &in)
{
    const auto it = m_fields.find({row, index});
    if (it == m_fields.end())
        return {};
    // Its label above it, the field and its button beside it (at the field's foot when it has lines);
    // alone on its line as wide as the line, in a row 260 px.
    at::Div line = at::div()
                           .flexRow()
                           .gap(8)
                           .child(inputFrame(row, index, it->second.input, in.multiline))
                           .child(submitButton(row, index, in.submit));
    at::Div aligned = in.multiline ? std::move(line).itemsEnd() : std::move(line).itemsCenter(); // (never onto itself)
    at::Div field = at::div()
                            .relative()
                            .flexCol()
                            .gap(4)
                            .child(caption(in.label))
                            .child(std::move(aligned))
                            .child(tracker(row, index));
    return place.alone ? std::move(field).wFull() : std::move(field).w(kInputWidth).flexShrink(1).minW0();
}

// A stepper's − or +: an icon button that steps it (its name says the number it steps from).
at::AnyElement ExtensionPageView::stepButton(int row, int index, const QString &icon, const QString &name,
                                             int direction) const
{
    return at::div()
            .size(m_look.touch ? m_look.controlHeight : m_look.smallButtonHeight)
            .flexCol()
            .itemsCenter()
            .justifyCenter()
            .rounded(m_look.radius)
            .hover([c = m_look.hover](at::Style &st) { st.background = at::Background::solid(c); })
            .active([c = m_look.pressed](at::Style &st) { st.background = at::Background::solid(c); })
            .cursorPointer()
            .role(at::Role::Button)
            .ariaLabel(u16View(name))
            .onClick([id = m_id, row, index, direction](const at::ClickEvent &, at::Window &w, at::App &a) {
                withView(a, id, [=](ExtensionPageView &v) { v.step(row, index, direction); });
                w.stopPropagation();
            })
            .child(editor::atr::iconElement(icon, m_look.iconSize, m_look.fg));
}

at::AnyElement ExtensionPageView::controlOf(int row, int index, RowPlace, const vt::Stepper &s)
{
    const auto it = m_fields.find({row, index});
    if (it == m_fields.end())
        return {};
    const at::Entity<at::TextInput> &input = it->second.input;
    const at::FocusHandle &focus = input.read(*m_app).focusHandle();
    const QString display = s.unit.isEmpty() ? formatNumber(s.value) : formatNumber(s.value) + u' ' + s.unit;
    // − number +, the number typed in as well (↑ / ↓ step it), its unit after it.
    return fieldFrame(at::div(), focus)
            .relative()
            .flexRow()
            .itemsCenter()
            .h(m_look.controlHeight)
            .px(2)
            .bg(m_look.background)
            .onKeyDown([id = m_id, row, index](const at::KeyDownEvent &e, at::Window &w, at::App &a) {
                const std::u16string k = e.keystroke.toString();
                if (k != u"up" && k != u"down")
                    return;
                const int direction = k == u"up" ? 1 : -1;
                withView(a, id, [=](ExtensionPageView &v) { v.step(row, index, direction); });
                w.stopPropagation();
            })
            .child(stepButton(row, index, u"minus"_s, tr("Less: %1").arg(display), -1))
            .child(at::div().w(52).minW0().textCenter().fontMedium().child(input))
            .when(!s.unit.isEmpty(),
                  [&](at::Div &&d) {
                      return std::move(d).child(
                              at::div().pr(6).textColor(m_look.muted).ariaHidden().child(at::text(u16View(s.unit))));
                  })
            .child(stepButton(row, index, u"plus"_s, tr("More: %1").arg(display), 1))
            .child(tracker(row, index));
}

at::AnyElement ExtensionPageView::controlOf(int row, int index, RowPlace, const vt::Select &s)
{
    // The chosen option (or "Choose…") on a small button whose menu — the host's — lists the
    // options; nothing to choose: faded, asking nothing.
    const bool options = !s.options.isEmpty() && !s.action.name.isEmpty();
    const QString shown = s.selected >= 0 ? s.options[s.selected].label : tr("Choose…");
    return at::div()
            .relative()
            .flexCol()
            .gap(4)
            .child(caption(s.label))
            .child(smallButton(row, index, shown, u"chevron-down"_s, options ? SmallAction::Menu : SmallAction::None,
                               s.label.isEmpty() ? shown : s.label + u": "_s + shown));
}

at::AnyElement ExtensionPageView::controlOf(int row, int index, RowPlace, const vt::DateField &d)
{
    // The day in the app's short words ("No date" without one) on a small button that opens the
    // host's calendar.
    const QString day = d.value.isEmpty() ? tr("No date") : formatDate ? formatDate(d.value) : d.value;
    return at::div()
            .relative()
            .flexCol()
            .gap(4)
            .child(caption(d.label))
            .child(smallButton(row, index, day, u"calendar"_s, SmallAction::Date,
                               d.label.isEmpty() ? day : d.label + u": "_s + day));
}

at::AnyElement ExtensionPageView::controlOf(int row, int index, RowPlace place, const vt::Toggle &t)
{
    // BSwitch: a tap asks for the other state — the next drawing shows what the script says (on a
    // touch screen a finger's height: the core's switchControl).
    const ExtensionPageView *self = this;
    at::ControlLook look;
    look.text = m_look.fg;
    look.muted = m_look.muted;
    look.trackOff = m_look.switchOff;
    look.trackOn = m_look.link;
    look.knob = t.on && m_look.dark ? m_look.background : m_look.switchKnob; // (BSwitch's)
    look.textSize = m_look.textSize;
    look.touch = m_look.touch;
    return focusable(
                   at::switchControl(
                           u"toggle", t.on, u16View(t.label),
                           [self, row, index](bool on, at::Window &, at::App &) { self->tap(row, index, on ? 1 : 0); },
                           look),
                   row, index)
            .relative()
            .when(place.alone, [](at::Div &&d) { return std::move(d).wFull(); })
            .child(tracker(row, index));
}

at::AnyElement ExtensionPageView::controlOf(int row, int index, RowPlace place, const vt::Slider &s)
{
    // BSlider under its caption, the value with its unit beside it. Dragged, it shows the value
    // under the finger; its action gets the value once let go (or at once from a key).
    const double value = m_slide && m_slide->row == row && m_slide->control == index ? m_slide->value : s.value;
    at::ControlLook look; // (BSlider's: the rail a switch's off, the link's fill and ring, the card's thumb)
    look.rail = m_look.switchOff;
    look.fill = m_look.link;
    look.knob = m_look.card;
    look.touch = m_look.touch;
    const QString shown = s.unit.isEmpty() ? formatNumber(vt::snapped(s, value))
                                           : formatNumber(vt::snapped(s, value)) + u' ' + s.unit;
    const at::EntityId id = m_id;
    at::Div track = at::slider(
                            u"slider", float(value), float(s.min), float(s.max), float(s.step), u16View(s.label),
                            [id, row, index](float to, at::Window &, at::App &a) {
                                a.updateEntity<ExtensionPageView>(
                                        id, [&](ExtensionPageView &v, at::Context<ExtensionPageView> &c) {
                                            v.slideTo(row, index, double(to), c);
                                        });
                            },
                            look)
                            .flex1()
                            .ariaValue(u16View(shown)); // ("82,5 kg", as it shows)
    return at::div()
            .relative()
            .flexCol()
            .when(place.alone, [](at::Div &&d) { return std::move(d).wFull(); })
            .when(!place.alone, [](at::Div &&d) { return std::move(d).w(kSliderWidth).flexShrink(1).minW0(); })
            .child(caption(s.label))
            .child(at::div()
                           .flexRow()
                           .itemsCenter()
                           .gap(8)
                           .child(focusable(std::move(track), row, index))
                           .child(at::div().textColor(m_look.muted).whitespaceNowrap().child(at::text(u16View(shown)))))
            .child(tracker(row, index));
}

} // namespace brulion::extensionviews::atr
