//! The query language of ```` ```query ```` blocks (docs/SYNTAX.md §10, `query.h`): the types,
//! [`parse_query`] (`queryparse.cpp`), the names in query blocks that renames and moves rewrite
//! ([`find_query_names`], [`format_query_name`], [`retarget_query_names`]) and the messages
//! (`querymessages.cpp`). Running a query (`runQuery`, `QueryCache`) lives with the index.
//!
//! ```text
//! type:tasks status:todo,doing tag:praca -tag:prywatne due:<=+7d sort:due,-priority limit:20
//! "dokładna fraza" słowo #tag [[Strona]] page:this path:Projekty/ ref:[[Jan]] group:page
//! ```
//!
//! # Where it matches Qt on purpose
//!
//! * `QChar`'s tests run on UTF-16 code units in the C++: a key's letters (`isLetter`,
//!   `isLetterOrNumber`, `isMark`) and a list marker's digits (`isDigit`) are BMP characters only
//!   here too — a mathematical letter outside the BMP (𝐀) ends a key as its surrogates do in Qt.
//! * Errors are the C++'s `QCoreApplication::translate("brulion::Query", …)` calls as [`Tr`]:
//!   [`Tr::english`] is the C++'s untranslated message byte for byte.
//! * `limit:` reads digits as `QString::toLongLong` does (an overflow is no number).
//!
//! # Differences
//!
//! * Positions ([`QueryKeyToken`], [`QueryNameRef`], [`QueryNameEdit`]) are UTF-8 byte offsets
//!   (R5).
//! * [`retarget_query_names`] sorts its replacements stably: of two edits of one name the first
//!   wins (the C++'s `std::ranges::sort` leaves it to the standard library).
//! * A group's label is its English text ([`QueryGroup::label`]) and, for the labels the C++
//!   translates, the message ([`QueryGroup::label_tr`]), where the C++ keeps a translated `QString`.
//! * `Query::type` and `QueryResult::type` are `kind` (`type` is a keyword).
//!
//! # Found while porting (kept as the C++ has it)
//!
//! * `firstUnclosedQuote` looks for an opening quote from the position of the last closer of its
//!   kind on, so for `"` it finds that last `"` itself — a closing one too. A ```query body with an
//!   unclosed `„` is then cut at its last `"`, which may open a quote of the cut text; the names
//!   are those of the tokens before that one (the C++'s tokenizer leaves them in its list when it
//!   gives up), so names between the last `"` and the unclosed quote are not found.

use brulion_dates::expr::{DateExpr, resolve_date_expr};
use std::sync::Arc;

use brulion_markdown::{BlockKind, ParsedNote, Priority, Reminder, Task, TaskStatus, VaultConfig};
use brulion_text::fold_key;
use brulion_util::unicode::{is_digit, is_letter, is_letter_or_number, is_mark, is_space};

use crate::Tr;
use crate::VaultPath;
use crate::textutil::nfc;

/// Largest accepted `limit:`.
pub const MAX_QUERY_LIMIT: usize = 10000;
/// Items returned when the query has no `limit:`.
pub const DEFAULT_QUERY_LIMIT: usize = 500;

/// What a query returns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum QueryType {
    Tasks,
    #[default]
    Blocks,
    Pages,
    Reminders,
}

/// Date fields: task dates, reminder times (`remind`) and the journal date of the page (`date`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum QueryDateField {
    #[default]
    Due,
    Scheduled,
    Start,
    Done,
    Created,
    Remind,
    Date,
}

/// Comparison written before a date expression; `Within` (no operator) = inside the range.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum QueryDateOp {
    #[default]
    Within,
    Before,
    OnOrBefore,
    After,
    OnOrAfter,
}

/// One date condition: operator + expression understood by `resolve_date_expr`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct QueryDateCondition {
    pub op: QueryDateOp,
    pub expr: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum QueryFilterKind {
    Status,
    Priority,
    Tag,
    Page,
    Path,
    Ref,
    #[default]
    Text,
    Date,
    Is,
    Property,
}

/// How a property filter compares (`key::value`, `key::>value`, `key::a..b`, `key::none`, …).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum QueryPropertyOp {
    #[default]
    Equals,
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
    Range,
    Glob,
    None,
    Any,
}

/// One condition of a property filter (`koszt::>100`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct QueryPropertyCondition {
    pub op: QueryPropertyOp,
    /// As written, unquoted (a link keeps its `[[ ]]`); Range: the lower end.
    pub value: String,
    /// Range: the upper end.
    pub to: String,
    /// Written in quotes: a text, never a keyword, number, date or pattern.
    pub quoted: bool,
}

/// A filter. Values of one filter are ORed; `negate` (written `-key:`) inverts the filter.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct QueryFilter {
    pub kind: QueryFilterKind,
    pub negate: bool,
    /// Tag (lower-case NFC, no '#'), Page, Path, Ref and Text values; Is: "blocked", "blocking",
    /// "running", "tracked".
    pub values: Vec<String>,
    pub statuses: Vec<TaskStatus>,
    /// Priority (`Priority::None` = no priority set).
    pub priorities: Vec<Priority>,
    pub field: QueryDateField,
    pub dates: Vec<QueryDateCondition>,
    /// Property: the key folded ([`query_property_key`]).
    pub property: String,
    /// Property: the key as written.
    pub property_name: String,
    pub conditions: Vec<QueryPropertyCondition>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum QuerySortKey {
    #[default]
    Due,
    Scheduled,
    Start,
    Done,
    Created,
    Remind,
    Date,
    Priority,
    Status,
    Page,
    Path,
    Property,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct QuerySort {
    pub key: QuerySortKey,
    /// Written `-key`; missing values stay last either way.
    pub descending: bool,
    /// Property: the key folded.
    pub property: String,
    /// As written (without '-' and a trailing `::`).
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum QueryGroupKey {
    #[default]
    None,
    Page,
    Due,
    Scheduled,
    Date,
    Tag,
    Status,
    Priority,
    Property,
}

/// How a query's results are shown (`view:`); None: the plain list of a ```query block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum QueryView {
    #[default]
    None,
    List,
    Table,
    Board,
    Gallery,
    Calendar,
}

/// What a column (`columns:`) shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum QueryColumnKind {
    Title,
    Path,
    Folder,
    Tags,
    Modified,
    Size,
    Date,
    Text,
    Status,
    Priority,
    Due,
    Scheduled,
    Start,
    Done,
    Created,
    #[default]
    Property,
    Formula,
}

/// One column of a view.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct QueryColumn {
    pub kind: QueryColumnKind,
    /// As written ("koszt", "Brutto" of `"Brutto = koszt * 1.23"`, "title").
    pub name: String,
    /// Property: the key folded.
    pub property: String,
    /// Formula: the expression.
    pub formula: String,
    /// A label written with `=` ("" for none).
    pub label: String,
}

/// A column summary (`summary:koszt=sum`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct QuerySummary {
    pub column: String,
    pub function: String,
}

/// A validated query.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Query {
    /// The query text as written.
    pub source: String,
    /// The C++'s `type`.
    pub kind: QueryType,
    /// Written `type:`; otherwise inferred.
    pub explicit_type: bool,
    pub filters: Vec<QueryFilter>,
    pub sort: Vec<QuerySort>,
    pub group: QueryGroupKey,
    /// Group Property: the key folded.
    pub group_property: String,
    /// … as written.
    pub group_property_name: String,
    pub limit: Option<usize>,
    pub view: QueryView,
    /// `columns:` in the order written (empty: the view's default).
    pub columns: Vec<QueryColumn>,
    pub summaries: Vec<QuerySummary>,
}

/// One result item. Pages have no block.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct QueryItem {
    pub path: crate::SharedPath,
    /// The block (index into `ParsedNote::blocks`); `None` for a page.
    pub block: Option<usize>,
    pub task: Option<Arc<Task>>,
    pub reminder: Option<Reminder>,
}

/// Items of one group (`group:` queries), in result order.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct QueryGroup {
    /// Path, ISO date, tag, status / priority name, a property value folded; empty for "none".
    pub key: String,
    /// The label's English text (a value as written, or `label_tr`'s English text).
    pub label: String,
    /// The translatable label ("No date", a status, a priority); `None` for a value as written.
    pub label_tr: Option<Tr>,
    pub items: Vec<QueryItem>,
    /// `group:<property>`: the value as written in a note.
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct QueryResult {
    /// The C++'s `type`.
    pub kind: QueryType,
    /// Matches after sorting and `limit`.
    pub items: Vec<QueryItem>,
    pub groups: Vec<QueryGroup>,
    /// Number of matches before `limit`.
    pub total: usize,
}

