#pragma once

#include <QByteArray>
#include <QMimeData>
#include <QString>

namespace brulion::platform {

/// The system's clipboard for the C++ that copies and pastes without QClipboard (docs/ATRAMENT.md,
/// E5's first cut: the app's entry without Qt Quick has no QGuiApplication). Installed by who runs
/// the app: the Qt app QClipboard's (platform/qtclipboard.h), the entry one over Atrament's platform
/// (text only), a test that copies the Qt app's. With none installed there is nothing to copy to or
/// paste from — as there was no clipboard without a QGuiApplication before.
class Clipboard {
public:
    /// The clipboard, or X11's selection (the primary: what a middle click pastes).
    enum class Mode { Clipboard, Selection };

    virtual ~Clipboard() = default;

    /// What it holds now (its own), or null.
    virtual const QMimeData *mimeData(Mode mode = Mode::Clipboard) const = 0;
    /// Holds `data` from now on (it owns it).
    virtual void setMimeData(QMimeData *data, Mode mode = Mode::Clipboard) = 0;
    /// Whether the system reads every format as it is set (Android, the browser, Windows), so a
    /// format rendered lazily is rendered at once anyway.
    virtual bool readsAtOnce() const { return false; }
    /// Whether it has the selection (X11's primary).
    virtual bool supportsSelection() const { return false; }
    /// The picture it holds (an image copied in another app: QMimeData's image) as PNG; empty when it
    /// holds none or cannot give it so (the entry's, which carries text: always).
    virtual QByteArray imagePng(Mode mode = Mode::Clipboard) const;

    /// Its text ("" when it holds none).
    QString text(Mode mode = Mode::Clipboard) const;
    /// Holds `text` alone.
    void setText(const QString &text, Mode mode = Mode::Clipboard);
};

/// The installed clipboard, or null.
Clipboard *clipboard();
/// Installs `clipboard` (not owned: it outlives its use; null uninstalls).
void setClipboard(Clipboard *clipboard);

} // namespace brulion::platform
