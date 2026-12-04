//! The template functions of `tst_markdown_edit.cpp` (applyTemplate): templateVariables,
//! templateFormats, templateCursor, templateTolerance, templateExtensionVariables,
//! templatePeriods. (The rest of tst_markdown_edit.cpp is ported with the edit functions.)

use std::cell::RefCell;

use brulion_dates::QtLocale;
use brulion_dates::UiLocale;
use brulion_markdown::{TemplateVars, apply_template, format_date_time};
use jiff::civil::{date, datetime};

fn vars(locale: UiLocale, title: &str) -> TemplateVars<'_> {
    TemplateVars {
        now: datetime(2026, 10, 14, 9, 5, 0, 0),
        title,
        locale,
        end: None,
        variable: None,
    }
}

fn pl() -> TemplateVars<'static> {
    vars(UiLocale::Polish, "")
}

fn text(tpl: &str, v: &TemplateVars<'_>) -> String {
    apply_template(tpl, v).text
}

#[test]
fn template_variables() {
    let r = apply_template(
        "# {{title}}\n{{date}} {{time}} ({{weekday}})",
        &vars(UiLocale::Polish, "Dziennik"),
    );
    assert_eq!(r.text, "# Dziennik\n2026-10-14 09:05 (środa)");
    assert_eq!(r.cursor, None);
    assert_eq!(
        text("{{weekday}}", &vars(UiLocale::English, "")),
        "Wednesday"
    );
}

#[test]
fn template_formats() {
    assert_eq!(
        text("{{date:dddd, d MMMM yyyy}}", &pl()),
        "środa, 14 października 2026"
    );
    assert_eq!(
        text("{{date:dddd, d MMMM yyyy}}", &vars(UiLocale::English, "")),
        "Wednesday, 14 October 2026"
    );
    assert_eq!(text("{{time:HH:mm:ss}}", &pl()), "09:05:00");
    assert_eq!(text("{{date:ddd}}", &vars(UiLocale::English, "")), "Wed");
    assert_eq!(
        text("{{time:h:mm AP}}", &vars(UiLocale::English, "")),
        "9:05 AM"
    );
    assert_eq!(
        text("{{date:yyyy-MM-dd'T'HH:mm}}", &pl()),
        "2026-10-14T09:05"
    );
}

#[test]
fn template_cursor() {
    let r = apply_template(
        "# {{title}}\n\n- {{cursor}}\n{{cursor}}end",
        &vars(UiLocale::Polish, "Żółw"),
    );
    assert_eq!(r.text, "# Żółw\n\n- \nend");
    // The C++ expects the UTF-16 length of the text before it; here its byte length.
    assert_eq!(r.cursor, Some("# Żółw\n\n- ".len()));
}

#[test]
fn template_tolerance() {
    assert_eq!(
        text(
            "{{ Title }} {{unknown}} {{date:}} {{",
            &vars(UiLocale::Polish, "T")
        ),
        "T {{unknown}} 2026-10-14 {{"
    );
    assert_eq!(
        text("{{title}}", &vars(UiLocale::Polish, "{{date}}")),
        "{{date}}"
    );
    assert_eq!(text("{{TIME}}", &pl()), "09:05");
    assert_eq!(text("{{week:x}}", &pl()), "{{week:x}}");
}

#[test]
fn template_extension_variables() {
    // {{<extension>/<name> arguments}}: the extension's (docs/TEMPLATES.md "Variables of
    // extensions"); a macro {{ext:…}} stays as written, so a note made from the template has it.
    let calls = RefCell::new(Vec::<String>::new());
    let variable = |extension: &str, name: &str, arguments: &str| -> Option<String> {
        calls
            .borrow_mut()
            .push(format!("{extension}/{name}({arguments})"));
        match name {
            "plan" => Some(format!("- Przysiad 3 × 5\n- {arguments}")),
            "pusta" => Some(String::new()),
            _ => None, // unknown or failed: as written
        }
    };
    let mut v = vars(UiLocale::Polish, "Trening");
    v.variable = Some(&variable);
    assert_eq!(
        text(
            "# {{title}}\n{{silownia/plan Wiosłowanie}}\nRekord: {{ext:silownia/rekord Przysiad}}\n{{ Nawyki/pusta }}|{{silownia/nieznana x}}|{{a/b c d}}",
            &v
        ),
        "# Trening\n- Przysiad 3 × 5\n- Wiosłowanie\nRekord: {{ext:silownia/rekord Przysiad}}\n|{{silownia/nieznana x}}|{{a/b c d}}"
    );
    assert_eq!(
        *calls.borrow(),
        [
            "silownia/plan(Wiosłowanie)",
            "nawyki/pusta()",
            "silownia/nieznana(x)",
            "a/b(c d)"
        ]
    );
    // Not variables: a name no macro could have, a slash path, two lines; unset, all stay.
    calls.borrow_mut().clear();
    assert_eq!(
        text("{{a/-x}} {{a/b/c}} {{a/b\nc}} {{/b}}", &v),
        "{{a/-x}} {{a/b/c}} {{a/b\nc}} {{/b}}"
    );
    assert!(calls.borrow().is_empty());
    assert_eq!(
        text("{{silownia/plan}} {{date}}", &pl()),
        "{{silownia/plan}} 2026-10-14"
    );
}