/// Extra context for running a query.
#[derive(Debug, Clone, PartialEq)]
pub struct QueryOptions {
    /// Page containing the query block: `page:this` and relative `ref:` targets use it.
    pub current_path: VaultPath,
    /// Current wall-clock time: `remind:overdue` = reminders before today at this time.
    pub now: Option<jiff::civil::Time>,
    /// Items returned without `limit:`.
    pub default_limit: usize,
}

impl Default for QueryOptions {
    fn default() -> Self {
        QueryOptions {
            current_path: VaultPath::new(),
            now: None,
            default_limit: DEFAULT_QUERY_LIMIT,
        }
    }
}

/// A `key:value` token of a query's text (any spelling of a key; `key::value` property filters
/// as "::").
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct QueryKeyToken {
    /// Canonical English key ("sort", "columns", …) or "::" for a property filter.
    pub key: String,
    /// The token (a leading '-' included), bytes.
    pub from: usize,
    pub to: usize,
    /// Where its value starts (after the colon or colons).
    pub value_from: usize,
    pub negated: bool,
}

/// A filter value of a ```query block that names a page, a folder or a tag.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct QueryNameRef {
    pub kind: QueryFilterKind,
    /// As written, without quotes, `[[ ]]`, a tag's '#' or the blanks inside them.
    pub value: String,
    /// `value`'s byte range in the note.
    pub from: usize,
    pub to: usize,
    /// Written in `[[ ]]`.
    pub bracketed: bool,
    /// The opening quote when written in quotes.
    pub quote: Option<char>,
}

/// One value to replace ([`retarget_query_names`]).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct QueryNameEdit {
    /// A [`QueryNameRef`]'s byte range (of [`find_query_names`] of the same content).
    pub from: usize,
    pub to: usize,
    /// The new value, unformatted.
    pub value: String,
}

// ---- messages (querymessages.cpp) -----------------------------------------------------------------

/// The translation context of the query language's texts.
pub const CONTEXT: &str = "brulion::Query";

fn tr(source: &'static str, args: &[&str]) -> Tr {
    Tr::new(
        CONTEXT,
        source,
        args.iter().map(|s| (*s).to_owned()).collect(),
    )
}

/// The translatable messages of the query language (`index_detail::messages`).
pub mod messages {
    use super::tr;
    use crate::Tr;

    pub fn unknown_key(key: &str, allowed: &str) -> Tr {
        tr(
            "Unknown filter “%1:”. Available: %2. Put text containing a colon in quotes.",
            &[key, allowed],
        )
    }
    pub fn empty_value(key: &str, example: &str) -> Tr {
        tr("Filter “%1:” needs a value, e.g. %2.", &[key, example])
    }
    pub fn bad_value(key: &str, value: &str, allowed: &str) -> Tr {
        tr(
            "Invalid value “%1” in “%2:”. Allowed: %3.",
            &[value, key, allowed],
        )
    }
    pub fn bad_date(key: &str, value: &str) -> Tr {
        tr(
            "Cannot understand the date “%1” in “%2:”. Examples: today, tomorrow, 2026-10-15, +7d, -2w, this-week, next-month, overdue, none, any.",
            &[value, key],
        )
    }
    pub fn operator_with_keyword(key: &str, op: &str, value: &str) -> Tr {
        tr(
            "Operator “%1” cannot be combined with “%2” in “%3:”.",
            &[op, value, key],
        )
    }
    /// `.arg(max).arg(value)`: the number is %1, the value %2.
    pub fn bad_limit(value: &str, max: usize) -> Tr {
        tr(
            "Limit must be a number from 1 to %1 (got “%2”).",
            &[&max.to_string(), value],
        )
    }
    pub fn unclosed_quote() -> Tr {
        tr("Missing closing quote.", &[])
    }
    pub fn not_negatable(key: &str) -> Tr {
        tr("Filter “%1:” cannot be negated with a minus.", &[key])
    }
    pub fn type_conflict(key: &str, value: &str, type_: &str) -> Tr {
        tr("“%1:%2” does not work with type:%3.", &[key, value, type_])
    }
    pub fn duplicate(key: &str) -> Tr {
        tr("Filter “%1:” may appear only once.", &[key])
    }
    pub fn bad_range(key: &str, value: &str, example: &str) -> Tr {
        tr(
            "The range “%1” in “%2:” needs both ends, e.g. %3.",
            &[value, key, example],
        )
    }
    pub fn bad_column(key: &str, value: &str) -> Tr {
        tr(
            "Invalid column “%1” in “%2:”. Write a name (title, status, koszt) or \"Label = expression\" in quotes.",
            &[value, key],
        )
    }
    /// Labels of groups without a value.
    pub fn no_date() -> Tr {
        tr("No date", &[])
    }
    pub fn no_tag() -> Tr {
        tr("No tag", &[])
    }
    pub fn no_status() -> Tr {
        tr("No status", &[])
    }
    pub fn no_priority() -> Tr {
        tr("No priority", &[])
    }
    pub fn no_value() -> Tr {
        tr("No value", &[])
    }
}

/// A status's group label.
pub fn query_status_label(status: TaskStatus) -> Tr {
    tr(
        match status {
            TaskStatus::Todo => "To do",
            TaskStatus::Doing => "In progress",
            TaskStatus::Done => "Done",
            TaskStatus::Cancelled => "Cancelled",
            TaskStatus::Deferred => "Deferred",
        },
        &[],
    )
}

/// A priority's group label.
pub fn query_priority_label(priority: Priority) -> Tr {
    tr(
        match priority {
            Priority::Highest => "Highest",
            Priority::High => "High",
            Priority::Medium => "Medium",
            Priority::None => "Normal",
            Priority::Low => "Low",
            Priority::Lowest => "Lowest",
        },
        &[],
    )
}

// ---- the tables ---------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Key {
    Type,
    Status,
    Priority,
    Tag,
    Page,
    Path,
    Ref,
    Text,
    Due,
    Scheduled,
    Start,
    Done,
    Created,
    Remind,
    Date,
    Is,
    Sort,
    Group,
    Limit,
    View,
    Columns,
    Summary,
}

const PUBLIC_KEYS: &str = "type, status, tag, page, path, ref, due, scheduled, start, done, created, remind, date, priority, is, text, sort, group, limit, view, columns, summary, key::value (a property)";

// Every table below maps a folded word ([`fold_key`]: lower case, no diacritics) to what it means,
// in English, Polish and German. A German umlaut therefore arrives as its bare vowel ("fällig" →
// "fallig"), and the tables also list the spelling with the umlaut written out ("faellig"); "ß"
// has no decomposition and stays, so a word with it is listed with "ß" and with "ss". "Tag" is
// the tag in German too (the interface says "Tags"); the day is "Datum".

fn key_alias(folded: &str) -> Option<Key> {
    Some(match folded {
        "type" | "typ" | "art" => Key::Type,
        "status" | "stan" | "zustand" => Key::Status,
        "priority" | "priorytet" | "prio" | "prioritat" | "prioritaet" => Key::Priority,
        "tag" | "tags" | "tagi" => Key::Tag,
        "page" | "strona" | "seite" => Key::Page,
        "path" | "sciezka" | "folder" | "pfad" | "ordner" => Key::Path,
        "ref" | "link" | "links" | "linki" | "odnosnik" | "verweis" | "verweise" => Key::Ref,
        "text" | "tekst" => Key::Text,
        "due" | "termin" | "deadline" | "fallig" | "faellig" | "frist" => Key::Due,
        "scheduled" | "zaplanowane" | "plan" | "geplant" => Key::Scheduled,
        "start" | "poczatek" | "beginn" | "anfang" => Key::Start,
        "done" | "zrobione" | "wykonane" | "erledigt" => Key::Done,
        "created" | "utworzone" | "erstellt" => Key::Created,
        "remind" | "reminder" | "przypomnienie" | "erinnerung" => Key::Remind,
        "date" | "data" | "dzien" | "datum" => Key::Date,
        "sort" | "sortuj" | "sortieren" | "sortierung" => Key::Sort,
        "group" | "grupuj" | "gruppieren" | "gruppierung" => Key::Group,
        "limit" => Key::Limit,
        "is" | "jest" | "ist" => Key::Is,
        "view" | "widok" | "ansicht" => Key::View,
        "columns" | "column" | "cols" | "kolumny" | "kolumna" | "spalten" | "spalte" => {
            Key::Columns
        }
        "summary" | "summaries" | "podsumowanie" | "podsumowania" | "zusammenfassung"
        | "zusammenfassungen" => Key::Summary,
        _ => return None,
    })
}

