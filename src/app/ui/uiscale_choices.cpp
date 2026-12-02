// The interface scale's choices (uiscale.h): pure, QtCore only. Apart from uiscale.cpp, which sets
// Qt's global factor (QHighDpiScaling, the windows): AppSettings needs only cleanInterfaceScale, and
// with both in one object the app's entry without Qt Quick linked QWindow and Qt's private scaling
// for it (docs/ATRAMENT.md, E5).
#include "uiscale.h"

#include <algorithm>
#include <array>
#include <cmath>

namespace brulion::ui {

namespace {

constexpr std::array kSteps{0.8, 0.9, 1.0, 1.1, 1.15, 1.25, 1.35, 1.5, 1.75, 2.0};

} // namespace

qreal autoInterfaceScale(QSize screen)
{
    const int h = screen.height();
    if (h < 1300)
        return 1.0;
    if (h < 1500)
        return 1.15;
    if (h < 1700)
        return 1.25;
    if (h < 2000)
        return 1.35;
    if (h < 2400)
        return 1.5;
    return 1.75;
}

qreal cleanInterfaceScale(qreal scale)
{
    if (!(scale > 0)) // also NaN
        return 0;
    const qreal stepped = std::round(scale * 20) / 20;
    return std::clamp(stepped, 0.8, 2.0);
}

qreal effectiveInterfaceScale(qreal setting, qreal automatic)
{
    const qreal chosen = cleanInterfaceScale(setting);
    return chosen > 0 ? chosen : (automatic > 0 ? automatic : 1.0);
}

qreal steppedInterfaceScale(qreal current, int steps)
{
    if (steps == 0)
        return cleanInterfaceScale(current) > 0 ? cleanInterfaceScale(current) : 1.0;
    // The step nearest to `current`, then `steps` further.
    qsizetype at = 0;
    for (qsizetype i = 1; i < qsizetype(kSteps.size()); ++i) {
        if (std::abs(kSteps[i] - current) < std::abs(kSteps[at] - current))
            at = i;
    }
    // Between two steps: the first step in the asked direction counts from the side it lies on.
    if (steps > 0 && kSteps[at] > current + 1e-6)
        --steps;
    else if (steps < 0 && kSteps[at] < current - 1e-6)
        ++steps;
    const qsizetype to = std::clamp<qsizetype>(at + steps, 0, qsizetype(kSteps.size()) - 1);
    return kSteps[to];
}

} // namespace brulion::ui
