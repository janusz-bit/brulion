//! Localized strings (PL/EN/DE), Polish/English/German pluralization, and ASCII whitespace helpers.

use brulion_plugin_sdk::brulion;

#[derive(Debug, Clone, Copy)]
pub struct WrittenStrings {
    pub tag: &'static str,
    pub page: &'static str,
    pub list_page: &'static str,
    pub every_day: &'static str,
}

const WRITTEN_PL: WrittenStrings = WrittenStrings {
    tag: "nawyk",
    page: "Nawyki",
    list_page: "Lista nawyków",
    every_day: "codziennie",
};

const WRITTEN_EN: WrittenStrings = WrittenStrings {
    tag: "habit",
    page: "Habits",
    list_page: "Habit list",
    every_day: "every day",
};

const WRITTEN_DE: WrittenStrings = WrittenStrings {
    tag: "habit",
    page: "Habits",
    list_page: "Habit list",
    every_day: "täglich",
};

#[derive(Debug, Clone, Copy)]
pub struct UnitForms {
    pub days: &'static [&'static str],
    pub times: &'static [&'static str],
    pub weeks: &'static [&'static str],
    pub months: &'static [&'static str],
    pub years: &'static [&'static str],
}

#[derive(Debug, Clone, Copy)]
pub struct PeriodForms {
    pub week: &'static str,
    pub month: &'static str,
    pub year: &'static str,
    pub any: &'static str,
}

#[derive(Debug, Clone, Copy)]
pub struct UiStrings {
    pub title: &'static str,
    pub page_summary: &'static str,
    pub previous_month: &'static str,
    pub next_month: &'static str,
    pub this_month: &'static str,
    pub add_label: &'static str,
    pub tick_label: &'static str,
    pub done_of: &'static str,
    pub with_problem: &'static [&'static str],
    pub no_habits: &'static str,
    pub no_habits_text: &'static str,
    pub add_habit: &'static str,
    pub streak: &'static str,
    pub longest: &'static str,
    pub completed: &'static str,
    pub units: UnitForms,
    pub periods: PeriodForms,
    pub duplicate: &'static str,
    pub not_understood: &'static str,
    pub more: &'static str,
    pub done_today: &'static str,
    pub skip_today: &'static str,
    pub no_check_today: &'static str,
    pub open_definition: &'static str,
    pub open_todays_journal: &'static str,
    pub done: &'static str,
    pub skipped: &'static str,
    pub no_check: &'static str,
    pub open_days_journal: &'static str,
    pub marked_today: &'static str,
    pub marked: &'static str,
    pub day_skipped: &'static str,
    pub removed: &'static str,
    pub undo: &'static str,
    pub not_saved: &'static str,
    pub new_habit: &'static str,
    pub name: &'static str,
    pub name_placeholder: &'static str,
    pub how_often: &'static str,
    pub schedule_placeholder: &'static str,
    pub no_name: &'static str,
    pub taken: &'static str,
    pub schedule_not_understood: &'static str,
    pub added: &'static str,
    pub open: &'static str,
    pub which_habit: &'static str,
    pub all_done: &'static str,
    pub state_words: &'static str,
    pub no_such_habit: &'static str,
    pub ambiguous_habit: &'static str,
    pub encrypted_note: &'static str,
    pub read_only_note: &'static str,
    pub page_habit_rename_unsupported: &'static str,
    pub unsupported_frontmatter: &'static str,
    pub bad_name: &'static str,
    pub bad_date: &'static str,
    pub macro_streak: &'static str,
    pub macro_habit: &'static str,
    pub macro_example: &'static str,
    pub macro_unknown: &'static str,
    pub panel_today: &'static str,
}

