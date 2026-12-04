//! A note's own options (`noteoptions.h`; docs/SYNTAX.md §4 "Note options"): how this one note is
//! shown where it differs from the device's settings — line numbers beside its code blocks, frames
//! around its pictures, a light backing under its pictures in a dark theme, its text width — and
//! whether its tasks are left out of the task lists. They are page properties (YAML frontmatter or
//! Logseq `key:: value` lines), so they travel with the file; a note without them follows the
//! device's settings. Written through `setPageProperty()` (`pageprops.h`), so an edit changes only
//! that property's line.
//!
//! No differences from the C++ (a `QVariant` is a [`Value`]; "no value" is `None`).

use brulion_util::unicode::to_lower;

use crate::tasks::tasks_ignored_in;
use crate::types::Properties;
use crate::value::Value;

/// The options a note can set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NoteOption {
    /// Line numbers beside code blocks: a flag.
    LineNumbers,
    /// A frame around pictures: a flag.
    PictureFrames,
    /// The width text keeps within: a [`NoteTextWidth`].
    TextWidth,
    /// The note's tasks left out of the task lists (`tasks: ignore`, §5).
    Tasks,
    /// A light backing under pictures in a dark theme: a flag.
    PictureBacking,
}

const ALL_OPTIONS: [NoteOption; 5] = [
    NoteOption::LineNumbers,
    NoteOption::PictureFrames,
    NoteOption::TextWidth,
    NoteOption::Tasks,
    NoteOption::PictureBacking,
];

/// The text widths a note can ask for (the device's choices of Settings → Editor → Text width).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NoteTextWidth {
    Narrow,
    Normal,
    Wide,
    Full,
}

const ALL_WIDTHS: [NoteTextWidth; 4] = [
    NoteTextWidth::Narrow,
    NoteTextWidth::Normal,
    NoteTextWidth::Wide,
    NoteTextWidth::Full,
];

/// The option's name in the app ("lineNumbers", "pictureFrames", "textWidth", "tasks",
/// "pictureBacking").
pub fn note_option_name(option: NoteOption) -> &'static str {
    match option {
        NoteOption::LineNumbers => "lineNumbers",
        NoteOption::PictureFrames => "pictureFrames",
        NoteOption::TextWidth => "textWidth",
        NoteOption::Tasks => "tasks",
        NoteOption::PictureBacking => "pictureBacking",
    }
}

/// The option named `name` ([`note_option_name`]), or `None`.
pub fn parse_note_option_name(name: &str) -> Option<NoteOption> {
    ALL_OPTIONS
        .into_iter()
        .find(|&o| note_option_name(o) == name)
}

/// The page property keys an option is read from, lower case: the English key first, then the
/// Polish one (`line-numbers`, `numery-linii`; `picture-frames`, `ramki`; `text-width`,
/// `szerokosc-tekstu`; `tasks`, `zadania`; `picture-backing`, `jasne-tlo`). The first key the
/// page has decides.
pub fn note_option_keys(option: NoteOption) -> [&'static str; 2] {
    match option {
        NoteOption::LineNumbers => ["line-numbers", "numery-linii"],
        NoteOption::PictureFrames => ["picture-frames", "ramki"],
        NoteOption::TextWidth => ["text-width", "szerokosc-tekstu"],
        NoteOption::Tasks => ["tasks", "zadania"],
        NoteOption::PictureBacking => ["picture-backing", "jasne-tlo"],
    }
}

/// The key Brulion writes for a new option: the English one, or the Polish one (`polish`).
pub fn note_option_key(option: NoteOption, polish: bool) -> &'static str {
    note_option_keys(option)[usize::from(polish)]
}

/// A value as text: a list by its first item, quotes of a Logseq line dropped, trimmed.
fn value_text(value: &Value) -> String {
    let text = if value.is_list() {
        value
            .to_string_list()
            .into_iter()
            .next()
            .unwrap_or_default()
    } else {
        value.to_qstring()
    };
    let mut text = text.trim();
    let b = text.as_bytes();
    if b.len() >= 2
        && ((b[0] == b'"' && b[b.len() - 1] == b'"') || (b[0] == b'\'' && b[b.len() - 1] == b'\''))
    {
        text = text[1..text.len() - 1].trim();
    }
    text.to_string()
}

