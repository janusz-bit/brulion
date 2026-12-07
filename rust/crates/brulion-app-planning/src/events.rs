//! What a list model tells its view: `QAbstractItemModel`'s signals as values (the editor's
//! `ModelEvent`, generic over the model's role enum). A model collects them; its owner takes them
//! with `take_events()` and replays them in order as `beginInsertRows` … `endInsertRows`,
//! `dataChanged` and so on (the facade), or checks them against the rows a view knows (the tests'
//! `ViewMirror`).

/// A change of a list model's rows.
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
    /// `dataChanged(first, last, roles)`; no roles: every role.
    Changed {
        first: usize,
        last: usize,
        roles: Vec<R>,
    },
}
