//! The slash commands of the `/` menu (blocktext.cpp's `slashCommands()` and its filters): the
//! names in Polish, English and German stay data, as in the C++.

use brulion_dates::UiLocale;
use brulion_text::fold_key;

/// A slash command of the `/` menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlashCommand {
    /// "task", "reminder", "alarm", "due", "scheduled", "recurrence", …
    pub id: &'static str,
    /// Polish name ("Przypomnienie…").
    pub name_pl: &'static str,
    /// English name ("Reminder…").
    pub name_en: &'static str,
    /// German name ("Erinnerung…").
    pub name_de: &'static str,
    /// Lucide icon name.
    pub icon: &'static str,
    /// Syntax preview ("⏰", "```calc").
    pub hint: &'static str,
    /// The menu's subtitle: what the command writes, in words ("⏰ data godzina").
    pub syntax_pl: &'static str,
    /// The same in English ("⏰ date time").
    pub syntax_en: &'static str,
    /// And in German ("⏰ Datum Uhrzeit").
    pub syntax_de: &'static str,
    /// Extra search words (any language, folded when matching).
    pub keywords: &'static [&'static str],
}

impl SlashCommand {
    /// The name in the UI language `locale`.
    pub fn name(&self, locale: UiLocale) -> &'static str {
        match locale {
            UiLocale::Polish => self.name_pl,
            UiLocale::German => self.name_de,
            UiLocale::English => self.name_en,
        }
    }

    /// The syntax line in the UI language `locale`.
    pub fn syntax(&self, locale: UiLocale) -> &'static str {
        match locale {
            UiLocale::Polish => self.syntax_pl,
            UiLocale::German => self.syntax_de,
            UiLocale::English => self.syntax_en,
        }
    }
}

/// All slash commands in menu order.
pub fn slash_commands() -> &'static [SlashCommand] {
    COMMANDS
}

/// The command with `id`.
pub fn slash_command(id: &str) -> Option<&'static SlashCommand> {
    COMMANDS.iter().find(|c| c.id == id)
}

/// How the folded `name` matches the folded query `q`: 0 at its start, 1 at a word's start, 2
/// anywhere; with no query everything matches.
fn folded_rank(q: &str, name: &str) -> Option<usize> {
    if q.is_empty() {
        return Some(0);
    }
    let f = fold_key(name);
    if f.starts_with(q) {
        Some(0)
    } else if f.contains(&format!(" {q}")) || f.contains(&format!("-{q}")) {
        Some(1)
    } else if f.contains(q) {
        Some(2)
    } else {
        None
    }
}

fn command_rank(c: &SlashCommand, q: &str) -> Option<usize> {
    let names = [c.name_pl, c.name_en, c.name_de, c.id]
        .into_iter()
        .filter_map(|n| folded_rank(q, n));
    let keywords = c
        .keywords
        .iter()
        .filter_map(|k| folded_rank(q, k).map(|r| r + 3));
    names.chain(keywords).min()
}

fn folded_filter(filter: &str) -> String {
    fold_key(filter).trim().to_owned()
}

/// How `name` matches `filter` as [`filter_slash_commands`] ranks it (both folded): 0 at its
/// start (and for an empty filter), 1 at a word's start, 2 anywhere, `None` not at all.
pub fn slash_match_rank(name: &str, filter: &str) -> Option<usize> {
    folded_rank(&folded_filter(filter), name)
}

/// The rank of command `c` for `filter` in [`filter_slash_commands`]: its names' best
/// [`slash_match_rank`], a keyword's + 3; `None` when it does not match.
pub fn slash_command_rank(c: &SlashCommand, filter: &str) -> Option<usize> {
    command_rank(c, &folded_filter(filter))
}

