//! `helpIsTranslatedSchemaStaysEnglish` of `tst_cli_args.cpp`: the help printed for people is
//! translatable (context `brulion::cli`); the schema, `help --json` and the MCP tools keep the
//! English source. The translator is process-wide, so this is a test file of its own.

use std::sync::Arc;

use brulion_cli::registry::{find_command, help_text, schema_document};

fn polish(context: &str, source: &str, _disambiguation: &str) -> Option<String> {
    if context != "brulion::cli" {
        return None;
    }
    match source {
        "Quick capture into today's journal, as the app's: a date in it makes a task with ⏰ or 📅" => {
            Some("Szybka notatka do dzisiejszego dziennika".to_owned())
        }
        "What to capture (English or Polish; German with a German language, e.g. --lang de)" => {
            Some("Co zanotować".to_owned())
        }
        "Arguments:" => Some("Argumenty:".to_owned()),
        _ => None,
    }
}

#[test]
fn help_is_translated_schema_stays_english() {
    brulion_tr::set_translator(Some(Arc::new(polish)));
    let capture = find_command("capture").expect("capture");
    let help = help_text("brulion-cli", Some(capture));
    let all = help_text("brulion-cli", None);
    let schema = schema_document()
        .value("commands")
        .to_object()
        .value("capture")
        .to_object();
    brulion_tr::set_translator(None);

    assert!(
        help.contains("Szybka notatka do dzisiejszego dziennika"),
        "{help}"
    );
    assert!(help.contains("Co zanotować"));
    assert!(help.contains("Argumenty:"));
    assert!(
        all.lines().any(|l| l.starts_with("  capture")
            && l.ends_with(" Szybka notatka do dzisiejszego dziennika")),
        "{all}"
    );
    assert!(
        schema
            .value("description")
            .to_qstring()
            .starts_with("Quick capture into today's journal")
    );
    assert_eq!(
        schema
            .value("properties")
            .get("text")
            .get("description")
            .to_qstring(),
        "What to capture (English or Polish; German with a German language, e.g. --lang de)"
    );
    assert_eq!(
        capture.def.summary,
        "Quick capture into today's journal, as the app's: a date in it makes a task with ⏰ or 📅"
    );
    // Without a catalog: English.
    assert!(help_text("brulion-cli", Some(capture)).contains(
        "What to capture (English or Polish; German with a German language, e.g. --lang de)"
    ));
}
