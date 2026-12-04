//! The logging categories' UI groups and the verbosity switch (`log/categories.h`).

/// The categories Brulion logs to (`lcApp`, `lcSync`, …): `brulion.app` and the rest.
pub const CATEGORIES: [&str; 8] = [
    "brulion.app",
    "brulion.sync",
    "brulion.net",
    "brulion.vault",
    "brulion.index",
    "brulion.reminders",
    "brulion.io",
    "brulion.platform",
];

/// UI filter group of a category name:
///
/// | group | categories |
/// |---|---|
/// | `sync` | `brulion.sync*` |
/// | `net` | `brulion.net*`, `qt.network*` |
/// | `vault` | `brulion.vault*`, `brulion.workspace*` |
/// | `index` | `brulion.index*` |
/// | `reminders` | `brulion.reminders*`, `brulion.notify*` |
/// | `io` | `brulion.io*` |
/// | `app` | every other `brulion.*` (app, platform, android, …) |
/// | `system` | everything else (`qt.*`, `qml`, `js`, `default`) |
///
/// A prefix counts only as the category itself or one below it (`brulion.sync.webdav`, not
/// `brulion.synchronous`).
pub fn category_group(category: &str) -> &'static str {
    // Checked in order: "brulion" last, it takes every other brulion.* category.
    const GROUPS: [(&str, &str); 10] = [
        ("brulion.sync", "sync"),
        ("brulion.net", "net"),
        ("qt.network", "net"),
        ("brulion.vault", "vault"),
        ("brulion.workspace", "vault"),
        ("brulion.index", "index"),
        ("brulion.reminders", "reminders"),
        ("brulion.notify", "reminders"),
        ("brulion.io", "io"),
        ("brulion", "app"),
    ];
    for (prefix, group) in GROUPS {
        if let Some(rest) = category.strip_prefix(prefix)
            && (rest.is_empty() || rest.starts_with('.'))
        {
            return group;
        }
    }
    "system"
}

/// The groups in display order (the table of [`category_group`]).
pub fn category_groups() -> [&'static str; 8] {
    [
        "sync",
        "net",
        "vault",
        "index",
        "reminders",
        "io",
        "app",
        "system",
    ]
}

/// The brulion categories whose debug output the verbosity switches (named one by one, so a
/// category with a higher default threshold — `brulion.touchflick` — never starts logging every
/// touch). Patterns as `QLoggingCategory` rules take them (`brulion.notify.*`).
pub fn verbosity_categories() -> [&'static str; 12] {
    [
        "brulion.app",
        "brulion.sync",
        "brulion.net",
        "brulion.vault",
        "brulion.index",
        "brulion.reminders",
        "brulion.io",
        "brulion.platform",
        "brulion.platform.*",
        "brulion.workspace",
        "brulion.notify.*",
        "brulion.android",
    ]
}

/// How much the log records: `Normal` (no debug lines of the brulion categories) or `Detailed`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Verbosity {
    #[default]
    Normal,
    Detailed,
}

impl Verbosity {
    /// `"normal"` | `"detailed"`.
    pub fn name(self) -> &'static str {
        match self {
            Verbosity::Normal => "normal",
            Verbosity::Detailed => "detailed",
        }
    }

    /// The name back (exactly as [`Verbosity::name`] writes it).
    pub fn from_name(name: &str) -> Option<Verbosity> {
        match name {
            "normal" => Some(Verbosity::Normal),
            "detailed" => Some(Verbosity::Detailed),
            _ => None,
        }
    }

    /// The filter rules the host gives `QLoggingCategory::setFilterRules` (later the Rust
    /// logger's filter): `brulion.sync.debug=false` (or `=true`) for each of
    /// [`verbosity_categories`], one per line. `QT_LOGGING_RULES` still wins (Qt's rule order).
    pub fn filter_rules(self) -> String {
        let suffix = match self {
            Verbosity::Detailed => ".debug=true",
            Verbosity::Normal => ".debug=false",
        };
        verbosity_categories()
            .iter()
            .map(|c| format!("{c}{suffix}"))
            .collect::<Vec<_>>()
            .join("\n")
    }
}