const UI_PL: UiStrings = UiStrings {
    title: "Nawyki",
    page_summary: "Codzienne punkty odhaczane w dzienniku",
    previous_month: "Poprzedni miesiąc",
    next_month: "Następny miesiąc",
    this_month: "Ten miesiąc",
    add_label: "Nawyki: dodaj nawyk",
    tick_label: "Nawyki: odhacz nawyk",
    done_of: "%d z %d zrobione dziś",
    with_problem: &["%d z problemem", "%d z problemem", "%d z problemem"],
    no_habits: "Nie ma jeszcze nawyków",
    no_habits_text: "Dodaj go tutaj albo dopisz do dowolnego punktu właściwość „habit:: codziennie” (albo „pn, śr, pt”, „3 razy w tygodniu”). Odhaczaj tutaj albo w dzienniku: „- [x] Nazwa #nawyk”.",
    add_habit: "Dodaj nawyk",
    streak: "Seria: %s",
    longest: "najdłuższa: %s",
    completed: "wykonano: %s",
    units: UnitForms {
        days: &["%d dzień", "%d dni", "%d dni"],
        times: &["%d raz", "%d razy", "%d razy"],
        weeks: &["%d tydzień", "%d tygodnie", "%d tygodni"],
        months: &["%d miesiąc", "%d miesiące", "%d miesięcy"],
        years: &["%d rok", "%d lata", "%d lat"],
    },
    periods: PeriodForms {
        week: "%d z %d w tym tygodniu",
        month: "%d z %d w tym miesiącu",
        year: "%d z %d w tym roku",
        any: "%d z %d w tym okresie",
    },
    duplicate: "Zapisany dwa razy — ta definicja nie jest używana",
    not_understood: "Niezrozumiały harmonogram: „%s”",
    more: "Więcej",
    done_today: "Zrobione dziś",
    skip_today: "Pomiń dziś",
    no_check_today: "Bez odhaczenia dziś",
    open_definition: "Otwórz definicję",
    open_todays_journal: "Otwórz dzisiejszy dziennik",
    done: "Zrobione",
    skipped: "Pominięte (seria trwa)",
    no_check: "Bez odhaczenia",
    open_days_journal: "Otwórz dziennik tego dnia",
    marked_today: "Zrobione na dziś: %s",
    marked: "Odhaczono: %s",
    day_skipped: "Pominięto dzień: %s",
    removed: "Cofnięto odhaczenie: %s",
    undo: "Cofnij",
    not_saved: "Nie udało się zapisać dziennika.",
    new_habit: "Nowy nawyk",
    name: "Nazwa",
    name_placeholder: "np. Medytacja",
    how_often: "Jak często",
    schedule_placeholder: "codziennie, pn śr pt, 3 razy w tygodniu…",
    no_name: "Podaj nazwę nawyku",
    taken: "Nawyk o tej nazwie już istnieje",
    schedule_not_understood: "Nie rozumiem — spróbuj „codziennie”, „pn, śr, pt” albo „3 razy w tygodniu”",
    added: "Dodano nawyk na stronie „%s”",
    open: "Otwórz",
    which_habit: "Który nawyk dziś zrobiony?",
    all_done: "Wszystkie nawyki na dziś zrobione",
    state_words: "Stan to zrobione, pominięte albo brak (też: done, skipped, open; erledigt, übersprungen, offen)",
    no_such_habit: "Nie ma nawyku „%s”",
    ambiguous_habit: "Kilka nawyków pasuje do „%s” — podaj identyfikator lub tag",
    encrypted_note: "Zaszyfrowanej notatki nie można zmienić: %s",
    read_only_note: "Brak uprawnień do zapisu notatki",
    page_habit_rename_unsupported: "Nie można zmienić nazwy nawyku zdefiniowanego jako strona",
    unsupported_frontmatter: "Nie można bezpiecznie zmienić właściwości w nagłówku YAML tej strony",
    bad_name: "Tej nazwy nie da się zapisać jako odhaczenia",
    bad_date: "Niepoprawna data: %s",
    macro_streak: "Seria nawyku, najdłuższa i wykonanie",
    macro_habit: "nawyk",
    macro_example: "Czytanie",
    macro_unknown: "nie ma nawyku „%s”",
    panel_today: "Nawyki dnia",
};