fn type_alias(k: &str) -> Option<QueryType> {
    Some(match k {
        "tasks" | "task" | "zadania" | "zadanie" | "aufgaben" | "aufgabe" => QueryType::Tasks,
        "blocks" | "block" | "bloki" | "blok" | "blocke" | "bloecke" => QueryType::Blocks,
        "pages" | "page" | "strony" | "strona" | "notes" | "notatki" | "seiten" | "seite"
        | "notizen" | "notiz" => QueryType::Pages,
        "reminders" | "reminder" | "przypomnienia" | "przypomnienie" | "erinnerungen"
        | "erinnerung" => QueryType::Reminders,
        _ => return None,
    })
}

fn is_alias(k: &str) -> Option<String> {
    Some(
        match k {
            "blocked" | "zablokowane" | "zablokowany" | "blockiert" => "blocked",
            "blocking" | "blokujace" | "blokuje" | "blockierend" => "blocking",
            "running" | "timing" | "mierzone" | "w-pomiarze" | "lauft" | "laeuft" | "laufend" => {
                "running"
            }
            "tracked" | "timed" | "z-czasem" | "erfasst" | "mit-zeit" => "tracked",
            _ => return None,
        }
        .to_owned(),
    )
}

fn status_alias(k: &str) -> Option<Vec<TaskStatus>> {
    use TaskStatus as S;
    Some(match k {
        "todo" | "do-zrobienia" | "dozrobienia" | "zu-erledigen" | "zuerledigen" => vec![S::Todo],
        "doing" | "in-progress" | "w-toku" | "wtoku" | "in-arbeit" | "inarbeit" => vec![S::Doing],
        "done" | "zrobione" | "wykonane" | "erledigt" | "fertig" => vec![S::Done],
        "cancelled" | "canceled" | "anulowane" | "abgebrochen" | "storniert" => {
            vec![S::Cancelled]
        }
        "deferred" | "waiting" | "odlozone" | "zuruckgestellt" | "zurueckgestellt"
        | "verschoben" | "wartet" | "wartend" => vec![S::Deferred],
        "open" | "otwarte" | "offen" => vec![S::Todo, S::Doing],
        "closed" | "zamkniete" | "geschlossen" | "abgeschlossen" => vec![S::Done, S::Cancelled],
        "all" | "any" | "wszystkie" | "alle" => {
            vec![S::Todo, S::Doing, S::Done, S::Cancelled, S::Deferred]
        }
        _ => return None,
    })
}

fn priority_alias(k: &str) -> Option<Priority> {
    Some(match k {
        "highest" | "najwyzszy" | "hochste" | "hoechste" => Priority::Highest,
        "high" | "wysoki" | "hoch" => Priority::High,
        "medium" | "sredni" | "mittel" => Priority::Medium,
        "low" | "niski" | "niedrig" => Priority::Low,
        "lowest" | "najnizszy" | "niedrigste" => Priority::Lowest,
        "none" | "normal" | "brak" | "normalny" | "keine" => Priority::None,
        _ => return None,
    })
}

fn sort_alias(k: &str) -> Option<QuerySortKey> {
    use QuerySortKey as K;
    Some(match k {
        "due" | "termin" | "fallig" | "faellig" | "frist" => K::Due,
        "scheduled" | "zaplanowane" | "geplant" => K::Scheduled,
        "start" | "beginn" => K::Start,
        "done" | "zrobione" | "erledigt" => K::Done,
        "created" | "utworzone" | "erstellt" => K::Created,
        "remind" | "przypomnienie" | "erinnerung" => K::Remind,
        "date" | "data" | "datum" => K::Date,
        "priority" | "priorytet" | "prioritat" | "prioritaet" => K::Priority,
        "status" => K::Status,
        "page" | "title" | "strona" | "tytul" | "seite" | "titel" => K::Page,
        "path" | "sciezka" | "pfad" => K::Path,
        _ => return None,
    })
}

fn group_alias(k: &str) -> Option<QueryGroupKey> {
    use QueryGroupKey as G;
    Some(match k {
        "page" | "strona" | "seite" => G::Page,
        "due" | "termin" | "fallig" | "faellig" | "frist" => G::Due,
        "scheduled" | "zaplanowane" | "geplant" => G::Scheduled,
        "date" | "data" | "datum" => G::Date,
        "tag" => G::Tag,
        "status" => G::Status,
        "priority" | "priorytet" | "prioritat" | "prioritaet" => G::Priority,
        _ => return None,
    })
}

fn view_alias(k: &str) -> Option<QueryView> {
    use QueryView as V;
    Some(match k {
        "list" | "lista" | "liste" => V::List,
        "table" | "tabela" | "tabelka" | "tabelle" => V::Table,
        "board" | "kanban" | "tablica" => V::Board,
        "gallery" | "cards" | "galeria" | "karty" | "galerie" | "karten" => V::Gallery,
        "calendar" | "kalendarz" | "kalender" => V::Calendar,
        _ => return None,
    })
}

fn column_alias(k: &str) -> Option<QueryColumnKind> {
    use QueryColumnKind as C;
    Some(match k {
        "title" | "tytul" | "page" | "strona" | "name" | "nazwa" | "file" | "plik" | "titel"
        | "seite" | "datei" => C::Title,
        "path" | "sciezka" | "pfad" => C::Path,
        "folder" | "katalog" | "ordner" => C::Folder,
        "tags" | "tagi" | "tag" => C::Tags,
        "mtime" | "modified" | "zmieniono" | "zmiana" | "geandert" | "geaendert" | "anderung"
        | "aenderung" => C::Modified,
        "size" | "rozmiar" | "große" | "grosse" | "groesse" => C::Size,
        "date" | "data" | "dzien" | "datum" => C::Date,
        "text" | "tekst" | "task" | "zadanie" | "block" | "blok" | "aufgabe" => C::Text,
        "status" | "stan" | "zustand" => C::Status,
        "priority" | "priorytet" | "prio" | "prioritat" | "prioritaet" => C::Priority,
        "due" | "termin" | "deadline" | "fallig" | "faellig" | "frist" => C::Due,
        "scheduled" | "zaplanowane" | "plan" | "geplant" => C::Scheduled,
        "start" | "poczatek" | "beginn" | "anfang" => C::Start,
        "done" | "zrobione" | "wykonane" | "erledigt" => C::Done,
        "created" | "utworzone" | "erstellt" => C::Created,
        _ => return None,
    })
}

fn is_task_column(k: QueryColumnKind) -> bool {
    use QueryColumnKind as C;
    matches!(
        k,
        C::Status | C::Priority | C::Due | C::Scheduled | C::Start | C::Done | C::Created
    )
}

fn summary_alias(k: &str) -> Option<&'static str> {
    Some(match k {
        "sum" | "suma" | "total" | "summe" => "sum",
        "average" | "avg" | "mean" | "srednia" | "durchschnitt" | "mittelwert" => "average",
        "median" | "mediana" => "median",
        "min" | "minimum" => "min",
        "max" | "maks" | "maximum" | "maksimum" => "max",
        "range" | "zakres" | "rozpietosc" | "spanne" | "spannweite" => "range",
        "stddev" | "odchylenie" | "standardabweichung" => "stddev",
        "count" | "liczba" | "ilosc" | "anzahl" => "count",
        "empty" | "puste" | "leer" => "empty",
        "filled" | "wypelnione" | "gefullt" | "gefuellt" | "ausgefullt" | "ausgefuellt" => "filled",
        "unique" | "unikalne" | "rozne" | "eindeutig" | "verschieden" => "unique",
        "checked" | "zaznaczone" | "angehakt" => "checked",
        "unchecked" | "niezaznaczone" | "nicht-angehakt" => "unchecked",
        "earliest" | "najwczesniej" | "najwczesniejsza" | "fruheste" | "frueheste" => "earliest",
        "latest" | "najpozniej" | "najpozniejsza" | "spateste" | "spaeteste" => "latest",
        _ => return None,
    })
}

fn property_keyword(folded: &str) -> Option<QueryPropertyOp> {
    Some(match folded {
        "none" | "brak" | "empty" | "puste" | "pusty" | "pusta" | "keine" | "leer" => {
            QueryPropertyOp::None
        }
        "any" | "dowolna" | "dowolny" | "dowolne" | "exists" | "istnieje" | "beliebig"
        | "vorhanden" => QueryPropertyOp::Any,
        _ => return None,
    })
}

fn is_task_key(k: Key) -> bool {
    matches!(
        k,
        Key::Status
            | Key::Priority
            | Key::Due
            | Key::Scheduled
            | Key::Start
            | Key::Done
            | Key::Created
            | Key::Is
    )
}

fn is_task_sort(k: QuerySortKey) -> bool {
    use QuerySortKey as K;
    matches!(
        k,
        K::Due | K::Scheduled | K::Start | K::Done | K::Created | K::Priority | K::Status
    )
}

