//! Milestone 6A editor services backed by `brulion-spell`, `brulion-writing`, and
//! `brulion-app-editor`:
//! - Spellchecking & per-notebook personal dictionary persisted in `.brulion/dictionary.txt`
//! - Writing assistant presets and word-by-word diff (`brulion-writing`)
//! - Smart input rules evaluation (`brulion-app-editor::inputrules`)
//! - Cross-vault block reference (`((`) and heading/alias (`[[Page#Heading]]`) lookups

#![forbid(unsafe_code)]

use std::collections::HashSet;

use brulion_app_editor::inputrules::{InputRule, input_rule_hit, source_input_rule_protected};
use brulion_index::VaultIndex;
use brulion_markdown::{BlockDocument, BlockKind};
use brulion_spell::{
    SpellBackend, SpellChecker, WordListBackend, find_words, normalized_word, resolve_languages,
};
use brulion_vault::{ChangeSource, Vault};
use brulion_writing::{
    ChangeKind, MAX_CONTEXT, MAX_TEXT, diff as writing_word_diff, preset_instruction, presets,
};

use crate::protocol::{
    EditorBlockRefDto, EditorBlocksParams, EditorBlocksResult, EditorHeadingRefDto,
    EditorHeadingsParams, EditorHeadingsResult, EditorInputRuleParams, EditorInputRuleResult,
    RpcError, SpellCheckParams, SpellCheckResult, SpellConfigResult, SpellMarkDto,
    SpellSetConfigParams, UiLanguage, WritingDiffChangeDto, WritingDiffParams, WritingDiffResult,
    WritingPresetDto, WritingPresetsResult,
};

const DICTIONARY_REL_PATH: &str = ".brulion/dictionary.txt";

/// Common built-in vocabulary for EN, PL, and DE so spellchecking provides real misspelling
/// detection and edit-distance suggestions in pure Rust (including WASM and tests) even when
/// system Hunspell dictionaries are not installed.
const BUILTIN_EN_WORDS: &[&str] = &[
    "a",
    "about",
    "after",
    "all",
    "also",
    "an",
    "and",
    "any",
    "are",
    "as",
    "at",
    "back",
    "be",
    "because",
    "been",
    "before",
    "between",
    "block",
    "brulion",
    "but",
    "by",
    "calendar",
    "call",
    "can",
    "change",
    "check",
    "clear",
    "code",
    "come",
    "could",
    "create",
    "daily",
    "data",
    "date",
    "day",
    "delete",
    "design",
    "detail",
    "do",
    "document",
    "done",
    "draft",
    "due",
    "each",
    "edit",
    "editor",
    "email",
    "end",
    "english",
    "entry",
    "error",
    "event",
    "every",
    "example",
    "export",
    "file",
    "find",
    "first",
    "fix",
    "focus",
    "folder",
    "for",
    "from",
    "full",
    "get",
    "give",
    "go",
    "good",
    "grammar",
    "graph",
    "group",
    "guide",
    "gym",
    "habit",
    "has",
    "have",
    "he",
    "heading",
    "hello",
    "help",
    "her",
    "here",
    "high",
    "his",
    "home",
    "how",
    "idea",
    "ideas",
    "if",
    "image",
    "import",
    "in",
    "index",
    "info",
    "input",
    "insert",
    "into",
    "is",
    "it",
    "item",
    "its",
    "journal",
    "just",
    "keep",
    "key",
    "kitchen",
    "know",
    "language",
    "last",
    "later",
    "learn",
    "left",
    "less",
    "let",
    "letter",
    "level",
    "life",
    "light",
    "like",
    "line",
    "link",
    "list",
    "local",
    "lock",
    "log",
    "long",
    "look",
    "low",
    "macro",
    "main",
    "make",
    "many",
    "markdown",
    "may",
    "me",
    "meeting",
    "memory",
    "menu",
    "merge",
    "message",
    "milk",
    "minute",
    "mode",
    "model",
    "monday",
    "month",
    "more",
    "morning",
    "most",
    "move",
    "much",
    "must",
    "my",
    "name",
    "need",
    "new",
    "next",
    "no",
    "not",
    "note",
    "notebook",
    "notes",
    "now",
    "number",
    "of",
    "off",
    "office",
    "often",
    "old",
    "on",
    "once",
    "one",
    "only",
    "open",
    "option",
    "or",
    "order",
    "other",
    "our",
    "out",
    "outline",
    "over",
    "own",
    "page",
    "pages",
    "paper",
    "paragraph",
    "part",
    "pass",
    "path",
    "people",
    "per",
    "plan",
    "planning",
    "please",
    "point",
    "polish",
    "post",
    "preview",
    "priority",
    "private",
    "problem",
    "project",
    "projects",
    "public",
    "push",
    "put",
    "query",
    "quick",
    "quote",
    "read",
    "reading",
    "ready",
    "recent",
    "record",
    "release",
    "reminder",
    "reminders",
    "remove",
    "rename",
    "replace",
    "reply",
    "report",
    "reset",
    "rest",
    "restore",
    "result",
    "review",
    "rewrite",
    "right",
    "room",
    "row",
    "rule",
    "run",
    "rust",
    "same",
    "save",
    "say",
    "schedule",
    "screen",
    "search",
    "second",
    "section",
    "see",
    "select",
    "send",
    "sentence",
    "server",
    "session",
    "set",
    "settings",
    "share",
    "she",
    "sheet",
    "short",
    "shorter",
    "should",
    "show",
    "side",
    "simple",
    "since",
    "size",
    "skip",
    "sleep",
    "small",
    "so",
    "some",
    "sort",
    "sound",
    "source",
    "space",
    "spell",
    "spelling",
    "split",
    "start",
    "state",
    "status",
    "step",
    "still",
    "stop",
    "store",
    "story",
    "study",
    "style",
    "subject",
    "summary",
    "summarize",
    "sunday",
    "support",
    "switch",
    "sync",
    "system",
    "tab",
    "table",
    "tag",
    "tags",
    "take",
    "talk",
    "target",
    "task",
    "tasks",
    "team",
    "test",
    "text",
    "than",
    "thank",
    "that",
    "the",
    "their",
    "them",
    "then",
    "there",
    "these",
    "they",
    "thing",
    "think",
    "this",
    "those",
    "three",
    "through",
    "thursday",
    "time",
    "timer",
    "title",
    "to",
    "today",
    "todo",
    "together",
    "tomorrow",
    "tone",
    "too",
    "tool",
    "top",
    "topic",
    "total",
    "track",
    "translate",
    "tray",
    "tree",
    "try",
    "tuesday",
    "turn",
    "two",
    "type",
    "under",
    "undo",
    "unit",
    "until",
    "up",
    "update",
    "upload",
    "use",
    "user",
    "using",
    "value",
    "vault",
    "version",
    "very",
    "video",
    "view",
    "voice",
    "wait",
    "waiting",
    "want",
    "warning",
    "was",
    "watch",
    "water",
    "way",
    "we",
    "web",
    "wednesday",
    "week",
    "weekly",
    "weight",
    "welcome",
    "well",
    "were",
    "what",
    "when",
    "where",
    "which",
    "while",
    "who",
    "why",
    "wide",
    "will",
    "window",
    "with",
    "within",
    "without",
    "word",
    "words",
    "work",
    "worker",
    "workflow",
    "workout",
    "world",
    "would",
    "write",
    "writing",
    "written",
    "wrong",
    "year",
    "yes",
    "yesterday",
    "yet",
    "you",
    "your",
];

