// MediaScreenView — the screen of a sound or a video opened as a page, drawn by Atrament (docs/ATRAMENT.md
// "Views of the notebook", Sounds and videos): ContentMediaView.qml's screen — a video's poster with
// the play button until it plays, then the player's frames (the spinner while it loads), on black;
// a sound's icon on the sunken card (the accent while it plays), "This file cannot be played on this
// device." under it when the player could not read it — over the app's one player (the editor's
// MediaSource, as the page's cards: paintMediaScreen, MediaCardState). A click plays or pauses it
// (from the route's fragment). The bar, MediaControls, the references and full screen stay QML.
// AtramentView's model-less kind "mediascreen": the look's map brings the file (path, video by its
// name, the fragment's start and end) and the theme's colours; AtramentView gives it the player.
#pragma once

#include "lookmap.h"
#include "mediasource.h"
#include "ui/atrament.h"

#include <QObject>
#include <QString>
#include <QVariantMap>

#include <functional>
#include <memory>
#include <optional>

namespace brulion::editor::atr {
class PictureCache;
}

namespace brulion::views::atr {

struct MediaScreenLook {
    atrament::Color card = atrament::rgb(0xf3f1ec);       // Theme.bgSunken (a sound's)
    atrament::Color border = atrament::rgba(0x1f232814);  // Theme.borderSubtle
    atrament::Color playing = atrament::rgb(0x3b5bdb);    // Theme.accent
    atrament::Color icon = atrament::rgb(0x8c959f);       // Theme.fgFaint
    atrament::Color muted = atrament::rgb(0x57606a);      // Theme.fgMuted (BText "muted")
    float radius = 14;                                    // Theme.radiusLg
    float iconSize = 48;
    float textSize = 14;                                  // BText's
    QString path;
    QString name;        // the file's name (screen readers)
    QString failedText;  // "This file cannot be played on this device." (qsTr)
    bool videoKind = false;
    double startMs = -1, endMs = -1;
    std::u16string uiFamily;

    static MediaScreenLook fromMap(const QVariantMap &look);
};

class MediaScreenView {
public:
    using Look = MediaScreenLook;
    enum class Part { Screen };
    static Part partNamed(const QString &) { return Part::Screen; }

    MediaScreenView(atrament::Context<MediaScreenView> &cx, QObject *);
    ~MediaScreenView();
    MediaScreenView(const MediaScreenView &) = delete;
    MediaScreenView &operator=(const MediaScreenView &) = delete;

    atrament::AnyElement render(atrament::Window &window, atrament::Context<MediaScreenView> &cx);
    void setLook(MediaScreenLook look, atrament::Context<MediaScreenView> &cx);
    const MediaScreenLook &look() const { return m_look; }
    // The app's player (AtramentView's; a fake in the tests).
    void setMediaSource(std::shared_ptr<editor::atr::MediaSource> source, atrament::Context<MediaScreenView> &cx);

    std::function<void(const QString &action, const QVariantMap &args)> onAction;

    // What the screen shows now (the card's state over the player).
    editor::atr::MediaCardState card() const;
    std::optional<atrament::Rect> screenBounds() const { return m_screen; }

    // AtramentView's views (EntityViews): the screen is the one part.
    std::optional<atrament::Rect> partBounds(int, Part) const { return m_screen; }
    int currentRow() const { return 0; }
    void revealRow(int, atrament::Context<MediaScreenView> &) { }

private:
    void paint(atrament::Rect bounds, atrament::Window &window);
    void paintSound(atrament::Rect bounds, atrament::Window &window, const editor::atr::MediaCardState &c);

    std::shared_ptr<editor::atr::MediaSource> m_source;
    std::shared_ptr<editor::atr::PictureCache> m_pictures;
    int m_subscription = 0;
    MediaScreenLook m_look;
    std::optional<atrament::Rect> m_screen;
    QString m_videoShown; // the video whose frames this view asked for
    atrament::App *m_app = nullptr;
    atrament::EntityId m_id{};
};

} // namespace brulion::views::atr
