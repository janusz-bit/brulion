//! What the canvas view's controllers and models tell their owners (the C++ classes' signals as
//! plain values). Each type collects events in emission order; its owner drains them with
//! `take_events()` and replays them as Qt signals (the facade) or checks them in tests.

/// A mouse button (`Qt::MouseButton`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum MouseButton {
    #[default]
    None,
    Left,
    Right,
    Middle,
}

/// Keyboard modifiers held during a pointer or wheel event (`Qt::KeyboardModifiers`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Modifiers {
    pub shift: bool,
    pub ctrl: bool,
    pub meta: bool,
    pub alt: bool,
}

impl Modifiers {
    pub const NONE: Self = Self {
        shift: false,
        ctrl: false,
        meta: false,
        alt: false,
    };
    pub const SHIFT: Self = Self {
        shift: true,
        ctrl: false,
        meta: false,
        alt: false,
    };
    pub const CTRL: Self = Self {
        shift: false,
        ctrl: true,
        meta: false,
        alt: false,
    };
    pub const META: Self = Self {
        shift: false,
        ctrl: false,
        meta: true,
        alt: false,
    };
    pub const ALT: Self = Self {
        shift: false,
        ctrl: false,
        meta: false,
        alt: true,
    };

    /// Shift, Ctrl or Meta (additive selection on click/press).
    pub const fn any_add_modifier(self) -> bool {
        self.shift || self.ctrl || self.meta
    }

    /// Shift or Ctrl (additive selection when starting a rubber band).
    pub const fn any_band_modifier(self) -> bool {
        self.shift || self.ctrl
    }

    /// Ctrl or Meta (wheel zoom).
    pub const fn ctrl_or_meta(self) -> bool {
        self.ctrl || self.meta
    }
}

/// The cursor shape the board requests (`QQuickItem::setCursor` / `unsetCursor`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CursorShape {
    /// No cursor override (`unsetCursor()`).
    #[default]
    Unset,
    Arrow,
    OpenHand,
    ClosedHand,
    SizeAll,
    Cross,
    SizeFDiag,
    SizeBDiag,
    SizeHor,
    SizeVer,
}

/// A change of a list model's rows (`QAbstractItemModel`'s signals).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelEvent<R> {
    /// `modelReset`: every row anew.
    Reset,
    /// `rowsInserted(first, last)`.
    Inserted { first: usize, last: usize },
    /// `rowsRemoved(first, last)`.
    Removed { first: usize, last: usize },
    /// `rowsMoved(first, last, destination)` (destination before the move, as Qt's).
    Moved {
        first: usize,
        last: usize,
        destination: usize,
    },
    /// `dataChanged(first, last, roles)`; empty `roles`: every role.
    Changed {
        first: usize,
        last: usize,
        roles: Vec<R>,
    },
}

/// The roles of [`crate::models::CanvasNodeModel`] (`CanvasNodeModel::Role`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NodeRole {
    NodeId,
    Kind,
    X,
    Y,
    Width,
    Height,
    Color,
    Text,
    File,
    Subpath,
    Url,
    Label,
    Background,
    BackgroundStyle,
    Shape,
    Border,
    Outline,
    TextAlign,
    Selected,
    FileKind,
    FilePath,
    Title,
    Order,
}

impl NodeRole {
    /// The QML role name (`CanvasNodeModel::roleNames()`).
    pub const fn name(self) -> &'static str {
        match self {
            NodeRole::NodeId => "nodeId",
            NodeRole::Kind => "kind",
            NodeRole::X => "nodeX",
            NodeRole::Y => "nodeY",
            NodeRole::Width => "nodeWidth",
            NodeRole::Height => "nodeHeight",
            NodeRole::Color => "cardColor",
            NodeRole::Text => "cardText",
            NodeRole::File => "cardFile",
            NodeRole::Subpath => "subpath",
            NodeRole::Url => "cardUrl",
            NodeRole::Label => "cardLabel",
            NodeRole::Background => "background",
            NodeRole::BackgroundStyle => "backgroundStyle",
            NodeRole::Shape => "cardShape",
            NodeRole::Border => "cardBorder",
            NodeRole::Outline => "cardOutline",
            NodeRole::TextAlign => "cardTextAlign",
            NodeRole::Selected => "selected",
            NodeRole::FileKind => "fileKind",
            NodeRole::FilePath => "filePath",
            NodeRole::Title => "cardTitle",
            NodeRole::Order => "order",
        }
    }
}

