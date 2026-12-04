//! The semantic tree as AccessKit speaks it (docs/ATRAMENT.md D13): a frame's
//! [`AccessibilityTree`] becomes an [`accesskit::TreeUpdate`] (node ids are Atrament's own, the
//! element paths' hashes, so a screen reader follows a node across frames), and an AccessKit
//! [`accesskit::ActionRequest`] becomes the request `Window::perform_accessibility_action` takes.
//! A platform adapter (`accesskit_winit` in atrament-winit: AT-SPI on Linux, UIA on Windows)
//! carries both. A text input's text goes as text runs, one per line, with each character's
//! length, position and width, so its caret and selection are AccessKit's text selection.

use atrament_base::{TextRange, hash_combine};
use atrament_text::{CaretAffinity, TextLayout};

use crate::accessibility::{
    AccessNodeId, AccessibilityAction, AccessibilityActionRequest, AccessibilityNode,
    AccessibilityTree, Live, Role,
};

fn role(r: Role) -> accesskit::Role {
    use accesskit::Role as A;
    match r {
        Role::None | Role::Group => A::Group,
        Role::Window => A::Window,
        Role::Button => A::Button,
        Role::CheckBox => A::CheckBox,
        Role::RadioButton => A::RadioButton,
        Role::Switch => A::Switch,
        Role::Link => A::Link,
        Role::Text => A::Label,
        Role::Heading => A::Heading,
        Role::TextInput => A::TextInput,
        Role::List => A::List,
        Role::ListItem => A::ListItem,
        Role::Image => A::Image,
        Role::ScrollView => A::ScrollView,
        Role::TabList => A::TabList,
        Role::Tab => A::Tab,
        Role::MenuItem => A::MenuItem,
        Role::Separator => A::Splitter,
        Role::ProgressBar => A::ProgressIndicator,
        Role::Slider => A::Slider,
        Role::Dialog => A::Dialog,
        Role::Table => A::Table,
        Role::Row => A::Row,
        Role::Cell => A::Cell,
        Role::ColumnHeader => A::ColumnHeader,
    }
}

fn rect(r: atrament_base::Rect, scale: f32) -> accesskit::Rect {
    let r = r.scaled(scale);
    accesskit::Rect {
        x0: r.left() as f64,
        y0: r.top() as f64,
        x1: r.right() as f64,
        y1: r.bottom() as f64,
    }
}

/// A text run's node id: its input's and its line's.
fn run_id(node: AccessNodeId, line: usize) -> accesskit::NodeId {
    accesskit::NodeId(hash_combine(node, 0x7275_6e00 + line as u64) | 1)
}

/// The text runs of a node with laid-out text (a text input): one per line.
fn text_runs(
    n: &AccessibilityNode,
    layout: &TextLayout,
    scale: f32,
    out: &mut Vec<(accesskit::NodeId, accesskit::Node)>,
) -> Vec<accesskit::NodeId> {
    let text = layout.text();
    let mut ids = Vec::new();
    for (i, line) in layout.lines().iter().enumerate() {
        let end = if i + 1 < layout.lines().len() {
            line.next
        } else {
            text.len()
        };
        let piece = &text[line.start..end];
        let mut node = accesskit::Node::new(accesskit::Role::TextRun);
        node.set_value(piece);
        let mut lengths = Vec::new();
        let mut positions = Vec::new();
        let mut widths = Vec::new();
        for (k, c) in piece.char_indices() {
            let at = line.start + k;
            let x0 = layout.caret_x(at, CaretAffinity::Downstream);
            let x1 = layout.caret_x(at + c.len_utf8(), CaretAffinity::Upstream);
            lengths.push(c.len_utf8() as u8);
            positions.push((x0 - line.x).max(0.0) * scale);
            widths.push((x1 - x0).max(0.0) * scale);
        }
        node.set_character_lengths(lengths);
        node.set_character_positions(positions);
        node.set_character_widths(widths);
        let o = n.text_origin;
        node.set_bounds(rect(
            atrament_base::Rect::from_xywh(o.x + line.x, o.y + line.top, line.width, line.height),
            scale,
        ));
        let id = run_id(n.id, i);
        out.push((id, node));
        ids.push(id);
    }
    ids
}

/// A byte offset of a node's text as an AccessKit text position (its line's run, the character).
fn position(
    n: &AccessibilityNode,
    layout: &TextLayout,
    offset: usize,
) -> Option<accesskit::TextPosition> {
    let lines = layout.lines();
    if lines.is_empty() {
        return None;
    }
    let li = layout.line_index(offset, CaretAffinity::Downstream);
    let line = lines[li];
    let text = layout.text();
    let end = if li + 1 < lines.len() {
        line.next
    } else {
        text.len()
    };
    let at = offset.clamp(line.start, end);
    let character_index = text[line.start..at].chars().count();
    Some(accesskit::TextPosition {
        node: run_id(n.id, li),
        character_index,
    })
}