const BUILTIN_PL_WORDS: &[&str] = &[
    "aby",
    "aktualizacja",
    "albo",
    "ale",
    "aplikacja",
    "archiwum",
    "asystent",
    "bardziej",
    "bardzo",
    "bez",
    "błąd",
    "blok",
    "brulion",
    "być",
    "cały",
    "cel",
    "chcę",
    "chwili",
    "czas",
    "czasu",
    "czy",
    "czwartek",
    "ćwiczenia",
    "dalej",
    "dane",
    "data",
    "dla",
    "dlaczego",
    "dni",
    "do",
    "dobra",
    "dobry",
    "dodaj",
    "dokument",
    "dokumentacja",
    "dom",
    "dostęp",
    "drugi",
    "duży",
    "dwa",
    "działa",
    "dziennik",
    "dzień",
    "dziś",
    "dzisiaj",
    "edytor",
    "eksport",
    "element",
    "filtr",
    "folder",
    "forma",
    "gdzie",
    "główny",
    "godzina",
    "gotowe",
    "graf",
    "grupa",
    "hasło",
    "historia",
    "i",
    "ich",
    "ile",
    "import",
    "indeks",
    "informacje",
    "inne",
    "inny",
    "ja",
    "jak",
    "jako",
    "jasny",
    "jeden",
    "jednak",
    "jego",
    "jej",
    "jest",
    "jeszcze",
    "jeśli",
    "język",
    "już",
    "jutro",
    "kalendarz",
    "karta",
    "kategoria",
    "każdy",
    "kiedy",
    "kilka",
    "kliknij",
    "klucz",
    "kod",
    "kolejny",
    "kolor",
    "komentarz",
    "koniec",
    "kopia",
    "kopiuj",
    "kosz",
    "krok",
    "krótki",
    "kto",
    "kuchnia",
    "kwota",
    "lepiej",
    "liczba",
    "linia",
    "link",
    "lista",
    "log",
    "lub",
    "ma",
    "mam",
    "mały",
    "mapa",
    "materiał",
    "media",
    "menu",
    "miasto",
    "mieć",
    "miesiąc",
    "miejsce",
    "minuta",
    "minutnik",
    "może",
    "można",
    "mój",
    "na",
    "nad",
    "nagłówek",
    "nagranie",
    "najnowsze",
    "napisz",
    "następny",
    "nawyk",
    "nawyki",
    "nazwa",
    "nie",
    "niedziela",
    "nigdy",
    "nikt",
    "notatka",
    "notatki",
    "notatnik",
    "nowa",
    "nowe",
    "nowy",
    "numer",
    "o",
    "obraz",
    "od",
    "odpowiedź",
    "okno",
    "okres",
    "on",
    "ona",
    "one",
    "oni",
    "opis",
    "opcje",
    "oraz",
    "osoba",
    "ostatni",
    "ostrzeżenie",
    "otwórz",
    "pamięć",
    "panel",
    "papier",
    "pasek",
    "pewny",
    "piątek",
    "pierwszy",
    "pisanie",
    "plan",
    "plik",
    "pliki",
    "po",
    "pod",
    "podgląd",
    "podsumowanie",
    "podsumuj",
    "pokaż",
    "pole",
    "polski",
    "pomoc",
    "poniedziałek",
    "popraw",
    "poprzedni",
    "porządek",
    "postęp",
    "potem",
    "powiadomienie",
    "powrót",
    "pozycja",
    "praca",
    "prawy",
    "problem",
    "projekt",
    "projekty",
    "prosty",
    "przerwa",
    "przez",
    "przycisk",
    "przypomnienia",
    "przypomnienie",
    "przykład",
    "przywroc",
    "przywróć",
    "pulpit",
    "pusty",
    "pytanie",
    "raport",
    "raz",
    "razem",
    "rok",
    "rozmiar",
    "rozszerzenia",
    "ruch",
    "rysunek",
    "rzecz",
    "sam",
    "samo",
    "sekcja",
    "sekund",
    "seria",
    "serwer",
    "sesja",
    "się",
    "siłownia",
    "skrót",
    "skróty",
    "słowa",
    "słownik",
    "słowo",
    "sobota",
    "sprawdź",
    "spis",
    "spotkanie",
    "sprawa",
    "stan",
    "start",
    "statystyki",
    "strona",
    "strony",
    "styl",
    "sukces",
    "synchronizacja",
    "system",
    "szablon",
    "szkic",
    "szukaj",
    "szybka",
    "szyfrowanie",
    "środa",
    "tabela",
    "tag",
    "tagi",
    "tak",
    "taki",
    "tam",
    "te",
    "tego",
    "tekst",
    "temat",
    "ten",
    "teraz",
    "termin",
    "test",
    "to",
    "ton",
    "trening",
    "treść",
    "trzy",
    "tu",
    "tutaj",
    "twój",
    "ty",
    "tydzień",
    "tylko",
    "tym",
    "typ",
    "tytuł",
    "u",
    "udało",
    "układ",
    "ulubione",
    "uprawnienia",
    "urządzenie",
    "ustawienia",
    "usuń",
    "utwórz",
    "uwaga",
    "użyj",
    "w",
    "waga",
    "ważne",
    "wczoraj",
    "według",
    "wersja",
    "wiadomość",
    "widok",
    "wieczór",
    "więcej",
    "wiersz",
    "włącz",
    "wniosek",
    "woda",
    "wpis",
    "wpisy",
    "wróć",
    "wstaw",
    "wstecz",
    "wszystkie",
    "wszystko",
    "wtorek",
    "wybierz",
    "wyczyść",
    "wydanie",
    "wydarzenia",
    "wygląd",
    "wykres",
    "wyłącz",
    "wynik",
    "wyszukaj",
    "z",
    "za",
    "zablokowany",
    "zaczekaj",
    "zadania",
    "zadanie",
    "zakupy",
    "zaległe",
    "zamień",
    "zamknij",
    "zapis",
    "zapisz",
    "zaplanowane",
    "zasobnik",
    "zastosuj",
    "zatrzymaj",
    "zawsze",
    "zdanie",
    "zdarzenia",
    "zdjęcie",
    "ze",
    "zespół",
    "zmiana",
    "zmień",
    "znajdź",
    "znak",
    "zobacz",
    "zrób",
    "zrobione",
    "zwykły",
    "źródło",
    "że",
    "żeby",
];