const UI_EN: UiStrings = UiStrings {
    title: "Habits",
    page_summary: "Recurring points of the day, ticked in the journal",
    previous_month: "Previous month",
    next_month: "Next month",
    this_month: "This month",
    add_label: "Habits: add a habit",
    tick_label: "Habits: tick a habit",
    done_of: "%d of %d done today",
    with_problem: &["%d with a problem", "%d with a problem"],
    no_habits: "No habits yet",
    no_habits_text: "Add one here, or give any point the property “habit:: every day” (or “mon, wed, fri”, “3 times a week”). Tick it here or in the journal: “- [x] Name #habit”.",
    add_habit: "Add habit",
    streak: "Streak: %s",
    longest: "longest: %s",
    completed: "completed: %s",
    units: UnitForms {
        days: &["%d day", "%d days"],
        times: &["%d time", "%d times"],
        weeks: &["%d week", "%d weeks"],
        months: &["%d month", "%d months"],
        years: &["%d year", "%d years"],
    },
    periods: PeriodForms {
        week: "%d of %d this week",
        month: "%d of %d this month",
        year: "%d of %d this year",
        any: "%d of %d this period",
    },
    duplicate: "Defined twice — this definition is not used",
    not_understood: "Schedule not understood: “%s”",
    more: "More",
    done_today: "Done today",
    skip_today: "Skip today",
    no_check_today: "No check today",
    open_definition: "Open its definition",
    open_todays_journal: "Open today's journal",
    done: "Done",
    skipped: "Skipped (no streak lost)",
    no_check: "No check",
    open_days_journal: "Open the journal of this day",
    marked_today: "Done for today: %s",
    marked: "Marked done: %s",
    day_skipped: "Day skipped: %s",
    removed: "Check removed: %s",
    undo: "Undo",
    not_saved: "The journal could not be saved.",
    new_habit: "New habit",
    name: "Name",
    name_placeholder: "e.g. Meditation",
    how_often: "How often",
    schedule_placeholder: "every day, Mon Wed Fri, 3 times a week…",
    no_name: "Give the habit a name",
    taken: "A habit of this name exists already",
    schedule_not_understood: "Not understood — try “every day”, “mon, wed, fri” or “3 times a week”",
    added: "Habit added to “%s”",
    open: "Open",
    which_habit: "Which habit is done today?",
    all_done: "Every habit is done for today",
    state_words: "The state is done, skipped or open (also: zrobione, pominięte, brak; erledigt, übersprungen, offen)",
    no_such_habit: "No habit named %s",
    ambiguous_habit: "Multiple habits match “%s” — specify id or tag",
    encrypted_note: "Cannot modify an encrypted note: %s",
    read_only_note: "Write permission is required to modify notes",
    page_habit_rename_unsupported: "Cannot rename a habit defined as a page",
    unsupported_frontmatter: "Cannot safely edit this page's YAML frontmatter habit property",
    bad_name: "The habit's name cannot be written as a check",
    bad_date: "Not a date: %s",
    macro_streak: "A habit's streak, its longest and how often it was done",
    macro_habit: "habit",
    macro_example: "Reading",
    macro_unknown: "no habit “%s”",
    panel_today: "The day's habits",
};

