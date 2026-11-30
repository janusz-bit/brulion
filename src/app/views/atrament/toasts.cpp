#include "toasts.h"

#include "pageicons.h"
#include "renderedspans.h"

#include <QColor>
#include <QVariantList>

#include <algorithm>
#include <cmath>
#include <iterator>

using namespace Qt::StringLiterals;
namespace at = brulion::atrament;
using brulion::editor::atr::u16View;

namespace brulion::views::atr {

namespace {

constexpr ColorField<ToastsLook> kColors[] = {
        {"surface", &ToastsLook::surface}, {"text", &ToastsLook::text},       {"action", &ToastsLook::action},
        {"hover", &ToastsLook::hover},     {"pressed", &ToastsLook::pressed}, {"info", &ToastsLook::info},
        {"success", &ToastsLook::success}, {"warning", &ToastsLook::warning}, {"error", &ToastsLook::error}};
constexpr SizeField<ToastsLook> kSizes[] = {
        {"maxWidth", &ToastsLook::maxWidth},         {"gap", &ToastsLook::gap},
        {"minHeight", &ToastsLook::minHeight},       {"paddingStart", &ToastsLook::paddingStart},
        {"paddingEnd", &ToastsLook::paddingEnd},     {"paddingY", &ToastsLook::paddingY},
        {"iconGap", &ToastsLook::iconGap},           {"trailingGap", &ToastsLook::trailingGap},
        {"buttonHeight", &ToastsLook::buttonHeight}, {"lineHeight", &ToastsLook::lineHeight}};
constexpr FlagField<ToastsLook> kFlags[] = {{"compact", &ToastsLook::compact}, {"atTop", &ToastsLook::atTop}};

// BToast's kinds: each its icon and its colour in the look; another kind (also "") is info's.
struct Kind {
    QStringView name;
    QStringView icon;
    at::Color ToastsLook::*color;
};
constexpr Kind kKinds[] = {{u"info", u"info", &ToastsLook::info},
                           {u"success", u"circle-check", &ToastsLook::success},
                           {u"warning", u"triangle-alert", &ToastsLook::warning},
                           {u"error", u"circle-alert", &ToastsLook::error}};

const Kind &kindOf(const QString &name)
{
    for (const Kind &k : kKinds)
        if (k.name == name)
            return k;
    return kKinds[0]; // (info's)
}

// The parts' names, in Part's order.
constexpr QStringView kPartNames[] = {u"toast", u"action", u"close"};

constexpr std::pair<const char *, QString ToastItem::*> kWords[] = {{"id", &ToastItem::id},
                                                                    {"text", &ToastItem::text},
                                                                    {"kind", &ToastItem::kind},
                                                                    {"actionText", &ToastItem::actionText}};

} // namespace

ToastItem ToastItem::fromMap(const QVariantMap &item)
{
    return withWordsFrom(ToastItem{}, item, kWords);
}

ToastsLook ToastsLook::fromMap(const QVariantMap &look)
{
    ToastsLook l = lookFields(look, kColors, kSizes);
    for (const auto &[key, field] : kFlags)
        l.*field = look.value(QString::fromLatin1(key), l.*field).toBool();
    l.tokens = ThemeTokens::fromMap(look.value(u"theme"_s).toMap());
    l.dismiss = look.value(u"dismiss"_s).toString();
    l.toasts = mapsAs(look.value(u"toasts"_s).toList(), &ToastItem::fromMap);
    return l;
}

ToastsView::ToastsView(at::Context<ToastsView> &, QObject *) { }

ToastsView::Part ToastsView::partNamed(const QString &name)
{
    const auto it = std::find(std::begin(kPartNames), std::end(kPartNames), name);
    return it != std::end(kPartNames) ? Part(it - std::begin(kPartNames)) : Part::Toast;
}

void ToastsView::setLook(ToastsLook look, at::Context<ToastsView> &cx)
{
    m_look = std::move(look);
    cx.notify();
}

void ToastsView::act(const QString &action, QVariantMap args) const
{
    if (onAction)
        onAction(action, args);
}

void ToastsView::tellHeight(float height)
{
    if (std::abs(height - m_toldHeight) < 0.5f)
        return;
    m_toldHeight = height;
    if (onContentHeight)
        onContentHeight(height);
}

// The stack: the newest at the bottom (at the top with `atTop`), centred, its height told.
at::AnyElement ToastsView::render(at::Window &window, at::Context<ToastsView> &)
{
    m_parts.clear();
    ToastsView *self = this;
    const float width =
            m_look.compact ? window.viewportSize().width : std::min(m_look.maxWidth, window.viewportSize().width);
    at::Div stack = at::div().wFull().flexCol().itemsCenter().gap(m_look.gap);
    const int count = int(m_look.toasts.size());
    for (int n = 0; n < count; ++n) {
        const int i = m_look.atTop ? n : count - 1 - n;
        std::move(stack).child(toast(i, m_look.toasts[std::size_t(i)], width));
    }
    std::move(stack).child(
            at::canvas({})
                    .onPrepaint([self](at::Rect b, at::Window &, at::App &) { self->tellHeight(b.height()); })
                    .absolute()
                    .inset(0));
    return inUiFont(std::move(stack), m_look.tokens);
}

// A toast: BToast's pill — the kind's icon, the words (plain, up to four lines), its buttons.
at::AnyElement ToastsView::toast(int index, const ToastItem &item, float width)
{
    const ToastsView *self = this;
    const QString id = item.id;
    at::Div pill = at::div()
                           .id(at::ElementId::number(id.toULongLong()))
                           .relative()
                           .flexRow()
                           .itemsCenter()
                           .gap(m_look.iconGap)
                           .maxW(width)
                           .minH(m_look.minHeight)
                           .pl(m_look.paddingStart)
                           .pr(m_look.paddingEnd)
                           .py(m_look.paddingY)
                           .rounded(m_look.tokens.radiusLg)
                           .bg(m_look.surface)
                           .shadowMd()
                           .role(at::Role::Group)
                           .ariaLabel(u16View(item.text))
                           .onHover([self, id](bool on, at::Window &, at::App &) {
                               self->act(u"hover"_s, {{u"id"_s, id}, {u"on"_s, on}});
                           })
                           .child(editor::atr::iconElement(kindOf(item.kind).icon.toString(), m_look.tokens.iconSize,
                                                           m_look.*kindOf(item.kind).color))
                           .child(at::div()
                                          .flex1()
                                          .minW0()
                                          .textSize(m_look.tokens.textBase)
                                          .lineHeight(m_look.lineHeight)
                                          .textColor(m_look.text)
                                          .lineClamp(4)
                                          .ariaHidden()
                                          .child(at::text(u16View(item.text))))
                           .child(trailing(index, item))
                           .child(m_parts.tracker(index, Part::Toast));
    if (m_look.compact)
        std::move(pill).wFull();
    return std::move(pill);
}

// The action's words (when it has one) and the close button.
at::Div ToastsView::trailing(int index, const ToastItem &item)
{
    const ToastsView *self = this;
    const QString id = item.id;
    const at::Color hover = m_look.hover;
    const at::Color pressed = m_look.pressed;
    const auto pressable = [hover, pressed](at::Div &&d) {
        return std::move(d)
                .flexRow()
                .itemsCenter()
                .justifyCenter()
                .cursorPointer()
                .hover([hover](at::Style &s) { s.background = at::Background::solid(hover); })
                .active([pressed](at::Style &s) { s.background = at::Background::solid(pressed); })
                .role(at::Role::Button);
    };
    at::Div row = at::div().flexShrink0().flexRow().itemsCenter().gap(2).ml(m_look.trailingGap - m_look.iconGap);
    if (!item.actionText.isEmpty())
        std::move(row).child(pressable(at::div())
                                     .h(m_look.buttonHeight)
                                     .px(10)
                                     .rounded(m_look.tokens.radiusMd)
                                     .textSize(m_look.tokens.textControl)
                                     .fontSemibold()
                                     .textColor(m_look.action)
                                     .ariaLabel(u16View(item.actionText))
                                     .onClick([self, id](const at::ClickEvent &, at::Window &w, at::App &) {
                                         self->act(u"action"_s, {{u"id"_s, id}});
                                         w.stopPropagation();
                                     })
                                     .child(at::text(u16View(item.actionText)))
                                     .child(m_parts.tracker(index, Part::Action)));
    return std::move(row).child(
            pressable(at::div())
                    .size(m_look.buttonHeight)
                    .rounded(m_look.tokens.radiusMd)
                    .ariaLabel(u16View(m_look.dismiss))
                    .onClick([self, id](const at::ClickEvent &, at::Window &w, at::App &) {
                        self->act(u"close"_s, {{u"id"_s, id}});
                        w.stopPropagation();
                    })
                    .child(editor::atr::iconElement(u"x"_s, m_look.tokens.iconSizeSm, m_look.text.withAlpha(0.7f)))
                    .child(m_parts.tracker(index, Part::Close)));
}

} // namespace brulion::views::atr
