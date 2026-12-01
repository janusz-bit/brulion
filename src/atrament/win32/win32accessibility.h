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
#include <span>
#include <string>
#include <variant>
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
    bool text = false;       // a text input's or a text node's text by ranges (TextPattern): a reader's caret
    bool expandCollapse = false; // a node that expands (a "more" button, a folded section)
    bool selectionItem = false;  // a node that can be selected (a tab, a list's row)
    bool scroll = false;         // a node whose content scrolls
    bool operator==(const UiaPatterns &) const = default;
};
UiaPatterns patternsOf(const AccessibilityNode &node);

// The text TextPattern reads: a text input's value, a text node's text (its name); "" for others.
std::u16string_view shownText(const AccessibilityNode &node);

// ToggleState_Off / On / Indeterminate (0, 1, 2) of a checkable node.
int toggleStateOf(const AccessibilityStates &states);

// ExpandCollapseState_Collapsed / Expanded (0, 1) of an expandable node.
int expandCollapseStateOf(const AccessibilityStates &states);

// UIA_ScrollPatternNoScroll (mingw-w64's headers have none).
constexpr double kNoScroll = -1;

// One axis of a scrolling node as the Scroll pattern tells it: the percent scrolled (0–100;
// kNoScroll when it does not scroll along it) and the part shown in percent
// of the content (100 when it does not).
struct ScrollAxis {
    bool scrollable = false;
    double percent = kNoScroll;
    double viewSize = 100;
};
ScrollAxis scrollAxisOf(const AccessibilityNode &node, bool horizontal);
// The content offset at those percents (kNoScroll: that axis where it is).
Point scrollOffsetFor(const AccessibilityNode &node, double horizontalPercent, double verticalPercent);
// How far one of Scroll's amounts (ScrollAmount_*) moves along an axis showing `viewport` px: a
// page, a tenth of one, or nothing; negative for a decrement.
float scrollStep(int amount, float viewport);

// A node's UIA runtime id: UiaAppendRuntimeId (its window's id first), then the node's id in two
// 31-bit parts (non-negative ints; ids beyond 62 bits share them).
std::array<int, 3> runtimeIdOf(AccessNodeId id);

// A node's UIA automation id: its id in lower-case hex (stable across frames, as the id is).
std::u16string automationIdOf(AccessNodeId id);

// A heading's UIA level (HeadingLevel1 … HeadingLevel9: 80051 …); nullopt for any other node or a
// level outside 1–9.
std::optional<long> headingLevelOf(const AccessibilityNode &node);

// UIA's text units (TextUnit_Character … TextUnit_Document; Page as Document) over a field's text:
// the offsets where each unit starts, sorted, the text's end last. Characters are graphemes; formats
// are the runs of one look (attributeRuns'); words are wordAt's pieces (a space run its own); lines
// are the layout's (each line's start; none given: the text one line); paragraphs end after a line
// feed.
enum class TextUnitKind : std::uint8_t { Character, Format, Word, Line, Paragraph, Document };
struct TextUnits {
    std::u16string_view text;
    std::vector<int> lineStarts;   // the layout's lines' starts (empty: one line)
    std::vector<int> formatStarts; // the runs' starts (empty: one run)
};
std::vector<int> unitBoundaries(const TextUnits &units, TextUnitKind kind);
// The unit containing `offset` (at the text's end: the last unit, empty for an empty text).
Range unitAt(const TextUnits &units, int offset, TextUnitKind kind);
// The boundary `count` units from the one at or before `offset` (the text's end is one: a step back
// from it reaches the last unit's start), clamped to the text; `moved` says how many units it went
// (negative backwards).
int moveByUnits(const TextUnits &units, int offset, TextUnitKind kind, int count, int &moved);

// --- text attributes (TextPattern's GetAttributeValue and FindAttribute; textAttributesAt's)

// A node's laid-out text as runs of one look, in order (textAttributesAt's ranges); none without.
std::vector<TextAttributes> attributeRuns(const AccessibilityNode &node, const FontCollection &fonts);

// What UIA is told of a run for `attribute` (a UIA_*AttributeId): FontName (the face's family),
// FontSize (points: logical px at 96 dpi), FontWeight, IsItalic, ForegroundColor (a COLORREF,
// 0x00BBGGRR), UnderlineStyle and StrikethroughStyle (TextDecorationLineStyle_Single or _None);
// nullopt for an attribute not reported.
using UiaAttributeValue = std::variant<std::u16string, double, long, bool>;
std::optional<UiaAttributeValue> uiaAttribute(const TextAttributes &run, int attribute);

// `attribute` over `range` of the runs (a degenerate range: the run at it, at the text's end the
// last): one value, `mixed` when the runs differ, neither when it is not reported or there is no text.
struct RangeAttribute {
    std::optional<UiaAttributeValue> value;
    bool mixed = false;
};
RangeAttribute attributeOver(std::span<const TextAttributes> runs, Range range, int attribute);

// The first run in `range` (the last when `backward`) whose `attribute` is `value`, cut to the
// range; nullopt when none is.
std::optional<Range> findAttribute(std::span<const TextAttributes> runs, Range range, int attribute,
                                   const UiaAttributeValue &value, bool backward);

// UIA's LiveSetting (Off, Polite, Assertive: 0, 1, 2) of a live region's politeness.
long liveSettingOf(Live live);

// What the Value pattern gives: a slider's value in words when it has them (valueText: "100 %"),
// else the node's value. (A slider has Value only when its words are more than a number.)
std::u16string_view valueOf(const AccessibilityNode &node);

// One call to UI Automation an event of the tree makes: an automation event, a property's new
// value, or a notification (its text: a pane's title).
struct UiaEventCall {
    enum class Kind : std::uint8_t { Event, Property, Notification };
    Kind kind = Kind::Event;
    int id = 0;              // the event's or the property's UIA id (a notification: 0)
    UiaAttributeValue value; // a property's new value; a notification's text
};
// The calls an event of `node` makes (the tree's structure changes are the provider's own).
std::vector<UiaEventCall> uiaEventsFor(const AccessibilityEvent &event, const AccessibilityNode &node);

// A node's bounds (window logical px) on the screen (device px), the client area's top left at
// `clientOrigin`.
Rect screenBounds(Rect bounds, float scale, Point clientOrigin);

} // namespace brulion::atrament::win32