/// Commands matching `filter` (diacritic- and case-insensitive; names in every language and
/// keywords), best first: name prefix, then word prefix, then substring; menu order otherwise.
/// `unavailable`: ids of the commands this build cannot run, left out ("voiceNote" without a
/// recorder; the C++'s `setUnavailableSlashCommands`).
pub fn filter_slash_commands<S: AsRef<str>>(
    filter: &str,
    unavailable: &[S],
) -> Vec<&'static SlashCommand> {
    let q = folded_filter(filter);
    let mut ranked: Vec<(usize, &'static SlashCommand)> = COMMANDS
        .iter()
        .filter(|c| !unavailable.iter().any(|u| u.as_ref() == c.id))
        .filter_map(|c| command_rank(c, &q).map(|r| (r, c)))
        .collect();
    // Names before keywords, then the menu's order (a stable sort keeps it).
    ranked.sort_by_key(|&(rank, _)| rank);
    ranked.into_iter().map(|(_, c)| c).collect()
}

/// Markdown inserted by text-only slash commands for a new / empty block ("calc" →
/// "```calc\n\n```") and the caret's byte offset in it. `None` for commands that open a dialog or
/// are not text templates (the C++: "" and 0).
pub fn slash_template(id: &str, locale: UiLocale) -> Option<(String, usize)> {
    let polish = locale == UiLocale::Polish;
    let (text, cursor) = match id {
        "table" => {
            let (a, b) = if polish {
                ("Kolumna 1", "Kolumna 2")
            } else {
                ("Column 1", "Column 2")
            };
            (format!("| {a} | {b} |\n| --- | --- |\n|  |  |"), 2)
        }
        "calc" => ("```calc\n\n```".to_owned(), 8),
        "math" => ("```math\n\n```".to_owned(), 8),
        "mermaid" => {
            let (start, end) = if polish {
                ("Początek", "Koniec")
            } else {
                ("Start", "End")
            };
            let text = format!("```mermaid\nflowchart TD\n    A[{start}] --> B[{end}]\n```");
            let c = text.len() - 4;
            (text, c)
        }
        "chart" => {
            let text = if polish {
                "```chart\ntyp: słupkowy\ntabela: powyżej\n```"
            } else {
                "```chart\ntype: bar\ntable: above\n```"
            };
            (text.to_owned(), text.len() - 4)
        }
        "query" => ("```query\ntype:tasks status:open\n```".to_owned(), 9),
        "code" => ("```\n\n```".to_owned(), 4),
        "rule" => ("---".to_owned(), 3),
        _ => return None,
    };
    Some((text, cursor))
}

