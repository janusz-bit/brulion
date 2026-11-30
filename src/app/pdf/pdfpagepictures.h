// PdfPagePictures — the PDF viewer's page pictures for a renderer other than Qt Quick's Image (the
// pages drawn by Atrament: docs/ATRAMENT.md "Views of the notebook", PDF): what the image provider
// "pdfview" gives an Image for PdfViewModel's URLs (a page's base picture, its detail picture),
// asked for by the same URL and drawn the same way (PdfViewImageProvider::renderPicture on
// PdfRenderPool's threads, a page before a detail picture), kept per slot while it is shown.
//
//   const QImage image = pictures.picture(u"3/base"_s, model.pageUrl(3), QSize(w, h) * ratio);
//   // null until drawn: changed() then; another URL or size for the slot keeps the last picture
//   // until the new one is there
//   pictures.keep(slotsShown); // the others dropped, their drawing cancelled
//
// A URL that is not the provider's, or one it would not draw (PdfViewImageProvider::pixels): no
// picture, nothing asked. Without a renderer (the browser): nothing is ever drawn.
#pragma once

#include <QHash>
#include <QImage>
#include <QObject>
#include <QSet>
#include <QSize>
#include <QString>
#include <QUrl>

#include <atomic>
#include <memory>

namespace brulion::pdfview {

class PdfPagePictures : public QObject {
    Q_OBJECT

public:
    explicit PdfPagePictures(QObject *parent = nullptr);
    ~PdfPagePictures() override;

    /// The picture of `slot` for `url` (an image://pdfview/… URL) at `pixels` device px — the
    /// request's size as Qt Quick gives a provider (an Image's sourceSize × the screen's ratio).
    /// Drawn when it is not there yet (changed() once it is); meanwhile the slot's last picture.
    QImage picture(const QString &slot, const QUrl &url, QSize pixels);
    /// Whether `slot` shows the picture of `url` at `pixels` (not an older one, not yet drawn).
    bool current(const QString &slot, const QUrl &url, QSize pixels) const;
    /// Only these slots stay; the others' pictures go, their drawing is cancelled.
    void keep(const QSet<QString> &slots);
    /// Slots kept, pictures being drawn (tests).
    int count() const { return int(m_slots.size()); }
    int pending() const;

    /// The provider's id of an image://pdfview/… URL ("" for any other URL).
    static QString idOf(const QUrl &url);

Q_SIGNALS:
    void changed();

private:
    struct Slot {
        QString key;     // what `image` is (URL and size)
        QImage image;
        QString pending; // what is being drawn ("" none)
        std::shared_ptr<std::atomic_bool> cancelled;
    };
    void deliver(const QString &slot, const QString &key, const QImage &image);

    QHash<QString, Slot> m_slots;
    std::shared_ptr<bool> m_alive = std::make_shared<bool>(true);
};

} // namespace brulion::pdfview
