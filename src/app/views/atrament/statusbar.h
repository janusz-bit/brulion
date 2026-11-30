// StatusBarView — the status bar drawn by Atrament (docs/ATRAMENT.md "The views in Atrament (M3)",
// step 12, the shell's slice 2): ShellStatusBar's thin bar along wide windows' bottom, its items
// given in the look's `items` by the host — the sync state (its dot and words), Vim's mode, the
// view's position and words, the extensions' texts and buttons, the palette's key —, the start's
// from the left, the end's to the right, each at most its share of the bar's width (its text
// elided), an item with nothing to show leaving no gap. AtramentView's model-less kind "statusbar".
//
// The view does nothing itself; it asks through `onAction(action, args)`:
//
//   "activate" {id, extension?}   an active item clicked (or Enter / Space on it): the sync
//                                 center, an extension's item (its extension too), the palette
//
// For screen readers a group named by the look's `label`, a button per active item (its tooltip
// its description), a text per plain one.
#pragma once

#include "lookmap.h"
#include "partrecorder.h"
#include "ui/atrament.h"

#include <QObject>
#include <QString>
#include <QVariantMap>

#include <functional>
#include <optional>
#include <vector>

namespace brulion::views::atr {

struct StatusBarItem {
    QString id, text, icon, tooltip;
    QString name;                                    // its name for screen readers ("": its text)
    QString extension;                               // an extension's item: the extension (told with `activate`)
    std::vector<QString> keys;                       // a shortcut's keys as BKbd's caps before its text (the palette's)
    atrament::Color color = atrament::rgb(0x6e7781); // its text and icon (Theme.fgMuted or a tone's)
    std::optional<atrament::Color> dot;              // the sync state's dot before the words
    bool mono = false;                               // Theme.fontMono (Vim's mode, the position, the words)
    bool bold = false;
    bool active = false; // a click does something: a button
    bool end = false;    // at the bar's end (right)
    float share = 0.25f; // the widest it gets, a share of the bar's width
    static StatusBarItem fromMap(const QVariantMap &item);
};

// ShellStatusBar's look: the theme's tokens, its colour roles, its sizes by name.
struct StatusBarLook {
    ThemeTokens tokens;
    atrament::Color background = atrament::rgb(0xf6f8fa); // Theme.bgSunken
    atrament::Color line = atrament::rgb(0xeaeef2);       // its top line: Theme.borderSubtle (none: transparent)
    atrament::Color hover = atrament::rgba(0x8c959f1f);   // Theme.bgHover
    atrament::Color pressed = atrament::rgba(0x1f23281a); // Theme.bgPressed
    atrament::Color keyFill = atrament::rgb(0xffffff);    // BKbd's cap: Theme.bgElevated
    atrament::Color keyFrame = atrament::rgb(0xd0d7de);   // Theme.borderStrong
    atrament::Color keyText = atrament::rgb(0x6e7781);    // Theme.fgMuted
    float paddingStart = 8;                               // Theme.space2
    float paddingEnd = 12;                                // Theme.space3
    float gap = 12;                                       // between the items (Theme.space3)
    float itemPaddingX = 4;                               // an item's sides (Theme.space1)
    float dotSize = 7;
    float dotGap = 6; // the dot to its words (Theme.space1 + 2)
    float iconGap = 4;
    float keyHeight = 16; // BKbd's small cap
    float hairline = 1;
    QString label; // the group's name ("Status bar")
    std::vector<StatusBarItem> items;
    static StatusBarLook fromMap(const QVariantMap &look);
};

class StatusBarView {
public:
    using Look = StatusBarLook;
    enum class Part { Item };
    static Part partNamed(const QString &name);

    StatusBarView(atrament::Context<StatusBarView> &cx, QObject *model);
    StatusBarView(const StatusBarView &) = delete;
    StatusBarView &operator=(const StatusBarView &) = delete;

    atrament::AnyElement render(atrament::Window &window, atrament::Context<StatusBarView> &cx);
    void setLook(StatusBarLook look, atrament::Context<StatusBarView> &cx);
    const StatusBarLook &look() const { return m_look; }
    std::function<void(const QString &action, const QVariantMap &args)> onAction;
    // (AtramentView's: no rows to show.)
    int currentRow() const { return -1; }
    void revealRow(int, atrament::Context<StatusBarView> &) { }
    // An item by its index in the look's `items`.
    std::optional<atrament::Rect> partBounds(int row, Part part) const { return m_parts.bounds(row, part); }

private:
    atrament::AnyElement itemElement(int index, const StatusBarItem &item, float width);
    atrament::Div itemContent(const StatusBarItem &item) const;
    atrament::Div itemText(const StatusBarItem &item) const;

    StatusBarLook m_look;
    PartRecorder<Part> m_parts;
};

} // namespace brulion::views::atr
