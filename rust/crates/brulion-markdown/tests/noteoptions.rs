//! Port of `tests/core/markdown/tst_markdown_noteoptions.cpp`: a note's own options. Carries
//! flags (+ _data), widths (+ _data), widthNamesAndPixels and names; `note_options_from_properties`
//! (Rust only) checks `note_options` on properties built by hand.
//!
//! Left for the `parse_note` / `pageprops` ports (they read options from whole notes):
//! pictureBacking (+ _data), fromNotes (+ _data), writtenValuesReadBack (+ _data).

use brulion_markdown::{
    NoteOption, NoteOptions, NoteTextWidth, Properties, Value, note_option_key, note_option_name,
    note_options, note_text_width_from_name, note_text_width_name, note_text_width_pixels,
    note_text_width_value, parse_note_flag, parse_note_option_name, parse_note_text_width,
};

#[test]
fn flags() {
    let rows: Vec<(&str, Value, Option<bool>)> = vec![
        ("bool true", Value::Bool(true), Some(true)),
        ("bool false", Value::Bool(false), Some(false)),
        ("1", Value::Int(1), Some(true)),
        ("0", Value::Int(0), Some(false)),
        ("2", Value::Int(2), None),
        ("0.5", Value::Double(0.5), None),
        ("tak", "tak".into(), Some(true)),
        ("NIE", "NIE".into(), Some(false)),
        ("Yes", "Yes".into(), Some(true)),
        ("off", " off ".into(), Some(false)),
        ("on", "on".into(), Some(true)),
        ("quoted", "\"true\"".into(), Some(true)),
        (
            "list",
            Value::StringList(vec!["false".into(), "true".into()]),
            Some(false),
        ),
        ("empty", "".into(), None),
        ("invalid", Value::Null, None),
        ("word", "może".into(), None),
        ("prawda", "prawda".into(), None),
    ];
    for (name, value, expected) in rows {
        assert_eq!(parse_note_flag(&value), expected, "row {name}");
    }
}

#[test]
fn widths() {
    use NoteTextWidth::*;
    let rows: &[(&str, &str, Option<NoteTextWidth>)] = &[
        ("narrow", "narrow", Some(Narrow)),
        ("Wide", "Wide", Some(Wide)),
        ("FULL", "FULL", Some(Full)),
        ("normal", "normal", Some(Normal)),
        ("wąska", "wąska", Some(Narrow)),
        ("waska", "waska", Some(Narrow)),
        ("WĄSKA", "WĄSKA", Some(Narrow)),
        ("pełna", "pełna", Some(Full)),
        ("pelna", "pelna", Some(Full)),
        ("szeroka", "szeroka", Some(Wide)),
        ("normalna", "normalna", Some(Normal)),
        ("pixels", "960", None),
        ("wider", "wider", None),
        ("empty", "", None),
    ];
    for &(name, value, expected) in rows {
        assert_eq!(
            parse_note_text_width(&Value::from(value)),
            expected,
            "row {name}"
        );
    }
}

#[test]
fn width_names_and_pixels() {
    use NoteTextWidth::*;
    for w in [Narrow, Normal, Wide, Full] {
        assert_eq!(note_text_width_from_name(note_text_width_name(w)), Some(w));
        assert_eq!(
            parse_note_text_width(&note_text_width_value(w, true).into()),
            Some(w)
        );
        assert_eq!(
            parse_note_text_width(&note_text_width_value(w, false).into()),
            Some(w)
        );
    }
    assert_eq!(note_text_width_value(Narrow, true), "wąska");
    assert_eq!(note_text_width_pixels(Narrow), 600);
    assert_eq!(note_text_width_pixels(Normal), 680);
    assert_eq!(note_text_width_pixels(Wide), 960);
    assert_eq!(note_text_width_pixels(Full), 0);
    assert_eq!(note_text_width_from_name("pełna"), None);
}

#[test]
fn names() {
    use NoteOption::*;
    for o in [LineNumbers, PictureFrames, TextWidth, Tasks, PictureBacking] {
        assert_eq!(parse_note_option_name(note_option_name(o)), Some(o));
    }
    assert_eq!(
        parse_note_option_name("pictureBacking"),
        Some(PictureBacking)
    );
    assert_eq!(parse_note_option_name("lineNumbers"), Some(LineNumbers));
    assert_eq!(parse_note_option_name("line-numbers"), None);
    assert_eq!(note_option_key(LineNumbers, false), "line-numbers");
    assert_eq!(note_option_key(LineNumbers, true), "numery-linii");
    assert_eq!(note_option_key(PictureFrames, true), "ramki");
    assert_eq!(note_option_key(TextWidth, true), "szerokosc-tekstu");
    assert_eq!(note_option_key(Tasks, true), "zadania");
    assert_eq!(note_option_key(PictureBacking, false), "picture-backing");
    assert_eq!(note_option_key(PictureBacking, true), "jasne-tlo");
}

/// (Rust only) `note_options` on properties as `parse_note` keeps them (keys lower case): the
/// English key decides over the Polish one, values that are none of the option's are no option.
#[test]
fn note_options_from_properties() {
    let props = |pairs: &[(&str, Value)]| -> Properties {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect()
    };
    assert_eq!(note_options(&Properties::new()), NoteOptions::default());
    let o = note_options(&props(&[
        ("numery-linii", Value::Bool(true)),
        ("line-numbers", Value::Bool(false)),
        ("ramki", "tak".into()),
        ("szerokosc-tekstu", "Pełna".into()),
        ("zadania", "ignoruj".into()),
        ("jasne-tlo", Value::Int(3)),
    ]));
    assert_eq!(o.line_numbers, Some(false));
    assert_eq!(o.picture_frames, Some(true));
    assert_eq!(o.text_width, Some(NoteTextWidth::Full));
    assert!(o.tasks_ignored);
    assert_eq!(o.picture_backing, None);
    let o = note_options(&props(&[
        (
            "text-width",
            Value::List(vec!["wide".into(), "narrow".into()]),
        ),
        ("picture-backing", "'off'".into()),
    ]));
    assert_eq!(o.text_width, Some(NoteTextWidth::Wide));
    assert_eq!(o.picture_backing, Some(false));
    assert_eq!(o.line_numbers, None);
    assert!(!o.tasks_ignored);
}
