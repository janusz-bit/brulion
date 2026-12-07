//! Polish catalog translations for `brulion-app-entry` (ports
//! `TestAppEntry::wordsForTheDeviceAndLanguage` in its own test binary because
//! `brulion_tr::set_translator` is process-global).

use std::sync::Arc;

use brulion_app_entry::journal_look;

fn polish_translator(context: &str, text: &str, _disambiguation: &str) -> Option<String> {
    let translated = match (context, text) {
        ("ContentJournalDay", "Today") => "Dziś",
        ("ContentJournalDay", "Yesterday") => "Wczoraj",
        ("ContentJournalDay", "Open as page") => "Otwórz jako stronę",
        ("ContentJournalDay", "What's on today? Tap to start writing.") => {
            "Co dziś w planach? Stuknij, aby zacząć pisać."
        }
        ("ContentJournalDay", "What's on today? Click to start writing.") => {
            "Co dziś w planach? Kliknij, aby zacząć pisać."
        }
        ("ContentJournalDay", "Nothing written on this day. Tap to start writing.") => {
            "Tego dnia nic nie zapisano. Stuknij, aby zacząć pisać."
        }
        ("ContentJournalDay", "Nothing written on this day. Click to start writing.") => {
            "Tego dnia nic nie zapisano. Kliknij, aby zacząć pisać."
        }
        ("ContentJournalDay", "Nothing written today yet.") => "Dziś jeszcze nic nie napisano.",
        ("ContentJournalDay", "Nothing written on this day.") => "Tego dnia nic nie napisano.",
        _ => return None,
    };
    Some(translated.to_owned())
}

#[test]
fn words_for_device_in_polish() {
    brulion_tr::set_translator(Some(Arc::new(polish_translator)));

    let cases = [
        (
            "desktop",
            false,
            "Co dziś w planach? Kliknij, aby zacząć pisać.",
        ),
        (
            "touch",
            true,
            "Co dziś w planach? Stuknij, aby zacząć pisać.",
        ),
    ];
    for (name, touch, expected_prompt) in cases {
        let look = journal_look(touch);
        assert_eq!(look.prompt_today(), expected_prompt, "case: {name}");
        assert_eq!(look.open_as_page, "Otwórz jako stronę", "case: {name}");
        assert_eq!(look.today_word, "Dziś", "case: {name}");
        assert_eq!(look.yesterday_word, "Wczoraj", "case: {name}");
    }

    brulion_tr::set_translator(None);
}
