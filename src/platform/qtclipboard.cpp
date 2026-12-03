#include "qtclipboard.h"

#include "clipboard.h"

#include <QBuffer>
#include <QClipboard>
#include <QGuiApplication>
#include <QImage>

using namespace Qt::StringLiterals;

namespace brulion::platform {

namespace {

QClipboard::Mode qtMode(Clipboard::Mode mode)
{
    return mode == Clipboard::Mode::Selection ? QClipboard::Selection : QClipboard::Clipboard;
}

class QtClipboard final : public Clipboard {
public:
    const QMimeData *mimeData(Mode mode) const override { return QGuiApplication::clipboard()->mimeData(qtMode(mode)); }
    void setMimeData(QMimeData *data, Mode mode) override
    {
        QGuiApplication::clipboard()->setMimeData(data, qtMode(mode));
    }
    bool readsAtOnce() const override
    {
        // Windows: OleSetClipboard() enumerates the formats, and Qt's CF_HTML converter offers its
        // format only for non-empty html() — a lazy format renders inside setMimeData() there too.
        const QString platform = QGuiApplication::platformName();
        return platform == u"android" || platform == u"wasm" || platform == u"windows";
    }
    bool supportsSelection() const override { return QGuiApplication::clipboard()->supportsSelection(); }
    QByteArray imagePng(Mode mode) const override
    {
        const QMimeData *data = mimeData(mode);
        if (!data || !data->hasImage())
            return {};
        const QImage image = qvariant_cast<QImage>(data->imageData());
        QByteArray png;
        QBuffer buffer(&png);
        if (image.isNull() || !buffer.open(QIODevice::WriteOnly) || !image.save(&buffer, "PNG"))
            return {};
        return png;
    }
};

} // namespace

void installQtClipboard()
{
    static QtClipboard clipboard;
    if (qobject_cast<QGuiApplication *>(QCoreApplication::instance()))
        setClipboard(&clipboard);
}

} // namespace brulion::platform
