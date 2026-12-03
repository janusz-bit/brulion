#include "pdfpagepictures.h"

#include "pdfpages.h"
#include "pdfrenderpool.h"
#include "pdfpicture.h"

#include <QCoreApplication>

using namespace Qt::StringLiterals;

namespace brulion::pdfview {

PdfPagePictures::PdfPagePictures(QObject *parent)
    : QObject(parent)
{
}

PdfPagePictures::~PdfPagePictures()
{
    for (const Slot &s : std::as_const(m_slots))
        if (s.cancelled)
            s.cancelled->store(true);
}

QString PdfPagePictures::idOf(const QUrl &url)
{
    const QString prefix = u"image://pdfview/"_s;
    const QString text = url.toString(QUrl::FullyEncoded);
    return text.startsWith(prefix) ? text.mid(prefix.size()) : QString();
}

namespace {

QString keyOf(const QUrl &url, QSize pixels)
{
    return url.toString(QUrl::FullyEncoded) + u'@' + QString::number(pixels.width()) + u'x'
           + QString::number(pixels.height());
}

} // namespace

bool PdfPagePictures::current(const QString &slot, const QUrl &url, QSize pixels) const
{
    const auto it = m_slots.constFind(slot);
    return it != m_slots.cend() && it->key == keyOf(url, pixels) && !it->image.isNull();
}

QImage PdfPagePictures::picture(const QString &slot, const QUrl &url, QSize pixels)
{
    const QString key = keyOf(url, pixels);
    Slot &s = m_slots[slot];
    if (s.key == key || s.pending == key)
        return s.image;
    const PdfPictureRequest request = parsePictureId(idOf(url));
    QSize full;
    QRect clip;
    if (!platform::pdfAvailable() || !picturePixels(request, pixels, &full, &clip))
        return s.image;
    if (s.cancelled)
        s.cancelled->store(true);
    s.pending = key;
    s.cancelled = std::make_shared<std::atomic_bool>(false);
    PdfRenderPool::start(
            [request, full, clip, cancelled = s.cancelled, alive = std::weak_ptr<bool>(m_alive), self = this, slot, key] {
                const QImage image = renderPicture(request, full, clip, *cancelled);
                if (cancelled->load())
                    return;
                // (On the GUI thread, where `alive` is let go: `self` is there while it is.)
                QMetaObject::invokeMethod(
                        QCoreApplication::instance(),
                        [alive, self, slot, key, image] {
                            if (!alive.expired())
                                self->deliver(slot, key, image);
                        },
                        Qt::QueuedConnection);
            },
            clip.isEmpty() ? PdfRenderPool::Page : PdfRenderPool::Detail);
    return s.image;
}

void PdfPagePictures::deliver(const QString &slot, const QString &key, const QImage &image)
{
    const auto it = m_slots.find(slot);
    if (it == m_slots.end() || it->pending != key)
        return; // (dropped, or asked for another since)
    it->pending.clear();
    it->cancelled.reset();
    if (image.isNull())
        return;
    it->key = key;
    it->image = image;
    Q_EMIT changed();
}

void PdfPagePictures::keep(const QSet<QString> &slots)
{
    for (auto it = m_slots.begin(); it != m_slots.end();) {
        if (slots.contains(it.key())) {
            ++it;
            continue;
        }
        if (it->cancelled)
            it->cancelled->store(true);
        it = m_slots.erase(it);
    }
}

int PdfPagePictures::pending() const
{
    int n = 0;
    for (const Slot &s : m_slots)
        n += s.pending.isEmpty() ? 0 : 1;
    return n;
}

} // namespace brulion::pdfview

// Its moc here, not in brulion_pdfview's one moc file, which the app's entry would link for any of the
// library's QObjects (docs/ATRAMENT.md, E1).
#include "moc_pdfpagepictures.cpp"