const BUILTIN_DE_WORDS: &[&str] = &[
    "aber",
    "aktuelle",
    "alle",
    "alles",
    "als",
    "also",
    "alt",
    "am",
    "an",
    "andere",
    "anfang",
    "anhang",
    "anmelden",
    "ansicht",
    "antwort",
    "anzeigen",
    "app",
    "arbeit",
    "archiv",
    "artikel",
    "auch",
    "auf",
    "aufgabe",
    "aufgaben",
    "aufnahme",
    "aus",
    "aussehen",
    "auswahl",
    "backup",
    "beispiel",
    "benachrichtigung",
    "bereich",
    "bericht",
    "beschreibung",
    "besser",
    "bild",
    "bis",
    "bitte",
    "block",
    "brulion",
    "buch",
    "code",
    "dabei",
    "dadurch",
    "dafür",
    "daher",
    "damit",
    "danach",
    "danke",
    "dann",
    "darauf",
    "das",
    "datei",
    "dateien",
    "daten",
    "datum",
    "dauer",
    "dazu",
    "dein",
    "deine",
    "dem",
    "den",
    "denn",
    "der",
    "des",
    "detail",
    "deutsch",
    "dialog",
    "dich",
    "die",
    "dienstag",
    "dies",
    "diese",
    "dieser",
    "dieses",
    "dir",
    "doch",
    "dokument",
    "donnerstag",
    "dort",
    "drei",
    "du",
    "dunkel",
    "durch",
    "ebene",
    "editor",
    "eigen",
    "ein",
    "eine",
    "einem",
    "einen",
    "einer",
    "einfach",
    "eingabe",
    "einstellung",
    "einstellungen",
    "eintrag",
    "ende",
    "englisch",
    "entfernen",
    "entwurf",
    "er",
    "ereignis",
    "ergebnis",
    "erinnerung",
    "erinnerungen",
    "erledigt",
    "erstellen",
    "erste",
    "es",
    "etwas",
    "export",
    "farbe",
    "fehler",
    "feld",
    "fenster",
    "fertig",
    "filter",
    "finden",
    "fokus",
    "format",
    "frage",
    "frei",
    "freitag",
    "früh",
    "für",
    "ganz",
    "geben",
    "gegen",
    "gehen",
    "gelöscht",
    "genau",
    "gerät",
    "gesamt",
    "gespeichert",
    "gestern",
    "gibt",
    "gleich",
    "grafik",
    "grammatik",
    "groß",
    "gruppe",
    "gut",
    "haben",
    "hallo",
    "haupt",
    "haus",
    "hell",
    "heute",
    "hier",
    "hilfe",
    "hinweis",
    "hinzufügen",
    "hoch",
    "ich",
    "idee",
    "ideen",
    "ihm",
    "ihn",
    "ihnen",
    "ihr",
    "ihre",
    "im",
    "immer",
    "import",
    "in",
    "index",
    "info",
    "inhalt",
    "ist",
    "jahr",
    "ja",
    "jeder",
    "jedoch",
    "jetzt",
    "journal",
    "kalender",
    "kann",
    "karte",
    "kategorie",
    "kein",
    "keine",
    "klarer",
    "klein",
    "klick",
    "kommentar",
    "konflikt",
    "konto",
    "kopie",
    "kopieren",
    "kurz",
    "kürzel",
    "kürzer",
    "lang",
    "lassen",
    "leer",
    "leeren",
    "lesen",
    "letzte",
    "licht",
    "linie",
    "link",
    "links",
    "liste",
    "lizenz",
    "lokal",
    "löschen",
    "machen",
    "mail",
    "man",
    "markdown",
    "mehr",
    "mein",
    "meine",
    "menü",
    "mich",
    "minute",
    "mir",
    "mit",
    "mittwoch",
    "modus",
    "monat",
    "montag",
    "morgen",
    "muss",
    "nach",
    "nachricht",
    "nächste",
    "nacht",
    "name",
    "nein",
    "neu",
    "neue",
    "neues",
    "nicht",
    "nichts",
    "nie",
    "noch",
    "notiz",
    "notizbuch",
    "notizen",
    "nummer",
    "nur",
    "oben",
    "oder",
    "offen",
    "öffnen",
    "ohne",
    "ok",
    "option",
    "ordner",
    "papier",
    "pause",
    "plan",
    "planung",
    "platz",
    "polnisch",
    "priorität",
    "privat",
    "problem",
    "projekt",
    "projekte",
    "protokoll",
    "prüfen",
    "punkt",
    "quelle",
    "rechts",
    "regel",
    "reihe",
    "rückgängig",
    "ruhe",
    "rust",
    "sache",
    "sagen",
    "samstag",
    "satz",
    "schließen",
    "schnell",
    "schreiben",
    "schrift",
    "schritt",
    "sehr",
    "sein",
    "seine",
    "seite",
    "seiten",
    "sekunde",
    "senden",
    "server",
    "setzen",
    "sich",
    "sicherheit",
    "sie",
    "sind",
    "sitzung",
    "so",
    "sofort",
    "soll",
    "sonntag",
    "sortieren",
    "später",
    "speichern",
    "sperren",
    "sprache",
    "start",
    "starten",
    "status",
    "stil",
    "stopp",
    "stunde",
    "suche",
    "suchen",
    "symbol",
    "sync",
    "system",
    "tabelle",
    "tag",
    "tage",
    "tags",
    "taste",
    "team",
    "teil",
    "termin",
    "termine",
    "test",
    "text",
    "thema",
    "timer",
    "titel",
    "todo",
    "ton",
    "training",
    "tray",
    "über",
    "übersetzen",
    "überschrift",
    "uhr",
    "um",
    "und",
    "uns",
    "unten",
    "unter",
    "update",
    "url",
    "verbinden",
    "verlauf",
    "version",
    "verwerfen",
    "video",
    "viel",
    "viele",
    "vielleicht",
    "von",
    "vor",
    "vorlage",
    "vorschau",
    "wählen",
    "warnung",
    "warten",
    "warum",
    "was",
    "wasser",
    "web",
    "weg",
    "weil",
    "weiter",
    "welche",
    "welt",
    "wenig",
    "wenn",
    "wer",
    "werden",
    "wert",
    "wichtig",
    "wie",
    "wieder",
    "willkommen",
    "wir",
    "wird",
    "wo",
    "woche",
    "wohin",
    "wollen",
    "wort",
    "wörter",
    "wörterbuch",
    "wurde",
    "zahl",
    "zeichen",
    "zeigen",
    "zeile",
    "zeit",
    "ziel",
    "zu",
    "zum",
    "zur",
    "zurück",
    "zusammen",
    "zusammenfassen",
    "zwei",
    "zwischen",
];

