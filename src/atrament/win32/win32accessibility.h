#pragma once
// Atrament's accessibility tree as UI Automation sees it (docs/ATRAMENT.md "M4, Win32"; the tree:
// ui/accessibility.h): each node a UIA fragment of the window's fragment root, its control type,
// its patterns (Invoke, Toggle, Value, RangeValue) and its properties from the node — Narrator,
// NVDA and JAWS read it, Windows' tools (Inspect, Accessibility Insights) show it.
//
//   Window &window = app.openWindow(*host, root);
//   win32::exposeToUiAutomation(*host, window); // the tree is built once a client asks for it
#include "base/geometry.h"
#include "ui/accessibility.h"

#include <array>
#include <cstdint>
#include <optional>
#include <string>
#include <vector>

struct IRawElementProviderSimple;

namespace brulion::atrament {
class PlatformWindow;
class Window;
} // namespace brulion::atrament

namespace brulion::atrament::win32 {

// Answers UI Automation's WM_GETOBJECT for `host` (a Win32Platform window) with `window`'s tree,
// turning its accessibility on when a client first asks; the frames' changes are raised as UIA
// events from then on. `window` must outlive `host`'s use of it (until the App goes).
void exposeToUiAutomation(PlatformWindow &host, Window &window);

// The fragment root UI Automation is handed (its reference the caller's; null before
// exposeToUiAutomation): what a client calls, for tests that call it in process.
IRawElementProviderSimple *uiaRootProvider(PlatformWindow &host);

// --- the pure parts (tested without UI Automation)

// UIA_*ControlTypeId of a role.
long controlTypeOf(Role role);

// The control patterns a node implements.
struct UiaPatterns {
    bool invoke = false;     // pressed (Click), when it does not toggle
    bool toggle = false;     // a checkbox, a switch
    bool value = false;      // a text input's text, or a value that is not a number
    bool rangeValue = false; // a slider, a progress bar
    bool text = false;       // a text input: its text by ranges (TextPattern), for a reader's caret
    bool operator==(const UiaPatterns &) const = default;
};
UiaPatterns patternsOf(const AccessibilityNode &node);

// ToggleState_Off / On / Indeterminate (0, 1, 2) of a checkable node.
int toggleStateOf(const AccessibilityStates &states);

// A node's UIA runtime id: UiaAppendRuntimeId (its window's id first), then the node's id in two
// 31-bit parts (non-negative ints; ids beyond 62 bits share them).
std::array<int, 3> runtimeIdOf(AccessNodeId id);

// A node's UIA automation id: its id in lower-case hex (stable across frames, as the id is).
std::u16string automationIdOf(AccessNodeId id);

// A heading's UIA level (HeadingLevel1 … HeadingLevel9: 80051 …); nullopt for any other node or a
// level outside 1–9.
std::optional<long> headingLevelOf(const AccessibilityNode &node);

// UIA's text units (TextUnit_Character … TextUnit_Document; Format and Page as Paragraph and
// Document) over a field's text: the offsets where each unit starts, sorted, the text's end last.
// Characters are graphemes; words are wordAt's pieces (a space run its own); lines are the layout's
// (each line's start; none given: the text one line); paragraphs end after a line feed.
enum class TextUnitKind : std::uint8_t { Character, Word, Line, Paragraph, Document };
struct TextUnits {
    std::u16string_view text;
    std::vector<int> lineStarts; // the layout's lines' starts (empty: one line)
};
std::vector<int> unitBoundaries(const TextUnits &units, TextUnitKind kind);
// The unit containing `offset` (at the text's end: the last unit, empty for an empty text).
Range unitAt(const TextUnits &units, int offset, TextUnitKind kind);
// The boundary `count` units from the one at or before `offset` (the text's end is one: a step back
// from it reaches the last unit's start), clamped to the text; `moved` says how many units it went
// (negative backwards).
int moveByUnits(const TextUnits &units, int offset, TextUnitKind kind, int count, int &moved);

// A node's bounds (window logical px) on the screen (device px), the client area's top left at
// `clientOrigin`.
Rect screenBounds(Rect bounds, float scale, Point clientOrigin);

} // namespace brulion::atrament::win32