fn is_task_group(g: QueryGroupKey) -> bool {
    matches!(
        g,
        QueryGroupKey::Due
            | QueryGroupKey::Scheduled
            | QueryGroupKey::Status
            | QueryGroupKey::Priority
    )
}

fn key_name(k: Key) -> &'static str {
    match k {
        Key::Type => "type",
        Key::Status => "status",
        Key::Priority => "priority",
        Key::Tag => "tag",
        Key::Page => "page",
        Key::Path => "path",
        Key::Ref => "ref",
        Key::Text => "text",
        Key::Due => "due",
        Key::Scheduled => "scheduled",
        Key::Start => "start",
        Key::Done => "done",
        Key::Created => "created",
        Key::Remind => "remind",
        Key::Date => "date",
        Key::Is => "is",
        Key::Sort => "sort",
        Key::Group => "group",
        Key::Limit => "limit",
        Key::View => "view",
        Key::Columns => "columns",
        Key::Summary => "summary",
    }
}

fn example_for(k: Key) -> String {
    match k {
        Key::Type => "type:tasks".into(),
        Key::Status => "status:open".into(),
        Key::Priority => "priority:high".into(),
        Key::Tag => "tag:praca".into(),
        Key::Page => "page:Projekt".into(),
        Key::Path => "path:journals/".into(),
        Key::Ref => "ref:[[Jan Kowalski]]".into(),
        Key::Text => "text:\"lista zakupów\"".into(),
        Key::Sort => "sort:due".into(),
        Key::Group => "group:page".into(),
        Key::Limit => "limit:20".into(),
        Key::Is => "is:blocked".into(),
        Key::View => "view:table".into(),
        Key::Columns => "columns:title,status,koszt".into(),
        Key::Summary => "summary:koszt=sum".into(),
        _ => format!("{}:today", key_name(k)),
    }
}

fn date_field(k: Key) -> QueryDateField {
    match k {
        Key::Scheduled => QueryDateField::Scheduled,
        Key::Start => QueryDateField::Start,
        Key::Done => QueryDateField::Done,
        Key::Created => QueryDateField::Created,
        Key::Remind => QueryDateField::Remind,
        Key::Date => QueryDateField::Date,
        _ => QueryDateField::Due,
    }
}

// ---- characters as QChar sees them (one UTF-16 unit) ------------------------------------------------

fn bmp(c: char) -> bool {
    (c as u32) <= 0xFFFF
}
fn q_letter(c: char) -> bool {
    bmp(c) && is_letter(c)
}
fn q_letter_or_number(c: char) -> bool {
    bmp(c) && is_letter_or_number(c)
}
fn q_mark(c: char) -> bool {
    bmp(c) && is_mark(c)
}
fn q_digit(c: char) -> bool {
    bmp(c) && is_digit(c)
}

/// `QStringView::trimmed()`.
fn trimmed(s: &str) -> &str {
    s.trim_matches(is_space)
}

// ---- tokens -------------------------------------------------------------------------------------

/// Closing quotes accepted for an opening quote; empty when `c` opens no quote.
fn closers_for(c: char) -> &'static str {
    match c {
        '"' => "\"",
        '„' => "”“\"",
        '“' => "”\"",
        '«' => "»",
        _ => "",
    }
}

fn opens_quote(c: char) -> bool {
    !closers_for(c).is_empty()
}

/// End (exclusive, bytes) of the quoted run starting at `i`; `None` when unclosed.
fn quote_end(s: &str, i: usize) -> Option<usize> {
    let open = s[i..].chars().next()?;
    let closers = closers_for(open);
    let start = i + open.len_utf8();
    s[start..]
        .char_indices()
        .find(|&(_, c)| closers.contains(c))
        .map(|(j, c)| start + j + c.len_utf8())
}

/// Offset of the first quote that no closer follows (`s.len()` when every quote closes).
fn first_unclosed_quote(s: &str) -> usize {
    let mut first = s.len();
    for quote in ['"', '„', '“', '«'] {
        let mut last_closer: Option<usize> = None;
        for c in closers_for(quote).chars() {
            if let Some(at) = s.rfind(c) {
                last_closer = Some(last_closer.map_or(at, |l: usize| l.max(at)));
            }
        }
        let from = last_closer.unwrap_or(0);
        if let Some(at) = s[from..].find(quote) {
            first = first.min(from + at);
        }
    }
    first
}

/// End of the quoted run or `[[…]]` starting at `i` in a value (the value's end when unclosed);
/// `None` when none starts there.
fn group_end(value: &str, i: usize) -> Option<usize> {
    let c = value[i..].chars().next()?;
    if opens_quote(c) {
        return Some(quote_end(value, i).unwrap_or(value.len()));
    }
    if value[i..].starts_with("[[") {
        return Some(
            value[i + 2..]
                .find("]]")
                .map_or(value.len(), |c| i + 2 + c + 2),
        );
    }
    None
}

/// Calls `f(part, offset)` for each part of a comma list (not split inside quotes and `[[…]]`).
fn for_each_part(value: &str, mut f: impl FnMut(&str, usize)) {
    let mut start = 0;
    let mut i = 0;
    loop {
        if i == value.len() {
            f(&value[start..i], start);
            break;
        }
        if value.as_bytes()[i] == b',' {
            f(&value[start..i], start);
            start = i + 1;
            i += 1;
        } else if let Some(end) = group_end(value, i) {
            i = end;
        } else {
            i += value[i..].chars().next().map_or(1, char::len_utf8);
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Token<'a> {
    raw: &'a str,
    from: usize,
}

fn is_hash_comment(src: &str, i: usize) -> bool {
    src.as_bytes()[i] == b'#' && src[i + 1..].chars().next().is_none_or(is_space)
}

fn is_line_break(c: char) -> bool {
    c == '\n' || c == '\r'
}

/// Splits the source into tokens; `None` on an unclosed quote.
fn tokenize(src: &str) -> Option<Vec<Token<'_>>> {
    let mut out = Vec::new();
    tokenize_into(src, &mut out).then_some(out)
}

/// [`tokenize`] into `out`; false on an unclosed quote, with the tokens before it in `out` (as
/// the C++ leaves them).
fn tokenize_into<'a>(src: &'a str, out: &mut Vec<Token<'a>>) -> bool {
    let n = src.len();
    let mut i = 0;
    let mut line_start = true;
    let mut brackets_close = true;
    let ch = |i: usize| src[i..].chars().next().expect("char");
    while i < n {
        let c = ch(i);
        if is_space(c) {
            line_start = line_start || is_line_break(c);
            i += c.len_utf8();
            continue;
        }
        if src[i..].starts_with("//") || (line_start && is_hash_comment(src, i)) {
            while i < n && !is_line_break(ch(i)) {
                i += ch(i).len_utf8();
            }
            continue;
        }
        line_start = false;
        let start = i;
        while i < n && !is_space(ch(i)) {
            let c = ch(i);
            if opens_quote(c) {
                match quote_end(src, i) {
                    Some(end) => i = end,
                    None => return false,
                }
            } else if src[i..].starts_with("[[") {
                let close = if brackets_close {
                    src[i + 2..].find("]]").map(|c| i + 2 + c)
                } else {
                    None
                };
                brackets_close = close.is_some();
                i = close.map_or(i + 2, |c| c + 2);
            } else {
                i += c.len_utf8();
            }
        }
        out.push(Token {
            raw: &src[start..i],
            from: start,
        });
    }
    true
}

/// One level of surrounding quotes removed (and the blanks around).
fn unquote(s: &str) -> String {
    let t = trimmed(s);
    let mut chars = t.chars();
    if let (Some(first), Some(last)) = (chars.next(), chars.next_back())
        && opens_quote(first)
        && closers_for(first).contains(last)
    {
        return t[first.len_utf8()..t.len() - last.len_utf8()].to_owned();
    }
    t.to_owned()
}

/// Surrounding `[[ ]]` removed.
fn unbracket(s: &str) -> String {
    let t = trimmed(s);
    if t.len() >= 4 && t.starts_with("[[") && t.ends_with("]]") {
        return trimmed(&t[2..t.len() - 2]).to_owned();
    }
    t.to_owned()
}

/// Splits a value on commas outside quotes and `[[…]]`; unquoted; empty parts dropped.
fn split_values(value: &str) -> Vec<String> {
    let mut out = Vec::new();
    for_each_part(value, |part, _| {
        let v = unquote(part);
        let v = trimmed(&v);
        if !v.is_empty() {
            out.push(v.to_owned());
        }
    });
    out
}

/// Tag value: no '#', no `[[ ]]`, NFC, lower-case.
fn tag_value(v: &str) -> String {
    let t = trimmed(v);
    let t = t.strip_prefix('#').unwrap_or(t);
    brulion_util::unicode::to_lower(&nfc(&unbracket(t)))
}

