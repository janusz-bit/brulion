//! The semantic tree (`ui/accessibility.h`, docs/ATRAMENT.md D13): what the elements say about
//! themselves each frame — role, name, bounds, focus — for screen readers through AccessKit.

use atrament_base::Rect;

use crate::window::FocusHandle;

/// What an element is to a screen reader (a subset of AccessKit's roles).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Role {
    Window,
    Group,
    Button,
    Label,
    Heading,
    List,
    ListItem,
    CheckBox,
}

impl Role {
    pub fn accesskit(self) -> accesskit::Role {
        match self {
            Role::Window => accesskit::Role::Window,
            Role::Group => accesskit::Role::Group,
            Role::Button => accesskit::Role::Button,
            Role::Label => accesskit::Role::Label,
            Role::Heading => accesskit::Role::Heading,
            Role::List => accesskit::Role::List,
            Role::ListItem => accesskit::Role::ListItem,
            Role::CheckBox => accesskit::Role::CheckBox,
        }
    }
}

/// One node of the tree, in paint order (a parent before its children).
#[derive(Clone, Debug, PartialEq)]
pub struct SemanticNode {
    pub role: Role,
    /// The accessible name (a button's label, a text's words).
    pub label: String,
    /// Logical pixels from the window's top-left.
    pub bounds: Rect,
    pub focus: Option<FocusHandle>,
    /// A checkbox's state (none: not a toggle).
    pub toggled: Option<bool>,
    pub parent: Option<usize>,
    pub children: Vec<usize>,
}
