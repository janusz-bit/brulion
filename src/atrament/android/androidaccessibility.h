#pragma once
// Atrament's semantic tree (ui/accessibility.h) as Android's virtual views (docs/ATRAMENT.md "M4,
// step 2"): what AtramentAccessibility (Kotlin, an AccessibilityNodeProvider) puts into an
// AccessibilityNodeInfo, an Android action as Atrament's request, and a frame's changes as the
// AccessibilityEvents TalkBack listens to. Pure: built and tested on every platform.
#include "ui/accessibility.h"

#include <cstdint>
#include <optional>
#include <string>
#include <unordered_map>
#include <vector>

namespace brulion::atrament::droid {

// android.view.accessibility's constants.
namespace a11y {
inline constexpr int HostId = -1; // AccessibilityNodeProvider.HOST_VIEW_ID: the view itself
inline constexpr int ActionFocus = 1, ActionClearFocus = 2, ActionSelect = 4, ActionClick = 16,
                     ActionAccessibilityFocus = 64, ActionClearAccessibilityFocus = 128, ActionScrollForward = 4096,
                     ActionScrollBackward = 8192, ActionSetSelection = 131072, ActionSetText = 2097152,
                     ActionShowOnScreen = 0x01020036, ActionSetProgress = 0x0102003d;
inline constexpr int EventWindowStateChanged = 32, ChangePaneTitle = 8;
inline constexpr int LiveNone = 0, LivePolite = 1, LiveAssertive = 2; // View.ACCESSIBILITY_LIVE_REGION_*
inline constexpr int EventViewClicked = 1, EventViewSelected = 4, EventViewFocused = 8, EventViewTextChanged = 16,
                     EventWindowContentChanged = 2048, EventViewScrolled = 4096, EventViewTextSelectionChanged = 8192;
inline constexpr int ChangeUndefined = 0, ChangeSubtree = 1, ChangeText = 2, ChangeContentDescription = 4,
                     ChangeStateDescription = 64;
inline constexpr int RangeFloat = 1;
} // namespace a11y

// Android's virtual view ids are ints: each of Atrament's node ids gets one, the same for as long
// as the node lives (TalkBack's focus stays on it from frame to frame); the root is the view.
class VirtualIds {
public:
    int idOf(AccessNodeId node, bool isRoot = false);
    std::optional<AccessNodeId> nodeOf(int id) const;
    void forget(AccessNodeId node);

private:
    std::unordered_map<AccessNodeId, int> m_ids;
    std::unordered_map<int, AccessNodeId> m_nodes;
    int m_next = 1;
};

// One AccessibilityNodeInfo's content. Bounds in the view's px (Kotlin adds where the view is).
struct NodeInfo {
    int id = a11y::HostId;
    int parent = a11y::HostId; // (the root's parent: none)
    std::vector<int> children;
    std::u16string className;
    std::u16string text;
    std::u16string contentDescription;
    std::u16string hint;    // a text input's name, shown while it is empty
    std::u16string tooltip; // the node's description
    Rect bounds;            // view px
    bool clickable = false, focusable = false, focused = false, checkable = false, checked = false, enabled = true,
         editable = false, multiline = false, password = false, scrollable = false, selected = false, heading = false,
         visible = true;
    std::vector<int> actions;
    int selectionStart = -1, selectionEnd = -1;
    bool hasRange = false;
    float rangeMin = 0, rangeMax = 0, rangeCurrent = 0;
    int rowCount = -1;               // a list's CollectionInfo
    int rowIndex = -1;               // a list item's CollectionItemInfo
    int columnCount = -1;            // a tab list's tabs (one row of them)
    int columnIndex = -1;            // a tab's place among them
    std::u16string stateDescription; // a slider's or progress bar's value as text ("100 %")
    int liveRegion = a11y::LiveNone; // a live region's politeness
    std::u16string paneTitle;        // a pane's title (setPaneTitle)
};

NodeInfo nodeInfo(const AccessibilityTree &tree, const AccessibilityNode &node, float density, VirtualIds &ids);

// An Android action (and its arguments: ACTION_SET_TEXT's text, ACTION_SET_SELECTION's start and
// end, ACTION_SET_PROGRESS's value) as Atrament's request; nullopt: none of Atrament's (the
// accessibility focus is TalkBack's own).
std::optional<AccessibilityActionRequest> actionRequest(int action, std::u16string_view text, int selectionStart,
                                                        int selectionEnd, float progress);

// An event for TalkBack: its type, the virtual view, its content change types.
struct AndroidEvent {
    int type = 0;
    int id = a11y::HostId;
    int contentChangeTypes = 0;
    bool operator==(const AndroidEvent &) const = default;
};
// A frame's changes as Android's events; nodes gone forget their ids.
std::vector<AndroidEvent> androidEvents(const std::vector<AccessibilityEvent> &events, const AccessibilityTree &tree,
                                        VirtualIds &ids);

} // namespace brulion::atrament::droid
