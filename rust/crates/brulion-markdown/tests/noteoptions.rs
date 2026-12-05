//! Port of `tests/core/markdown/tst_markdown_noteoptions.cpp`: a note's own options. Carries
//! flags (+ _data), widths (+ _data), widthNamesAndPixels and names; `note_options_from_properties`
//! (Rust only) checks `note_options` on properties built by hand.
//!
//! pictureBacking (+ _data), fromNotes (+ _data) and writtenValuesReadBack (+ _data) read options
//! from whole notes (`parse_note`) and write them with `pageprops`' edits.

use jiff::tz::TimeZone;

use brulion_markdown::{
    NoteOption, NoteOptions, NoteTextWidth, Properties, PropertyEditStatus, PropertyType, Value,
    VaultConfig, note_option_key, note_option_name, note_options, note_text_width_from_name,
    note_text_width_name, note_text_width_pixels, note_text_width_value, parse_note,
    parse_note_flag, parse_note_option_name, parse_note_text_width, read_page_properties,
    set_page_property,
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

fn options_of(content: &str) -> NoteOptions {
    note_options(
        &parse_note(
            "Notatka.md",
            content,
            &VaultConfig::default(),
            &TimeZone::UTC,
        )
        .properties,
    )
}

/// The light backing under pictures in a dark theme (`picture-backing` / `jasne-tlo`): a flag.
#[test]
fn picture_backing() {
    let rows: &[(&str, &str, Option<bool>)] = &[
        ("nothing", "# Notatka\n\n![[stos.png]]\n", None),
        (
            "yaml off",
            "---\npicture-backing: false\n---\n![[stos.png]]\n",
            Some(false),
        ),
        (
            "yaml polish on",
            "---\njasne-tlo: tak\n---\nZażółć gęślą jaźń\n",
            Some(true),
        ),
        ("any case", "---\nJasne-Tlo: NIE\n---\nTekst\n", Some(false)),
        (
            "logseq crlf",
            "jasne-tlo:: on\r\n\r\n- blok\r\n",
            Some(true),
        ),
        (
            "english first",
            "---\njasne-tlo: true\npicture-backing: false\n---\n",
            Some(false),
        ),
        ("no value", "---\npicture-backing: może\n---\n", None),
        (
            "block property",
            "- blok\n  picture-backing:: false\n",
            None,
        ),
    ];
    for &(row, content, backing) in rows {
        let o = options_of(content);
        assert_eq!(o.picture_backing, backing, "row {row}");
        // (The other options are left alone.)
        assert_eq!(o.picture_frames, None, "row {row}");
    }
}

#[test]
fn from_notes() {
    use NoteTextWidth::{Full, Narrow, Wide};
    type Row = (
        &'static str,
        &'static str,
        Option<bool>,
        Option<bool>,
        Option<NoteTextWidth>,
        bool,
    );
    let rows: &[Row] = &[
        ("nothing", "# Notatka\n\nTekst.", None, None, None, false),
        (
            "yaml",
            "---\nline-numbers: true\npicture-frames: false\ntext-width: wide\n---\n# Kod\n",
            Some(true),
            Some(false),
            Some(Wide),
            false,
        ),
        (
            "yaml polish",
            "---\nnumery-linii: tak\nramki: nie\nszerokosc-tekstu: pełna\nzadania: ignoruj\n---\nTekst",
            Some(true),
            Some(false),
            Some(Full),
            true,
        ),
        (
            "yaml keys any case",
            "---\nLine-Numbers: false\nRAMKI: true\n---\nTekst",
            Some(false),
            Some(true),
            None,
            false,
        ),
        (
            "logseq",
            "numery-linii:: true\nszerokosc-tekstu:: wąska\ntasks:: ignore\n\n- blok",
            Some(true),
            None,
            Some(Narrow),
            true,
        ),
        (
            "logseq crlf",
            "ramki:: false\r\n\r\n- zażółć gęślą jaźń\r\n",
            None,
            Some(false),
            None,
            false,
        ),
        // The English key decides over the Polish one.
        (
            "english first",
            "---\nnumery-linii: true\nline-numbers: false\n---\n",
            Some(false),
            None,
            None,
            false,
        ),
        // A value that is none of the option's is no option: the device's setting holds.
        (
            "no values",
            "---\nline-numbers: może\nramki: 3\ntext-width: 960\n---\n",
            None,
            None,
            None,
            false,
        ),
        (
            "empty values",
            "---\nline-numbers:\ntext-width: \"\"\n---\n",
            None,
            None,
            None,
            false,
        ),
        // Block properties are no note options.
        (
            "block property",
            "# Notatka\n\n- blok\n  line-numbers:: true\n",
            None,
            None,
            None,
            false,
        ),
        // Not at the very top: the frontmatter is the page's text.
        (
            "late frontmatter",
            "Tekst\n\n---\nline-numbers: true\n---\n",
            None,
            None,
            None,
            false,
        ),
        (
            "malformed yaml",
            "---\nline-numbers: [true\n---\nTekst",
            None,
            None,
            None,
            false,
        ),
    ];
    for &(row, content, line_numbers, picture_frames, text_width, tasks_ignored) in rows {
        let o = options_of(content);
        assert_eq!(o.line_numbers, line_numbers, "row {row}");
        assert_eq!(o.picture_frames, picture_frames, "row {row}");
        assert_eq!(o.text_width, text_width, "row {row}");
        assert_eq!(o.tasks_ignored, tasks_ignored, "row {row}");
    }
}

/// What Brulion writes (a checkbox `true`/`false`, a width's name, `ignoruj`) reads back as that
/// option, in a frontmatter and in Logseq lines, and only the option's line changes.
#[test]
fn written_values_read_back() {
    let rows: &[(&str, &str, bool)] = &[
        ("no properties", "# Notatka\n\nZażółć gęślą jaźń.\n", true),
        ("yaml", "---\ntags: [kod]\n---\n# Notatka\n", false),
        ("yaml crlf", "---\r\ntags: [kod]\r\n---\r\nTekst\r\n", true),
        ("logseq", "alias:: Kod\n\n- blok\n", true),
    ];
    for &(row, content, polish) in rows {
        let mut text = content.to_string();
        let mut set = |option: NoteOption, value: Value, kind: PropertyType| {
            let props = read_page_properties(&text);
            let r = set_page_property(
                &text,
                props.add_target(),
                note_option_key(option, polish),
                &value,
                kind,
            );
            assert_eq!(
                r.status,
                PropertyEditStatus::Changed,
                "row {row}: {option:?}"
            );
            text = r.content;
        };
        set(
            NoteOption::LineNumbers,
            Value::Bool(true),
            PropertyType::Checkbox,
        );
        set(
            NoteOption::PictureFrames,
            Value::Bool(false),
            PropertyType::Checkbox,
        );
        set(
            NoteOption::PictureBacking,
            Value::Bool(false),
            PropertyType::Checkbox,
        );
        set(
            NoteOption::TextWidth,
            note_text_width_value(NoteTextWidth::Full, polish).into(),
            PropertyType::Text,
        );
        set(
            NoteOption::Tasks,
            (if polish { "ignoruj" } else { "ignore" }).into(),
            PropertyType::Text,
        );
        let o = options_of(&text);
        assert_eq!(o.line_numbers, Some(true), "row {row}");
        assert_eq!(o.picture_frames, Some(false), "row {row}");
        assert_eq!(o.picture_backing, Some(false), "row {row}");
        assert_eq!(o.text_width, Some(NoteTextWidth::Full), "row {row}");
        assert!(o.tasks_ignored, "row {row}");
        // The text after the properties stays as it was (C++: from the line break before the
        // last one).
        let before_last = &content[..content.len() - 1];
        let body = &content[before_last.rfind('\n').map_or(0, |i| i + 1)..];
        assert!(text.ends_with(body), "row {row}: {text}");
    }
}