const UI_DE: UiStrings = UiStrings {
    title: "Gewohnheiten",
    page_summary: "Wiederkehrende Tagespunkte, im Journal abgehakt",
    previous_month: "Vorheriger Monat",
    next_month: "Nächster Monat",
    this_month: "Dieser Monat",
    add_label: "Gewohnheiten: Gewohnheit hinzufügen",
    tick_label: "Gewohnheiten: Gewohnheit abhaken",
    done_of: "%d von %d heute erledigt",
    with_problem: &["%d mit einem Problem", "%d mit Problemen"],
    no_habits: "Noch keine Gewohnheiten",
    no_habits_text: "Füge hier eine hinzu oder gib einem beliebigen Punkt die Eigenschaft „habit:: täglich“ (oder „Mo, Mi, Fr“, „3-mal pro Woche“). Hake sie hier oder im Journal ab: „- [x] Name #habit“.",
    add_habit: "Gewohnheit hinzufügen",
    streak: "Serie: %s",
    longest: "längste: %s",
    completed: "erfüllt: %s",
    units: UnitForms {
        days: &["%d Tag", "%d Tage"],
        times: &["%d-mal", "%d-mal"],
        weeks: &["%d Woche", "%d Wochen"],
        months: &["%d Monat", "%d Monate"],
        years: &["%d Jahr", "%d Jahre"],
    },
    periods: PeriodForms {
        week: "%d von %d diese Woche",
        month: "%d von %d diesen Monat",
        year: "%d von %d dieses Jahr",
        any: "%d von %d in diesem Zeitraum",
    },
    duplicate: "Zweimal eingetragen — diese Definition wird nicht verwendet",
    not_understood: "Zeitplan nicht verstanden: „%s“",
    more: "Mehr",
    done_today: "Heute erledigt",
    skip_today: "Heute überspringen",
    no_check_today: "Heute kein Häkchen",
    open_definition: "Definition öffnen",
    open_todays_journal: "Heutiges Journal öffnen",
    done: "Erledigt",
    skipped: "Übersprungen (die Serie bleibt)",
    no_check: "Kein Häkchen",
    open_days_journal: "Journal dieses Tages öffnen",
    marked_today: "Für heute erledigt: %s",
    marked: "Abgehakt: %s",
    day_skipped: "Tag übersprungen: %s",
    removed: "Häkchen entfernt: %s",
    undo: "Rückgängig",
    not_saved: "Das Journal konnte nicht gespeichert werden.",
    new_habit: "Neue Gewohnheit",
    name: "Name",
    name_placeholder: "z. B. Meditation",
    how_often: "Wie oft",
    schedule_placeholder: "täglich, Mo Mi Fr, 3-mal pro Woche…",
    no_name: "Gib der Gewohnheit einen Namen",
    taken: "Eine Gewohnheit mit diesem Namen gibt es schon",
    schedule_not_understood: "Nicht verstanden — versuch „täglich“, „Mo, Mi, Fr“ oder „3-mal pro Woche“",
    added: "Gewohnheit zu „%s“ hinzugefügt",
    open: "Öffnen",
    which_habit: "Welche Gewohnheit ist heute erledigt?",
    all_done: "Alle Gewohnheiten sind für heute erledigt",
    state_words: "Der Stand ist erledigt, übersprungen oder offen (auch: done, skipped, open; zrobione, pominięte, brak)",
    no_such_habit: "Keine Gewohnheit namens %s",
    ambiguous_habit: "Mehrere Gewohnheiten passen zu „%s“ — bitte ID oder Tag angeben",
    encrypted_note: "Verschlüsselte Notiz kann nicht geändert werden: %s",
    read_only_note: "Schreibberechtigung zum Ändern von Notizen erforderlich",
    page_habit_rename_unsupported: "Eine als Seite definierte Gewohnheit kann nicht umbenannt werden",
    unsupported_frontmatter: "Die YAML-Frontmatter-Eigenschaft dieser Seite kann nicht sicher geändert werden",
    bad_name: "Der Name der Gewohnheit lässt sich nicht als Häkchen schreiben",
    bad_date: "Kein Datum: %s",
    macro_streak: "Die Serie einer Gewohnheit, ihre längste und wie oft sie erledigt wurde",
    macro_habit: "Gewohnheit",
    macro_example: "Lesen",
    macro_unknown: "keine Gewohnheit „%s“",
    panel_today: "Gewohnheiten des Tages",
};

/// Written into notes for a given language code (`"pl"`, `"de"`, or `"en"`).
pub fn written_for(lang: &str) -> WrittenStrings {
    match lang {
        "pl" => WRITTEN_PL,
        "de" => WRITTEN_DE,
        _ => WRITTEN_EN,
    }
}