// The menu's order. A bare "/" lists every command: its first screen (5 rows on touch, 8 on
// desktop) mixes the kinds used most — a phone's five end with Reminder…, then Due date…, File…,
// Image… —, then come text blocks, dates, inserts and data, and the other task statuses last. A
// filtered list ranks by the match, then by this order, which keeps the statuses in the status
// menu's order ("/zad"), Heading 1–3, Table before Table from CSV…, File… before Image… before
// the picture from the internet, Drawing before Drawing on…. "task" is the plain "make it a task"
// of old. (Generated from blocktext.cpp's table; keep the two equal.)
static COMMANDS: &[SlashCommand] = &[
    SlashCommand {
        id: "task",
        name_pl: "Zadanie: do zrobienia",
        name_en: "Task: to do",
        name_de: "Aufgabe: offen",
        icon: "square-check-big",
        hint: "[ ]",
        syntax_pl: "- [ ] zadanie",
        syntax_en: "- [ ] task",
        syntax_de: "- [ ] Aufgabe",
        keywords: &[
            "zadanie",
            "todo",
            "do zrobienia",
            "checkbox",
            "zrobić",
            "status",
            "aufgabe",
        ],
    },
    SlashCommand {
        id: "h1",
        name_pl: "Nagłówek 1",
        name_en: "Heading 1",
        name_de: "Überschrift 1",
        icon: "heading",
        hint: "#",
        syntax_pl: "# Nagłówek",
        syntax_en: "# Heading",
        syntax_de: "# Überschrift",
        keywords: &["tytuł", "title", "h1", "titel"],
    },
    SlashCommand {
        id: "h2",
        name_pl: "Nagłówek 2",
        name_en: "Heading 2",
        name_de: "Überschrift 2",
        icon: "heading",
        hint: "##",
        syntax_pl: "## Nagłówek",
        syntax_en: "## Heading",
        syntax_de: "## Überschrift",
        keywords: &["h2"],
    },
    SlashCommand {
        id: "table",
        name_pl: "Tabela",
        name_en: "Table",
        name_de: "Tabelle",
        icon: "table",
        hint: "| |",
        syntax_pl: "| kolumna | kolumna |",
        syntax_en: "| column | column |",
        syntax_de: "| Spalte | Spalte |",
        keywords: &[
            "tabelka",
            "grid",
            "arkusz",
            "spreadsheet",
            "tabellenkalkulation",
        ],
    },
    SlashCommand {
        id: "reminder",
        name_pl: "Przypomnienie…",
        name_en: "Reminder…",
        name_de: "Erinnerung…",
        icon: "bell",
        hint: "⏰",
        syntax_pl: "⏰ data godzina",
        syntax_en: "⏰ date time",
        syntax_de: "⏰ Datum Uhrzeit",
        keywords: &[
            "przypomnij",
            "powiadomienie",
            "remind",
            "notification",
            "erinnern",
            "benachrichtigung",
        ],
    },
    SlashCommand {
        id: "due",
        name_pl: "Termin…",
        name_en: "Due date…",
        name_de: "Fälligkeitsdatum…",
        icon: "calendar",
        hint: "📅",
        syntax_pl: "📅 data",
        syntax_en: "📅 date",
        syntax_de: "📅 Datum",
        keywords: &["deadline", "termin", "due", "frist", "fällig"],
    },
    SlashCommand {
        id: "fileLink",
        name_pl: "Plik…",
        name_en: "File…",
        name_de: "Datei…",
        icon: "file",
        hint: "[[…]]",
        syntax_pl: "[[plik.docx]]",
        syntax_en: "[[file.docx]]",
        syntax_de: "[[datei.docx]]",
        keywords: &[
            "załącznik",
            "dokument",
            "link do pliku",
            "attachment",
            "document",
            "link to a file",
            "anhang",
            "dokument",
            "link zu einer datei",
        ],
    },
    SlashCommand {
        id: "image",
        name_pl: "Obraz…",
        name_en: "Image…",
        name_de: "Bild…",
        icon: "image",
        hint: "![[…]]",
        syntax_pl: "![[obraz.png]]",
        syntax_en: "![[image.png]]",
        syntax_de: "![[bild.png]]",
        keywords: &[
            "zdjęcie",
            "obrazek",
            "foto",
            "grafika",
            "załącznik",
            "plik",
            "picture",
            "photo",
            "attachment",
            "file",
            "foto",
            "grafik",
            "anhang",
            "datei",
        ],
    },
    SlashCommand {
        id: "code",
        name_pl: "Kod",
        name_en: "Code block",
        name_de: "Codeblock",
        icon: "code",
        hint: "```",
        syntax_pl: "```język",
        syntax_en: "```language",
        syntax_de: "```sprache",
        keywords: &["snippet", "fence", "program", "quelltext"],
    },
    SlashCommand {
        id: "quote",
        name_pl: "Cytat",
        name_en: "Quote",
        name_de: "Zitat",
        icon: "quote",
        hint: ">",
        syntax_pl: "> cytat",
        syntax_en: "> quote",
        syntax_de: "> Zitat",
        keywords: &["blockquote"],
    },
    SlashCommand {
        id: "callout",
        name_pl: "Callout",
        name_en: "Callout",
        name_de: "Callout",
        icon: "info",
        hint: "> [!note]",
        syntax_pl: "> [!note] tytuł",
        syntax_en: "> [!note] title",
        syntax_de: "> [!note] Titel",
        keywords: &[
            "ramka",
            "notatka",
            "admonition",
            "note",
            "wskazówka",
            "tip",
            "hinweis",
            "kasten",
            "tipp",
        ],
    },
    SlashCommand {
        id: "h3",
        name_pl: "Nagłówek 3",
        name_en: "Heading 3",
        name_de: "Überschrift 3",
        icon: "heading",
        hint: "###",
        syntax_pl: "### Nagłówek",
        syntax_en: "### Heading",
        syntax_de: "### Überschrift",
        keywords: &["h3"],
    },
    SlashCommand {
        id: "rule",
        name_pl: "Linia pozioma",
        name_en: "Divider",
        name_de: "Trennlinie",
        icon: "minus",
        hint: "---",
        syntax_pl: "---",
        syntax_en: "---",
        syntax_de: "---",
        keywords: &["separator", "linia", "hr", "rule", "linie"],
    },
    SlashCommand {
        id: "alarm",
        name_pl: "Alarm…",
        name_en: "Alarm…",
        name_de: "Alarm…",
        icon: "alarm-clock",
        hint: "⏰!",
        syntax_pl: "⏰! data godzina",
        syntax_en: "⏰! date time",
        syntax_de: "⏰! Datum Uhrzeit",
        keywords: &["budzik", "głośny", "wake", "wecker"],
    },
    SlashCommand {
        id: "scheduled",
        name_pl: "Zaplanuj…",
        name_en: "Scheduled…",
        name_de: "Geplant…",
        icon: "hourglass",
        hint: "⏳",
        syntax_pl: "⏳ data",
        syntax_en: "⏳ date",
        syntax_de: "⏳ Datum",
        keywords: &["zaplanowane", "schedule", "plan", "planen"],
    },
    SlashCommand {
        id: "recurrence",
        name_pl: "Powtarzaj…",
        name_en: "Repeat…",
        name_de: "Wiederholen…",
        icon: "repeat",
        hint: "🔁",
        syntax_pl: "🔁 co tydzień",
        syntax_en: "🔁 every week",
        syntax_de: "🔁 jede Woche",
        keywords: &[
            "powtarzanie",
            "cykliczne",
            "co tydzień",
            "recurring",
            "every",
            "wiederholung",
        ],
    },
    SlashCommand {
        id: "today",
        name_pl: "Dziś",
        name_en: "Today",
        name_de: "Heute",
        icon: "calendar-check",
        hint: "[[…]]",
        syntax_pl: "[[dzisiejsza data]]",
        syntax_en: "[[today's date]]",
        syntax_de: "[[heutiges Datum]]",
        keywords: &["dzisiaj", "dziennik", "journal"],
    },
    SlashCommand {
        id: "tomorrow",
        name_pl: "Jutro",
        name_en: "Tomorrow",
        name_de: "Morgen",
        icon: "calendar-plus",
        hint: "[[…]]",
        syntax_pl: "[[jutrzejsza data]]",
        syntax_en: "[[tomorrow's date]]",
        syntax_de: "[[morgiges Datum]]",
        keywords: &["jutro"],
    },
    SlashCommand {
        id: "date",
        name_pl: "Data…",
        name_en: "Date…",
        name_de: "Datum…",
        icon: "calendar-days",
        hint: "[[…]]",
        syntax_pl: "[[data]]",
        syntax_en: "[[date]]",
        syntax_de: "[[Datum]]",
        keywords: &["kalendarz", "dzień", "calendar", "day"],
    },
    SlashCommand {
        id: "time",
        name_pl: "Aktualna godzina",
        name_en: "Current time",
        name_de: "Aktuelle Uhrzeit",
        icon: "clock",
        hint: "HH:mm",
        syntax_pl: "GG:MM",
        syntax_en: "HH:MM",
        syntax_de: "HH:MM",
        keywords: &["godzina", "teraz", "now", "jetzt", "uhrzeit"],
    },
    SlashCommand {
        id: "priorityHigh",
        name_pl: "Priorytet wysoki",
        name_en: "High priority",
        name_de: "Hohe Priorität",
        icon: "arrow-up",
        hint: "⏫",
        syntax_pl: "⏫ przy zadaniu",
        syntax_en: "⏫ on a task",
        syntax_de: "⏫ an einer Aufgabe",
        keywords: &["pilne", "ważne", "urgent", "priority", "wichtig"],
    },
    SlashCommand {
        id: "priorityLow",
        name_pl: "Priorytet niski",
        name_en: "Low priority",
        name_de: "Niedrige Priorität",
        icon: "arrow-down",
        hint: "🔽",
        syntax_pl: "🔽 przy zadaniu",
        syntax_en: "🔽 on a task",
        syntax_de: "🔽 an einer Aufgabe",
        keywords: &["priority"],
    },
    SlashCommand {
        id: "webImage",
        name_pl: "Obraz z internetu…",
        name_en: "Picture from the internet…",
        name_de: "Bild aus dem Internet…",
        icon: "image",
        hint: "![](https://…)",
        syntax_pl: "![](adres zdjęcia)",
        syntax_en: "![](picture address)",
        syntax_de: "![](Bildadresse)",
        keywords: &[
            "zdjęcie", "obrazek", "internet", "sieć", "www", "adres", "url", "link", "web",
            "picture", "photo", "online",
        ],
    },
    SlashCommand {
        id: "photo",
        name_pl: "Zdjęcie",
        name_en: "Photo",
        name_de: "Foto",
        icon: "camera",
        hint: "![[….jpg]]",
        syntax_pl: "zdjęcie z aparatu w notatce",
        syntax_en: "a photo from the camera in the note",
        syntax_de: "ein Foto der Kamera in der Notiz",
        keywords: &[
            "aparat",
            "kamera",
            "fotka",
            "foto",
            "zrób zdjęcie",
            "camera",
            "picture",
            "snap",
            "take a photo",
            "kamera",
        ],
    },
    SlashCommand {
        id: "scan",
        name_pl: "Skan dokumentu",
        name_en: "Scan document",
        name_de: "Dokument scannen",
        icon: "scan-text",
        hint: "![[….pdf]]",
        syntax_pl: "strony z aparatu wyprostowane w PDF",
        syntax_en: "pages from the camera straightened into a PDF",
        syntax_de: "Seiten von der Kamera, gerade gerückt, als PDF",
        keywords: &[
            "skanuj", "skaner", "dokument", "kartka", "paragon", "faktura", "pdf", "scanner",
            "document", "receipt", "invoice", "beleg", "quittung",
        ],
    },
    SlashCommand {
        id: "drawing",
        name_pl: "Rysunek",
        name_en: "Drawing",
        name_de: "Zeichnung",
        icon: "pen-tool",
        hint: "![[….svg]]",
        syntax_pl: "rysunek w notatce (SVG)",
        syntax_en: "drawing in the note (SVG)",
        syntax_de: "eine Zeichnung in der Notiz (SVG)",
        keywords: &[
            "rysuj",
            "szkic",
            "notatka odręczna",
            "pismo odręczne",
            "pióro",
            "rysik",
            "draw",
            "sketch",
            "ink",
            "handwriting",
            "excalidraw",
            "pen",
            "zeichnen",
            "skizze",
        ],
    },
    SlashCommand {
        id: "voiceNote",
        name_pl: "Notatka głosowa",
        name_en: "Voice note",
        name_de: "Sprachnotiz",
        icon: "mic",
        hint: "![[….m4a]]",
        syntax_pl: "nagranie z mikrofonu, spisane na urządzeniu",
        syntax_en: "a recording from the microphone, transcribed on the device",
        syntax_de: "eine Aufnahme vom Mikrofon, auf dem Gerät transkribiert",
        keywords: &[
            "nagranie",
            "nagraj",
            "mikrofon",
            "dyktuj",
            "dyktowanie",
            "głos",
            "dźwięk",
            "audio",
            "transkrypcja",
            "record",
            "recording",
            "microphone",
            "dictate",
            "voice",
            "sound",
            "transcribe",
            "memo",
            "aufnahme",
            "diktieren",
            "mikrofon",
        ],
    },
    SlashCommand {
        id: "drawingOn",
        name_pl: "Rysunek na obrazie lub PDF…",
        name_en: "Drawing on a picture or PDF…",
        name_de: "Zeichnung auf einem Bild oder PDF…",
        icon: "pen-tool",
        hint: "![[… s. 1.svg]]",
        syntax_pl: "notatki na slajdzie, stronie PDF, zdjęciu",
        syntax_en: "notes on a slide, a PDF page, a photo",
        syntax_de: "Notizen auf einer Folie, einer PDF-Seite, einem Foto",
        keywords: &[
            "slajd",
            "slajdy",
            "pdf",
            "podkład",
            "wykład",
            "tło",
            "prezentacja",
            "slide",
            "annotate",
            "backdrop",
            "lecture",
            "folie",
            "vorlesung",
        ],
    },
    SlashCommand {
        id: "embed",
        name_pl: "Osadź",
        name_en: "Embed",
        name_de: "Einbetten",
        icon: "copy",
        hint: "![[ ]]",
        syntax_pl: "![[Strona]]",
        syntax_en: "![[Page]]",
        syntax_de: "![[Seite]]",
        keywords: &[
            "osadź stronę",
            "sekcja",
            "transkluzja",
            "transclude",
            "section",
            "page",
        ],
    },
    SlashCommand {
        id: "blockRef",
        name_pl: "Odwołanie do bloku",
        name_en: "Block reference",
        name_de: "Blockverweis",
        icon: "link",
        hint: "(( ))",
        syntax_pl: "((id bloku))",
        syntax_en: "((block id))",
        syntax_de: "((Block-ID))",
        keywords: &["blok", "odwołanie", "reference", "ref"],
    },
    SlashCommand {
        id: "template",
        name_pl: "Szablon…",
        name_en: "Template…",
        name_de: "Vorlage…",
        icon: "sparkles",
        hint: "{{ }}",
        syntax_pl: "z folderu szablonów",
        syntax_en: "from the templates folder",
        syntax_de: "aus dem Vorlagenordner",
        keywords: &["wzór", "szablony"],
    },
    SlashCommand {
        id: "csvTable",
        name_pl: "Tabela z CSV…",
        name_en: "Table from CSV…",
        name_de: "Tabelle aus CSV…",
        icon: "table",
        hint: "CSV",
        syntax_pl: "tabela z pliku CSV (Excel, arkusz)",
        syntax_en: "table from a CSV file (Excel, spreadsheet)",
        syntax_de: "Tabelle aus einer CSV-Datei (Excel, Tabellenkalkulation)",
        keywords: &[
            "csv",
            "import",
            "excel",
            "arkusz",
            "tabela",
            "spreadsheet",
            "table",
        ],
    },
    SlashCommand {
        id: "encrypt",
        name_pl: "Tekst zaszyfrowany…",
        name_en: "Encrypted text…",
        name_de: "Verschlüsselter Text…",
        icon: "lock",
        hint: "%%🔐γ … 🔐%%",
        syntax_pl: "pod hasłem, widoczny dopiero po odblokowaniu",
        syntax_en: "under a password, shown only once unlocked",
        syntax_de: "mit Passwort, erst nach dem Entsperren sichtbar",
        keywords: &[
            "szyfr",
            "zaszyfruj",
            "hasło",
            "sekret",
            "tajne",
            "prywatne",
            "encrypt",
            "password",
            "secret",
            "private",
            "meld",
            "verschlüsseln",
            "passwort",
            "geheim",
        ],
    },
    SlashCommand {
        id: "calc",
        name_pl: "Obliczenia",
        name_en: "Calculation",
        name_de: "Berechnung",
        icon: "calculator",
        hint: "```calc",
        syntax_pl: "blok ```calc",
        syntax_en: "```calc block",
        syntax_de: "```calc-Block",
        keywords: &["kalkulator", "liczenie", "oblicz", "rechnen"],
    },
    SlashCommand {
        id: "query",
        name_pl: "Zapytanie",
        name_en: "Query",
        name_de: "Abfrage",
        icon: "filter",
        hint: "```query",
        syntax_pl: "blok ```query",
        syntax_en: "```query block",
        syntax_de: "```query-Block",
        keywords: &["kwerenda", "wyszukaj", "lista zadań", "filtr", "search"],
    },
    SlashCommand {
        id: "mermaid",
        name_pl: "Diagram",
        name_en: "Diagram",
        name_de: "Diagramm",
        icon: "network",
        hint: "```mermaid",
        syntax_pl: "blok ```mermaid: schemat, sekwencja, wykres kołowy",
        syntax_en: "```mermaid block: flowchart, sequence, pie chart",
        syntax_de: "```mermaid-Block: Ablaufdiagramm, Sequenz, Kreisdiagramm",
        keywords: &[
            "mermaid",
            "schemat",
            "schemat blokowy",
            "graf",
            "wykres",
            "sekwencja",
            "flowchart",
            "graph",
            "chart",
            "sequence",
            "pie",
            "ablaufdiagramm",
        ],
    },
    SlashCommand {
        id: "chart",
        name_pl: "Wykres",
        name_en: "Chart",
        name_de: "Tabellendiagramm",
        icon: "chart-column",
        hint: "```chart",
        syntax_pl: "wykres z tabeli powyżej: słupkowy, liniowy, kołowy",
        syntax_en: "chart of the table above: bar, line, pie",
        syntax_de: "Diagramm der Tabelle darüber: Balken, Linie, Kreis",
        keywords: &[
            "wykres",
            "diagram",
            "słupki",
            "słupkowy",
            "liniowy",
            "kołowy",
            "graph",
            "chart",
            "plot",
            "bar",
            "line",
            "pie",
            "balken",
            "kreisdiagramm",
        ],
    },
    SlashCommand {
        id: "math",
        name_pl: "Wzór matematyczny",
        name_en: "Math formula",
        name_de: "Mathematische Formel",
        icon: "sigma",
        hint: "```math",
        syntax_pl: "blok ```math (LaTeX)",
        syntax_en: "```math block (LaTeX)",
        syntax_de: "```math-Block (LaTeX)",
        keywords: &[
            "wzór",
            "równanie",
            "latex",
            "formuła",
            "math",
            "matematyka",
            "formula",
            "equation",
            "tex",
            "formel",
            "gleichung",
        ],
    },
    SlashCommand {
        id: "taskDoing",
        name_pl: "Zadanie: w toku",
        name_en: "Task: in progress",
        name_de: "Aufgabe: in Arbeit",
        icon: "clock",
        hint: "[/]",
        syntax_pl: "- [/] zadanie",
        syntax_en: "- [/] task",
        syntax_de: "- [/] Aufgabe",
        keywords: &["zadanie", "w toku", "doing", "status"],
    },
    SlashCommand {
        id: "taskDone",
        name_pl: "Zadanie: zrobione",
        name_en: "Task: done",
        name_de: "Aufgabe: erledigt",
        icon: "circle-check",
        hint: "[x]",
        syntax_pl: "- [x] zadanie ✅ data",
        syntax_en: "- [x] task ✅ date",
        syntax_de: "- [x] Aufgabe ✅ Datum",
        keywords: &[
            "zadanie",
            "zrobione",
            "gotowe",
            "ukończone",
            "done",
            "finished",
            "status",
            "fertig",
        ],
    },
    SlashCommand {
        id: "taskWaiting",
        name_pl: "Zadanie: oczekujące",
        name_en: "Task: waiting",
        name_de: "Aufgabe: wartend",
        icon: "hourglass",
        hint: "[>]",
        syntax_pl: "- [>] zadanie",
        syntax_en: "- [>] task",
        syntax_de: "- [>] Aufgabe",
        keywords: &[
            "zadanie",
            "czeka",
            "odłożone",
            "waiting",
            "deferred",
            "status",
            "zurückgestellt",
        ],
    },
    SlashCommand {
        id: "taskCancelled",
        name_pl: "Zadanie: anulowane",
        name_en: "Task: cancelled",
        name_de: "Aufgabe: abgebrochen",
        icon: "circle-x",
        hint: "[-]",
        syntax_pl: "- [-] zadanie ❌ data",
        syntax_en: "- [-] task ❌ date",
        syntax_de: "- [-] Aufgabe ❌ Datum",
        keywords: &[
            "zadanie",
            "anulowane",
            "porzucone",
            "cancel",
            "canceled",
            "status",
            "abgesagt",
        ],
    },
    SlashCommand {
        id: "taskNone",
        name_pl: "Zadanie: bez statusu",
        name_en: "Task: no status",
        name_de: "Aufgabe: ohne Status",
        icon: "list",
        hint: "-",
        syntax_pl: "- zadanie (bez pola wyboru)",
        syntax_en: "- task (no checkbox)",
        syntax_de: "- Aufgabe (ohne Kästchen)",
        keywords: &[
            "zadanie",
            "bez statusu",
            "usuń status",
            "zwykły punkt",
            "remove status",
            "none",
            "status",
            "status entfernen",
        ],
    },
];
