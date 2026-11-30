#include "bottomnav.h"

#include "pageicons.h"
#include "renderedspans.h"

#include <QVariantList>

#include <algorithm>

using namespace Qt::StringLiterals;
namespace at = brulion::atrament;
using brulion::editor::atr::u16View;

namespace brulion::views::atr {

namespace {

constexpr ColorField<BottomNavLook> kColors[] = {{"background", &BottomNavLook::background},
                                                 {"elevated", &BottomNavLook::elevated},
                                                 {"borderSubtle", &BottomNavLook::borderSubtle},
                                                 {"accentBg", &BottomNavLook::accentBg},
                                                 {"accentText", &BottomNavLook::accentText},
                                                 {"muted", &BottomNavLook::muted},
                                                 {"pressed", &BottomNavLook::pressed},
                                                 {"hover", &BottomNavLook::hover},
                                                 {"badge", &BottomNavLook::badge},
                                                 {"onBadge", &BottomNavLook::onBadge}};
constexpr SizeField<BottomNavLook> kSizes[] = {{"capsuleHeight", &BottomNavLook::capsuleHeight},
                                               {"sideMargin", &BottomNavLook::sideMargin},
                                               {"topMargin", &BottomNavLook::topMargin},
                                               {"bottomMargin", &BottomNavLook::bottomMargin},
                                               {"innerPadding", &BottomNavLook::innerPadding},
                                               {"itemGap", &BottomNavLook::itemGap},
                                               {"minItemWidth", &BottomNavLook::minItemWidth},
                                               {"pillPaddingX", &BottomNavLook::pillPaddingX},
                                               {"iconGap", &BottomNavLook::iconGap},
                                               {"bottomInset", &BottomNavLook::bottomInset},
                                               {"hairline", &BottomNavLook::hairline},
                                               {"badgeHeight", &BottomNavLook::badgeHeight},
                                               {"badgeTouchHeight", &BottomNavLook::badgeTouchHeight},
                                               {"badgePaddingX", &BottomNavLook::badgePaddingX},
                                               {"badgeOffset", &BottomNavLook::badgeOffset}};

} // namespace

BottomNavItem BottomNavItem::fromMap(const QVariantMap &item)
{
    BottomNavItem i;
    i.id = item.value(u"id"_s).toString();
    i.title = item.value(u"title"_s).toString();
    i.icon = item.value(u"icon"_s).toString();
    i.current = item.value(u"current"_s).toBool();
    i.badge = item.value(u"badge"_s).toInt();
    i.extension = item.value(u"extension"_s).toString();
    return i;
}

BottomNavLook BottomNavLook::fromMap(const QVariantMap &look)
{
    BottomNavLook l = lookFields(look, kColors, kSizes);
    l.tokens = ThemeTokens::fromMap(look.value(u"theme"_s).toMap());
    l.label = look.value(u"label"_s).toString();
    l.items = mapsAs(look.value(u"items"_s).toList(), &BottomNavItem::fromMap);
    return l;
}

BottomNavView::BottomNavView(at::Context<BottomNavView> &, QObject *) { }

BottomNavView::Part BottomNavView::partNamed(const QString &name)
{
    return partByName(name, {{u"capsule"_s, Part::Capsule}, {u"badge"_s, Part::Badge}}, Part::Item);
}

void BottomNavView::setLook(BottomNavLook look, at::Context<BottomNavView> &cx)
{
    m_look = std::move(look);
    if (onContentHeight)
        onContentHeight(preferredHeight());
    cx.notify();
}

float BottomNavView::preferredHeight() const
{
    return m_look.topMargin + m_look.capsuleHeight + m_look.bottomMargin + m_look.bottomInset;
}

at::AnyElement BottomNavView::render(at::Window &, at::Context<BottomNavView> &)
{
    m_parts.clear();
    at::Div capsule = at::div()
                              .relative()
                              .flexRow()
                              .gap(m_look.itemGap)
                              .h(m_look.capsuleHeight)
                              .p(m_look.innerPadding)
                              .rounded(m_look.capsuleHeight / 2)
                              .bg(m_look.elevated)
                              .shadowMd() // (BShadow's level 2)
                              .role(at::Role::TabList)
                              .ariaLabel(u16View(m_look.label));
    // (Its edge as ShellBottomNav's Rectangle border: over it, taking no room from the items.)
    std::move(capsule).child(frameOver(m_look.capsuleHeight / 2, m_look.hairline, m_look.borderSubtle));
    for (std::size_t i = 0; i < m_look.items.size(); ++i)
        std::move(capsule).child(itemElement(int(i), m_look.items[i]));
    // (The capsule at the top: under it the margin and the system's bar, the height the host is
    // given — preferredHeight.)
    return inUiFont(at::div()
                            .sizeFull()
                            .flexCol()
                            .bg(m_look.background)
                            .pt(m_look.topMargin)
                            .px(m_look.sideMargin)
                            // (The capsule's part its border box: the tracker beside it, not in it.)
                            .child(at::div()
                                           .relative()
                                           .flexCol()
                                           .child(std::move(capsule))
                                           .child(m_parts.tracker(-1, Part::Capsule))),
                    m_look.tokens);
}

// An item: the current one a pill of its icon and name (as wide as they are), the others their
// icon, sharing the rest; pressed or hovered tinted. A tap asks to open its view or run its button.
at::AnyElement BottomNavView::itemElement(int index, const BottomNavItem &item)
{
    const BottomNavView *self = this;
    const bool current = item.current;
    const at::Color iconColor = current ? m_look.accentText : m_look.muted;
    at::Div content = at::div().relative().minW0().flexRow().itemsCenter().justifyCenter().gap(m_look.iconGap);
    at::Div icon = at::div().relative().child(editor::atr::iconElement(item.icon, m_look.tokens.iconSize, iconColor));
    if (item.badge > 0)
        std::move(icon).child(badge(index, item.badge));
    std::move(content).child(std::move(icon));
    if (current)
        // (A column: the text as wide as its box, so a name too long ends with "…" there.)
        std::move(content).child(at::div()
                                         .minW0()
                                         .flexCol()
                                         .textSize(m_look.tokens.textSm)
                                         .fontSemibold()
                                         .textColor(m_look.accentText)
                                         .whitespaceNowrap()
                                         .lineClamp(1)
                                         .child(at::text(u16View(item.title))));
    const QString action = item.extension.isEmpty() ? u"open"_s : u"activate"_s;
    const QVariantMap args = item.extension.isEmpty()
                                     ? QVariantMap{{u"id"_s, item.id}, {u"current"_s, current}}
                                     : QVariantMap{{u"extension"_s, item.extension}, {u"id"_s, item.id}};
    const at::Color hover = m_look.hover;
    const at::Color pressed = m_look.pressed;
    return at::div()
            .id(at::ElementId::number(std::uint64_t(index)))
            .relative()
            .flexRow()
            .itemsCenter()
            .justifyCenter()
            .minW(m_look.minItemWidth)
            // (The pill as wide as its icon and name, shrinking to what the others leave at their
            // smallest: its name elides.)
            .when(current, [this](at::Div &&d) { return std::move(d).px(m_look.pillPaddingX).bg(m_look.accentBg); })
            .when(!current, [](at::Div &&d) { return std::move(d).flex1(); })
            .roundedFull()
            .when(!current,
                  [hover, pressed](at::Div &&d) {
                      return std::move(d)
                              .hover([hover](at::Style &s) { s.background = at::Background::solid(hover); })
                              .active([pressed](at::Style &s) { s.background = at::Background::solid(pressed); });
                  })
            .role(at::Role::Tab)
            .ariaLabel(u16View(item.title))
            .selected(current)
            .cursorPointer()
            .onClick([self, action, args](const at::ClickEvent &, at::Window &, at::App &) { self->act(action, args); })
            .child(std::move(content))
            .child(m_parts.tracker(index, Part::Item));
}

// A count at the icon's top right corner (BBadge's accent variant: a pill as tall as BBadge on
// this device, round for a digit, "99+" above badgeMax).
at::AnyElement BottomNavView::badge(int index, int count)
{
    const float height = m_look.tokens.touch ? m_look.badgeTouchHeight : m_look.badgeHeight;
    const QString label = count > m_look.badgeMax ? QString::number(m_look.badgeMax) + u'+' : QString::number(count);
    return at::div()
            .absolute()
            .top(-m_look.badgeOffset)
            .left(m_look.tokens.iconSize - m_look.badgeOffset)
            .minW(height)
            .h(height)
            .px(m_look.badgePaddingX)
            .roundedFull()
            .bg(m_look.badge)
            .textColor(m_look.onBadge)
            .textSize(m_look.tokens.textXs)
            .fontSemibold()
            .whitespaceNowrap() // (hanging out of a 16 px icon: its own width, not what is left of it)
            .flexRow()
            .itemsCenter()
            .justifyCenter()
            .ariaHidden()
            .child(at::text(u16View(label)))
            .child(m_parts.tracker(index, Part::Badge));
}

void BottomNavView::act(const QString &action, const QVariantMap &args) const
{
    if (onAction)
        onAction(action, args);
}

} // namespace brulion::views::atr
