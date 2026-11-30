// ToastsView — the toasts drawn by Atrament (docs/ATRAMENT.md "The views in Atrament (M3)", step 12,
// the shell's slice 3): BToastHost's stack, its toasts given in the look by the host (which keeps
// their model, timers and signals) — BToast's pill each: the inverse surface, the kind's icon in its
// colour, the message (plain text, up to four lines), the action's words, a close button —, stacked
// up from the bottom (newest at the bottom), or one at the top (`atTop`). The view is as large as
// its stack (its height told: the host sizes and places it). AtramentView's model-less kind
// "toasts".
//
// The view does nothing itself; it asks through `onAction(action, args)`:
//
//   "action" {id}        the toast's action pressed (Undo…)
//   "close"  {id}        its close button pressed
//   "hover"  {id, on}    the pointer over it or gone (the host pauses its timer)
//
// For screen readers each toast a group named by its words, its buttons buttons (the host
// announces a new toast itself).
#pragma once

#include "lookmap.h"
#include "partrecorder.h"
#include "ui/atrament.h"

#include <QString>
#include <QVariantMap>

#include <functional>
#include <optional>
#include <vector>

namespace brulion::views::atr {

struct ToastItem {
    QString id; // the host's toast id (a number), as words: told back as it came
    QString text;
    QString kind; // "info" (also ""), "success", "warning", "error"
    QString actionText;
    static ToastItem fromMap(const QVariantMap &item);
};

// BToast's look: the theme's tokens, its colours by role, its sizes by name.
struct ToastsLook {
    ThemeTokens tokens;
    atrament::Color surface = atrament::rgb(0x1f2328);    // Theme.bgInverse
    atrament::Color text = atrament::rgb(0xffffff);       // Theme.fgInverse
    atrament::Color action = atrament::rgb(0x9fc3e6);     // BToast's actionColor
    atrament::Color hover = atrament::rgba(0xffffff1a);   // fgInverse at 0.10
    atrament::Color pressed = atrament::rgba(0xffffff29); // fgInverse at 0.16
    atrament::Color info = atrament::rgb(0x9fc3e6);       // the kinds' icons (BToast's iconColor)
    atrament::Color success = atrament::rgb(0x7fcb98);
    atrament::Color warning = atrament::rgb(0xf2b33d);
    atrament::Color error = atrament::rgb(0xef7a6f);
    float maxWidth = 480;
    float gap = 8;        // between toasts (Theme.space2)
    float minHeight = 44; // (touch 52)
    float paddingStart = 14;
    float paddingEnd = 6; // (the close button's own room)
    float paddingY = 7;
    float iconGap = 10;
    float trailingGap = 8;
    float buttonHeight = 32;       // the action's and the close button's (touch: the touch target)
    float lineHeight = 20;         // the message's (Theme.lineHeightPx(textBase, 1.4))
    bool compact = false;          // as wide as the view (phones)
    bool atTop = false;            // newest at the top
    QString dismiss;               // the close button's name ("Dismiss")
    std::vector<ToastItem> toasts; // newest first
    static ToastsLook fromMap(const QVariantMap &look);
};

class ToastsView {
public:
    using Look = ToastsLook;
    enum class Part { Toast, Action, Close };
    static Part partNamed(const QString &name);

    ToastsView(atrament::Context<ToastsView> &cx, QObject *model);
    ToastsView(const ToastsView &) = delete;
    ToastsView &operator=(const ToastsView &) = delete;

    atrament::AnyElement render(atrament::Window &window, atrament::Context<ToastsView> &cx);
    void setLook(ToastsLook look, atrament::Context<ToastsView> &cx);
    const ToastsLook &look() const { return m_look; }
    std::function<void(const QString &action, const QVariantMap &args)> onAction;
    // The stack's height, told after each frame it changed (the host's height for the view).
    std::function<void(float height)> onContentHeight;

    // (AtramentView's: no rows to show.)
    int currentRow() const { return -1; }
    void revealRow(int, atrament::Context<ToastsView> &) { }
    // A toast's part by its index in the look's `toasts`.
    std::optional<atrament::Rect> partBounds(int row, Part part) const { return m_parts.bounds(row, part); }

private:
    atrament::AnyElement toast(int index, const ToastItem &item, float width);
    atrament::Div trailing(int index, const ToastItem &item);
    void act(const QString &action, QVariantMap args) const;
    void tellHeight(float height);

    ToastsLook m_look;
    PartRecorder<Part> m_parts;
    float m_toldHeight = -1;
};

} // namespace brulion::views::atr