fn builtin_words_for(lang: &str) -> &'static [&'static str] {
    match lang {
        "pl" => BUILTIN_PL_WORDS,
        "de" => BUILTIN_DE_WORDS,
        _ => BUILTIN_EN_WORDS,
    }
}

/// Pure-Rust spellcheck state kept per `AppShell`.
#[derive(Debug, Clone)]
pub struct SpellState {
    pub enabled: bool,
    pub languages: Vec<String>,
    pub dictionary: Vec<String>,
    pub ignored: Vec<String>,
}

impl Default for SpellState {
    fn default() -> Self {
        Self {
            enabled: true,
            languages: vec!["en".to_string(), "pl".to_string(), "de".to_string()],
            dictionary: Vec::new(),
            ignored: Vec::new(),
        }
    }
}

impl SpellState {
    pub fn load_from_vault(&mut self, vault: &mut Vault, ui_language: UiLanguage) {
        if self.languages.is_empty() {
            let ui_tag = match ui_language {
                UiLanguage::Pl => "pl",
                UiLanguage::En => "en",
                UiLanguage::De => "de",
            };
            self.languages = resolve_languages("", ui_tag, "en", &["en", "pl", "de"]);
        }
        self.dictionary.clear();
        if let Some(raw) = vault.read_text(DICTIONARY_REL_PATH) {
            let mut seen = HashSet::new();
            for line in raw.lines() {
                let w = normalized_word(line.trim());
                if !w.is_empty() && seen.insert(w.clone()) {
                    self.dictionary.push(w);
                }
            }
            self.dictionary.sort();
        }
    }