/// Lookup key of a written value: folded, whitespace and underscore runs as '-'.
fn value_key(v: &str) -> String {
    let folded = fold_key(trimmed(v));
    let mut out = String::with_capacity(folded.len());
    let mut dash = false;
    for c in folded.chars() {
        if is_space(c) || c == '_' {
            dash = true;
            continue;
        }
        if dash {
            out.push('-');
        }
        dash = false;
        out.push(c);
    }
    out
}

/// `key` of a `key:value` token: a letter or '_' followed by letters, digits, '_', '-' or marks.
fn key_length(raw: &str) -> Option<usize> {
    let mut chars = raw.char_indices();
    let (_, first) = chars.next()?;
    if !(q_letter(first) || first == '_') {
        return None;
    }
    let mut k = first.len_utf8();
    for (i, c) in chars {
        if q_letter_or_number(c) || c == '_' || c == '-' || q_mark(c) {
            k = i + c.len_utf8();
        } else {
            break;
        }
    }
    (raw.as_bytes().get(k) == Some(&b':')).then_some(k)
}

/// `key` of a `key::value` token (a property filter).
fn property_key_length(raw: &str) -> Option<usize> {
    let mut k = 0;
    for (i, c) in raw.char_indices() {
        if q_letter_or_number(c) || c == '_' || (i > 0 && c == '-') || q_mark(c) {
            k = i + c.len_utf8();
        } else {
            break;
        }
    }
    (k > 0 && raw[k..].starts_with("::")).then_some(k)
}

/// A property key written in quotes: the end of the quotes when `::` follows them.
fn quoted_property_key_end(raw: &str) -> Option<usize> {
    let first = raw.chars().next()?;
    if !opens_quote(first) {
        return None;
    }
    let end = quote_end(raw, 0)?;
    // C++: end > 2 (UTF-16 units: at least one unit between the quotes, as the quotes are BMP).
    let inner_units = brulion_util::strings::utf16_len(&raw[..end]);
    (inner_units > 2 && raw[end..].starts_with("::")).then_some(end)
}

/// A comma list's value ending with `::`: a property even when the name is a built-in key.
fn without_property_mark(name: &str) -> (String, bool) {
    if name.ends_with("::") && name.len() > 2 {
        return (unquote(trimmed(&name[..name.len() - 2])), true);
    }
    (name.to_owned(), false)
}

/// The offset of `..` outside quotes and `[[ ]]` (a range).
fn range_dots(v: &str) -> Option<usize> {
    let b = v.as_bytes();
    let mut i = 0;
    while i + 1 < v.len() {
        if let Some(end) = group_end(v, i) {
            i = end;
            continue;
        }
        if b[i] == b'.' && b[i + 1] == b'.' {
            return Some(i);
        }
        i += v[i..].chars().next().map_or(1, char::len_utf8);
    }
    None
}

// ---- parser -------------------------------------------------------------------------------------

struct Used {
    key: Key,
    value: String,
}

fn name_kind(k: Key) -> Option<QueryFilterKind> {
    match k {
        Key::Tag => Some(QueryFilterKind::Tag),
        Key::Page => Some(QueryFilterKind::Page),
        Key::Path => Some(QueryFilterKind::Path),
        Key::Ref => Some(QueryFilterKind::Ref),
        _ => None,
    }
}

fn append_new<T: PartialEq + Clone>(list: &mut Vec<T>, value: T) {
    if !list.contains(&value) {
        list.push(value);
    }
}

#[derive(Default)]
struct Parser {
    query: Query,
    type_: Option<QueryType>,
    used: Vec<Used>,
    sort_names: Vec<(String, bool)>,
    group_name: Option<String>,
    columns_set: bool,
    summary_set: bool,
}

type Step = Result<(), Tr>;

impl Parser {
    fn lookup<T: Clone>(
        written: &str,
        value: &str,
        table: fn(&str) -> Option<T>,
        allowed: &str,
    ) -> Result<T, Tr> {
        table(&value_key(value)).ok_or_else(|| messages::bad_value(written, value, allowed))
    }

    fn add_filter(&mut self, kind: QueryFilterKind, value: String, negate: bool) {
        self.query.filters.push(QueryFilter {
            kind,
            negate,
            values: vec![value],
            ..QueryFilter::default()
        });
    }

    fn apply_date(&mut self, key: Key, written: &str, values: &[String], negate: bool) -> Step {
        let reference = jiff::civil::date(2026, 1, 15);
        const OPERATORS: [(&str, QueryDateOp); 5] = [
            ("<=", QueryDateOp::OnOrBefore),
            (">=", QueryDateOp::OnOrAfter),
            ("<", QueryDateOp::Before),
            (">", QueryDateOp::After),
            ("=", QueryDateOp::Within),
        ];
        let mut f = QueryFilter {
            kind: QueryFilterKind::Date,
            field: date_field(key),
            negate,
            ..QueryFilter::default()
        };
        for v in values {
            let mut cond = QueryDateCondition::default();
            let mut rest = v.as_str();
            let mut op = "";
            for (spelling, date_op) in OPERATORS {
                if let Some(r) = rest.strip_prefix(spelling) {
                    op = spelling;
                    cond.op = date_op;
                    rest = r;
                    break;
                }
            }
            cond.expr = trimmed(rest).to_owned();
            if cond.expr.is_empty() {
                return Err(messages::empty_value(written, &example_for(key)));
            }
            let Some(resolved) =
                resolve_date_expr(&cond.expr, reference, jiff::civil::Weekday::Monday)
            else {
                return Err(messages::bad_date(written, &cond.expr));
            };
            if matches!(resolved, DateExpr::Special(_)) && cond.op != QueryDateOp::Within {
                return Err(messages::operator_with_keyword(written, op, &cond.expr));
            }
            f.dates.push(cond);
        }
        self.query.filters.push(f);
        Ok(())
    }

    fn apply_key(&mut self, key: Key, written: &str, raw_value: &str, negate: bool) -> Step {
        let values = split_values(raw_value);
        if values.is_empty() {
            return Err(messages::empty_value(written, &example_for(key)));
        }
        self.used.push(Used {
            key,
            value: values.join(","),
        });
        let once = matches!(
            key,
            Key::Type
                | Key::Sort
                | Key::Group
                | Key::Limit
                | Key::View
                | Key::Columns
                | Key::Summary
        );
        if once && negate {
            return Err(messages::not_negatable(written));
        }
        let mut f = QueryFilter {
            negate,
            ..QueryFilter::default()
        };
        match key {
            Key::Type => {
                if self.type_.is_some() {
                    return Err(messages::duplicate(written));
                }
                let allowed = "tasks, blocks, pages, reminders";
                if values.len() > 1 {
                    return Err(messages::bad_value(written, &values.join(","), allowed));
                }
                self.type_ = Some(Self::lookup(written, &values[0], type_alias, allowed)?);
                return Ok(());
            }
            Key::Status => {
                f.kind = QueryFilterKind::Status;
                for v in &values {
                    let s = Self::lookup(
                        written,
                        v,
                        status_alias,
                        "todo, doing, done, cancelled, deferred, open, closed",
                    )?;
                    for x in s {
                        append_new(&mut f.statuses, x);
                    }
                }
            }
            Key::Is => {
                f.kind = QueryFilterKind::Is;
                for v in &values {
                    let s =
                        Self::lookup(written, v, is_alias, "blocked, blocking, running, tracked")?;
                    append_new(&mut f.values, s);
                }
            }
            Key::Priority => {
                f.kind = QueryFilterKind::Priority;
                for v in &values {
                    let p = Self::lookup(
                        written,
                        v,
                        priority_alias,
                        "highest, high, medium, low, lowest, none",
                    )?;
                    append_new(&mut f.priorities, p);
                }
            }
            Key::Tag | Key::Page | Key::Path | Key::Ref => {
                f.kind = name_kind(key).expect("name key");
                for v in &values {
                    let clean = if key == Key::Tag {
                        tag_value(v)
                    } else {
                        unbracket(v)
                    };
                    if !clean.is_empty() {
                        f.values.push(clean);
                    }
                }
                if f.values.is_empty() {
                    return Err(messages::empty_value(written, &example_for(key)));
                }
            }
            Key::Text => {
                f.kind = QueryFilterKind::Text;
                f.values = values;
            }
            Key::Sort => {
                for v in &values {
                    let desc = v.starts_with('-');
                    let name = if desc || v.starts_with('+') {
                        &v[1..]
                    } else {
                        v.as_str()
                    };
                    let name = trimmed(name);
                    if name.is_empty() || name == "::" {
                        return Err(messages::empty_value(written, &example_for(key)));
                    }
                    self.sort_names.push((name.to_owned(), desc));
                }
                return Ok(());
            }
            Key::Group => {
                if self.group_name.is_some() {
                    return Err(messages::duplicate(written));
                }
                if values.len() > 1 {
                    return Err(messages::bad_value(
                        written,
                        &values.join(","),
                        "page, due, scheduled, date, tag, status, priority, a property",
                    ));
                }
                self.group_name = Some(trimmed(&values[0]).to_owned());
                return Ok(());
            }
            Key::View => {
                if self.query.view != QueryView::None {
                    return Err(messages::duplicate(written));
                }
                let allowed = "list, table, board, gallery, calendar";
                if values.len() > 1 {
                    return Err(messages::bad_value(written, &values.join(","), allowed));
                }
                self.query.view = Self::lookup(written, &values[0], view_alias, allowed)?;
                return Ok(());
            }
            Key::Columns => return self.apply_columns(written, raw_value),
            Key::Summary => return self.apply_summary(written, raw_value),
            Key::Limit => {
                let v = &values[0];
                let digits = values.len() == 1 && v.bytes().all(|c| c.is_ascii_digit());
                let n = if digits { v.parse::<i64>().ok() } else { None };
                match n {
                    Some(n) if (1..=MAX_QUERY_LIMIT as i64).contains(&n) => {
                        self.query.limit = Some(n as usize);
                        return Ok(());
                    }
                    _ => return Err(messages::bad_limit(&values.join(","), MAX_QUERY_LIMIT)),
                }
            }
            _ => return self.apply_date(key, written, &values, negate),
        }
        self.query.filters.push(f);
        Ok(())
    }

