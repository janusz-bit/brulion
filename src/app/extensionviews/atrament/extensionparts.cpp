// ExtensionPageView's page parts (docs/EXTENSIONS.md "Views drawn by Atrament", "Pages of their
// own"; docs/ATRAMENT.md "Extension views (stream 8)", step 5): a page's header, its tabs and the
// extension's running timer, as ShellExtensionView draws them (the gym's header, tabs and rest
// banner before them).
#include "extensionpageview.h"

#include "pageicons.h"
#include "ui/controls.h"

#include <QCoreApplication>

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

// A header's button's words and icon (a run's "play" when it names none).
std::pair<QString, QString> buttonWordsOf(const vt::Control &c)
{
    if (const auto *b = std::get_if<vt::Button>(&c))
        return {b->label, b->look.icon};
    if (const auto *o = std::get_if<vt::Open>(&c))
        return {o->label, o->look.icon};
    if (const auto *r = std::get_if<vt::Run>(&c))
        return {r->label, r->icon.isEmpty() ? u"play"_s : r->icon};
    return {};
}

} // namespace

// The header: its title (the heading's size, semibold, cut with "…"), its line under it muted, its
// button at its end on the accent — on a phone its icon alone.
at::AnyElement ExtensionPageView::lineOf(int row, bool, const vt::Header &h)
{
    at::Div words = at::div()
                            .flex1()
                            .minW0()
                            .flexCol()
                            .gap(2)
                            .child(at::div()
                                           .role(at::Role::Heading)
                                           .ariaLevel(1)
                                           .textSize(m_look.headingSize)
                                           .leading(m_look.tightLineHeight)
                                           .fontSemibold()
                                           .whitespaceNowrap()
                                           .lineClamp(1)
                                           .child(at::text(u16View(h.title))))
                            .child(h.text.isEmpty() ? at::AnyElement{}
                                                    : at::AnyElement(at::div()
                                                                             .textColor(m_look.muted)
                                                                             .whitespaceNowrap()
                                                                             .lineClamp(1)
                                                                             .child(at::text(u16View(h.text)))));
    at::Div line = at::div().wFull().flexRow().itemsCenter().gap(12).child(std::move(words));
    if (!h.button)
        return line;
    const auto [label, icon] = buttonWordsOf(*h.button);
    const QString shown = m_look.touch && !icon.isEmpty() ? QString() : label;
    return std::move(line).child(
            smallButton(row, 0, shown, icon, SmallAction::Tap, label, ButtonStyle::Primary, m_look.controlHeight));
}

// The tabs: the extension's views as segments (BSegmented), the view drawn raised; a tab opens its
// view (in a built-in's route: the route's tab).
at::AnyElement ExtensionPageView::lineOf(int row, bool, const vt::Tabs &t)
{
    std::vector<std::u16string> words;
    std::vector<QString> icons;
    for (const vt::Tab &tab : t.items) {
        words.push_back(tab.label.toStdU16String());
        icons.push_back(tab.icon);
    }
    at::ControlLook look;
    look.text = m_look.fg;
    look.band = m_look.sunken;
    look.bandBorder = m_look.cardBorder;
    look.raised = m_look.card;
    look.raisedBorder = m_look.border;
    look.textSize = m_look.textSize;
    look.radius = m_look.radius;
    look.touch = m_look.touch;
    const ExtensionPageView *self = this;
    const float iconSize = m_look.iconSize;
    const at::Color ink = m_look.fg;
    return at::div().flexRow().child(
            focusable(at::segmented(
                              u"tabs", words, m_model ? m_model->selectedTab(row) : -1, u16View(t.label),
                              [self, row](int index, at::Window &, at::App &) {
                                  if (self->m_model)
                                      self->m_model->activateTab(row, index);
                              },
                              look,
                              [icons, iconSize, ink](int index) -> at::AnyElement {
                                  const QString &icon = icons[std::size_t(index)];
                                  return icon.isEmpty() ? at::AnyElement{}
                                                        : editor::atr::iconElement(icon, iconSize, ink);
                              }),
                      row, 0)
                    .relative()
                    .child(tracker(row, 0)));
}

// The extension's running timer: its icon, its label and the time left, its button that stops it
// ("Skip" unless it names its own), a bar of the time left — on the accent's tint, framed in the
// accent; nothing while none runs.
at::AnyElement ExtensionPageView::lineOf(int row, bool, const vt::Timer &t)
{
    const QVariantMap timer = m_model ? m_model->timer() : QVariantMap();
    const int remaining = timer.value(u"remaining"_s).toInt();
    if (remaining <= 0)
        return at::div();
    const QString label = timer.value(u"label"_s).toString();
    const QString left = timer.value(u"text"_s).toString();
    const int total = std::max(1, timer.value(u"total"_s).toInt());
    const float share = std::clamp(float(remaining) / float(total), 0.0f, 1.0f);
    return at::div()
            .wFull()
            .flexCol()
            .gap(8)
            .p(12 - 1)
            .rounded(m_look.cardRadius)
            .bg(m_look.accentBg)
            .border(1)
            .borderColor(m_look.accent)
            .role(at::Role::Text)
            .ariaLabel(u16View(tr("%1: %2 left").arg(label, left)))
            .child(at::div()
                           .flexRow()
                           .itemsCenter()
                           .gap(8)
                           .child(editor::atr::iconElement(u"timer"_s, m_look.iconSize, m_look.accent))
                           .child(at::div()
                                          .flex1()
                                          .minW0()
                                          .textSize(m_look.titleSize)
                                          .fontSemibold()
                                          .lineClamp(1)
                                          .ariaHidden()
                                          .child(at::text(u16View(label + u" · "_s + left))))
                           .child(smallButton(row, 0, t.stop.isEmpty() ? tr("Skip") : t.stop, {},
                                              SmallAction::StopTimer, {}, ButtonStyle::Ghost)))
            .child(at::div()
                           .wFull()
                           .h(6)
                           .roundedFull()
                           .bg(m_look.track)
                           .overflowHidden()
                           .ariaHidden()
                           .child(at::div().h(6).w(at::Length::percent(100 * share)).roundedFull().bg(m_look.accent)));
}

// A period's pager (the habits' month row): ‹ its title (medium weight) ›, the way back to the
// present a ghost small button at the line's end; a way not given is room left empty (the title
// stays where it is).
at::AnyElement ExtensionPageView::lineOf(int row, bool, const vt::Pager &p)
{
    const ExtensionPageView *self = this;
    const auto turn = [&](int control, const std::optional<vt::PagerStep> &step,
                          const QString &icon) -> at::AnyElement {
        if (!step)
            return at::div().size(m_look.controlHeight);
        return iconButton(row, control, icon, step->label)
                .onClick([self, row, control](const at::ClickEvent &click, at::Window &w, at::App &) {
                    self->smallTap(row, control, SmallAction::Turn, click);
                    w.stopPropagation();
                });
    };
    at::Div line = at::div()
                           .wFull()
                           .flexRow()
                           .itemsCenter()
                           .gap(4)
                           .child(turn(0, p.previous, u"chevron-left"_s))
                           .child(at::div()
                                          .minW0()
                                          .fontMedium()
                                          .lineClamp(1)
                                          .role(at::Role::Heading)
                                          .ariaLevel(2)
                                          .child(at::text(u16View(p.title))))
                           .child(turn(1, p.next, u"chevron-right"_s))
                           .child(at::div().flex1());
    if (!p.reset)
        return line;
    return std::move(line).child(smallButton(row, 2, p.reset->label, {}, SmallAction::Turn, {}, ButtonStyle::Ghost));
}

} // namespace brulion::extensionviews::atr