/// The byte offset of an AccessKit text position in a node's text.
fn offset_of(
    n: &AccessibilityNode,
    layout: &TextLayout,
    p: &accesskit::TextPosition,
) -> Option<usize> {
    let lines = layout.lines();
    let li = (0..lines.len()).find(|&i| run_id(n.id, i) == p.node)?;
    let line = lines[li];
    let text = layout.text();
    let end = if li + 1 < lines.len() {
        line.next
    } else {
        text.len()
    };
    let piece = &text[line.start..end];
    Some(
        line.start
            + piece
                .char_indices()
                .nth(p.character_index)
                .map_or(piece.len(), |(k, _)| k),
    )
}

/// The tree as AccessKit's update: the whole tree (AccessKit keeps what did not change), bounds in
/// device pixels (`scale`), the focus on the focused node (else the root); `window_name` names the
/// root (the window's title) when it has no name of its own.
pub fn tree_update(
    tree: &AccessibilityTree,
    scale: f32,
    window_name: &str,
) -> accesskit::TreeUpdate {
    let id = |n: &AccessibilityNode| accesskit::NodeId(n.id);
    let root = tree.root().map_or(accesskit::NodeId(1), id);
    let mut nodes = Vec::with_capacity(tree.len());
    let mut runs = Vec::new();
    for n in tree.nodes() {
        let mut node = accesskit::Node::new(role(n.role));
        if !n.name.is_empty() {
            node.set_label(n.name.as_str());
        } else if n.role == Role::Window && !window_name.is_empty() {
            node.set_label(window_name);
        }
        if !n.description.is_empty() {
            node.set_description(n.description.as_str());
        }
        if !n.value_text.is_empty() {
            node.set_value(n.value_text.as_str());
        } else if !n.value.is_empty() {
            node.set_value(n.value.as_str());
        } else if n.role == Role::Text && !n.name.is_empty() {
            // Static text's words are its value to AccessKit (its name on AT-SPI, UIA).
            node.set_value(n.name.as_str());
        }
        node.set_bounds(rect(n.bounds, scale));
        let mut children: Vec<accesskit::NodeId> =
            n.children.iter().map(|&c| id(&tree.nodes()[c])).collect();
        let st = &n.states;
        if st.focusable {
            node.add_action(accesskit::Action::Focus);
        }
        for (a, b) in [
            (AccessibilityAction::Click, accesskit::Action::Click),
            (AccessibilityAction::Increment, accesskit::Action::Increment),
            (AccessibilityAction::Decrement, accesskit::Action::Decrement),
            (
                AccessibilityAction::ScrollIntoView,
                accesskit::Action::ScrollIntoView,
            ),
            (AccessibilityAction::SetValue, accesskit::Action::SetValue),
            (
                AccessibilityAction::SetSelection,
                accesskit::Action::SetTextSelection,
            ),
            (
                AccessibilityAction::ReplaceText,
                accesskit::Action::ReplaceSelectedText,
            ),
            (
                AccessibilityAction::ScrollTo,
                accesskit::Action::SetScrollOffset,
            ),
        ] {
            if n.has_action(a) {
                node.add_action(b);
            }
        }
        if n.has_action(AccessibilityAction::ScrollForward) {
            node.add_action(if n.scroll_x && !n.scroll_y {
                accesskit::Action::ScrollRight
            } else {
                accesskit::Action::ScrollDown
            });
        }
        if n.has_action(AccessibilityAction::ScrollBackward) {
            node.add_action(if n.scroll_x && !n.scroll_y {
                accesskit::Action::ScrollLeft
            } else {
                accesskit::Action::ScrollUp
            });
        }
        if st.checkable {
            node.set_toggled(if st.mixed {
                accesskit::Toggled::Mixed
            } else if st.checked {
                accesskit::Toggled::True
            } else {
                accesskit::Toggled::False
            });
        }
        if st.selectable {
            node.set_selected(st.selected);
        }
        if st.expandable {
            node.set_expanded(st.expanded);
        }
        if st.disabled {
            node.set_disabled();
        }
        if n.role == Role::TextInput && !st.editable {
            node.set_read_only();
        }
        if n.role == Role::TextInput && st.multiline {
            node.set_role(accesskit::Role::MultilineTextInput);
        }
        if st.password {
            node.set_role(accesskit::Role::PasswordInput);
        }
        if n.level > 0 {
            node.set_level(n.level as usize);
        }
        if let Some(r) = n.range {
            node.set_numeric_value(r.value as f64);
            node.set_min_numeric_value(r.min as f64);
            node.set_max_numeric_value(r.max as f64);
            if r.step > 0.0 {
                node.set_numeric_value_step(r.step as f64);
            }
        }
        if n.live != Live::Off {
            node.set_live(if n.live == Live::Assertive {
                accesskit::Live::Assertive
            } else {
                accesskit::Live::Polite
            });
        }
        if n.row_index >= 0 {
            node.set_position_in_set(n.row_index as usize + 1);
        }
        if n.row_count >= 0 {
            node.set_size_of_set(n.row_count as usize);
        }
        if n.scrolls {
            let max_x = (n.scroll_content.width - n.scroll_viewport.width()).max(0.0);
            let max_y = (n.scroll_content.height - n.scroll_viewport.height()).max(0.0);
            node.set_scroll_x(n.scroll_offset.x as f64);
            node.set_scroll_x_min(0.0);
            node.set_scroll_x_max(max_x as f64);
            node.set_scroll_y(n.scroll_offset.y as f64);
            node.set_scroll_y_min(0.0);
            node.set_scroll_y_max(max_y as f64);
            node.set_clips_children();
        }
        if n.role == Role::TextInput
            && !st.password
            && let Some(layout) = &n.text_layout
            && layout.text() == n.value
        {
            let ids = text_runs(n, layout, scale, &mut runs);
            children.extend(ids);
            if let (Some(anchor), Some(focus)) = (
                position(n, layout, n.selection.anchor),
                position(n, layout, n.selection.focus),
            ) {
                node.set_text_selection(accesskit::TextSelection { anchor, focus });
            }
        }
        node.set_children(children);
        nodes.push((id(n), node));
    }
    nodes.extend(runs);
    accesskit::TreeUpdate {
        nodes,
        tree: Some(accesskit::TreeInfo {
            toolkit_name: Some("Atrament".into()),
            toolkit_version: Some(env!("CARGO_PKG_VERSION").into()),
            ..accesskit::TreeInfo::new(root)
        }),
        tree_id: accesskit::TreeId::ROOT,
        focus: tree.focused().map_or(root, id),
    }
}