    fn apply_property(&mut self, written: &str, raw_value: &str, negate: bool) -> Step {
        let shown = format!("{written}:");
        let example = format!("{written}::done");
        let mut f = QueryFilter {
            kind: QueryFilterKind::Property,
            negate,
            property_name: written.to_owned(),
            property: query_property_key(written),
            ..QueryFilter::default()
        };
        if f.property.is_empty() {
            return Err(messages::empty_value("::", "status::done"));
        }
        const OPERATORS: [(&str, QueryPropertyOp); 5] = [
            ("<=", QueryPropertyOp::LessOrEqual),
            (">=", QueryPropertyOp::GreaterOrEqual),
            ("<", QueryPropertyOp::Less),
            (">", QueryPropertyOp::Greater),
            ("=", QueryPropertyOp::Equals),
        ];
        let mut error: Option<Tr> = None;
        for_each_part(raw_value, |part, _| {
            if error.is_some() {
                return;
            }
            let mut rest = trimmed(part);
            if rest.is_empty() {
                return;
            }
            let mut c = QueryPropertyCondition::default();
            let mut op = "";
            for (spelling, prop_op) in OPERATORS {
                if let Some(r) = rest.strip_prefix(spelling) {
                    op = spelling;
                    c.op = prop_op;
                    rest = trimmed(r);
                    break;
                }
            }
            if rest.is_empty() {
                error = Some(messages::empty_value(&shown, &example));
                return;
            }
            let first = rest.chars().next().expect("char");
            let last = rest.chars().next_back().expect("char");
            if opens_quote(first)
                && brulion_util::strings::utf16_len(rest) >= 2
                && closers_for(first).contains(last)
                && rest.len() > first.len_utf8()
            {
                c.value = rest[first.len_utf8()..rest.len() - last.len_utf8()].to_owned();
                c.quoted = true;
                f.conditions.push(c);
                return;
            }
            if let Some(keyword) = property_keyword(&value_key(rest)) {
                if !op.is_empty() {
                    error = Some(messages::operator_with_keyword(&shown, op, rest));
                    return;
                }
                c.op = keyword;
                f.conditions.push(c);
                return;
            }
            if let Some(dots) = range_dots(rest)
                && op.is_empty()
            {
                c.op = QueryPropertyOp::Range;
                c.value = unquote(&rest[..dots]);
                c.to = unquote(&rest[dots + 2..]);
                if trimmed(&c.value).is_empty() || trimmed(&c.to).is_empty() {
                    error = Some(messages::bad_range(
                        &shown,
                        rest,
                        &format!("{written}::100..200"),
                    ));
                    return;
                }
                f.conditions.push(c);
                return;
            }
            c.value = rest.to_owned();
            if op.is_empty() && c.value.contains('*') && !c.value.starts_with("[[") {
                c.op = QueryPropertyOp::Glob;
            }
            f.conditions.push(c);
        });
        if let Some(e) = error {
            return Err(e);
        }
        if f.conditions.is_empty() {
            return Err(messages::empty_value(&shown, &example));
        }
        self.query.filters.push(f);
        Ok(())
    }

    fn apply_columns(&mut self, written: &str, raw_value: &str) -> Step {
        if self.columns_set {
            return Err(messages::duplicate(written));
        }
        self.columns_set = true;
        let mut error: Option<Tr> = None;
        let columns = &mut self.query.columns;
        for_each_part(raw_value, |part, _| {
            if error.is_some() {
                return;
            }
            let text = unquote(part);
            let text = trimmed(&text);
            if text.is_empty() {
                return;
            }
            let mut c = QueryColumn::default();
            if let Some(eq) = text.find('=') {
                c.label = trimmed(&text[..eq]).to_owned();
                let expr = trimmed(&text[eq + 1..]);
                if c.label.is_empty() || expr.is_empty() {
                    error = Some(messages::bad_column(written, text));
                    return;
                }
                let (plain, marked) = without_property_mark(expr);
                if property_key_length(&format!("{plain}::")) == Some(plain.len()) || marked {
                    c.kind = QueryColumnKind::Property;
                    c.property = query_property_key(&plain);
                    c.name = plain;
                } else {
                    c.kind = QueryColumnKind::Formula;
                    c.name = c.label.clone();
                    c.formula = expr.to_owned();
                }
                columns.push(c);
                return;
            }
            c.name = text.to_owned();
            columns.push(c);
        });
        if let Some(e) = error {
            return Err(e);
        }
        if self.query.columns.is_empty() {
            return Err(messages::empty_value(written, &example_for(Key::Columns)));
        }
        Ok(())
    }

    fn apply_summary(&mut self, written: &str, raw_value: &str) -> Step {
        if self.summary_set {
            return Err(messages::duplicate(written));
        }
        self.summary_set = true;
        let allowed = "sum, average, median, min, max, range, stddev, count, empty, filled, unique, checked, unchecked, earliest, latest";
        let mut error: Option<Tr> = None;
        let summaries = &mut self.query.summaries;
        for_each_part(raw_value, |part, _| {
            if error.is_some() {
                return;
            }
            let text = unquote(part);
            let text = trimmed(&text);
            if text.is_empty() {
                return;
            }
            let eq = text.rfind('=').filter(|&e| e > 0);
            let column = eq.map_or(String::new(), |e| {
                without_property_mark(trimmed(&text[..e])).0
            });
            let function = eq.map_or(String::new(), |e| query_summary_function(&text[e + 1..]));
            if column.is_empty() || function.is_empty() {
                error = Some(messages::bad_value(
                    written,
                    text,
                    &format!("column=function ({allowed})"),
                ));
                return;
            }
            summaries.push(QuerySummary {
                column: query_property_key(&column),
                function,
            });
        });
        if let Some(e) = error {
            return Err(e);
        }
        if self.query.summaries.is_empty() {
            return Err(messages::empty_value(written, &example_for(Key::Summary)));
        }
        Ok(())
    }

    fn apply_token(&mut self, token: &str) -> Step {
        if token == "-" {
            return Ok(());
        }
        let negate = token.starts_with('-');
        let raw = if negate { &token[1..] } else { token };
        if let Some(end) = quoted_property_key_end(raw) {
            let first = raw.chars().next().expect("char").len_utf8();
            let last_len = raw[..end].chars().next_back().expect("char").len_utf8();
            return self.apply_property(
                trimmed(&raw[first..end - last_len]),
                &raw[end + 2..],
                negate,
            );
        }
        if let Some(k) = property_key_length(raw) {
            return self.apply_property(&raw[..k], &raw[k + 2..], negate);
        }
        let first = raw.chars().next().expect("token");
        if opens_quote(first) {
            let phrase = unquote(raw);
            if !trimmed(&phrase).is_empty() {
                self.add_filter(QueryFilterKind::Text, phrase, negate);
            }
            return Ok(());
        }
        if raw.len() > 1 && first == '#' && !raw[1..].chars().next().is_some_and(is_space) {
            let tag = tag_value(&raw[1..]);
            if !tag.is_empty() {
                self.add_filter(QueryFilterKind::Tag, tag, negate);
            }
            return Ok(());
        }
        if raw.starts_with("[[") && raw.ends_with("]]") {
            let name = unbracket(raw);
            if !name.is_empty() {
                self.add_filter(QueryFilterKind::Ref, name, negate);
            }
            return Ok(());
        }
        if let Some(k) = key_length(raw)
            && !raw[k + 1..].starts_with("//")
        {
            let written = &raw[..k];
            let Some(key) = key_alias(&fold_key(written)) else {
                return Err(messages::unknown_key(written, PUBLIC_KEYS));
            };
            return self.apply_key(key, written, &raw[k + 1..], negate);
        }
        self.add_filter(QueryFilterKind::Text, raw.to_owned(), negate);
        Ok(())
    }