    pub fn add_word(
        &mut self,
        vault: &mut Vault,
        raw_word: &str,
    ) -> Result<SpellConfigResult, RpcError> {
        let word = normalized_word(raw_word.trim());
        if word.is_empty() {
            return Err(RpcError::invalid_params("Word must not be empty"));
        }
        if !self.dictionary.iter().any(|w| w == &word) {
            self.dictionary.push(word);
            self.dictionary.sort();
        }
        let body = if self.dictionary.is_empty() {
            String::new()
        } else {
            format!("{}\n", self.dictionary.join("\n"))
        };
        if !vault.write_text(DICTIONARY_REL_PATH, &body, ChangeSource::User) {
            return Err(RpcError::internal(format!(
                "Failed to save dictionary: {}",
                vault.error_string()
            )));
        }
        Ok(self.config_snapshot())
    }

    pub fn ignore_word(&mut self, raw_word: &str) -> Result<SpellConfigResult, RpcError> {
        let word = normalized_word(raw_word.trim());
        if word.is_empty() {
            return Err(RpcError::invalid_params("Word must not be empty"));
        }
        if !self.ignored.iter().any(|w| w == &word) {
            self.ignored.push(word);
        }
        Ok(self.config_snapshot())
    }

    pub fn set_config(
        &mut self,
        params: &SpellSetConfigParams,
        vault: Option<&mut Vault>,
    ) -> Result<SpellConfigResult, RpcError> {
        if let Some(enabled) = params.enabled {
            self.enabled = enabled;
        }
        if let Some(langs) = &params.languages {
            let cleaned: Vec<String> = langs
                .iter()
                .map(|l| l.trim().to_ascii_lowercase())
                .filter(|l| matches!(l.as_str(), "en" | "pl" | "de"))
                .collect();
            if !cleaned.is_empty() {
                self.languages = cleaned;
            }
        }
        if let Some(words) = &params.dictionary_words {
            let mut next = Vec::new();
            for raw in words {
                let w = normalized_word(raw.trim());
                if !w.is_empty() && !next.iter().any(|x| x == &w) {
                    next.push(w);
                }
            }
            next.sort();
            self.dictionary = next;
            if let Some(vault) = vault {
                let body = if self.dictionary.is_empty() {
                    String::new()
                } else {
                    format!("{}\n", self.dictionary.join("\n"))
                };
                if !vault.write_text(DICTIONARY_REL_PATH, &body, ChangeSource::User) {
                    return Err(RpcError::internal(format!(
                        "Failed to save dictionary: {}",
                        vault.error_string()
                    )));
                }
            }
        }
        Ok(self.config_snapshot())
    }

