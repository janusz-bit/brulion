#include "statusbar.h"

#include "keycaps.h"
#include "pageicons.h"
#include "renderedspans.h"

#include <QColor>
#include <QStringList>
#include <QVariantList>

using namespace Qt::StringLiterals;
namespace at = brulion::atrament;
using brulion::editor::atr::u16View;

namespace brulion::views::atr {

namespace {

constexpr ColorField<StatusBarLook> kColors[] = {
        {"background", &StatusBarLook::background}, {"line", &StatusBarLook::line},
        {"hover", &StatusBarLook::hover},           {"pressed", &StatusBarLook::pressed},
        {"keyFill", &StatusBarLook::keyFill},       {"keyFrame", &StatusBarLook::keyFrame},
        {"keyText", &StatusBarLook::keyText}};
constexpr SizeField<StatusBarLook> kSizes[] = {{"paddingStart", &StatusBarLook::paddingStart},
                                               {"paddingEnd", &StatusBarLook::paddingEnd},
                                               {"gap", &StatusBarLook::gap},
                                               {"itemPaddingX", &StatusBarLook::itemPaddingX},
                                               {"dotSize", &StatusBarLook::dotSize},
                                               {"dotGap", &StatusBarLook::dotGap},
                                               {"iconGap", &StatusBarLook::iconGap},
                                               {"keyHeight", &StatusBarLook::keyHeight},
                                               {"hairline", &StatusBarLook::hairline}};

} // namespace

StatusBarItem StatusBarItem::fromMap(const QVariantMap &item)
{
    StatusBarItem i;
    i.id = item.value(u"id"_s).toString();
    i.text = item.value(u"text"_s).toString();
    i.icon = item.value(u"icon"_s).toString();
    i.tooltip = item.value(u"tooltip"_s).toString();
    i.name = item.value(u"name"_s).toString();
    i.extension = item.value(u"extension"_s).toString();
    const QStringList keys = item.value(u"keys"_s).toStringList();
    i.keys.assign(keys.cbegin(), keys.cend());
    i.color = colorAt(item, u"color"_s, i.color);
    if (item.value(u"dot"_s).value<QColor>().isValid())
        i.dot = colorAt(item, u"dot"_s, {});
    i.mono = item.value(u"mono"_s).toBool();
    i.bold = item.value(u"bold"_s).toBool();
    i.active = item.value(u"active"_s).toBool();
    i.end = item.value(u"end"_s).toBool();
    i.share = item.value(u"share"_s, 0.25).toFloat();
    return i;
}

StatusBarLook StatusBarLook::fromMap(const QVariantMap &look)
{
    return barLook(look, kColors, kSizes);
}

StatusBarView::StatusBarView(at::Context<StatusBarView> &, QObject *) { }

StatusBarView::Part StatusBarView::partNamed(const QString &)
{
    return Part::Item;
}

void StatusBarView::setLook(StatusBarLook look, at::Context<StatusBarView> &cx)
{
    m_look = std::move(look);
    cx.notify();
}

at::AnyElement StatusBarView::render(at::Window &window, at::Context<StatusBarView> &)
{
    m_parts.clear();
    const float width = window.viewportSize().width;
    at::Div start = at::div().flexRow().itemsCenter().gap(m_look.gap).minW0();
    at::Div end = at::div().flexRow().itemsCenter().gap(m_look.gap).minW0();
    for (std::size_t i = 0; i < m_look.items.size(); ++i) {
        const StatusBarItem &item = m_look.items[i];
        if (item.text.isEmpty() && item.icon.isEmpty() && item.keys.empty())
            continue; // (nothing to show: no gap)
        std::move(item.end ? end : start).child(itemElement(int(i), item, width));
    }
    at::Div bar = at::div()
                          .relative()
                          .sizeFull()
                          .flexRow()
                          .itemsCenter()
                          .justifyBetween()
                          .gap(m_look.gap)
                          .pl(m_look.paddingStart)
                          .pr(m_look.paddingEnd)
                          .bg(m_look.background)
                          .role(at::Role::Group)
                          .ariaLabel(u16View(m_look.label))
                          .child(std::move(start))
                          .child(std::move(end));
    std::move(bar).child(at::div().absolute().top(0).left(0).right(0).h(m_look.hairline).bg(m_look.line));
    return inUiFont(std::move(bar), m_look.tokens);
}

// An item's content: its dot (the sync state's), its icon, its keys (BKbd's caps: the palette's),
// its text.
at::Div StatusBarView::itemContent(const StatusBarItem &item) const
{
    at::Div content = at::div().flexRow().itemsCenter().gap(item.dot ? m_look.dotGap : m_look.iconGap).minW0();
    if (item.dot)
        std::move(content).child(at::div().size(m_look.dotSize).flexShrink0().roundedFull().bg(*item.dot));
    if (!item.icon.isEmpty())
        std::move(content).child(editor::atr::iconElement(item.icon, m_look.tokens.iconSizeSm - 2, item.color));
    if (!item.keys.empty())
        std::move(content).child(keyCaps(item.keys, {m_look.keyFill, m_look.keyFrame, m_look.keyText, m_look.keyHeight,
                                                     m_look.tokens.textXs - 1, 4})
                                         .ariaHidden());
    return std::move(content).child(itemText(item));
}

// An item's text in its colour on one line, elided at the item's end; mono for Vim's mode, the
// position and the words, bold for Vim's mode.
at::Div StatusBarView::itemText(const StatusBarItem &item) const
{
    at::Div text = at::div()
                           .minW0()
                           .flexCol()
                           .textSize(m_look.tokens.textXs)
                           .textColor(item.color)
                           .whitespaceNowrap()
                           .lineClamp(1)
                           .child(at::text(u16View(item.text)));
    if (item.mono && !m_look.tokens.fontMono.empty())
        std::move(text).fontFamily(m_look.tokens.fontMono);
    if (item.bold)
        std::move(text).fontBold();
    return text;
}

namespace {

// What a click on an item asks with: its id, an extension's item its extension too.
QVariantMap activateArgs(const StatusBarItem &item)
{
    QVariantMap args{{u"id"_s, item.id}};
    if (!item.extension.isEmpty())
        args.insert(u"extension"_s, item.extension);
    return args;
}

} // namespace

// An item at most its share of the bar, named for screen readers (its tooltip its description);
// an active one a button, hovered and pressed, a click asking to activate it.
at::AnyElement StatusBarView::itemElement(int index, const StatusBarItem &item, float width)
{
    const StatusBarView *self = this;
    const QVariantMap args = activateArgs(item);
    const at::Color hover = m_look.hover;
    const at::Color pressed = m_look.pressed;
    const bool described = !item.tooltip.isEmpty() && item.tooltip != item.text;
    return at::div()
            .id(at::ElementId::number(std::uint64_t(index)))
            .relative()
            .flexRow()
            .itemsCenter()
            .minW0()
            .maxW(width * item.share)
            .hFull()
            .px(m_look.itemPaddingX)
            .rounded(m_look.tokens.radiusXs)
            .role(item.active ? at::Role::Button : at::Role::Text)
            .ariaLabel(u16View(item.name.isEmpty() ? item.text : item.name))
            .when(described, [&item](at::Div &&d) { return std::move(d).ariaDescription(u16View(item.tooltip)); })
            .when(item.active,
                  [self, args, hover, pressed](at::Div &&d) {
                      return std::move(d)
                              .cursorPointer()
                              .hover([hover](at::Style &s) { s.background = at::Background::solid(hover); })
                              .active([pressed](at::Style &s) { s.background = at::Background::solid(pressed); })
                              .onClick([self, args](const at::ClickEvent &, at::Window &, at::App &) {
                                  if (self->onAction)
                                      self->onAction(u"activate"_s, args);
                              });
                  })
            .child(itemContent(item))
            .child(m_parts.tracker(index, Part::Item));
}

} // namespace brulion::views::atr