/// Lower case without the Polish diacritics ("Pełna" → "pelna").
fn folded(text: &str) -> String {
    to_lower(text)
        .chars()
        .map(|c| match c {
            'ą' => 'a',
            'ć' => 'c',
            'ę' => 'e',
            'ł' => 'l',
            'ń' => 'n',
            'ó' => 'o',
            'ś' => 's',
            'ź' | 'ż' => 'z',
            c => c,
        })
        .collect()
}

/// A flag's value: `true` / `yes` / `tak` / `on` / `1` or `false` / `no` / `nie` / `off` / `0`
/// (any case, a YAML bool or number, a list's first item); anything else is no value.
pub fn parse_note_flag(value: &Value) -> Option<bool> {
    let number = match *value {
        Value::Bool(b) => return Some(b),
        Value::Int(n) => Some(n as f64),
        Value::Double(d) => Some(d),
        _ => None,
    };
    if let Some(n) = number {
        return if n == 1.0 {
            Some(true)
        } else if n == 0.0 {
            Some(false)
        } else {
            None
        };
    }
    let v = to_lower(&value_text(value));
    if ["true", "yes", "tak", "on", "1"].contains(&v.as_str()) {
        return Some(true);
    }
    if ["false", "no", "nie", "off", "0"].contains(&v.as_str()) {
        return Some(false);
    }
    None
}

/// A width's name in the app and in an English note ("narrow", "normal", "wide", "full").
pub fn note_text_width_name(width: NoteTextWidth) -> &'static str {
    match width {
        NoteTextWidth::Narrow => "narrow",
        NoteTextWidth::Normal => "normal",
        NoteTextWidth::Wide => "wide",
        NoteTextWidth::Full => "full",
    }
}

/// The width named `name` ([`note_text_width_name`], exactly), or `None`.
pub fn note_text_width_from_name(name: &str) -> Option<NoteTextWidth> {
    ALL_WIDTHS
        .into_iter()
        .find(|&w| note_text_width_name(w) == name)
}

/// What Brulion writes for a width: the English name, or the Polish one (`wąska` …).
pub fn note_text_width_value(width: NoteTextWidth, polish: bool) -> &'static str {
    if !polish {
        return note_text_width_name(width);
    }
    match width {
        NoteTextWidth::Narrow => "wąska",
        NoteTextWidth::Normal => "normalna",
        NoteTextWidth::Wide => "szeroka",
        NoteTextWidth::Full => "pełna",
    }
}

/// A width's value: `narrow` / `wąska`, `normal` / `normalna`, `wide` / `szeroka`, `full` /
/// `pełna` (any case, diacritics optional, a list's first item); anything else is no value.
pub fn parse_note_text_width(value: &Value) -> Option<NoteTextWidth> {
    let v = folded(&value_text(value));
    ALL_WIDTHS
        .into_iter()
        .find(|&w| v == note_text_width_name(w) || v == folded(note_text_width_value(w, true)))
}

/// The width in pixels the editor keeps text within, as Settings → Editor → Text width stores it
/// (600, 680, 960; 0 for the full width).
pub fn note_text_width_pixels(width: NoteTextWidth) -> u32 {
    match width {
        NoteTextWidth::Narrow => 600,
        NoteTextWidth::Normal => 680,
        NoteTextWidth::Wide => 960,
        NoteTextWidth::Full => 0,
    }
}

/// The options a note sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct NoteOptions {
    pub line_numbers: Option<bool>,
    pub picture_frames: Option<bool>,
    pub text_width: Option<NoteTextWidth>,
    pub tasks_ignored: bool,
    pub picture_backing: Option<bool>,
}

/// The options of a note from its properties as `parse_note` keeps them
/// (`ParsedNote::properties`: keys lower case). For each option the first of its keys the note
/// has decides; a value that is none of the option's is no option (the device's setting holds).
pub fn note_options(properties: &Properties) -> NoteOptions {
    // The value of the first of the option's keys the note has (null: none).
    let value_of = |option: NoteOption| -> &Value {
        static NULL: Value = Value::Null;
        note_option_keys(option)
            .into_iter()
            .find_map(|key| properties.get(key))
            .unwrap_or(&NULL)
    };
    NoteOptions {
        line_numbers: parse_note_flag(value_of(NoteOption::LineNumbers)),
        picture_frames: parse_note_flag(value_of(NoteOption::PictureFrames)),
        text_width: parse_note_text_width(value_of(NoteOption::TextWidth)),
        tasks_ignored: tasks_ignored_in(properties),
        picture_backing: parse_note_flag(value_of(NoteOption::PictureBacking)),
    }
}