/// The roles of [`crate::models::CanvasEdgeModel`] (`CanvasEdgeModel::Role`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EdgeRole {
    EdgeId,
    Path,
    Arrows,
    Color,
    Label,
    LabelX,
    LabelY,
    Selected,
    FromNode,
    ToNode,
}

impl EdgeRole {
    /// The QML role name (`CanvasEdgeModel::roleNames()`).
    pub const fn name(self) -> &'static str {
        match self {
            EdgeRole::EdgeId => "edgeId",
            EdgeRole::Path => "edgePath",
            EdgeRole::Arrows => "arrows",
            EdgeRole::Color => "edgeColor",
            EdgeRole::Label => "edgeLabel",
            EdgeRole::LabelX => "labelX",
            EdgeRole::LabelY => "labelY",
            EdgeRole::Selected => "selected",
            EdgeRole::FromNode => "fromNode",
            EdgeRole::ToNode => "toNode",
        }
    }
}

/// Events emitted by [`crate::models::CanvasNodeModel`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeModelEvent {
    Model(ModelEvent<NodeRole>),
    CountChanged,
}

/// Events emitted by [`crate::models::CanvasEdgeModel`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EdgeModelEvent {
    Model(ModelEvent<EdgeRole>),
    CountChanged,
}

/// Signals emitted by [`crate::editor::CanvasEditor`].
#[derive(Debug, Clone, PartialEq)]
pub enum CanvasEvent {
    HostChanged,
    PathChanged,
    ModifiedChanged,
    HistoryChanged,
    ContentChanged,
    ViewChanged,
    DetailedChanged,
    AnimateChanged,
    SelectionChanged,
    SelectionGeometryChanged,
    HoverChanged,
    GestureChanged,
    PanModeChanged,
    SelectModeChanged,
    EditingNodeChanged,
    HandleRadiusChanged,
    /// Cursor shape changed (`setCursor` / `unsetCursor`).
    CursorChanged(CursorShape),
    /// A click / tap that did not move: on a card ("" none) at `(x, y)` in canvas units.
    Tapped {
        node_id: String,
        x: f64,
        y: f64,
        button: MouseButton,
        modifiers: Modifiers,
    },
    /// A double click / tap: on a card, an edge, or neither (`(x, y)` in canvas units).
    DoubleTapped {
        node_id: String,
        edge_id: String,
        x: f64,
        y: f64,
    },
    /// A right click / long press on a card, an edge, or the canvas (`(x, y)` on screen).
    ContextMenuRequested {
        node_id: String,
        edge_id: String,
        x: f64,
        y: f64,
    },
    /// The wheel over a selected scrollable card: scroll it by `dy`.
    CardScrollRequested {
        node_id: String,
        dy: f64,
    },
    /// A card made by a gesture (an edge dropped on empty canvas) wants its text typed.
    EditRequested {
        node_id: String,
    },
}

/// Signals emitted by [`crate::cards::CanvasCards`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(clippy::enum_variant_names)]
pub enum CardsEvent {
    HostChanged,
    PathChanged,
    PaletteChanged,
    LocaleChanged,
    NowChanged,
    RevisionChanged,
}

/// Signals emitted by [`crate::cards::CanvasCardContent`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(clippy::enum_variant_names)]
pub enum CardContentEvent {
    InputChanged,
    ContentChanged,
}
