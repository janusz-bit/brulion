// BottomNavView — the phone's bottom navigation drawn by Atrament (docs/ATRAMENT.md "The views in
// Atrament (M3)", step 12, the shell's first slice): ShellBottomNav's floating capsule held off the
// screen's sides, its items — the views' tabs and the extensions' buttons that fit, given in the
// look's `items` by the host (their id, title, icon, whether current, a badge's count, an
// extension's name) — side by side: the current one an accent pill with its name beside the icon,
// the others its icon in at least a touch target's width, sharing the rest. AtramentView's
// model-less kind "bottomnav".
//
// The view does nothing itself; it asks through `onAction(action, args)`:
//
//   "open"     {id, current}     a view's tab tapped (current: the Journal's opens today)
//   "activate" {extension, id}   an extension's button tapped
//   "capture"  {}                the capture button tapped (the new look: an item with `capture`)
//
// For screen readers a tab list named by the look's `label`, a tab each named by its title, the
// current one selected.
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

struct BottomNavItem {
    QString id, title, icon;
    bool current = false;
    int badge = 0;     // a count at the icon's corner (the flashcards to study); 0: none
    QString extension; // an extension's button: its extension's name ("": a view's tab)
    bool capture = false; // the capture button (the new look): drawn after the capsule, not a tab
    static BottomNavItem fromMap(const QVariantMap &item);
};

// ShellBottomNav's look: the theme's tokens, its colour roles, the capsule's sizes by name.
struct BottomNavLook {
    ThemeTokens tokens;
    atrament::Color background = atrament::rgb(0xffffff);   // Theme.bg: around the capsule
    atrament::Color elevated = atrament::rgb(0xffffff);     // Theme.bgElevated: the capsule
    atrament::Color borderSubtle = atrament::rgb(0xeaeef2); // Theme.borderSubtle: its edge
    atrament::Color accentBg = atrament::rgba(0x3b5bdb1f);  // Theme.accentBg: the current pill
    atrament::Color accentText = atrament::rgb(0x3b5bdb);   // Theme.accentText: its icon and name
    atrament::Color muted = atrament::rgb(0x6e7781);        // Theme.fgMuted: the others' icons
    atrament::Color pressed = atrament::rgba(0x1f23281a);   // Theme.bgPressed
    atrament::Color hover = atrament::rgba(0x8c959f1f);     // Theme.bgHover
    atrament::Color badge = atrament::rgb(0x3b5bdb);        // Theme.accentSolid: a badge's ground
    atrament::Color onBadge = atrament::rgb(0xffffff);      // Theme.fgOnAccent: its count
    // The new look's nav pill (DESIGN.md "Nav pill"): every item its icon over its `nameSize` name,
    // the current one a capsule of `current` (Layer 4) with its icon and name in `currentText` (ink).
    bool named = false;
    float nameSize = 11;
    atrament::Color current = atrament::rgb(0xd8dde4);     // Theme.bgElevated2 (Layer 4)
    atrament::Color currentText = atrament::rgb(0x1f2328); // Theme.fg (ink)
    // Its capture button (DESIGN.md "capture-button"): a `captureSize` circle in `capture` with
    // its icon in `onCapture`, `captureGap` after the capsule.
    atrament::Color capture = atrament::rgb(0xb8461c);   // Theme.accentSolid (coral)
    atrament::Color onCapture = atrament::rgb(0xffffff); // Theme.fgOnAccent
    float captureSize = 56, captureGap = 8;
    float capsuleHeight = 56, sideMargin = 14, topMargin = 2, bottomMargin = 6;
    float innerPadding = 5, itemGap = 2, minItemWidth = 48; // a touch target (Material's 48)
    float pillPaddingX = 14, iconGap = 8;
    float hairline = 1; // the capsule's edge
    // A badge (BBadge's count): its height (taller on touch), its sides, how far it hangs over the
    // icon's top right corner; a count above badgeMax shows as "99+".
    float badgeHeight = 18, badgeTouchHeight = 20, badgePaddingX = 6, badgeOffset = 6;
    int badgeMax = 99;
    float bottomInset = 0; // the system's navigation bar under the bar (the safe area)
    QString label;         // the tab list's name ("Navigation")
    std::vector<BottomNavItem> items;
    static BottomNavLook fromMap(const QVariantMap &look);
};

class BottomNavView {
public:
    using Look = BottomNavLook;
    enum class Part { Capsule, Item, Badge, Name };
    static Part partNamed(const QString &name);

    BottomNavView(atrament::Context<BottomNavView> &cx, QObject *model);
    BottomNavView(const BottomNavView &) = delete;
    BottomNavView &operator=(const BottomNavView &) = delete;

    atrament::AnyElement render(atrament::Window &window, atrament::Context<BottomNavView> &cx);
    void setLook(BottomNavLook look, atrament::Context<BottomNavView> &cx);
    const BottomNavLook &look() const { return m_look; }
    std::function<void(const QString &action, const QVariantMap &args)> onAction;
    // How tall the bar is: the capsule, its margins, the system's bar under it (the host's height).
    float preferredHeight() const;
    std::function<void(float height)> onContentHeight;

    // (AtramentView's: no rows to show.)
    int currentRow() const { return -1; }
    void revealRow(int, atrament::Context<BottomNavView> &) { }
    // A part: the capsule (row −1), an item or its badge by the item's index.
    std::optional<atrament::Rect> partBounds(int row, Part part) const { return m_parts.bounds(row, part); }

private:
    atrament::AnyElement itemElement(int index, const BottomNavItem &item);
    atrament::Div pillItem(int index, const BottomNavItem &item);
    atrament::Div namedItem(int index, const BottomNavItem &item);
    atrament::Div iconWithBadge(int index, const BottomNavItem &item, atrament::Color colour);
    atrament::AnyElement captureButton(int index, const BottomNavItem &item);
    atrament::AnyElement badge(int index, int count);
    void act(const QString &action, const QVariantMap &args) const;

    BottomNavLook m_look;
    PartRecorder<Part> m_parts;
};

} // namespace brulion::views::atr
