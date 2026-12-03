#include "clipboard.h"

namespace brulion::platform {

namespace {

Clipboard *s_clipboard = nullptr;

} // namespace

QString Clipboard::text(Mode mode) const
{
    const QMimeData *data = mimeData(mode);
    return data && data->hasText() ? data->text() : QString();
}

QByteArray Clipboard::imagePng(Mode) const
{
    return {};
}

void Clipboard::setText(const QString &text, Mode mode)
{
    auto *data = new QMimeData;
    data->setText(text);
    setMimeData(data, mode);
}

Clipboard *clipboard()
{
    return s_clipboard;
}

void setClipboard(Clipboard *clipboard)
{
    s_clipboard = clipboard;
}

} // namespace brulion::platform
