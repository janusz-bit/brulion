#include "android/androidframe.h"

namespace brulion::atrament::droid {

namespace {

// ANativeWindow's formats (android/native_window.h: WINDOW_FORMAT_*), kept here: the decision is
// built without the NDK.
constexpr std::int32_t kRgba8888 = 1;
constexpr std::int32_t kRgbx8888 = 2;

} // namespace

std::optional<RasterView> directView(const WindowBuffer &buffer, int frameWidth, int frameHeight)
{
    if (buffer.format != kRgba8888 && buffer.format != kRgbx8888)
        return std::nullopt;
    if (buffer.width < frameWidth || buffer.height < frameHeight)
        return std::nullopt;
    const RasterView view{static_cast<Pixel *>(buffer.bits), frameWidth, frameHeight, buffer.stride};
    if (!view.isValid())
        return std::nullopt;
    return view;
}

std::optional<Rect> damageOf(int left, int top, int right, int bottom, int frameWidth, int frameHeight)
{
    if (left <= 0 && top <= 0 && right >= frameWidth && bottom >= frameHeight)
        return std::nullopt;
    return Rect::fromLTRB(float(left), float(top), float(right), float(bottom));
}

} // namespace brulion::atrament::droid
