#include "keycaps.h"

#include "renderedspans.h"

#include <QStringList>

namespace at = brulion::atrament;
using brulion::editor::atr::u16View;

namespace brulion::views::atr {

at::Div keyCaps(const std::vector<QString> &keys, const KeyCapLook &look)
{
    QStringList words;
    at::Div caps = at::div().flexShrink0().flexRow().itemsCenter().gap(3).role(at::Role::Text);
    for (const QString &key : keys) {
        words.append(key);
        std::move(caps).child(at::div()
                                      .h(look.height)
                                      .minW(look.height)
                                      .px(look.paddingX - 1) // (the frame adds its pixel)
                                      .flexRow()
                                      .itemsCenter()
                                      .justifyCenter()
                                      .rounded(5)
                                      .bg(look.fill)
                                      .border(1)
                                      .borderB(2)
                                      .borderColor(look.frame)
                                      .textSize(look.textSize)
                                      .fontMedium()
                                      .textColor(look.words)
                                      .ariaHidden()
                                      .child(at::text(u16View(key))));
    }
    return std::move(caps).ariaLabel(u16View(words.join(u'+')));
}

} // namespace brulion::views::atr
