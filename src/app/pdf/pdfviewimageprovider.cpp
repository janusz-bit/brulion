#include "pdfviewimageprovider.h"

#include "pdfpicture.h"

#include "pdfrenderpool.h"

#include "pdfpages.h"

#include <atomic>
#include <memory>

namespace brulion::pdfview {

namespace {

class Response : public QQuickImageResponse {
    Q_OBJECT

public:
    Response() = default;
    QQuickTextureFactory *textureFactory() const override
    {
        return QQuickTextureFactory::textureFactoryForImage(m_image);
    }
    void cancel() override { m_cancelled->store(true); }
    std::shared_ptr<std::atomic_bool> cancelled() const { return m_cancelled; }

    void deliver(const QImage &image)
    {
        m_image = image;
        Q_EMIT finished();
    }

private:
    QImage m_image;
    std::shared_ptr<std::atomic_bool> m_cancelled = std::make_shared<std::atomic_bool>(false);
};

} // namespace

QQuickImageResponse *PdfViewImageProvider::requestImageResponse(const QString &id, const QSize &requestedSize)
{
    auto *response = new Response;
    const PdfPictureRequest request = parsePictureId(id);
    QSize full;
    QRect clip;
    if (!platform::pdfAvailable() || !picturePixels(request, requestedSize, &full, &clip)) {
        // (Queued: Qt connects to finished() after this returns.)
        QMetaObject::invokeMethod(response, [response] { response->deliver(QImage()); }, Qt::QueuedConnection);
        return response;
    }
    const std::shared_ptr<std::atomic_bool> cancelled = response->cancelled();
    // (Alive until it has finished: Qt deletes a response only after finished(), cancelled or not.)
    PdfRenderPool::start(
            [request, full, clip, cancelled, response] {
                const QImage image = renderPicture(request, full, clip, *cancelled);
                // finished() must come also for a cancelled response (Qt waits for it).
                QMetaObject::invokeMethod(
                        response, [response, image] { response->deliver(image); }, Qt::QueuedConnection);
            },
            clip.isEmpty() ? PdfRenderPool::Page : PdfRenderPool::Detail);
    return response;
}

} // namespace brulion::pdfview

#include "pdfviewimageprovider.moc"
