#pragma once
// Atrament's accessibility tree as the page's hidden DOM (docs/ATRAMENT.md D13, "M4, the browser"):
// the browser's screen readers (NVDA, JAWS, VoiceOver, TalkBack in Chrome, Orca) read the page's
// DOM, so every node becomes an element with its ARIA role, name, states and place over the
// canvas, and their clicks and focus come back as accessibility actions. The pure half: the
// snapshot the page's script mirrors, and node ids as the DOM keeps them.
#include "ui/accessibility.h"

#include <optional>
#include <string>
#include <string_view>

namespace brulion::atrament::web {

// The ARIA role of a node; empty for static text (the text itself) and for a node of no role.
std::string_view ariaRole(Role role);

// The tree, one line per node in pre-order (`\n` after each), its fields separated by tabs, a
// field's own tab, newline and backslash written as `\t`, `\n`, `\\`:
//
//   id  parent  role  flags  x  y  width  height  level  value-now  min  max  name  value
//
// ids as domNodeId (the root's parent empty); flags one letter each: f focusable, F focused,
// s selectable, S selected, c checkable, C checked, m mixed, d disabled, e expandable, E expanded,
// t editable, M multiline, p password, o offscreen, r a range (value-now, min, max); bounds in
// window px, rounded; level a heading's (0: none). Empty for an empty tree.
std::u16string domSnapshot(const AccessibilityTree &tree);

// A node's id as the DOM keeps it (hexadecimal: a JavaScript number has 53 bits) and back; nullopt
// for anything else (and for 0, no node).
std::u16string domNodeId(AccessNodeId id);
std::optional<AccessNodeId> nodeIdFromDom(std::u16string_view text);

} // namespace brulion::atrament::web