/// Written into notes: the notebook's language (`brulion.lang`).
pub fn written() -> WrittenStrings {
    if brulion::lang().unwrap_or_default() == "pl" {
        WRITTEN_PL
    } else {
        WRITTEN_EN
    }
}

/// The interface's language: `"pl"`, `"de"` or `"en"` (any other).
pub fn ui_language() -> &'static str {
    match brulion::ui_lang().unwrap_or_default().as_str() {
        "pl" => "pl",
        "de" => "de",
        _ => "en",
    }
}

pub fn ui_for(lang: &str) -> &'static UiStrings {
    match lang {
        "pl" => &UI_PL,
        "de" => &UI_DE,
        _ => &UI_EN,
    }
}

pub fn ui() -> &'static UiStrings {
    ui_for(ui_language())
}

/// Polish plural forms: 1, 2–4 (not 12–14), the rest; English/German: 1, the rest.
pub fn plural(n: i64, forms: &[&str]) -> String {
    let form = if forms.len() == 2 {
        if n == 1 { forms[0] } else { forms[1] }
    } else if n == 1 {
        forms[0]
    } else {
        let mod10 = n.rem_euclid(10);
        let mod100 = n.rem_euclid(100);
        if (2..=4).contains(&mod10) && !(12..=14).contains(&mod100) {
            forms[1]
        } else {
            forms[2]
        }
    };
    form.replacen("%d", &n.to_string(), 1)
}

pub fn fmt_str(tpl: &str, arg: &str) -> String {
    tpl.replacen("%s", arg, 1)
}

pub fn fmt_two_ints(tpl: &str, a: i64, b: i64) -> String {
    tpl.replacen("%d", &a.to_string(), 1)
        .replacen("%d", &b.to_string(), 1)
}

/// Matches Lua's `%s`: space, `\t`, `\n`, `\x0b`, `\x0c`, `\r`.
#[inline]
pub fn is_ascii_space(b: u8) -> bool {
    b == b' ' || (0x09..=0x0d).contains(&b)
}

pub fn trim_ascii_ws(s: &str) -> &str {
    let bytes = s.as_bytes();
    let mut start = 0;
    let mut end = bytes.len();
    while start < end && is_ascii_space(bytes[start]) {
        start += 1;
    }
    while end > start && is_ascii_space(bytes[end - 1]) {
        end -= 1;
    }
    &s[start..end]
}

/// ASCII whitespace trimmed and collapsed to single spaces (matches Luau `simplify`).
pub fn simplify(s: &str) -> String {
    let trimmed = trim_ascii_ws(s);
    if trimmed.is_empty() {
        return String::new();
    }
    let mut out = String::with_capacity(trimmed.len());
    let mut in_space = false;
    for ch in trimmed.chars() {
        if ch.is_ascii() && is_ascii_space(ch as u8) {
            if !in_space {
                out.push(' ');
                in_space = true;
            }
        } else {
            in_space = false;
            out.push(ch);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::ui_for;
    use crate::model::Mark;

    #[test]
    fn state_words_messages_list_german_and_every_named_word_parses() {
        for lang in ["en", "pl", "de"] {
            let msg = ui_for(lang).state_words;
            for word in [
                "done",
                "skipped",
                "open",
                "zrobione",
                "pominięte",
                "brak",
                "erledigt",
                "übersprungen",
                "offen",
            ] {
                assert!(
                    msg.contains(word),
                    "ui_for({lang:?}).state_words lacks {word:?}: {msg}"
                );
                assert!(
                    Mark::from_word(word).is_some(),
                    "named word {word:?} is not accepted by Mark::from_word"
                );
            }
        }
        assert!(
            ui_for("de")
                .state_words
                .starts_with("Der Stand ist erledigt, übersprungen oder offen"),
            "German state_words should lead with German words: {}",
            ui_for("de").state_words
        );
    }
}