    fn builtin_sort(s: &(String, bool)) -> Option<QuerySortKey> {
        let (name, property) = without_property_mark(&s.0);
        if property {
            return None;
        }
        sort_alias(&value_key(&name))
    }

    fn infer_type(&self) -> QueryType {
        let mut group = None;
        if let Some(g) = &self.group_name {
            let (name, property) = without_property_mark(g);
            if !property {
                group = group_alias(&value_key(&name));
            }
        }
        let taskish = self.used.iter().any(|u| is_task_key(u.key))
            || self
                .sort_names
                .iter()
                .any(|s| Self::builtin_sort(s).is_some_and(is_task_sort))
            || group.is_some_and(is_task_group);
        if taskish {
            return QueryType::Tasks;
        }
        let remind = self.used.iter().any(|u| u.key == Key::Remind)
            || self
                .sort_names
                .iter()
                .any(|s| Self::builtin_sort(s) == Some(QuerySortKey::Remind));
        if remind {
            QueryType::Reminders
        } else {
            QueryType::Blocks
        }
    }

    fn resolve_names(&mut self) {
        let pages = self.query.kind == QueryType::Pages;
        for (written, desc) in &self.sort_names {
            let (name, marked) = without_property_mark(written);
            let mut s = QuerySort {
                descending: *desc,
                name: name.clone(),
                ..QuerySort::default()
            };
            let it = sort_alias(&value_key(&name));
            let builtin = !marked
                && it.is_some_and(|k| {
                    !pages
                        || k == QuerySortKey::Page
                        || k == QuerySortKey::Path
                        || k == QuerySortKey::Date
                });
            if builtin {
                s.key = it.expect("builtin");
            } else {
                s.key = QuerySortKey::Property;
                s.property = query_property_key(&name);
            }
            self.query.sort.push(s);
        }
        if let Some(g) = &self.group_name {
            let (name, marked) = without_property_mark(g);
            let it = group_alias(&value_key(&name));
            let builtin = !marked
                && it.is_some_and(|k| {
                    !pages
                        || k == QueryGroupKey::Page
                        || k == QueryGroupKey::Tag
                        || k == QueryGroupKey::Date
                });
            if builtin {
                self.query.group = it.expect("builtin");
            } else {
                self.query.group = QueryGroupKey::Property;
                self.query.group_property = query_property_key(&name);
                self.query.group_property_name = name;
            }
        }
        for c in &mut self.query.columns {
            if c.kind == QueryColumnKind::Formula || !c.label.is_empty() {
                continue;
            }
            let (name, marked) = without_property_mark(&c.name);
            c.name = name.clone();
            match column_alias(&value_key(&name)) {
                Some(kind) if !marked && !(pages && is_task_column(kind)) => c.kind = kind,
                _ => {
                    c.kind = QueryColumnKind::Property;
                    c.property = query_property_key(&name);
                }
            }
        }
    }

    fn validate_pages(&self) -> Step {
        for u in &self.used {
            if is_task_key(u.key) || u.key == Key::Remind {
                return Err(messages::type_conflict(key_name(u.key), &u.value, "pages"));
            }
        }
        Ok(())
    }

    fn parse(mut self, source: &str) -> Result<Query, Tr> {
        self.query.source = source.to_owned();
        let tokens = tokenize(source).ok_or_else(messages::unclosed_quote)?;
        for t in &tokens {
            self.apply_token(t.raw)?;
        }
        self.query.explicit_type = self.type_.is_some();
        self.query.kind = self.type_.unwrap_or_else(|| self.infer_type());
        self.resolve_names();
        if self.query.kind == QueryType::Pages {
            self.validate_pages()?;
        }
        Ok(self.query)
    }
}

/// Parses and validates a query (the body of a ```query block): the Query, or a helpful message.
pub fn parse_query(source: &str) -> Result<Query, Tr> {
    Parser::default().parse(source)
}

/// The key tokens of `source` in order (comments and quoted phrases skipped, as [`parse_query`]
/// reads them); empty for a source with an unclosed quote.
pub fn query_key_tokens(source: &str) -> Vec<QueryKeyToken> {
    let mut out = Vec::new();
    let Some(tokens) = tokenize(source) else {
        return out;
    };
    for t in tokens {
        let negated = t.raw.starts_with('-') && t.raw.len() > 1;
        let raw = if negated { &t.raw[1..] } else { t.raw };
        let at = t.from + usize::from(negated);
        let (key, value_from) = if let Some(end) = quoted_property_key_end(raw) {
            ("::".to_owned(), at + end + 2)
        } else if let Some(p) = property_key_length(raw) {
            ("::".to_owned(), at + p + 2)
        } else if let Some(n) = key_length(raw)
            && !raw[n + 1..].starts_with("//")
        {
            let Some(k) = key_alias(&fold_key(&raw[..n])) else {
                continue;
            };
            (key_name(k).to_owned(), at + n + 1)
        } else {
            continue;
        };
        out.push(QueryKeyToken {
            key,
            from: t.from,
            to: t.from + t.raw.len(),
            value_from,
            negated,
        });
    }
    out
}

/// The folded form of a property key in queries and views: case- and diacritic-insensitive,
/// blanks and '_' as '-' ("Termin oddania" → "termin-oddania", "Budżet" → "budzet").
pub fn query_property_key(key: &str) -> String {
    let mut k = value_key(key);
    while k.ends_with(':') {
        k.pop();
    }
    k
}

/// The canonical summary function of a written name (English, Polish or German: "suma", "Summe" →
/// "sum"); "" for none.
pub fn query_summary_function(name: &str) -> String {
    summary_alias(&value_key(name)).unwrap_or("").to_owned()
}

// ---- names in query blocks ----------------------------------------------------------------------

/// A fence line alone: three or more backticks or tildes, after indentation and quote markers.
fn is_fence_only(line: &str) -> bool {
    let rest = line.trim_start_matches(|c: char| is_space(c) || c == '>');
    let rest = trimmed(rest);
    let Some(first) = rest.chars().next() else {
        return false;
    };
    if rest.len() < 3 || (first != '`' && first != '~') {
        return false;
    }
    rest.chars().all(|c| c == first)
}

/// The language of the fence `text` opens, lower-cased ("query"); "" when it opens none, "-" for a
/// fence without a language.
fn fence_language(text: &str) -> String {
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() && i < 3 && b[i] == b' ' {
        i += 1;
    }
    if i >= b.len() || (b[i] != b'`' && b[i] != b'~') {
        return String::new();
    }
    let marker = b[i];
    let mut n = 0;
    while i + n < b.len() && b[i + n] == marker {
        n += 1;
    }
    if n < 3 {
        return String::new();
    }
    let mut info = trimmed(&text[i + n..]);
    if marker == b'`' && info.contains('`') {
        return String::new();
    }
    info = info.trim_start_matches(|c: char| c == '{' || is_space(c));
    let end = info
        .char_indices()
        .find(|&(_, c)| is_space(c) || c == '{' || c == '}')
        .map_or(info.len(), |(i, _)| i);
    if end > 0 {
        brulion_util::unicode::to_lower(&info[..end])
    } else {
        "-".to_owned()
    }
}

/// A list item's line without its marker ("- ```query" → "```query"); other lines as they are.
fn after_list_marker(line: &str) -> &str {
    let i = line.len() - line.trim_start_matches(is_space).len();
    let rest = &line[i..];
    let mut j = i;
    let first = rest.chars().next();
    if matches!(first, Some('-' | '*' | '+')) {
        j += 1;
    } else {
        let digits: usize = rest
            .chars()
            .take_while(|&c| q_digit(c))
            .map(char::len_utf8)
            .sum();
        j += digits;
        if j == i || j >= line.len() || !matches!(line.as_bytes()[j], b'.' | b')') {
            return line;
        }
        j += 1;
    }
    if line[j..].chars().next().is_some_and(|c| !is_space(c)) {
        return line;
    }
    let skipped = line[j..].len() - line[j..].trim_start_matches(is_space).len();
    &line[j + skipped..]
}

