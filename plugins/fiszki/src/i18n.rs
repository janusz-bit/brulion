use brulion_plugin_sdk::brulion;

/// Strings written into notes (review logs): follows the notebook's language (`brulion::lang`).
pub struct WrittenStrings {
    pub log_folder: &'static str,
    pub log_page_prefix: &'static str,
    pub log_title_prefix: &'static str,
    pub log_title_suffix: &'static str,
    pub grades: [&'static str; 4],
    pub states: [&'static str; 4],
}

pub const WRITTEN_PL: WrittenStrings = WrittenStrings {
    log_folder: "Fiszki",
    log_page_prefix: "Powtórki ",
    log_title_prefix: "Powtórki fiszek: ",
    log_title_suffix: ". Każdy wiersz to jedna ocena — Brulion czyta je do statystyk.",
    grades: ["znowu", "trudne", "dobrze", "łatwe"],
    states: ["nowa", "nauka", "powtórka", "ponowna"],
};

pub const WRITTEN_EN: WrittenStrings = WrittenStrings {
    log_folder: "Flashcards",
    log_page_prefix: "Reviews ",
    log_title_prefix: "Flashcard reviews of ",
    log_title_suffix: ". Each line is one grade — Brulion reads them for its statistics.",
    grades: ["again", "hard", "good", "easy"],
    states: ["new", "learning", "review", "relearning"],
};

pub fn written() -> &'static WrittenStrings {
    if brulion::lang().as_deref() == Ok("pl") {
        &WRITTEN_PL
    } else {
        &WRITTEN_EN
    }
}

pub fn grade_word(word: &str) -> Option<i32> {
    match word {
        "again" | "znowu" => Some(1),
        "hard" | "trudne" => Some(2),
        "good" | "dobrze" => Some(3),
        "easy" | "łatwe" | "latwe" => Some(4),
        _ => None,
    }
}

pub fn state_word(word: &str) -> Option<i32> {
    match word {
        "new" | "nowa" => Some(0),
        "learning" | "nauka" => Some(1),
        "review" | "powtórka" | "powtorka" => Some(2),
        "relearning" | "ponowna" => Some(3),
        _ => None,
    }
}

pub const STATE_KEYS: [&str; 4] = ["new", "learning", "review", "relearning"];

pub struct UnitForms {
    pub minutes: &'static [&'static str],
    pub hours: &'static [&'static str],
    pub days: &'static [&'static str],
    pub months: &'static [&'static str],
    pub years: &'static [&'static str],
}