    pub fn config_snapshot(&self) -> SpellConfigResult {
        SpellConfigResult {
            enabled: self.enabled,
            languages: self.languages.clone(),
            dictionary_words: self.dictionary.clone(),
        }
    }

    /// Check `params.text` using `brulion_spell::SpellChecker`, vault vocabulary, and personal list.
    pub fn check_text(&self, params: &SpellCheckParams, index: &VaultIndex) -> SpellCheckResult {
        let langs: Vec<String> = match &params.languages {
            Some(list) if !list.is_empty() => list
                .iter()
                .map(|l| l.trim().to_ascii_lowercase())
                .filter(|l| !l.is_empty())
                .collect(),
            _ => self.languages.clone(),
        };

        if !self.enabled || params.text.trim().is_empty() {
            return SpellCheckResult {
                enabled: self.enabled,
                languages: langs,
                marks: Vec::new(),
                dictionary_words: self.dictionary.clone(),
            };
        }

        let mut checker = SpellChecker::new();
        let backends: Vec<Box<dyn SpellBackend>> = langs
            .iter()
            .map(|lang| {
                let words = builtin_words_for(lang);
                Box::new(WordListBackend::new(lang, words)) as Box<dyn SpellBackend>
            })
            .collect();
        checker.set_backends(backends);

        // Treat vault page titles and tags as known notebook vocabulary in addition to personal words.
        let mut extra_personal: Vec<String> = self.dictionary.clone();
        for path in index.paths().iter() {
            let Some(note) = index.note(path.as_ref()) else {
                continue;
            };
            for tok in note
                .title
                .split(|c: char| !c.is_alphanumeric() && c != '\'')
            {
                let norm = normalized_word(tok);
                if norm.chars().count() >= 2 {
                    extra_personal.push(norm);
                }
            }
            for tag in &note.tags {
                for seg in tag.split('/') {
                    let norm = normalized_word(seg);
                    if norm.chars().count() >= 2 {
                        extra_personal.push(norm);
                    }
                }
            }
        }
        let personal_refs: Vec<&str> = extra_personal.iter().map(String::as_str).collect();
        checker.set_personal_words(&personal_refs);
        let ignored_refs: Vec<&str> = self.ignored.iter().map(String::as_str).collect();
        checker.set_ignored_words(&ignored_refs);

        let mut marks = Vec::new();
        for line_offset_and_str in line_spans(&params.text) {
            let (line_start, line_str) = line_offset_and_str;
            for span in find_words(line_str, true) {
                let word = &line_str[span.from..span.to];
                if !checker.is_correct(word) {
                    let suggestions = checker.suggestions(word, 5);
                    marks.push(SpellMarkDto {
                        from: line_start + span.from,
                        to: line_start + span.to,
                        word: word.to_string(),
                        suggestions,
                    });
                }
            }
        }

        SpellCheckResult {
            enabled: self.enabled,
            languages: langs,
            marks,
            dictionary_words: self.dictionary.clone(),
        }
    }
}