/// An AccessKit action request as the window's: the node and what to do (none: not one
/// Atrament takes, or a node no longer there).
pub fn action_request(
    tree: &AccessibilityTree,
    request: &accesskit::ActionRequest,
) -> Option<(AccessNodeId, AccessibilityActionRequest)> {
    use accesskit::Action as A;
    let target = request.target_node.0;
    // A text run's request goes to its text input.
    let node = tree.find(target).or_else(|| {
        tree.nodes().iter().find(|n| {
            n.text_layout
                .as_ref()
                .is_some_and(|l| (0..l.lines().len()).any(|i| run_id(n.id, i).0 == target))
        })
    })?;
    let mut r = AccessibilityActionRequest::new(match request.action {
        A::Click => AccessibilityAction::Click,
        A::Focus => AccessibilityAction::Focus,
        A::Increment => AccessibilityAction::Increment,
        A::Decrement => AccessibilityAction::Decrement,
        A::ScrollIntoView => AccessibilityAction::ScrollIntoView,
        A::ScrollDown | A::ScrollRight => AccessibilityAction::ScrollForward,
        A::ScrollUp | A::ScrollLeft => AccessibilityAction::ScrollBackward,
        A::SetScrollOffset => AccessibilityAction::ScrollTo,
        A::SetValue => AccessibilityAction::SetValue,
        A::SetTextSelection => AccessibilityAction::SetSelection,
        A::ReplaceSelectedText => AccessibilityAction::ReplaceText,
        _ => return None,
    });
    match &request.data {
        Some(accesskit::ActionData::Value(v)) => {
            r.text = v.to_string();
            if r.action == AccessibilityAction::ReplaceText {
                r.range = node.selection.range();
            }
        }
        Some(accesskit::ActionData::NumericValue(v)) => r.number = *v as f32,
        Some(accesskit::ActionData::SetScrollOffset(p)) => {
            r.offset = atrament_base::Point {
                x: p.x as f32,
                y: p.y as f32,
            }
        }
        Some(accesskit::ActionData::SetTextSelection(s)) => {
            let layout = node.text_layout.as_ref()?;
            r.range = TextRange::new(
                offset_of(node, layout, &s.anchor)?,
                offset_of(node, layout, &s.focus)?,
            );
        }
        _ => {}
    }
    Some((node.id, r))
}
