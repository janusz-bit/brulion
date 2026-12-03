#include "picturecodec.h"

#include <mutex>

namespace brulion::platform {

namespace {

std::mutex s_lock;
std::shared_ptr<PictureCodec> s_codec;

} // namespace

std::shared_ptr<PictureCodec> pictureCodec()
{
    const std::lock_guard lock(s_lock);
    return s_codec;
}

void setPictureCodec(std::shared_ptr<PictureCodec> codec)
{
    const std::lock_guard lock(s_lock);
    s_codec = std::move(codec);
}

} // namespace brulion::platform