fn line_spans(text: &str) -> Vec<(usize, &str)> {
    let mut out = Vec::new();
    let mut start = 0usize;
    for (idx, b) in text.bytes().enumerate() {
        if b == b'\n' {
            out.push((start, &text[start..idx]));
            start = idx + 1;
        }
    }
    if start <= text.len() {
        out.push((start, &text[start..]));
    }
    out
}

/// Returns the built-in `brulion-writing` presets and limits.
pub fn get_writing_presets() -> WritingPresetsResult {
    let list = presets()
        .into_iter()
        .map(|id| WritingPresetDto {
            id: id.to_string(),
            instruction: preset_instruction(id),
        })
        .collect();
    WritingPresetsResult {
        presets: list,
        max_text: MAX_TEXT,
        max_context: MAX_CONTEXT,
    }
}

/// Computes the word-by-word diff between `before` and `after` using `brulion-writing::diff`.
pub fn compute_writing_diff(params: &WritingDiffParams) -> WritingDiffResult {
    let changes = writing_word_diff(&params.before, &params.after)
        .into_iter()
        .map(|ch| WritingDiffChangeDto {
            kind: match ch.kind {
                ChangeKind::Same => "same",
                ChangeKind::Removed => "removed",
                ChangeKind::Added => "added",
            }
            .to_string(),
            text: ch.text,
        })
        .collect();
    WritingDiffResult { changes }
}

/// Built-in smart typographic input rules evaluated through `brulion-app-editor::inputrules`.
fn default_input_rules() -> Vec<InputRule> {
    vec![
        InputRule::new("<->", "↔"),
        InputRule::new("->", "→"),
        InputRule::new("<-", "←"),
        InputRule::new("=>", "⇒"),
        InputRule::new("!=", "≠"),
        InputRule::new("<=", "≤"),
        InputRule::new(">=", "≥"),
        InputRule::new("...", "…"),
        InputRule::new("--", "—"),
    ]
}

/// Evaluates built-in smart input rules at `cursor` (byte offset), skipping code spans, math
/// formulas, URLs, and frontmatter via `brulion-app-editor::inputrules`.
pub fn evaluate_input_rule(params: &EditorInputRuleParams) -> EditorInputRuleResult {
    let cursor = params.cursor.min(params.text.len());
    if !params.text.is_char_boundary(cursor) {
        return EditorInputRuleResult {
            matched: false,
            from: 0,
            to: 0,
            replace: String::new(),
        };
    }
    if params.source_mode.unwrap_or(false) && source_input_rule_protected(&params.text, cursor) {
        return EditorInputRuleResult {
            matched: false,
            from: 0,
            to: 0,
            replace: String::new(),
        };
    }
    let rules = default_input_rules();
    let typed = params.typed.unwrap_or(1);
    if let Some(hit) = input_rule_hit(&params.text, cursor, typed, &rules) {
        EditorInputRuleResult {
            matched: true,
            from: hit.from,
            to: hit.to,
            replace: hit.replace,
        }
    } else {
        EditorInputRuleResult {
            matched: false,
            from: 0,
            to: 0,
            replace: String::new(),
        }
    }
}

/// Lists blocks across the vault (or a single page) for `((` block reference autocomplete.
pub fn list_vault_block_refs(
    vault: &mut Vault,
    index: &VaultIndex,
    params: &EditorBlocksParams,
) -> EditorBlocksResult {
    let query = params.query.as_deref().unwrap_or("").trim().to_lowercase();
    let limit = params.limit.unwrap_or(24).clamp(1, 100);
    let mut items = Vec::new();

    for path in index.paths().iter() {
        let path_str = path.as_ref();
        if let Some(filter_page) = params.page_id.as_deref()
            && path_str != filter_page
        {
            continue;
        }
        let page_title = index
            .note(path_str)
            .map(|n| n.title.clone())
            .unwrap_or_else(|| path_str.to_string());
        let Some(content) = vault.read_text(path_str) else {
            continue;
        };
        let doc = BlockDocument::new(&content);
        for i in 0..doc.count() {
            let entry = doc.at(i);
            if entry.kind == BlockKind::Frontmatter {
                continue;
            }
            let text = entry.body.trim();
            if text.is_empty() {
                continue;
            }
            if !query.is_empty()
                && !text.to_lowercase().contains(&query)
                && !page_title.to_lowercase().contains(&query)
                && !entry.block_id.to_lowercase().contains(&query)
            {
                continue;
            }
            items.push(EditorBlockRefDto {
                page_id: path_str.to_string(),
                page_title: page_title.clone(),
                block_id: format!("blk-{}", entry.uid),
                explicit_id: (!entry.block_id.is_empty()).then(|| entry.block_id.clone()),
                text: text.chars().take(160).collect(),
                line: entry.line,
            });
            if items.len() >= limit {
                return EditorBlocksResult { items };
            }
        }
    }

    EditorBlocksResult { items }
}

