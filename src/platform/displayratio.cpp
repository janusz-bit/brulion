#include "displayratio.h"

namespace brulion::platform {

namespace {

DisplayRatioSource &source()
{
    static DisplayRatioSource s;
    return s;
}

} // namespace

void setDisplayRatioSource(DisplayRatioSource s)
{
    source() = std::move(s);
}

qreal displayRatio()
{
    const qreal ratio = source() ? source()() : 1.0;
    return ratio > 0 ? ratio : 1.0;
}

} // namespace brulion::platform