pub struct UiStrings {
    pub tab_decks: &'static str,
    pub tab_review: &'static str,
    pub tab_stats: &'static str,
    pub group_tags: &'static str,
    pub group_pages: &'static str,
    pub group_folders: &'static str,
    pub decks_by: &'static str,
    pub page_tabs: &'static str,
    pub page_summary: &'static str,
    pub to_study_now: &'static [&'static str],
    pub top_folder: &'static str,
    pub title: &'static str,
    pub all_cards: &'static str,
    pub due: &'static str,
    pub new: &'static str,
    pub learning: &'static str,
    pub reviewed_today: &'static str,
    pub total: &'static str,
    pub young: &'static str,
    pub mature: &'static str,
    pub retention: &'static str,
    pub study_all: &'static str,
    pub study: &'static str,
    pub study_ahead: &'static str,
    pub more_new: &'static str,
    pub statistics: &'static str,
    pub open_page: &'static str,
    pub by_tag: &'static str,
    pub by_page: &'static str,
    pub by_folder: &'static str,
    pub root: &'static str,
    pub deck_counts: &'static str,
    pub no_cards: &'static str,
    pub no_cards_text: &'static str,
    pub none_in_deck: &'static str,
    pub done_title: &'static str,
    pub done_text: &'static str,
    pub done_nothing: &'static str,
    pub no_next: &'static str,
    pub show_answer: &'static str,
    pub type_hint: &'static str,
    pub check: &'static str,
    pub typed: &'static str,
    pub grades: [&'static str; 4],
    pub undo: &'static str,
    pub undone: &'static str,
    pub nothing_to_undo: &'static str,
    pub edit: &'static str,
    pub more: &'static str,
    pub reset: &'static str,
    pub reset_done: &'static str,
    pub back_to_decks: &'static str,
    pub session: &'static str,
    pub state_names: [&'static str; 4],
    pub changed: &'static str,
    pub not_saved: &'static str,
    pub reviews_per_day: &'static str,
    pub correct: &'static str,
    pub forgotten: &'static str,
    pub forecast: &'static str,
    pub cards: &'static str,
    pub today: &'static str,
    pub tomorrow: &'static str,
    pub in_days: &'static str,
    pub units: UnitForms,
    pub no_reviews: &'static str,
    pub no_reviews_text: &'static str,
    pub deck_of: &'static str,
    pub bad_grade: &'static str,
    pub no_such_card: &'static str,
    /// A picture occlusion card's group: "Region 2".
    pub occlusion_region: &'static str,
    pub notes_title: &'static str,
    pub no_notes: &'static str,
    pub no_notes_text: &'static str,
    pub notes_done_title: &'static str,
    pub note_session: &'static str,
    pub skip: &'static str,
    pub open_note: &'static str,
    pub note_new: &'static str,
    pub note_changed: &'static str,
    pub note_cut: &'static str,
    pub bad_note_grade: &'static str,
    pub no_such_note: &'static str,
    pub not_review_note: &'static str,
    pub show_skipped: &'static str,
}

pub const UI_PL: UiStrings = UiStrings {
    tab_decks: "Talie",
    tab_review: "Powtórka",
    tab_stats: "Statystyki",
    group_tags: "Tagi",
    group_pages: "Strony",
    group_folders: "Foldery",
    decks_by: "Talie według",
    page_tabs: "Widoki fiszek",
    page_summary: "Fiszki z Twoich notatek, powtarzane tuż przed zapomnieniem",
    to_study_now: &[
        "%d fiszka do nauki teraz",
        "%d fiszki do nauki teraz",
        "%d fiszek do nauki teraz",
    ],
    top_folder: "Główny folder",
    title: "Fiszki",
    all_cards: "Wszystkie fiszki",
    due: "Do powtórki",
    new: "Nowe",
    learning: "W nauce",
    reviewed_today: "Dziś ocenione",
    total: "Wszystkie",
    young: "Młode",
    mature: "Dojrzałe",
    retention: "Zapamiętane (30 dni)",
    study_all: "Ucz się wszystkich",
    study: "Ucz się",
    study_ahead: "Ucz się z wyprzedzeniem",
    more_new: "Jeszcze %d nowych",
    statistics: "Statystyki",
    open_page: "Otwórz stronę",
    by_tag: "Talie według tagów",
    by_page: "Talie według stron",
    by_folder: "Talie według folderów",
    root: "(główny folder)",
    deck_counts: "%d do powtórki · %d nowych · %d wszystkich",
    no_cards: "Nie ma jeszcze fiszek",
    no_cards_text: "Oznacz notatkę tagiem #fiszki (albo #flashcards) i pisz w niej „Pytanie::Odpowiedź”, pytanie, wiersz „?” i odpowiedź, albo luki ==tak==. Bloki z #card (Logseq) też są fiszkami.",
    none_in_deck: "W tej talii nie ma fiszek",
    done_title: "Na dziś wszystko",
    done_text: "Ocenione: %d. Następna powtórka: %s.",
    done_nothing: "Następna powtórka: %s.",
    no_next: "brak zaplanowanych",
    show_answer: "Pokaż odpowiedź",
    type_hint: "Wpisz odpowiedź",
    check: "Sprawdź",
    typed: "Twoja odpowiedź: %s",
    grades: ["Znowu", "Trudne", "Dobrze", "Łatwe"],
    undo: "Cofnij",
    undone: "Cofnięto ocenę",
    nothing_to_undo: "Nie ma czego cofnąć",
    edit: "Edytuj",
    more: "Więcej",
    reset: "Zacznij od nowa (zapomnij)",
    reset_done: "Fiszka zaczyna od nowa",
    back_to_decks: "Talie",
    session: "%d ocenione · zostało: %d do powtórki, %d nowych, %d w nauce",
    state_names: ["nowa", "w nauce", "powtórka", "ponowna nauka"],
    changed: "Wiersz zmienił się w międzyczasie — fiszka pokazana od nowa",
    not_saved: "Nie udało się zapisać oceny: %s",
    reviews_per_day: "Oceny dziennie (30 dni)",
    correct: "Pamiętane",
    forgotten: "Zapomniane",
    forecast: "Do powtórki w kolejnych dniach",
    cards: "Fiszki",
    today: "dziś",
    tomorrow: "jutro",
    in_days: "za %s",
    units: UnitForms {
        minutes: &["%d min", "%d min", "%d min"],
        hours: &["%d godz.", "%d godz.", "%d godz."],
        days: &["%d dzień", "%d dni", "%d dni"],
        months: &["%s mies.", "%s mies.", "%s mies."],
        years: &["%s roku", "%s lata", "%s lat"],
    },
    no_reviews: "Nie ma jeszcze ocen",
    no_reviews_text: "Statystyki pojawią się po pierwszych powtórkach.",
    deck_of: "Talia: %s",
    bad_grade: "Ocena to 1–4 albo again, hard, good, easy (znowu, trudne, dobrze, łatwe)",
    no_such_card: "Nie ma fiszki %s",
    occlusion_region: "Obszar",
    notes_title: "Notatki do powtórki",
    no_notes: "Nie ma notatek do powtórki",
    no_notes_text: "Oznacz notatkę tagiem #%s: pojawi się tu cała, a po przeczytaniu ocenisz ją — trudne, dobrze albo łatwe. Stan powtórek trafia do nagłówka notatki (sr-due, sr-interval, sr-ease), jak w wtyczce Spaced Repetition.",
    notes_done_title: "Notatki na dziś przejrzane",
    note_session: "%d ocenione · zostało: %d do powtórki, %d nowych",
    skip: "Pomiń",
    open_note: "Otwórz notatkę",
    note_new: "nowa notatka",
    note_changed: "Nagłówek notatki zmienił się w międzyczasie — notatka pokazana od nowa",
    note_cut: "Dalsza część notatki jest w edytorze.",
    bad_note_grade: "Ocena notatki to 2–4 albo hard, good, easy (trudne, dobrze, łatwe)",
    no_such_note: "Nie ma notatki %s",
    not_review_note: "Notatka %s nie ma tagu do powtórki (#%s)",
    show_skipped: "Pokaż pominięte",
};

pub const UI_EN: UiStrings = UiStrings {
    tab_decks: "Decks",
    tab_review: "Review",
    tab_stats: "Statistics",
    group_tags: "Tags",
    group_pages: "Pages",
    group_folders: "Folders",
    decks_by: "Decks by",
    page_tabs: "Flashcards' views",
    page_summary: "Cards from your notes, repeated just before you would forget them",
    to_study_now: &["%d card to study now", "%d cards to study now"],
    top_folder: "Top folder",
    title: "Flashcards",
    all_cards: "All cards",
    due: "Due",
    new: "New",
    learning: "Learning",
    reviewed_today: "Reviewed today",
    total: "All",
    young: "Young",
    mature: "Mature",
    retention: "Retention (30 days)",
    study_all: "Study all",
    study: "Study",
    study_ahead: "Study ahead",
    more_new: "%d more new cards",
    statistics: "Statistics",
    open_page: "Open the page",
    by_tag: "Decks by tag",
    by_page: "Decks by page",
    by_folder: "Decks by folder",
    root: "(top folder)",
    deck_counts: "%d due · %d new · %d in all",
    no_cards: "No flashcards yet",
    no_cards_text: "Tag a note #flashcards and write “Question::Answer” in it, a question, a line “?” and the answer, or clozes ==like this==. Blocks tagged #card (Logseq) are cards too.",
    none_in_deck: "This deck has no cards",
    done_title: "All done for today",
    done_text: "Reviewed: %d. Next review: %s.",
    done_nothing: "Next review: %s.",
    no_next: "none scheduled",
    show_answer: "Show answer",
    type_hint: "Type the answer",
    check: "Check",
    typed: "Your answer: %s",
    grades: ["Again", "Hard", "Good", "Easy"],
    undo: "Undo",
    undone: "Grade undone",
    nothing_to_undo: "Nothing to undo",
    edit: "Edit",
    more: "More",
    reset: "Start over (forget)",
    reset_done: "The card starts over",
    back_to_decks: "Decks",
    session: "%d reviewed · left: %d due, %d new, %d learning",
    state_names: ["new", "learning", "review", "relearning"],
    changed: "The line changed in the meantime — the card is shown again",
    not_saved: "The grade could not be saved: %s",
    reviews_per_day: "Reviews per day (30 days)",
    correct: "Recalled",
    forgotten: "Forgotten",
    forecast: "Due in the coming days",
    cards: "Cards",
    today: "today",
    tomorrow: "tomorrow",
    in_days: "in %s",
    units: UnitForms {
        minutes: &["%d min", "%d min"],
        hours: &["%d h", "%d h"],
        days: &["%d day", "%d days"],
        months: &["%s mo", "%s mo"],
        years: &["%s year", "%s years"],
    },
    no_reviews: "No reviews yet",
    no_reviews_text: "The statistics show up after the first reviews.",
    deck_of: "Deck: %s",
    bad_grade: "A grade is 1–4 or again, hard, good, easy (znowu, trudne, dobrze, łatwe)",
    no_such_card: "No card %s",
    occlusion_region: "Region",
    notes_title: "Notes to review",
    no_notes: "No notes to review",
    no_notes_text: "Tag a note #%s: it shows up here whole, and after reading it you grade it — hard, good or easy. The state of the reviews goes into the note's header (sr-due, sr-interval, sr-ease), as in the Spaced Repetition plugin.",
    notes_done_title: "All notes reviewed for today",
    note_session: "%d reviewed · left: %d due, %d new",
    skip: "Skip",
    open_note: "Open the note",
    note_new: "new note",
    note_changed: "The note's header changed in the meantime — the note is shown again",
    note_cut: "The rest of the note is in the editor.",
    bad_note_grade: "A note's grade is 2–4 or hard, good, easy (trudne, dobrze, łatwe)",
    no_such_note: "No note %s",
    not_review_note: "The note %s does not have a review tag (#%s)",
    show_skipped: "Show the skipped notes",
};

pub const UI_DE: UiStrings = UiStrings {
    tab_decks: "Stapel",
    tab_review: "Wiederholung",
    tab_stats: "Statistiken",
    group_tags: "Tags",
    group_pages: "Seiten",
    group_folders: "Ordner",
    decks_by: "Stapel nach",
    page_tabs: "Ansichten der Lernkarten",
    page_summary: "Karten aus deinen Notizen, wiederholt kurz bevor du sie vergessen würdest",
    to_study_now: &["%d Karte jetzt zu lernen", "%d Karten jetzt zu lernen"],
    top_folder: "Oberster Ordner",
    title: "Lernkarten",
    all_cards: "Alle Karten",
    due: "Fällig",
    new: "Neu",
    learning: "Lernphase",
    reviewed_today: "Heute bewertet",
    total: "Alle",
    young: "Jung",
    mature: "Ausgereift",
    retention: "Behaltensquote (30 Tage)",
    study_all: "Alle lernen",
    study: "Lernen",
    study_ahead: "Im Voraus lernen",
    more_new: "%d weitere neue Karten",
    statistics: "Statistiken",
    open_page: "Seite öffnen",
    by_tag: "Stapel nach Tags",
    by_page: "Stapel nach Seiten",
    by_folder: "Stapel nach Ordnern",
    root: "(oberster Ordner)",
    deck_counts: "%d fällig · %d neu · %d insgesamt",
    no_cards: "Noch keine Lernkarten",
    no_cards_text: "Versieh eine Notiz mit dem Tag #flashcards und schreib „Frage::Antwort“ hinein, eine Frage, eine Zeile „?“ und die Antwort oder Lückentexte ==wie hier==. Blöcke mit dem Tag #card (Logseq) sind auch Karten.",
    none_in_deck: "Dieser Stapel hat keine Karten",
    done_title: "Für heute alles erledigt",
    done_text: "Bewertet: %d. Nächste Wiederholung: %s.",
    done_nothing: "Nächste Wiederholung: %s.",
    no_next: "keine geplant",
    show_answer: "Antwort zeigen",
    type_hint: "Antwort eintippen",
    check: "Prüfen",
    typed: "Deine Antwort: %s",
    grades: ["Nochmal", "Schwer", "Gut", "Einfach"],
    undo: "Rückgängig",
    undone: "Bewertung zurückgenommen",
    nothing_to_undo: "Nichts rückgängig zu machen",
    edit: "Bearbeiten",
    more: "Mehr",
    reset: "Von vorn beginnen (vergessen)",
    reset_done: "Die Karte beginnt von vorn",
    back_to_decks: "Stapel",
    session: "%d bewertet · übrig: %d fällig, %d neu, %d in der Lernphase",
    state_names: ["neu", "in der Lernphase", "Wiederholung", "erneutes Lernen"],
    changed: "Die Zeile hat sich inzwischen geändert — die Karte wird neu gezeigt",
    not_saved: "Die Bewertung konnte nicht gespeichert werden: %s",
    reviews_per_day: "Bewertungen pro Tag (30 Tage)",
    correct: "Erinnert",
    forgotten: "Vergessen",
    forecast: "Fällig in den nächsten Tagen",
    cards: "Karten",
    today: "heute",
    tomorrow: "morgen",
    in_days: "in %s",
    units: UnitForms {
        minutes: &["%d Min.", "%d Min."],
        hours: &["%d Std.", "%d Std."],
        days: &["%d Tg.", "%d Tg."],
        months: &["%s Mon.", "%s Mon."],
        years: &["%s J.", "%s J."],
    },
    no_reviews: "Noch keine Bewertungen",
    no_reviews_text: "Die Statistik erscheint nach den ersten Wiederholungen.",
    deck_of: "Stapel: %s",
    bad_grade: "Eine Bewertung ist 1–4 oder again, hard, good, easy (znowu, trudne, dobrze, łatwe)",
    no_such_card: "Keine Karte %s",
    occlusion_region: "Bereich",
    notes_title: "Notizen zum Wiederholen",
    no_notes: "Keine Notizen zum Wiederholen",
    no_notes_text: "Versieh eine Notiz mit dem Tag #%s: Sie erscheint hier vollständig, und nachdem du sie gelesen hast, bewertest du sie — schwer, gut oder einfach. Der Stand der Wiederholungen kommt in die Eigenschaften der Notiz (sr-due, sr-interval, sr-ease), wie im Plugin Spaced Repetition.",
    notes_done_title: "Alle Notizen für heute wiederholt",
    note_session: "%d bewertet · übrig: %d fällig, %d neu",
    skip: "Überspringen",
    open_note: "Notiz öffnen",
    note_new: "neue Notiz",
    note_changed: "Die Eigenschaften der Notiz haben sich inzwischen geändert — die Notiz wird neu gezeigt",
    note_cut: "Der Rest der Notiz steht im Editor.",
    bad_note_grade: "Die Bewertung einer Notiz ist 2–4 oder hard, good, easy (trudne, dobrze, łatwe)",
    no_such_note: "Keine Notiz %s",
    not_review_note: "Die Notiz %s hat keinen Tag zum Wiederholen (#%s)",
    show_skipped: "Übersprungene Notizen zeigen",
};

pub fn ui() -> &'static UiStrings {
    match brulion::ui_lang().as_deref() {
        Ok("pl") => &UI_PL,
        Ok("de") => &UI_DE,
        _ => &UI_EN,
    }
}