/// The byte ranges of the bodies of the ```query blocks of `content` (their own lines, not the
/// fences): fenced code blocks, and fences inside list items.
fn query_bodies(content: &str, parsed: Option<&ParsedNote>) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    if (!content.contains("```") && !content.contains("~~~"))
        || !brulion_qt::contains_ignoring_case(content, "query")
    {
        return out;
    }
    let own;
    let note = match parsed {
        Some(n) => n,
        None => {
            // Only the blocks are read: the zone task clocks are measured in cannot matter.
            own = brulion_markdown::parse_note(
                "",
                content,
                &VaultConfig::default(),
                &jiff::tz::TimeZone::UTC,
            );
            &own
        }
    };
    let mut lines: Vec<brulion_text::Line<'_>> = Vec::new();
    for b in &note.blocks {
        if b.kind != BlockKind::ListItem && (b.kind != BlockKind::Code || b.lang != "query") {
            continue;
        }
        if lines.is_empty() {
            lines = brulion_text::split_lines(content);
        }
        let end = (b.own_end_line as i64).min(lines.len() as i64 - 1);
        let body = |first: i64, last: i64, out: &mut Vec<(usize, usize)>| {
            if last >= first && first >= 0 {
                let (f, l) = (first as usize, last as usize);
                out.push((lines[f].start, lines[l].start + lines[l].text.len()));
            }
        };
        let line = b.line as i64;
        if b.kind == BlockKind::Code {
            let last = if end > line && is_fence_only(lines[end as usize].text) {
                end - 1
            } else {
                end
            };
            body(line + 1, last, &mut out);
            continue;
        }
        let mut ln = line;
        while ln <= end {
            let raw = lines[ln as usize].text;
            let text = if ln == line {
                after_list_marker(raw)
            } else {
                trimmed(raw)
            };
            let lang = fence_language(text);
            if lang.is_empty() {
                ln += 1;
                continue;
            }
            let mut close = ln + 1;
            while close <= end && !is_fence_only(lines[close as usize].text) {
                close += 1;
            }
            if lang == "query" {
                body(ln + 1, close.min(end + 1) - 1, &mut out);
            }
            ln = close + 1;
        }
    }
    out.sort();
    out
}

/// One value of a filter as written (`part`, at `at`): bare, quoted or in `[[ ]]`.
fn add_name(kind: QueryFilterKind, part: &str, at: usize, out: &mut Vec<QueryNameRef>) {
    let mut r = QueryNameRef {
        kind,
        ..QueryNameRef::default()
    };
    let mut a = 0;
    let mut b = part.len();
    if kind == QueryFilterKind::Tag && part.starts_with('#') {
        a += 1;
    }
    let v = &part[a..b];
    let mut chars = v.chars();
    let (first, last) = (chars.next(), chars.next_back());
    if let (Some(f), Some(l)) = (first, last)
        && opens_quote(f)
        && closers_for(f).contains(l)
    {
        r.quote = Some(f);
        a += f.len_utf8();
        b -= l.len_utf8();
    } else if v.len() >= 4 && v.starts_with("[[") && v.ends_with("]]") {
        r.bracketed = true;
        a += 2;
        b -= 2;
    }
    while a < b {
        match part[a..b].chars().next() {
            Some(c) if is_space(c) => a += c.len_utf8(),
            _ => break,
        }
    }
    while b > a {
        match part[a..b].chars().next_back() {
            Some(c) if is_space(c) => b -= c.len_utf8(),
            _ => break,
        }
    }
    if a >= b {
        return;
    }
    r.value = part[a..b].to_owned();
    r.from = at + a;
    r.to = at + b;
    out.push(r);
}

/// The names in one token (at `at`), as the parser reads it.
fn token_names(token: &str, at: usize, out: &mut Vec<QueryNameRef>) {
    if token == "-" {
        return;
    }
    let neg = usize::from(token.starts_with('-'));
    let raw = &token[neg..];
    let at = at + neg;
    let value_at = quoted_property_key_end(raw)
        .map(|e| e + 2)
        .or_else(|| property_key_length(raw).map(|k| k + 2));
    if let Some(value_at) = value_at {
        let base = at + value_at;
        for_each_part(&raw[value_at..], |part, offset| {
            let skip = part.len()
                - part
                    .trim_start_matches(|c: char| is_space(c) || c == '<' || c == '>' || c == '=')
                    .len();
            let value = trimmed(&part[skip..]);
            if value.starts_with("[[") && value.ends_with("]]") && range_dots(value).is_none() {
                add_name(
                    QueryFilterKind::Ref,
                    &part[skip..],
                    base + offset + skip,
                    out,
                );
            }
        });
        return;
    }
    let Some(first) = raw.chars().next() else {
        return;
    };
    if opens_quote(first) {
        return; // a phrase
    }
    if raw.len() > 1 && first == '#' && !raw[1..].chars().next().is_some_and(is_space) {
        add_name(QueryFilterKind::Tag, &raw[1..], at + 1, out);
        return;
    }
    if raw.starts_with("[[") && raw.ends_with("]]") {
        add_name(QueryFilterKind::Ref, raw, at, out);
        return;
    }
    let Some(k) = key_length(raw) else {
        return;
    };
    if raw[k + 1..].starts_with("//") {
        return;
    }
    let Some(kind) = key_alias(&fold_key(&raw[..k])).and_then(name_kind) else {
        return;
    };
    let base = at + k + 1;
    for_each_part(&raw[k + 1..], |part, offset| {
        add_name(kind, part, base + offset, out);
    });
}

/// Can `value` stand bare as a filter value (one token, one value of a comma list)?
fn bare_value(value: &str) -> bool {
    !value.starts_with("//")
        && !value.contains("[[")
        && !value.contains("]]")
        && !value
            .chars()
            .any(|c| is_space(c) || c == ',' || opens_quote(c))
}

/// The note (`content` and its parse) has a ```query block — also a fence in a list item.
pub fn has_query_blocks(content: &str, note: &ParsedNote) -> bool {
    !query_bodies(content, Some(note)).is_empty()
}

/// Every [`QueryNameRef`] of the ```query blocks of a note, in document order. `parsed`: the
/// note's parse when the caller has it.
pub fn find_query_names(content: &str, parsed: Option<&ParsedNote>) -> Vec<QueryNameRef> {
    let mut out = Vec::new();
    for (from, to) in query_bodies(content, parsed) {
        let body = &content[from..to];
        let mut tokens = Vec::new();
        if !tokenize_into(body, &mut tokens) {
            // An unclosed quote: the query does not run; the tokens before it are still names
            // (those of the cut text before its own unclosed quote too, as the C++ keeps them).
            tokens.clear();
            tokenize_into(&body[..first_unclosed_quote(body)], &mut tokens);
        }
        for t in tokens {
            token_names(t.raw, from + t.from, &mut out);
        }
    }
    out
}

/// How `value` is written in place of `name.value`, in the name's own form; "" when no form can
/// hold it.
pub fn format_query_name(name: &QueryNameRef, value: &str) -> String {
    if trimmed(value).is_empty() || value.contains('\n') || value.contains('\r') {
        return String::new();
    }
    let brackets = value.contains("[[") || value.contains("]]");
    if name.bracketed {
        return if brackets {
            String::new()
        } else {
            value.to_owned()
        };
    }
    if let Some(q) = name.quote {
        let closes = closers_for(q).chars().any(|c| value.contains(c));
        return if closes {
            String::new()
        } else {
            value.to_owned()
        };
    }
    if bare_value(value) {
        return value.to_owned();
    }
    if brackets {
        String::new()
    } else {
        format!("[[{value}]]")
    }
}

/// Replaces filter values of ```query blocks (content in → content out); returns the content and
/// how many edits were written. Content without changes comes back as it is.
pub fn retarget_query_names(content: &str, edits: &[QueryNameEdit]) -> (String, usize) {
    if edits.is_empty() {
        return (content.to_owned(), 0);
    }
    let names = find_query_names(content, None);
    let mut replacements: Vec<(usize, usize, String)> = Vec::new();
    for e in edits {
        let Some(n) = names.iter().find(|n| n.from == e.from && n.to == e.to) else {
            continue;
        };
        let written = format_query_name(n, &e.value);
        if written.is_empty() || written == content[e.from..e.to] {
            continue;
        }
        replacements.push((e.from, e.to, written));
    }
    replacements.sort_by_key(|r| r.0);
    let mut out = String::with_capacity(content.len());
    let mut pos = 0;
    let mut count = 0;
    for (from, to, text) in &replacements {
        if *from < pos {
            continue; // overlaps an earlier edit
        }
        out.push_str(&content[pos..*from]);
        out.push_str(text);
        pos = *to;
        count += 1;
    }
    if count == 0 {
        return (content.to_owned(), 0);
    }
    out.push_str(&content[pos..]);
    (out, count)
}
