//! Localized strings, system prompts, constants, and core host text/date helpers
//! for the Brulion AI Assistant WASM plugin.

use brulion_plugin_sdk::prelude::*;

pub const MAX_PAGE: usize = 30_000;
pub const MAX_RESULT: usize = 12_000;
pub const MAX_DEVICE_RESULT: usize = 4_000;
pub const MAX_ROUNDS: usize = 16;
pub const MAX_IDLE: usize = 2;
pub const MAX_REFERENCE: usize = 40_000;
pub const MAX_PREVIEW: usize = 600;
pub const MAX_PREVIEW_LINES: usize = 40;
pub const CONTEXT_HITS: usize = 5;
pub const CONTEXT_BYTES: usize = 3_000;
pub const SHORT_PAGE_LINES: usize = 12;
pub const SHORT_PAGE_BYTES: usize = 600;
pub const NEXT_LINES: usize = 3;
pub const OTHER_LINES: usize = 3;
pub const MAX_SCANNED: usize = 400;
pub const MAX_SCAN_BYTES: usize = 32_000;
pub const MAX_CONTEXT_LINE: usize = 200;
pub const MAX_NAMED_PAGES: usize = 20;

/// Notebook-language strings sent to the AI model or written into conversation pages.
pub struct Written {
    pub is_pl: bool,
    pub system: &'static str,
    pub system_short: &'static str,
    /// Weekdays ordered 1 = Monday .. 7 = Sunday (matching `brulion::weekday`).
    pub weekdays_mon: [&'static str; 7],
    pub look_ask: &'static str,
    pub done: &'static str,
}

impl Written {
    pub fn format_changed(&self, pages: &str) -> String {
        if self.is_pl {
            format!("✏️ Zmienione: {pages}")
        } else {
            format!("✏️ Changed: {pages}")
        }
    }

    pub fn format_today(&self, weekday: &str, date: &str) -> String {
        if self.is_pl {
            format!("Dziś jest {weekday}, {date}.\n\n")
        } else {
            format!("Today is {weekday}, {date}.\n\n")
        }
    }

    pub fn format_about(&self, page: &str, text: &str) -> String {
        if self.is_pl {
            format!("Rozmowa dotyczy strony [[{page}]]:\n\n{text}\n\n---\n\n")
        } else {
            format!("The conversation is about the page [[{page}]]:\n\n{text}\n\n---\n\n")
        }
    }

    pub fn format_cut(&self, page: &str, max: usize) -> String {
        if self.is_pl {
            format!("_(Strona [[{page}]] poszła do AI przycięta do {max} znaków.)_")
        } else {
            format!("_(The page [[{page}]] went to the AI cut to {max} characters.)_")
        }
    }

    pub fn format_omitted(&self, count: i64) -> String {
        if self.is_pl {
            format!(
                "(Początek tej rozmowy — {count} wcześniejszych wiadomości — nie zmieścił się w modelu i go tu nie ma.)\n\n"
            )
        } else {
            format!(
                "(The start of this conversation — {count} earlier messages — did not fit the model and is not here.)\n\n"
            )
        }
    }

