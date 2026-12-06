//! What a list model tells its view: `QAbstractItemModel`'s signals and the models' own property
//! signals as values, and the trait a test's `ViewMirror` reads a model through.

/// The roles of a `dataChanged`: every role (Qt's empty list) or some, as indices into the
/// model's [`ListView::role_names`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Roles {
    All,
    Some(Vec<usize>),
}

impl Roles {
    pub fn is_all(&self) -> bool {
        matches!(self, Roles::All)
    }

    /// Whether `role` is among them (always for `All`).
    pub fn has(&self, role: usize) -> bool {
        match self {
            Roles::All => true,
            Roles::Some(list) => list.contains(&role),
        }
    }
}

/// A change a model reports, in the order the C++ emits them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelEvent {
    /// `modelReset`: every row anew.
    Reset,
    /// `rowsInserted(first, last)`.
    Inserted { first: usize, last: usize },
    /// `rowsRemoved(first, last)`.
    Removed { first: usize, last: usize },
    /// `rowsMoved(first, last, destination)` (the destination as before the move, as Qt's).
    Moved {
        first: usize,
        last: usize,
        destination: usize,
    },
    /// `dataChanged(first, last, roles)`.
    Changed {
        first: usize,
        last: usize,
        roles: Roles,
    },
    /// `countChanged`: the number of rows differs from the one last told.
    CountChanged,
    /// A property's signal of the model (`totalCountChanged`, `todayPathChanged`, `refreshed`,
    /// `resultsChanged` …), by its name.
    Signal(&'static str),
}

/// What a view reads of a list model: the rows' count, the roles' names and a role's value as
/// text (the fixtures compare views and models through it).
pub trait ListView {
    fn row_count(&self) -> usize;
    fn role_names(&self) -> &'static [&'static str];
    /// The value of `role` (an index into [`Self::role_names`]) of `row`.
    fn role_value(&self, row: usize, role: usize) -> String;
    /// Every event since the model was made or its events were last taken.
    fn events(&self) -> &[ModelEvent];
}

/// The index of the role called `name`.
pub fn role_index(names: &[&str], name: &str) -> Option<usize> {
    names.iter().position(|n| *n == name)
}
