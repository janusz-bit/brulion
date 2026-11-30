#pragma once
// Controls (docs/ATRAMENT.md "The views in Atrament (M3)", step 8): a switch, a segmented choice
// and a slider, as the app's BSwitch, BSegmented and slider rows have them — free functions
// building a Div, each its own accessibility node with its keys and the pointer, in a look of the
// theme's colours. The value is the caller's: a control draws the value it is given and asks for a
// change through its callback (the caller changes its state and draws again). Focus is the
// caller's too: `.trackFocus(handle)` on the control's Div gives it the keys (a press focuses it).
//
//   switchControl(u"sync", s.sync, u"Sync in the background", cx.listener([](S &s, bool on, Window &,
//                 Context<S> &cx) { s.sync = on; cx.notify(); })).trackFocus(s.syncFocus)
#include "base/function.h"
#include "ui/div.h"

#include <chrono>
#include <optional>
#include <span>
#include <string>
#include <string_view>

namespace brulion::atrament {

// The theme's colours and sizes for controls (the app's Theme by name in the QML host).
struct ControlLook {
    Color text = rgb(0x1f2328);         // Theme.fg
    Color muted = rgb(0x6e7781);        // a switch's description: Theme.fgMuted
    Color trackOff = rgb(0x8c959f);     // a switch off: Theme.borderControl
    Color trackOn = rgb(0x3b5bdb);      // on: Theme.link
    Color knob = rgb(0xffffff);         // Theme.switchThumb
    Color band = rgb(0xf0f2f4);         // a segmented choice's band: Theme.bgSunken
    Color bandBorder = rgb(0xeaeef2);   // Theme.borderSubtle
    Color raised = rgb(0xffffff);       // the selected segment: Theme.bgElevated
    Color raisedBorder = rgb(0xd0d7de); // Theme.border
    Color rail = rgb(0xd0d7de);         // a slider's track
    Color fill = rgb(0x3b5bdb);         // its part up to the value, its thumb's ring
    float textSize = 14;                // Theme.textBase
    float smallSize = 12;               // a switch's description: Theme.textSm
    float radius = 8;                   // Theme.radius
    float controlHeight = 34;           // a segmented choice's band: Theme.controlHeight (dense 30)
    bool touch = false;                 // a finger's sizes (Theme.touchUi: at least 44)
    float titleBarHeight = 46;          // a client-side title bar (GNOME's header bar)
    float titleButtonSize = 24;         // its round buttons
    float titleBarPadding = 10;         // its sides' room
    float titleButtonGap = 8;           // between its buttons
    float titleGap = 10;                // between the title and the buttons
};

using ToggleListener = Fn<void(bool on, Window &, App &)>;
using ChoiceListener = Fn<void(int index, Window &, App &)>;
using ValueListener = Fn<void(float value, Window &, App &)>;
using CloseListener = Fn<void(Window &, App &)>;

// A row: `label` at its start, the track at its end (34 × 20; a finger's 40 × 24), the knob at the
// end of the state with a check (on) or a cross (off) in it. A click — Space and Enter too, once
// focused (a focused Div's keyboard click) — asks for the other state; for screen readers a switch
// named by its label, checked when on.
Div switchControl(ElementId id, bool on, std::u16string_view label, ToggleListener onChange,
                  const ControlLook &look = {});
// The same with `description` below the label (a settings row's: muted, smaller, wrapped; the
// node's description), the track centred on both; `leading` (an icon, BSwitch's iconName) before
// the words.
Div switchControl(ElementId id, bool on, std::u16string_view label, std::u16string_view description,
                  ToggleListener onChange, const ControlLook &look = {}, AnyElement leading = {});

// A check box: `label` beside an 18-px box (a finger's 22; BCheckBox's), filled in the switch's on colour with a
// check when checked, framed in its off colour when not. A click — Space and Enter too, once
// focused — asks for the other state; for screen readers a check box named by its label.
Div checkBox(ElementId id, bool checked, std::u16string_view label, ToggleListener onChange,
             const ControlLook &look = {});

// A segment's icon, drawn before its word: `icon(index)` (an empty element: that segment has none).
using SegmentIcon = Fn<AnyElement(int index)>;

// The options as segments on a band, `selected` raised. A click on another asks for it, ← / →
// for the one beside, Home / End the first / last; for screen readers a tab list named by `label`,
// its tabs the options, the selected one selected. `icon` (optional) puts an icon before a word.
Div segmented(ElementId id, std::span<const std::u16string> options, int selected, std::u16string_view label,
              ChoiceListener onSelect, const ControlLook &look = {}, const SegmentIcon &icon = {});

// A track from `min` to `max` filled up to `value`, its thumb there. A press on it asks for the
// value under the pointer, a drag goes on asking (on steps of `step`, 0: none; clamped to the
// ends); ← / ↓ and → / ↑ a step, PageDown / PageUp ten, Home / End the ends. For screen readers a
// slider named by `label` with its range, Increment, Decrement and SetValue, its value said as
// `valueText` (the words a label beside it shows: "100 %"; empty: sliderValueText()).
Div slider(ElementId id, float value, float min, float max, float step, std::u16string_view label,
           ValueListener onChange, const ControlLook &look = {}, std::u16string_view valueText = {});
// A slider's value as words when it has none of its own: the number with as many decimals as its
// step has (at most three; no step: two), without trailing zeros ("40", "0.5", "1.02").
std::u16string sliderValueText(float value, float step);

// The slider's value at window x `x` over a track's bounds (pure; on a step from `min`, clamped).
float sliderValueAt(float x, Rect track, float min, float max, float step);
// How far along the track `value` is (0–1; an empty range: 0).
float sliderShare(float value, float min, float max);
// The value a key asks for ("left" / "down" a step, "right" / "up" one more, "pagedown" /
// "pageup" ten, "home" / "end" the ends; a step ≤ 0: a hundredth of the range), on a step and
// clamped; nullopt: not one of those keys.
std::optional<float> sliderAfterKey(std::u16string_view key, float value, float min, float max, float step);
// `value` on the nearest step from `min` (step ≤ 0: as it is), clamped to [min, max].
float steppedValue(float value, float min, float max, float step);
// The segment a key picks from `selected` of `count` ("left", "right", "home", "end"); −1: not one
// of those keys.
int segmentAfterKey(std::u16string_view key, int selected, int count);

// A client-side title bar's words for screen readers (the app's: Atrament has none of its own).
struct TitleBarWords {
    std::u16string minimize = u"Minimize";
    std::u16string maximize = u"Maximize";
    std::u16string restore = u"Restore";
    std::u16string close = u"Close";
};
// A window's own title bar where the system draws none (PlatformWindow::decorations() Client:
// GNOME, weston): `title` centred over the window, `buttons` on their sides
// (PlatformWindow::titleBarButtons()), the rest of it the drag area — a press there moves the
// window (startMove), a double click maximizes or restores it (`maximized`: isMaximized() as the
// caller renders); minimize and maximize ask the platform, close calls `onClose` (closing is the
// app's to decide). For screen readers a group named by the title, a button each.
Div titleBar(ElementId id, std::u16string_view title, const TitleBarButtons &buttons, bool maximized,
             CloseListener onClose, const TitleBarWords &words = {}, const ControlLook &look = {});
// The window's edges and corners around `content`, `width` inside the window (a corner `corner`
// square): a press there starts the system's resize from that edge (startResize) — a client-side
// decorated window's frame.
Div windowEdges(Div content, float width = 6, float corner = 12);

// BSpinner: a faint ring and an arc of 100° on it turning once in 850 ms, `size` across, centred
// at `c`, as it stands at `now` (the platform's clock: App::platform().now()). Whoever draws it asks
// for a frame again soon (every 33 ms) while it is shown. With animations off (Window::appearance()'s
// reducedMotion) it stands still, the arc from the top, whatever `now` is.
void paintSpinner(Window &w, Point c, float size, Color color, std::chrono::steady_clock::time_point now);

} // namespace brulion::atrament