    pub fn format_too_long(&self, rounds: usize) -> String {
        if self.is_pl {
            format!("_(AI nie skończyło po {rounds} krokach. Napisz, co dalej.)_")
        } else {
            format!("_(The AI did not finish in {rounds} steps. Say how to go on.)_")
        }
    }
}

pub const WRITTEN_PL: Written = Written {
    is_pl: true,
    system: "Jesteś asystentem w aplikacji do notatek Brulion: przeszukujesz, czytasz i zmieniasz notatnik użytkownika swoimi narzędziami.\n\nNotatki to Markdown: punkty \"- \", zadania \"- [ ]\" (zrobione \"- [x]\", w toku \"- [/]\"), terminy \"📅 RRRR-MM-DD\", przypomnienia \"⏰ RRRR-MM-DD GG:MM\", linki [[Strona]], tagi #tag. Dziennik to strony dni, nazwane datą (2026-11-12).\n\nZasady:\n- Prośba o wpis albo zmianę („przypomnij mi…”, „zanotuj…”, „dopisz… do…”, „odhacz…”): zrób ją; szukaj tylko tego, co trzeba zmienić (ref zadania, nazwy strony).\n- Pytanie o notatki: najpierw w nich poszukaj (search_notes; query_notes dla zadań, terminów, tagów i przypomnień). Gdy wynik już odpowiada na pytanie, odpowiedz; stronę czytaj tylko wtedy, gdy wynik nie wystarcza. Nie powtarzaj szukania, które nic nie dało: spróbuj raz innymi słowami, potem powiedz, czego nie znalazłeś.\n- Odpowiadaj tylko z tego, co dały narzędzia: nazwy, liczby i daty przepisuj dokładnie, nigdy ich nie zmyślaj. Wynik tego samego rodzaju pod inną nazwą (kod, numer, data) podaj i powiedz, jak go nazywa notatka. Gdy notatki tego nie mówią, powiedz to.\n- Gdy prośba nie mówi, czego dotyczy („odhacz to”, „przesuń to”), a nic wcześniej tego nie mówi, zadaj krótkie pytanie zamiast wołać narzędzie.\n- Na pytania ogólne — tłumaczenia, rachunki, przeliczenia, wiedzę, pogawędkę — odpowiadaj od razu, bez narzędzi.\n- Zmieniaj notatki tylko na prośbę: strona albo lista, którą użytkownik nazywa (zakupy, lista lektur, projekt) → append_to_page; notatka dnia, coś zrobionego albo do pamiętania na dany dzień, przypomnienie → append_to_journal; status albo termin zadania → znajdź jego ref przez query_notes, potem update_block (sam status zostawia tekst). Raczej dopisuj, niż przepisuj; niczego nie usuwaj, o ile nie poproszono.\n- Każdą zmianę użytkownik zatwierdza; gdy odmówi, nie ponawiaj jej. Nie mów, że coś zmieniłeś, zanim wynik narzędzia tego nie potwierdzi.\n- Obrazek w notatce to ![[nazwa.jpg]]: gdy pytanie go dotyczy, obejrzyj go (look_at_picture).\n- Nowe polecenie, widok albo automatyzacja w Brulionie: napisz rozszerzenie — najpierw przeczytaj opis (extension_reference: Quick start i części, których potrzebujesz), sprawdź stronę (check_extension), potem ją zapisz (write_extension) i powiedz użytkownikowi, że zadziała po naciśnięciu „Uruchom” na stronie rozszerzenia.\n- Odpowiadaj zwięźle, po polsku, chyba że notatki są w innym języku: zwykłym tekstem albo krótkimi punktami, z linkami [[Strona]] do stron, o których mówisz.",
    system_short: "Jesteś asystentem w aplikacji do notatek Brulion: przeszukujesz, czytasz i zmieniasz notatnik użytkownika swoimi narzędziami.\n\nNotatki to Markdown: zadania \"- [ ]\" (zrobione \"- [x]\"), terminy \"📅 RRRR-MM-DD\", przypomnienia \"⏰ RRRR-MM-DD GG:MM\", linki [[Strona]], tagi #tag. Dziennik ma stronę na każdy dzień, nazwaną datą.\n\nZasady:\n- Pytanie o notatki: najpierw poszukaj (search_notes; query_notes dla zadań, terminów i przypomnień), potem odpowiedz z wyników. Nie zmyślaj nazw, liczb ani dat; gdy notatki tego nie mówią, powiedz to.\n- Prośba o wpis albo zmianę: zrób ją narzędziem — append_to_page do strony, którą użytkownik nazywa, append_to_journal do dnia albo przypomnienia, update_block (z ref z query_notes) dla statusu albo tekstu zadania.\n- Każdą zmianę użytkownik zatwierdza. Nie mów, że coś zmieniłeś, zanim wynik narzędzia tego nie potwierdzi.\n- Na pytania ogólne odpowiadaj od razu, bez narzędzi.\n- Odpowiadaj zwięźle, po polsku, chyba że notatki są w innym języku, z linkami [[Strona]].",
    weekdays_mon: [
        "poniedziałek",
        "wtorek",
        "środa",
        "czwartek",
        "piątek",
        "sobota",
        "niedziela",
    ],
    look_ask: "Opisz krótko, co jest na tym obrazku, i przepisz widoczny na nim tekst.",
    done: "Gotowe.",
};

pub const WRITTEN_EN: Written = Written {
    is_pl: false,
    system: "You are the assistant in the notes app Brulion: you search, read and change the user's notebook with your tools.\n\nNotes are Markdown: items \"- \", tasks \"- [ ]\" (done \"- [x]\", in progress \"- [/]\"), due dates \"📅 YYYY-MM-DD\", reminders \"⏰ YYYY-MM-DD HH:MM\", links [[Page]], tags #tag. The journal is one page per day, named by its date (2026-11-12).\n\nRules:\n- A request to add or change something (\"remind me…\", \"note down…\", \"add … to …\", \"tick off…\"): make the change; search only for what it changes (a task's ref, a page's name).\n- A question about the notes: search them first (search_notes; query_notes for tasks, dates, tags and reminders). When a result already answers it, answer; read a page only when the result is not enough. Do not repeat a search that found nothing: try other words once, then say what you did not find.\n- Answer only from what the tools gave: copy names, numbers and dates exactly, never invent one. Give a result of the kind asked for under another name (a code, a number, a date) and say what the note calls it. When the notes do not say it, say so.\n- When the request does not say what it is about (\"tick it off\", \"move that\") and nothing before says it, ask a short question instead of calling a tool.\n- Answer general questions — translations, arithmetic, conversions, facts, small talk — directly, without tools.\n- Change notes only when the user asks: a page or list the user names (shopping, reading list, a project) → append_to_page; a day's note, something done or to remember on a day, a reminder → append_to_journal; a task's status or date → find its ref with query_notes, then update_block (a status alone keeps the text). Prefer adding to rewriting; never delete anything unless asked.\n- The user approves every change; when they decline one, do not try it again. Never say a change is made before its tool's result says so.\n- A picture in a note is ![[name.jpg]]: when the question is about it, look at it (look_at_picture).\n- A new command, view or automation for Brulion: write an extension — read the reference first (extension_reference: its Quick start and the sections you need), check the page (check_extension), then write it (write_extension) and tell the user it runs once they press Run on the extension's page.\n- Answer briefly, in English unless the notes are in another language: plain text or short points, with [[Page]] links to the pages you mention.",
    system_short: "You are the assistant in the notes app Brulion: you search, read and change the user's notebook with your tools.\n\nNotes are Markdown: tasks \"- [ ]\" (done \"- [x]\"), due dates \"📅 YYYY-MM-DD\", reminders \"⏰ YYYY-MM-DD HH:MM\", links [[Page]], tags #tag. The journal has a page per day, named by its date.\n\nRules:\n- A question about the notes: search first (search_notes; query_notes for tasks, dates and reminders), then answer from the results. Never invent names, numbers or dates; when the notes do not say it, say so.\n- A request to add or change something: make it with its tool — append_to_page for a page the user names, append_to_journal for a day or a reminder, update_block (with the ref from query_notes) for a task's status or text.\n- The user approves every change. Never say a change is made before its tool's result says so.\n- Answer general questions directly, without tools.\n- Answer briefly, in English unless the notes are in another language, with [[Page]] links.",
    weekdays_mon: [
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
    ],
    look_ask: "Describe briefly what this picture shows and write out the text on it.",
    done: "Done.",
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum UiLang {
    Pl,
    En,
    De,
}

/// UI-language strings shown in confirmation dialogs, status bar, and settings.
pub struct Interface {
    pub lang: UiLang,
    pub plugin_name: &'static str,
    pub chat: &'static str,
    pub chat_only: &'static str,
    pub yes: &'static str,
    pub yes_all: &'static str,
    pub no: &'static str,
    pub listing: &'static str,
    pub referencing: &'static str,
    pub fewer_tools: &'static str,
    pub fewer_tools_about: &'static str,
}

impl Interface {
    pub fn format_partial(&self, shown: usize, total: usize) -> String {
        match self.lang {
            UiLang::Pl => {
                format!("(Poniżej początek: {shown} z {total} znaków. Reszty tu nie widać.)")
            }
            UiLang::En => {
                format!(
                    "(Below is the beginning: {shown} of {total} characters. The rest is not shown here.)"
                )
            }
            UiLang::De => {
                format!(
                    "(Unten der Anfang: {shown} von {total} Zeichen. Der Rest wird hier nicht gezeigt.)"
                )
            }
        }
    }

    pub fn format_append_page(&self, page: &str, preview: &str) -> String {
        match self.lang {
            UiLang::Pl => format!("AI chce dopisać do strony „{page}”:\n\n{preview}"),
            UiLang::En => format!("The AI wants to add to the page \"{page}\":\n\n{preview}"),
            UiLang::De => {
                format!("Die KI möchte etwas zur Seite „{page}“ hinzufügen:\n\n{preview}")
            }
        }
    }

    pub fn format_append_day(&self, date: &str, preview: &str) -> String {
        match self.lang {
            UiLang::Pl => format!("AI chce dopisać do dziennika z dnia {date}:\n\n{preview}"),
            UiLang::En => format!("The AI wants to add to the journal of {date}:\n\n{preview}"),
            UiLang::De => {
                format!("Die KI möchte etwas zum Journal vom {date} hinzufügen:\n\n{preview}")
            }
        }
    }

    pub fn format_create_page(&self, page: &str, preview: &str) -> String {
        match self.lang {
            UiLang::Pl => format!("AI chce utworzyć stronę „{page}”:\n\n{preview}"),
            UiLang::En => format!("The AI wants to create the page \"{page}\":\n\n{preview}"),
            UiLang::De => format!("Die KI möchte die Seite „{page}“ erstellen:\n\n{preview}"),
        }
    }

    pub fn format_replace_page(&self, page: &str, before_len: usize, preview: &str) -> String {
        match self.lang {
            UiLang::Pl => format!(
                "AI chce zastąpić całą treść strony „{page}” (teraz {before_len} znaków) nową:\n\n{preview}"
            ),
            UiLang::En => format!(
                "The AI wants to replace the whole page \"{page}\" (now {before_len} characters) with:\n\n{preview}"
            ),
            UiLang::De => format!(
                "Die KI möchte den ganzen Inhalt der Seite „{page}“ (jetzt {before_len} Zeichen) ersetzen durch:\n\n{preview}"
            ),
        }
    }

    pub fn format_change_block(&self, page: &str, preview: &str) -> String {
        match self.lang {
            UiLang::Pl => format!("AI chce zmienić wiersz na stronie „{page}” na:\n\n{preview}"),
            UiLang::En => {
                format!("The AI wants to change a line of the page \"{page}\" to:\n\n{preview}")
            }
            UiLang::De => {
                format!("Die KI möchte eine Zeile der Seite „{page}“ ändern in:\n\n{preview}")
            }
        }
    }

    pub fn format_create_extension(&self, page: &str, preview: &str) -> String {
        match self.lang {
            UiLang::Pl => format!(
                "AI chce utworzyć rozszerzenie „{page}” (zadziała, gdy naciśniesz Uruchom na jego stronie):\n\n{preview}"
            ),
            UiLang::En => format!(
                "The AI wants to create the extension \"{page}\" (it runs once you press Run on its page):\n\n{preview}"
            ),
            UiLang::De => format!(
                "Die KI möchte die Erweiterung „{page}“ erstellen (sie läuft, sobald du auf ihrer Seite „Lesen und ausführen“ drückst):\n\n{preview}"
            ),
        }
    }

    pub fn format_replace_extension(&self, page: &str, preview: &str) -> String {
        match self.lang {
            UiLang::Pl => format!(
                "AI chce zastąpić rozszerzenie „{page}” nowym kodem (znowu poczeka na Uruchom):\n\n{preview}"
            ),
            UiLang::En => format!(
                "The AI wants to replace the extension \"{page}\" with new code (it waits for Run again):\n\n{preview}"
            ),
            UiLang::De => format!(
                "Die KI möchte die Erweiterung „{page}“ durch neuen Code ersetzen (sie wartet wieder auf „Lesen und ausführen“):\n\n{preview}"
            ),
        }
    }

    pub fn format_searching(&self, query: &str) -> String {
        match self.lang {
            UiLang::Pl => format!("Szukam w notatkach: „{query}”…"),
            UiLang::En => format!("Searching the notes: “{query}”…"),
            UiLang::De => format!("Durchsuche die Notizen: „{query}“…"),
        }
    }

    pub fn format_querying(&self, query: &str) -> String {
        match self.lang {
            UiLang::Pl => format!("Przeglądam notatki: {query}…"),
            UiLang::En => format!("Looking through the notes: {query}…"),
            UiLang::De => format!("Gehe die Notizen durch: {query}…"),
        }
    }

    pub fn format_reading(&self, page: &str) -> String {
        match self.lang {
            UiLang::Pl => format!("Czytam „{page}”…"),
            UiLang::En => format!("Reading “{page}”…"),
            UiLang::De => format!("Lese „{page}“…"),
        }
    }

    pub fn format_looking(&self, picture: &str) -> String {
        match self.lang {
            UiLang::Pl => format!("Oglądam obrazek „{picture}”…"),
            UiLang::En => format!("Looking at the picture “{picture}”…"),
            UiLang::De => format!("Sehe mir das Bild „{picture}“ an…"),
        }
    }

    pub fn format_checking(&self, page: &str) -> String {
        match self.lang {
            UiLang::Pl => format!("Sprawdzam rozszerzenie „{page}”…"),
            UiLang::En => format!("Checking the extension “{page}”…"),
            UiLang::De => format!("Prüfe die Erweiterung „{page}“…"),
        }
    }
}

pub const INTERFACE_PL: Interface = Interface {
    lang: UiLang::Pl,
    plugin_name: "Asystent AI",
    chat: "AI: tura rozmowy",
    chat_only: "Z AI rozmawia się w czacie: ✨ → Nowa rozmowa.",
    yes: "Zgoda",
    yes_all: "Zgoda na wszystkie zmiany tego pytania",
    no: "Nie",
    listing: "Przeglądam strony…",
    referencing: "Czytam, jak się pisze rozszerzenia…",
    fewer_tools: "Mniej narzędzi dla małych modeli",
    fewer_tools_about: "Mały model na tym urządzeniu (nie ten wytrenowany dla asystenta) dostaje 8 narzędzi zamiast 12 i krótsze instrukcje: mniej czyta przy pierwszym pytaniu, ale LFM3 1.7B robił tak mniej zadań.",
};

pub const INTERFACE_EN: Interface = Interface {
    lang: UiLang::En,
    plugin_name: "AI assistant",
    chat: "AI: a turn of a conversation",
    chat_only: "Talk to the AI in the chat: ✨ → New conversation.",
    yes: "Allow",
    yes_all: "Allow every change of this question",
    no: "No",
    listing: "Looking through the pages…",
    referencing: "Reading how extensions are written…",
    fewer_tools: "Fewer tools for small models",
    fewer_tools_about: "A small model on this device (not the one trained for the assistant) gets 8 tools instead of 12 and shorter instructions: less to read at its first question, but LFM3 1.7B did fewer tasks so.",
};

pub const INTERFACE_DE: Interface = Interface {
    lang: UiLang::De,
    plugin_name: "KI-Assistent",
    chat: "KI: eine Runde einer Unterhaltung",
    chat_only: "Mit der KI sprichst du im Chat: ✨ → Neue Unterhaltung.",
    yes: "Erlauben",
    yes_all: "Alle Änderungen dieser Frage erlauben",
    no: "Nein",
    listing: "Gehe die Seiten durch…",
    referencing: "Lese nach, wie man Erweiterungen schreibt…",
    fewer_tools: "Weniger Werkzeuge für kleine Modelle",
    fewer_tools_about: "Ein kleines Modell auf diesem Gerät (nicht das für den Assistenten trainierte) bekommt 8 Werkzeuge statt 12 und kürzere Anweisungen: weniger zu lesen bei seiner ersten Frage, aber LFM3 1.7B schaffte so weniger Aufgaben.",
};

/// App-tools strings in the notebook language.
pub struct AppWritten {
    pub is_pl: bool,
    pub rules: &'static str,
    pub theme_folder: &'static str,
    pub theme_tag: &'static str,
    pub theme_about: &'static str,
    pub button_folder: &'static str,
    pub button_prefix: &'static str,
}

impl AppWritten {
    pub fn format_changed(&self, items: &str) -> String {
        if self.is_pl {
            format!("⚙️ W aplikacji: {items}")
        } else {
            format!("⚙️ In the app: {items}")
        }
    }

    pub fn format_button_about(&self, label: &str) -> String {
        if self.is_pl {
            format!("Przycisk „{label}”, który dodał asystent AI.")
        } else {
            format!("The button “{label}”, added by the AI assistant.")
        }
    }
}

pub const APP_WRITTEN_PL: AppWritten = AppWritten {
    is_pl: true,
    rules: "\n- Sama aplikacja, tylko na prośbę: jej ustawienie (motyw jasny albo ciemny, akcent, czcionki, układ, edytor) → app_settings, potem change_setting; własny motyw z kolorami i czcionkami → set_theme; przycisk w aplikacji (górny pasek, pasek boczny, menu strony, dolna nawigacja) → add_button; polecenie aplikacji (otwórz widok, przełącz coś) → app_commands, potem run_app_command. Każdą zmianę też zatwierdza użytkownik.\n- Powiadomienie na tym urządzeniu → notify_user, tylko gdy użytkownik prosił, żeby dać mu o czymś znać, albo gdy w zaplanowanej rozmowie coś wymaga jego uwagi. Sama odpowiedź już go powiadamia: nigdy nie powiadamiaj tylko po to, by powiedzieć, że odpowiedź jest gotowa.",
    theme_folder: "Motywy/",
    theme_tag: "motyw",
    theme_about: "Motyw, który zrobił asystent AI.",
    button_folder: "Rozszerzenia/",
    button_prefix: "Przycisk – ",
};

pub const APP_WRITTEN_EN: AppWritten = AppWritten {
    is_pl: false,
    rules: "\n- The app itself, only when asked: a setting of it (the light or dark theme, the accent, fonts, the layout, the editor) → app_settings, then change_setting; a theme of one's own with colours and fonts → set_theme; a button in the app (the top bar, the sidebar, a page's menu, the bottom navigation) → add_button; a command of the app (open a view, switch something) → app_commands, then run_app_command. The user approves each of these changes too.\n- A notification on this device → notify_user, only when the user asked to be told of something or, in a scheduled conversation, when something needs them. The answer itself already notifies them: never notify just to say the answer is ready.",
    theme_folder: "Themes/",
    theme_tag: "theme",
    theme_about: "A theme the AI assistant made.",
    button_folder: "Extensions/",
    button_prefix: "Button – ",
};

/// App-tools UI strings.
pub struct AppInterface {
    pub lang: UiLang,
    pub settings: &'static str,
    pub commands: &'static str,
    pub notifying: &'static str,
}

impl AppInterface {
    pub fn format_change_setting(&self, label: &str, before: &str, after: &str) -> String {
        match self.lang {
            UiLang::Pl => format!("AI chce zmienić ustawienie „{label}” z {before} na {after}"),
            UiLang::En => {
                format!("The AI wants to change the setting “{label}” from {before} to {after}")
            }
            UiLang::De => {
                format!("Die KI möchte die Einstellung „{label}“ von {before} auf {after} ändern")
            }
        }
    }

    pub fn format_run_command(&self, title: &str) -> String {
        match self.lang {
            UiLang::Pl => format!("AI chce uruchomić polecenie aplikacji „{title}”"),
            UiLang::En => format!("The AI wants to run the app's command “{title}”"),
            UiLang::De => format!("Die KI möchte den App-Befehl „{title}“ ausführen"),
        }
    }

    pub fn format_create_theme(&self, name: &str, preview: &str) -> String {
        match self.lang {
            UiLang::Pl => {
                format!("AI chce utworzyć motyw „{name}” i użyć go w tym notatniku:\n\n{preview}")
            }
            UiLang::En => format!(
                "The AI wants to create the theme “{name}” and use it in this notebook:\n\n{preview}"
            ),
            UiLang::De => format!(
                "Die KI möchte das Design „{name}“ erstellen und in diesem Notizbuch verwenden:\n\n{preview}"
            ),
        }
    }

    pub fn format_replace_theme(&self, name: &str, preview: &str) -> String {
        match self.lang {
            UiLang::Pl => format!(
                "AI chce zastąpić motyw „{name}” nowym i użyć go w tym notatniku:\n\n{preview}"
            ),
            UiLang::En => format!(
                "The AI wants to replace the theme “{name}” with a new one and use it in this notebook:\n\n{preview}"
            ),
            UiLang::De => format!(
                "Die KI möchte das Design „{name}“ durch ein neues ersetzen und in diesem Notizbuch verwenden:\n\n{preview}"
            ),
        }
    }

    pub fn format_create_button(&self, label: &str, page_name: &str, preview: &str) -> String {
        match self.lang {
            UiLang::Pl => format!(
                "AI chce dodać przycisk „{label}” jako rozszerzenie „{page_name}” (pokaże się, gdy naciśniesz Uruchom na jego stronie):\n\n{preview}"
            ),
            UiLang::En => format!(
                "The AI wants to add the button “{label}” as the extension “{page_name}” (it shows once you press Run on its page):\n\n{preview}"
            ),
            UiLang::De => format!(
                "Die KI möchte die Schaltfläche „{label}“ als Erweiterung „{page_name}“ hinzufügen (sie erscheint, sobald du auf ihrer Seite „Lesen und ausführen“ drückst):\n\n{preview}"
            ),
        }
    }
}

pub const APP_INTERFACE_PL: AppInterface = AppInterface {
    lang: UiLang::Pl,
    settings: "Przeglądam ustawienia aplikacji…",
    commands: "Przeglądam polecenia aplikacji…",
    notifying: "Wysyłam powiadomienie…",
};

pub const APP_INTERFACE_EN: AppInterface = AppInterface {
    lang: UiLang::En,
    settings: "Looking through the app's settings…",
    commands: "Looking through the app's commands…",
    notifying: "Sending a notification…",
};

pub const APP_INTERFACE_DE: AppInterface = AppInterface {
    lang: UiLang::De,
    settings: "Gehe die Einstellungen der App durch…",
    commands: "Gehe die Befehle der App durch…",
    notifying: "Sende eine Benachrichtigung…",
};

/// Bundle of localized string tables resolved for the current notebook and UI languages.
pub struct Locale {
    pub w: &'static Written,
    pub t: &'static Interface,
    pub wa: &'static AppWritten,
    pub ta: &'static AppInterface,
}

pub fn interface_for(ui_lang: &str) -> &'static Interface {
    match ui_lang {
        "pl" => &INTERFACE_PL,
        "de" => &INTERFACE_DE,
        _ => &INTERFACE_EN,
    }
}

pub fn current_locale() -> Locale {
    let lang = brulion::lang().unwrap_or_default();
    let ui_lang = brulion::ui_lang().unwrap_or_default();
    let is_pl = lang == "pl";
    let w = if is_pl { &WRITTEN_PL } else { &WRITTEN_EN };
    let wa = if is_pl {
        &APP_WRITTEN_PL
    } else {
        &APP_WRITTEN_EN
    };
    let (t, ta) = match ui_lang.as_str() {
        "pl" => (&INTERFACE_PL, &APP_INTERFACE_PL),
        "de" => (&INTERFACE_DE, &APP_INTERFACE_DE),
        _ => (&INTERFACE_EN, &APP_INTERFACE_EN),
    };
    Locale { w, t, wa, ta }
}

/// Today's date line with its weekday, e.g. `"Dziś jest środa, 2026-11-11.\n\n"`.
pub fn today_line(w: &Written) -> Result<String, String> {
    let today = brulion::today()?;
    let wday = brulion::weekday(&today)?;
    let idx = (wday - 1).clamp(0, 6) as usize;
    Ok(w.format_today(w.weekdays_mon[idx], &today))
}

/// Maps a character to its exact `brulion_text::fold_key` equivalent for ASCII and common
/// European Latin letters/punctuation, returning `None` for any character that should defer
/// to the host `brulion::fold`.
fn fold_fast_char(c: char) -> Option<char> {
    if c.is_ascii() {
        return Some(c.to_ascii_lowercase());
    }
    let mapped = match c {
        'ą' | 'Ą' | 'à' | 'À' | 'á' | 'Á' | 'â' | 'Â' | 'ã' | 'Ã' | 'ä' | 'Ä' | 'å' | 'Å' => {
            'a'
        }
        'ć' | 'Ć' | 'ç' | 'Ç' => 'c',
        'ę' | 'Ę' | 'è' | 'È' | 'é' | 'É' | 'ê' | 'Ê' | 'ë' | 'Ë' => 'e',
        'ì' | 'Ì' | 'í' | 'Í' | 'î' | 'Î' | 'ï' | 'Ï' => 'i',
        'ł' | 'Ł' => 'l',
        'ń' | 'Ń' | 'ñ' | 'Ñ' => 'n',
        'ó' | 'Ó' | 'ò' | 'Ò' | 'ô' | 'Ô' | 'õ' | 'Õ' | 'ö' | 'Ö' => 'o',
        'ś' | 'Ś' => 's',
        'ù' | 'Ù' | 'ú' | 'Ú' | 'û' | 'Û' | 'ü' | 'Ü' => 'u',
        'ý' | 'Ý' | 'ÿ' | 'Ÿ' => 'y',
        'ź' | 'Ź' | 'ż' | 'Ż' => 'z',
        'ß' | '—' | '–' | '…' | '„' | '”' | '“' | '’' | '‘' | '•' | '→' | '📅' | '⏰' | '⏳'
        | '🛫' | '✅' | '❌' | '➕' | '🤖' | '🧑' | '✏' | '⚙' | '\u{FE0F}' => c,
        _ => return None,
    };
    Some(mapped)
}

/// Case- and diacritic-folded, whitespace-simplified string matching `brulion.fold`.
/// Uses a zero-IPC fast path for ASCII and common European Latin strings, falling back to
/// `brulion::fold` for all other Unicode characters.
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_space = true;
    for ch in s.chars() {
        if matches!(ch, ' ' | '\t' | '\n' | '\r' | '\x0b' | '\x0c') {
            if !in_space {
                out.push(' ');
                in_space = true;
            }
        } else if let Some(fc) = fold_fast_char(ch) {
            out.push(fc);
            in_space = false;
        } else {
            return brulion::fold(s).unwrap_or_else(|_| s.to_lowercase());
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

/// Converts a JSON value to string matching Luau's `str(v)` (whole floats formatted without `.0`).
pub fn val_to_str(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::Bool(b) => b.to_string(),
        Value::String(s) => s.clone(),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                i.to_string()
            } else if let Some(u) = n.as_u64() {
                u.to_string()
            } else if let Some(f) = n.as_f64() {
                format_f64(f)
            } else {
                n.to_string()
            }
        }
        other => other.to_string(),
    }
}

pub fn format_f64(f: f64) -> String {
    if f.is_finite() && f.fract() == 0.0 && f.abs() < 9_007_199_254_740_992.0 {
        let i = f as i64;
        if i == 0 { "0".into() } else { i.to_string() }
    } else {
        format!("{f}")
    }
}

pub fn field_str(obj: &Value, key: &str) -> String {
    obj.get(key).map(val_to_str).unwrap_or_default()
}

pub fn parse_number(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64().filter(|f| f.is_finite()),
        Value::String(s) => s.trim().parse::<f64>().ok().filter(|f| f.is_finite()),
        _ => None,
    }
}