#[test]
fn template_periods() {
    // 2026-10-14 is in ISO week 42; without an end {{end}} is the day itself.
    assert_eq!(
        text("Tydzień {{week}}: {{date}}–{{end}}", &pl()),
        "Tydzień 42: 2026-10-14–2026-10-14"
    );
    let mut week = TemplateVars {
        now: datetime(2026, 12, 28, 9, 5, 0, 0),
        title: "2026-W53",
        locale: UiLocale::Polish,
        end: Some(date(2027, 1, 3)),
        variable: None,
    };
    assert_eq!(
        text(
            "# Tydzień {{week}} ({{date:d MMMM}} – {{end:d MMMM yyyy}})",
            &week
        ),
        "# Tydzień 53 (28 grudnia – 3 stycznia 2027)"
    );
    // 2027-01-01 is in week 53 of 2026: the ISO week, not the calendar's.
    week.now = datetime(2027, 1, 1, 8, 0, 0, 0);
    assert_eq!(text("{{ WEEK }}", &week), "53");
    let mut month = TemplateVars {
        now: datetime(2026, 2, 1, 7, 0, 0, 0),
        title: "2026-02",
        locale: UiLocale::English,
        end: Some(date(2026, 2, 28)),
        variable: None,
    };
    assert_eq!(
        text("{{date:MMMM}} {{date:d}}–{{end:d}}", &month),
        "February 1–28"
    );
    assert_eq!(text("{{month}}", &month), "February");
    month.locale = UiLocale::Polish;
    assert_eq!(
        text("# {{Month}} {{date:yyyy}} ({{date:MMMM}})", &month),
        "# luty 2026 (lutego)"
    );
    assert_eq!(text("{{month:x}}", &month), "{{month:x}}");
}

/// Qt writes a null string for a format of a lone `'`: the variable stays as written (found by
/// the differential check against the C++).
#[test]
fn template_empty_format_kept() {
    assert_eq!(
        text("{{date:'}} {{time: ' }} {{end:'}} {{date:''}}", &pl()),
        "{{date:'}} {{time: ' }} {{end:'}} '"
    );
}

#[test]
fn end_to_end_template_part() {
    // The template step of tst_markdown_edit.cpp's endToEnd (the parsing steps come with
    // parseNote's port).
    let tpl = apply_template(
        "# {{date:dddd}}\n- [ ] {{cursor}}Przegląd [[Projekt]] ⏰ {{date}} 09:30",
        &TemplateVars {
            now: datetime(2026, 10, 14, 8, 0, 0, 0),
            title: "x",
            locale: UiLocale::Polish,
            end: None,
            variable: None,
        },
    );
    assert_eq!(
        tpl.text,
        "# środa\n- [ ] Przegląd [[Projekt]] ⏰ 2026-10-14 09:30"
    );
    assert_eq!(tpl.cursor, Some("# środa\n- [ ] ".len()));
}

/// Qt's date-time format letters beyond the C++ rows: what QLocale::toString(QDateTime, format)
/// gives (an oracle program against the dev shell's Qt, TZ=Europe/Warsaw).
#[test]
fn date_time_formats() {
    let afternoon = datetime(2026, 10, 14, 15, 7, 3, 450_000_000);
    let midnight = datetime(2026, 1, 2, 0, 0, 0, 5_000_000);
    let rows: &[(&str, jiff::civil::DateTime, QtLocale, &str)] = &[
        ("hh:mm ap", afternoon, QtLocale::C, "03:07 pm"),
        ("h A", midnight, QtLocale::C, "12 AM"),
        ("H:m:s", afternoon, QtLocale::C, "15:7:3"),
        ("HH:mm:ss.zzz", afternoon, QtLocale::C, "15:07:03.450"),
        ("s.z", afternoon, QtLocale::C, "3.45"),
        ("s.z", midnight, QtLocale::C, "0.005"),
        ("hhh", afternoon, QtLocale::C, "1515"),
        ("'h' h", afternoon, QtLocale::C, "h 15"),
        ("ddd d MMM", afternoon, QtLocale::Polish, "śr. 14 paź"),
        ("yy y", afternoon, QtLocale::C, "26 y"),
        ("mmm", afternoon, QtLocale::C, "077"),
        ("zz", midnight, QtLocale::C, "005"),
        ("Ap aP a", afternoon, QtLocale::Polish, "PM PM pm"),
        (
            "ddddd MMMMM",
            afternoon,
            QtLocale::Polish,
            "środa14 października10",
        ),
        ("'", afternoon, QtLocale::C, ""),
        ("'abc", afternoon, QtLocale::C, "abc"),
        ("''", afternoon, QtLocale::C, "'"),
        // Known difference: the zone (Qt writes "iCEST'3" and "CEST" in Europe/Warsaw).
        ("it''s", afternoon, QtLocale::C, "i'3"),
        ("t", afternoon, QtLocale::C, ""),
    ];
    for &(format, dt, locale, want) in rows {
        assert_eq!(format_date_time(dt, format, locale), want, "{format}");
    }
}