/// Lists headings and aliases across the vault (or for a specific page) for `[[Page#Heading]]`
/// autocomplete.
pub fn list_vault_headings(
    _vault: &Vault,
    index: &VaultIndex,
    params: &EditorHeadingsParams,
) -> EditorHeadingsResult {
    let page_filter = params
        .page_title
        .as_deref()
        .unwrap_or("")
        .trim()
        .to_lowercase();
    let query = params.query.as_deref().unwrap_or("").trim().to_lowercase();
    let mut items = Vec::new();

    for path in index.paths().iter() {
        let path_str = path.as_ref();
        let Some(note) = index.note(path_str) else {
            continue;
        };
        if !page_filter.is_empty()
            && note.title.to_lowercase() != page_filter
            && !note.title.to_lowercase().contains(&page_filter)
            && !note
                .aliases
                .iter()
                .any(|a| a.to_lowercase().contains(&page_filter))
        {
            continue;
        }
        let first_alias = note.aliases.first().cloned();

        for heading in &note.headings {
            let text = heading.text.trim();
            if text.is_empty() {
                continue;
            }
            if !query.is_empty() && !text.to_lowercase().contains(&query) {
                continue;
            }
            items.push(EditorHeadingRefDto {
                page_id: path_str.to_string(),
                page_title: note.title.clone(),
                heading: text.to_string(),
                level: u8::try_from(heading.level.clamp(1, 6)).unwrap_or(2),
                alias: first_alias.clone(),
            });
            if items.len() >= 40 {
                return EditorHeadingsResult { items };
            }
        }
    }

    EditorHeadingsResult { items }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use brulion_vault::{MemFs, SystemClock, Vault, VaultFs};

    #[test]
    fn spell_checker_detects_typos_and_learns_notebook_dictionary_words() {
        let fs = Arc::new(MemFs::new());
        assert!(fs.create_dir_all("/vault"));
        let mut vault = Vault::new("/vault", "", fs, Arc::new(SystemClock));
        vault.open().expect("open vault");
        assert!(vault.write_text("notes.md", "- Hello wrold\n", ChangeSource::User));
        let mut index = VaultIndex::new(brulion_notebook::dialect_config(vault.config()));
        index.update("notes.md", "- Hello wrold\n");

        let mut spell = SpellState::default();
        spell.load_from_vault(&mut vault, UiLanguage::En);

        let checked = spell.check_text(
            &SpellCheckParams {
                text: "Hello wrold from Brulion".to_string(),
                languages: Some(vec!["en".to_string()]),
            },
            &index,
        );
        assert!(checked.marks.iter().any(|m| m.word == "wrold"));
        assert!(!checked.marks.iter().any(|m| m.word == "Hello"));
        assert!(!checked.marks.iter().any(|m| m.word == "Brulion"));
        let typo = checked.marks.iter().find(|m| m.word == "wrold").unwrap();
        assert!(typo.suggestions.iter().any(|s| s == "world"));

        // Persist into `.brulion/dictionary.txt` and verify it clears the mark
        spell.add_word(&mut vault, "wrold").expect("add word");
        let after = spell.check_text(
            &SpellCheckParams {
                text: "Hello wrold".to_string(),
                languages: Some(vec!["en".to_string()]),
            },
            &index,
        );
        assert!(after.marks.is_empty());
        assert!(
            vault
                .read_text(DICTIONARY_REL_PATH)
                .unwrap()
                .contains("wrold")
        );
    }

    #[test]
    fn writing_presets_diff_and_input_rules_work() {
        let presets = get_writing_presets();
        assert!(presets.presets.iter().any(|p| p.id == "shorter"));
        assert!(presets.presets.iter().any(|p| p.id == "grammar"));

        let diff = compute_writing_diff(&WritingDiffParams {
            before: "The quick brown fox".to_string(),
            after: "The fast brown fox".to_string(),
        });
        assert!(
            diff.changes
                .iter()
                .any(|c| c.kind == "removed" && c.text.contains("quick"))
        );
        assert!(
            diff.changes
                .iter()
                .any(|c| c.kind == "added" && c.text.contains("fast"))
        );

        let hit = evaluate_input_rule(&EditorInputRuleParams {
            text: "a ->".to_string(),
            cursor: 4,
            typed: Some(1),
            source_mode: Some(false),
        });
        assert!(hit.matched);
        assert_eq!(hit.replace, "→");

        let ignored = evaluate_input_rule(&EditorInputRuleParams {
            text: "`a ->".to_string(),
            cursor: 5,
            typed: Some(1),
            source_mode: Some(false),
        });
        assert!(!ignored.matched);
    }
}