/// Polish plural forms: 1, 2–4 (not 12–14), the rest; English/German: 1, the rest.
pub fn plural_form(n: i64, forms: &[&'static str]) -> &'static str {
    if forms.len() == 2 {
        return if n == 1 { forms[0] } else { forms[1] };
    }
    if n == 1 {
        return forms[0];
    }
    let mod10 = n.rem_euclid(10);
    let mod100 = n.rem_euclid(100);
    if (2..=4).contains(&mod10) && !(12..=14).contains(&mod100) {
        forms[1]
    } else {
        forms[2]
    }
}

pub fn fmt_s(template: &str, a: &str) -> String {
    template.replacen("%s", a, 1)
}

pub fn fmt_ss(template: &str, a: &str, b: &str) -> String {
    template.replacen("%s", a, 1).replacen("%s", b, 1)
}

pub fn fmt_d(template: &str, a: i64) -> String {
    template.replacen("%d", &a.to_string(), 1)
}

pub fn fmt_ds(template: &str, a: i64, b: &str) -> String {
    template
        .replacen("%d", &a.to_string(), 1)
        .replacen("%s", b, 1)
}

pub fn fmt_ddd(template: &str, a: i64, b: i64, c: i64) -> String {
    template
        .replacen("%d", &a.to_string(), 1)
        .replacen("%d", &b.to_string(), 1)
        .replacen("%d", &c.to_string(), 1)
}

pub fn fmt_dddd(template: &str, a: i64, b: i64, c: i64, d: i64) -> String {
    template
        .replacen("%d", &a.to_string(), 1)
        .replacen("%d", &b.to_string(), 1)
        .replacen("%d", &c.to_string(), 1)
        .replacen("%d", &d.to_string(), 1)
}

/// ASCII whitespace matching Lua's `%s`: space, tab, LF, VT, FF, CR.
pub fn is_lua_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\x0b' | b'\x0c' | b'\r')
}

pub fn trim(s: &str) -> &str {
    let bytes = s.as_bytes();
    let mut start = 0;
    while start < bytes.len() && is_lua_space(bytes[start]) {
        start += 1;
    }
    let mut end = bytes.len();
    while end > start && is_lua_space(bytes[end - 1]) {
        end -= 1;
    }
    &s[start..end]
}

pub fn trim_end(s: &str) -> &str {
    let bytes = s.as_bytes();
    let mut end = bytes.len();
    while end > 0 && is_lua_space(bytes[end - 1]) {
        end -= 1;
    }
    &s[..end]
}

/// Lowercases `s` using `brulion::lower` for non-ASCII text and fast ASCII folding for pure ASCII.
pub fn lower(s: &str) -> String {
    if s.is_ascii() {
        s.to_ascii_lowercase()
    } else {
        brulion::lower(s).unwrap_or_else(|_| s.to_lowercase())
    }
}

pub fn fold(s: &str) -> String {
    brulion::fold(s).unwrap_or_else(|_| s.to_lowercase())
}

// ---- Time: local wall-clock minutes ------------------------------------------------------------

pub fn is_leap(y: i64) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

const MONTH_DAYS: [i64; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];

pub fn days_in_month(y: i64, m: i64) -> i64 {
    if m == 2 && is_leap(y) {
        29
    } else {
        MONTH_DAYS[(m - 1) as usize]
    }
}

/// Days since 1970-01-01 of a valid `y-m-d` (proleptic Gregorian calendar).
pub fn from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

pub fn civil(n: i64) -> (i64, i64, i64) {
    let n = n + 719468;
    let era = n.div_euclid(146097);
    let doe = n - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

pub fn valid_day(y: i64, m: i64, d: i64) -> Option<i64> {
    if y < 1 || !(1..=12).contains(&m) || d < 1 || d > days_in_month(y, m) {
        return None;
    }
    Some(from_civil(y, m, d))
}

fn parse_digits(b: &[u8]) -> Option<i64> {
    if b.is_empty() || !b.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let mut v: i64 = 0;
    for &c in b {
        v = v * 10 + i64::from(c - b'0');
    }
    Some(v)
}

/// `"2026-11-20"` -> day number since 1970-01-01.
pub fn day_of(date: &str) -> Option<i64> {
    let b = date.as_bytes();
    if b.len() < 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let y = parse_digits(&b[0..4])?;
    let m = parse_digits(&b[5..7])?;
    let d = parse_digits(&b[8..10])?;
    valid_day(y, m, d)
}

/// `"2026-11-20"` or `"2026-11-20 18:30"` / `"2026-11-20T18:30"` -> local minutes.
pub fn minutes_of(text: &str) -> Option<i64> {
    let day = day_of(text)?;
    let b = text.as_bytes();
    let (h, m) = if b.len() >= 15 && (b[10] == b' ' || b[10] == b'T') {
        // Match ^\d{4}-\d{2}-\d{2}[ T](\d\d?):(\d\d)
        let rest = &b[11..];
        if rest.len() >= 4 && rest[1] == b':' {
            match (parse_digits(&rest[0..1]), parse_digits(&rest[2..4])) {
                (Some(h), Some(m)) => (h, m),
                _ => (0, 0),
            }
        } else if rest.len() >= 5 && rest[2] == b':' {
            match (parse_digits(&rest[0..2]), parse_digits(&rest[3..5])) {
                (Some(h), Some(m)) => (h, m),
                _ => (0, 0),
            }
        } else {
            (0, 0)
        }
    } else {
        (0, 0)
    };
    if h > 23 || m > 59 {
        return None;
    }
    Some(day * 1440 + h * 60 + m)
}

pub fn date_of(day: i64) -> String {
    let (y, m, d) = civil(day);
    format!("{y:04}-{m:02}-{d:02}")
}

pub fn stamp_of(minutes: i64) -> String {
    let day = minutes.div_euclid(1440);
    let rest = minutes - day * 1440;
    format!("{} {:02}:{:02}", date_of(day), rest / 60, rest % 60)
}

pub fn month_of(day: i64) -> String {
    let (y, m, _) = civil(day);
    format!("{y:04}-{m:02}")
}

/// This month and the previous two (covers 30 days of statistics regardless of day-of-month).
pub fn recent_months(today: i64) -> Vec<String> {
    let (y, m, _) = civil(today);
    let mut out = Vec::with_capacity(3);
    for k in (0..=2).rev() {
        let index = y * 12 + (m - 1) - k;
        out.push(format!(
            "{:04}-{:02}",
            index.div_euclid(12),
            index.rem_euclid(12) + 1
        ));
    }
    out
}

pub fn now_minutes() -> Result<i64, String> {
    let now = brulion::now()?;
    minutes_of(&now).ok_or_else(|| format!("invalid host time: {now}"))
}

/// Formats an interval in minutes for grade buttons: "1 min", "10 min", "4 dni", "2,5 mies.", "1,2 roku".
pub fn interval_text(minutes: i64) -> String {
    let u = &ui().units;
    let mins = minutes as f64;
    if mins < 60.0 {
        let n = (mins + 0.5).floor().max(1.0) as i64;
        return fmt_d(plural_form(n, u.minutes), n);
    }
    if mins < 1440.0 {
        let n = (mins / 60.0 + 0.5).floor() as i64;
        return fmt_d(plural_form(n, u.hours), n);
    }
    let days = (mins / 1440.0 + 0.5).floor() as i64;
    if days < 31 {
        return fmt_d(plural_form(days, u.days), days);
    }
    if days < 365 {
        let months = (days as f64 / 30.0 * 10.0 + 0.5).floor() / 10.0;
        let shown = brulion::format_number(months, Some(1)).unwrap_or_else(|_| format!("{months}"));
        let form_n = if months == months.floor() {
            months as i64
        } else {
            5
        };
        return fmt_s(plural_form(form_n, u.months), &shown);
    }
    let years = (days as f64 / 365.0 * 10.0 + 0.5).floor() / 10.0;
    let shown = brulion::format_number(years, Some(1)).unwrap_or_else(|_| format!("{years}"));
    let form_n = if years == years.floor() {
        years as i64
    } else {
        2
    };
    fmt_s(plural_form(form_n, u.years), &shown)
}

pub fn due_text(state: i32, due_minutes: i64, now: i64) -> String {
    let today = now.div_euclid(1440);
    let day = due_minutes.div_euclid(1440);
    let i = ui();
    if state == 0 || day <= today {
        i.today.to_string()
    } else if day == today + 1 {
        i.tomorrow.to_string()
    } else {
        fmt_s(i.in_days, &interval_text((day - today) * 1440))
    }
}

pub fn days_text(today: i64, due_day: i64) -> String {
    interval_text((due_day - today).max(1) * 1440)
}

pub fn percent(x: f64) -> String {
    let n =
        brulion::format_number(x * 100.0, Some(1)).unwrap_or_else(|_| format!("{:.1}", x * 100.0));
    format!("{n} %")
}

/// Formats a floating point value to at most 4 decimals without trailing zeros (for FSRS state).
pub fn format_fsrs_number(x: f64) -> String {
    let mut s = format!("{x:.4}");
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    if s == "-0" { "0".to_string() } else { s }
}

/// Formats a floating point value to at most 1 decimal (for whole-note frontmatter: `jsRound(x*10)/10`).
pub fn format_note_number(x: f64) -> String {
    let tenths = (x * 10.0 + 0.5).floor() as i64;
    if tenths == 0 {
        return "0".to_string();
    }
    if tenths % 10 == 0 {
        format!("{}", tenths / 10)
    } else {
        let sign = if tenths < 0 { "-" } else { "" };
        let abs = tenths.unsigned_abs();
        format!("{sign}{}.{}", abs / 10, abs % 10)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The German flashcards are "Lernkarten", as the app's sidebar and settings call them — the
    /// plugin's name, its page's header and its empty state say the same word.
    #[test]
    fn german_flashcards_are_lernkarten() {
        assert_eq!(UI_DE.title, "Lernkarten");
        assert_eq!(UI_DE.page_tabs, "Ansichten der Lernkarten");
        assert_eq!(UI_DE.no_cards, "Noch keine Lernkarten");
        // The other languages keep their one word each.
        assert_eq!(UI_EN.title, "Flashcards");
        assert_eq!(UI_PL.title, "Fiszki");
    }
}
