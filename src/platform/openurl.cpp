#include "openurl.h"

namespace brulion::platform {

namespace {

UrlOpener &opener()
{
    static UrlOpener o;
    return o;
}

} // namespace

void setUrlOpener(UrlOpener o)
{
    opener() = std::move(o);
}

bool openUrl(const QUrl &url)
{
    return url.isValid() && opener() && opener()(url);
}

} // namespace brulion::platform
