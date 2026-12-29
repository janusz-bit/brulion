//! The built-in catalog: Polish and German translations of `tr!` texts, compiled into the binary.
//!
//! A text that should be translated in the app gets its row here: the exact context, text and
//! disambiguation of its `tr!` (a row that differs by one byte is never found) and its Polish
//! and German translations, with the same `%1` … `%99` and `%n` markers as the English text.
//! [`catalog_translator`] makes a [`Translator`] of one language's rows for
//! [`crate::set_translator`], which `brulion-app-shell` calls with the interface's language.
//!
//! `tests/catalog.rs` checks every row: both translations present, different from the English
//! text, the same markers, no row twice, and every row's text found in a `tr!` of the sources it
//! covers (and every `tr!` of those sources found in the catalog). A covered source outside the
//! `rust/` workspace has the same check among its own tests ([`crate::source_keys`]).

use std::sync::Arc;

use crate::Translator;

/// One text of the catalog: the key of its `tr!` and its translations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CatalogEntry {
    /// The `tr!`'s context, as written in the source.
    pub context: &'static str,
    /// The English text, as written in the source.
    pub text: &'static str,
    /// The `tr!`'s disambiguation; "" for none.
    pub disambiguation: &'static str,
    /// The Polish translation.
    pub pl: &'static str,
    /// The German translation.
    pub de: &'static str,
}

/// A language the catalog translates into.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CatalogLanguage {
    Polish,
    German,
}

impl CatalogLanguage {
    /// Every language of the catalog.
    pub const ALL: [CatalogLanguage; 2] = [CatalogLanguage::Polish, CatalogLanguage::German];

    /// The language of a tag such as `pl`, `pl-PL`, `de_DE.UTF-8` or `DE` (its primary subtag,
    /// case ignored); `None` for English and every language without a catalog.
    pub fn from_tag(tag: &str) -> Option<CatalogLanguage> {
        let primary = tag
            .split(['-', '_', '.', '@'])
            .next()
            .unwrap_or_default()
            .trim();
        if primary.eq_ignore_ascii_case("pl") {
            Some(CatalogLanguage::Polish)
        } else if primary.eq_ignore_ascii_case("de") {
            Some(CatalogLanguage::German)
        } else {
            None
        }
    }

    /// The language's primary subtag: `pl` or `de`.
    pub fn code(self) -> &'static str {
        match self {
            CatalogLanguage::Polish => "pl",
            CatalogLanguage::German => "de",
        }
    }

    /// `entry`'s translation into this language.
    pub fn of(self, entry: &CatalogEntry) -> &'static str {
        match self {
            CatalogLanguage::Polish => entry.pl,
            CatalogLanguage::German => entry.de,
        }
    }
}

/// The translation of (context, text, disambiguation) into `language`, if the catalog has it.
pub fn catalog_text(
    language: CatalogLanguage,
    context: &str,
    text: &str,
    disambiguation: &str,
) -> Option<&'static str> {
    CATALOG
        .iter()
        .find(|e| e.context == context && e.text == text && e.disambiguation == disambiguation)
        .map(|e| language.of(e))
}

/// A translator answering from the catalog in the language of `tag` (see
/// [`CatalogLanguage::from_tag`]); `None` for English and every language without a catalog, which
/// [`crate::set_translator`] takes as "keep the English texts".
pub fn catalog_translator(tag: &str) -> Option<Arc<Translator>> {
    let language = CatalogLanguage::from_tag(tag)?;
    Some(Arc::new(
        move |context: &str, text: &str, disambiguation: &str| {
            catalog_text(language, context, text, disambiguation).map(str::to_owned)
        },
    ))
}

/// Every row of the catalog.
pub static CATALOG: &[CatalogEntry] = &[
    // brulion-cloudimport/src/todoist.rs — Todoist's token import.
    CatalogEntry {
        context: "CloudMessages",
        text: "Enter the Todoist API token first.",
        disambiguation: "",
        pl: "Najpierw wpisz token API Todoist.",
        de: "Gib zuerst das API-Token von Todoist ein.",
    },
    CatalogEntry {
        context: "CloudMessages",
        text: "%1 sent an answer Brulion does not understand.",
        disambiguation: "",
        pl: "Brulion nie rozumie odpowiedzi, którą przysłał serwis %1.",
        de: "%1 hat eine Antwort gesendet, die Brulion nicht versteht.",
    },
    CatalogEntry {
        context: "CloudMessages",
        text: "Todoist's archived projects could not be downloaded: their completed tasks were left out.",
        disambiguation: "",
        pl: "Nie udało się pobrać zarchiwizowanych projektów z Todoist: ich ukończone zadania zostały pominięte.",
        de: "Die archivierten Projekte aus Todoist ließen sich nicht herunterladen: Deren erledigte Aufgaben wurden ausgelassen.",
    },
    CatalogEntry {
        context: "CloudMessages",
        text: "Todoist's completed tasks",
        disambiguation: "",
        pl: "Ukończone zadania z Todoist",
        de: "Erledigte Aufgaben aus Todoist",
    },
    CatalogEntry {
        context: "CloudMessages",
        text: "Todoist's completed tasks could not be downloaded: only the active tasks were imported.",
        disambiguation: "",
        pl: "Nie udało się pobrać ukończonych zadań z Todoist: zaimportowano tylko aktywne zadania.",
        de: "Die erledigten Aufgaben aus Todoist ließen sich nicht herunterladen: Nur die aktiven Aufgaben wurden importiert.",
    },
    CatalogEntry {
        context: "CloudMessages",
        text: "Todoist's older completed tasks could not be downloaded: only the newer ones were imported.",
        disambiguation: "",
        pl: "Nie udało się pobrać starszych ukończonych zadań z Todoist: zaimportowano tylko nowsze.",
        de: "Die älteren erledigten Aufgaben aus Todoist ließen sich nicht herunterladen: Nur die neueren wurden importiert.",
    },
    CatalogEntry {
        context: "CloudMessages",
        text: "Todoist's older completed tasks were left out: together they are too large to import at once.",
        disambiguation: "",
        pl: "Pominięto starsze ukończone zadania z Todoist: razem są zbyt duże, by zaimportować je naraz.",
        de: "Die älteren erledigten Aufgaben aus Todoist wurden ausgelassen: Zusammen sind sie zu groß, um sie auf einmal zu importieren.",
    },
    CatalogEntry {
        context: "CloudMessages",
        text: "Todoist's comments of completed tasks",
        disambiguation: "",
        pl: "Komentarze do ukończonych zadań z Todoist",
        de: "Kommentare zu erledigten Aufgaben aus Todoist",
    },
    CatalogEntry {
        context: "CloudMessages",
        text: "Some of Todoist's comments of completed tasks could not be downloaded: the ones downloaded before were kept.",
        disambiguation: "",
        pl: "Nie udało się pobrać części komentarzy do ukończonych zadań z Todoist: wcześniej pobrane zostały zachowane.",
        de: "Einige Kommentare zu erledigten Aufgaben aus Todoist ließen sich nicht herunterladen: Die zuvor heruntergeladenen wurden behalten.",
    },
    CatalogEntry {
        context: "CloudMessages",
        text: "Some of Todoist's comments of completed tasks were left out: together they are too large to import at once.",
        disambiguation: "",
        pl: "Pominięto część komentarzy do ukończonych zadań z Todoist: razem są zbyt duże, by zaimportować je naraz.",
        de: "Einige Kommentare zu erledigten Aufgaben aus Todoist wurden ausgelassen: Zusammen sind sie zu groß, um sie auf einmal zu importieren.",
    },
    CatalogEntry {
        context: "CloudMessages",
        text: "Files stored outside Todoist were linked, not downloaded.",
        disambiguation: "",
        pl: "Pliki przechowywane poza Todoist wstawiono jako linki, bez pobierania.",
        de: "Dateien außerhalb von Todoist wurden verlinkt, nicht heruntergeladen.",
    },
    CatalogEntry {
        context: "CloudMessages",
        text: "Some files of comments could not be downloaded.",
        disambiguation: "",
        pl: "Nie udało się pobrać niektórych plików z komentarzy.",
        de: "Einige Dateien aus Kommentaren ließen sich nicht herunterladen.",
    },
    // src-tauri/src/acp_remote_stream.rs — an agent of a paired computer (%1) that cannot be reached.
    CatalogEntry {
        context: "brulion::acp_remote_stream",
        text: "Could not reach “%1”. The message was not sent.",
        disambiguation: "",
        pl: "Nie udało się połączyć z „%1”. Wiadomość nie została wysłana.",
        de: "„%1“ konnte nicht erreicht werden. Die Nachricht wurde nicht gesendet.",
    },
    CatalogEntry {
        context: "brulion::acp_remote_stream",
        text: "The agent on “%1” does not answer. The message was not sent.",
        disambiguation: "",
        pl: "Agent na „%1” nie odpowiada. Wiadomość nie została wysłana.",
        de: "Der Agent auf „%1“ antwortet nicht. Die Nachricht wurde nicht gesendet.",
    },
    CatalogEntry {
        context: "brulion::acp_remote_stream",
        text: "The connection to “%1” was lost. It may have the message already.",
        disambiguation: "",
        pl: "Utracono połączenie z „%1”. Wiadomość mogła już tam dotrzeć.",
        de: "Die Verbindung zu „%1“ wurde unterbrochen. Die Nachricht ist vielleicht schon dort.",
    },
    CatalogEntry {
        context: "brulion::acp_remote_stream",
        text: "“%1” has the message, but the answer did not come back.",
        disambiguation: "",
        pl: "Wiadomość dotarła do „%1”, ale odpowiedź nie wróciła.",
        de: "„%1“ hat die Nachricht, aber die Antwort kam nicht zurück.",
    },
    CatalogEntry {
        context: "brulion::acp_remote_stream",
        text: "Stopped. The message was not sent.",
        disambiguation: "",
        pl: "Zatrzymano. Wiadomość nie została wysłana.",
        de: "Gestoppt. Die Nachricht wurde nicht gesendet.",
    },
    CatalogEntry {
        context: "brulion::acp_remote_stream",
        text: "“%1” no longer accepts this device. Pair it again.",
        disambiguation: "",
        pl: "„%1” nie przyjmuje już tego urządzenia. Sparuj je ponownie.",
        de: "„%1“ akzeptiert dieses Gerät nicht mehr. Kopple es erneut.",
    },
    CatalogEntry {
        context: "brulion::acp_remote_stream",
        text: "Brulion on “%1” is too old or too new for this one. Update both.",
        disambiguation: "",
        pl: "Brulion na „%1” jest za stary albo za nowy dla tego. Zaktualizuj oba.",
        de: "Brulion auf „%1“ ist zu alt oder zu neu für dieses. Aktualisiere beide.",
    },
    CatalogEntry {
        context: "brulion::acp_remote_stream",
        text: "The connection to “%1” was lost.",
        disambiguation: "",
        pl: "Utracono połączenie z „%1”.",
        de: "Die Verbindung zu „%1“ wurde unterbrochen.",
    },
    CatalogEntry {
        context: "brulion::acp_remote_stream",
        text: "“%1” does not share the agent “%2”.",
        disambiguation: "",
        pl: "„%1” nie udostępnia agenta „%2”.",
        de: "„%1“ gibt den Agenten „%2“ nicht frei.",
    },
    CatalogEntry {
        context: "brulion::acp_remote_stream",
        text: "Too many agents work on “%1” now. Try again when one is done.",
        disambiguation: "",
        pl: "Na „%1” pracuje teraz zbyt wielu agentów. Spróbuj ponownie, gdy któryś skończy.",
        de: "Auf „%1“ arbeiten gerade zu viele Agenten. Versuche es erneut, wenn einer fertig ist.",
    },
    CatalogEntry {
        context: "brulion::acp_remote_stream",
        text: "“%1” does not let this device use its agents.",
        disambiguation: "",
        pl: "„%1” nie pozwala temu urządzeniu korzystać ze swoich agentów.",
        de: "„%1“ erlaubt diesem Gerät nicht, seine Agenten zu verwenden.",
    },
    CatalogEntry {
        context: "brulion::acp_remote_stream",
        text: "“%1” refused the message: %2",
        disambiguation: "",
        pl: "„%1” odrzucił wiadomość: %2",
        de: "„%1“ hat die Nachricht abgelehnt: %2",
    },
    CatalogEntry {
        context: "brulion::acp_remote_stream",
        text: "“%1” refused the message.",
        disambiguation: "",
        pl: "„%1” odrzucił wiadomość.",
        de: "„%1“ hat die Nachricht abgelehnt.",
    },
    CatalogEntry {
        context: "brulion::acp_remote_stream",
        text: "Another thread started the agent on “%1” again.",
        disambiguation: "",
        pl: "Inny wątek uruchomił agenta na „%1” od nowa.",
        de: "Ein anderer Thread hat den Agenten auf „%1“ neu gestartet.",
    },
    CatalogEntry {
        context: "brulion::acp_remote_stream",
        text: "The agent on “%1” ended: %2",
        disambiguation: "",
        pl: "Agent na „%1” zakończył działanie: %2",
        de: "Der Agent auf „%1“ wurde beendet: %2",
    },
    CatalogEntry {
        context: "brulion::acp_remote_stream",
        text: "The agent on “%1” ended.",
        disambiguation: "",
        pl: "Agent na „%1” zakończył działanie.",
        de: "Der Agent auf „%1“ wurde beendet.",
    },
    // src-tauri/src/send_failure.rs — a message or a new thread another device (%1) did not take.
    CatalogEntry {
        context: "brulion::send_failure",
        text: "“%1” does not let this device send messages.",
        disambiguation: "",
        pl: "„%1” nie pozwala temu urządzeniu wysyłać wiadomości.",
        de: "„%1“ erlaubt diesem Gerät nicht, Nachrichten zu senden.",
    },
    CatalogEntry {
        context: "brulion::send_failure",
        text: "“%1” does not let this device start threads.",
        disambiguation: "",
        pl: "„%1” nie pozwala temu urządzeniu zaczynać wątków.",
        de: "„%1“ erlaubt diesem Gerät nicht, Threads zu starten.",
    },
    CatalogEntry {
        context: "brulion::send_failure",
        text: "Brulion on “%1” does not answer. Check that it is running.",
        disambiguation: "",
        pl: "Brulion na „%1” nie odpowiada. Sprawdź, czy jest uruchomiony.",
        de: "Brulion auf „%1“ antwortet nicht. Prüfe, ob es läuft.",
    },
    CatalogEntry {
        context: "brulion::send_failure",
        text: "“%1” does not answer. It may be asleep.",
        disambiguation: "",
        pl: "„%1” nie odpowiada. To urządzenie może być uśpione.",
        de: "„%1“ antwortet nicht. Vielleicht schläft das Gerät.",
    },
    CatalogEntry {
        context: "brulion::send_failure",
        text: "The agent on “%1” is still working in this thread. Queue the message, or wait until it is done.",
        disambiguation: "",
        pl: "Agent na „%1” jeszcze pracuje w tym wątku. Dodaj wiadomość do kolejki albo poczekaj, aż skończy.",
        de: "Der Agent auf „%1“ arbeitet noch in diesem Thread. Reihe die Nachricht ein oder warte, bis er fertig ist.",
    },
    CatalogEntry {
        context: "brulion::send_failure",
        text: "This thread is no longer on “%1”.",
        disambiguation: "",
        pl: "Tego wątku nie ma już na „%1”.",
        de: "Dieser Thread ist nicht mehr auf „%1“.",
    },
    CatalogEntry {
        context: "brulion::send_failure",
        text: "This project is no longer on “%1”.",
        disambiguation: "",
        pl: "Tego projektu nie ma już na „%1”.",
        de: "Dieses Projekt ist nicht mehr auf „%1“.",
    },
    CatalogEntry {
        context: "brulion::send_failure",
        text: "Could not create the worktree on “%1”: %2",
        disambiguation: "",
        pl: "Nie udało się utworzyć worktree na „%1”: %2",
        de: "Der Worktree auf „%1“ konnte nicht angelegt werden: %2",
    },
    CatalogEntry {
        context: "brulion::send_failure",
        text: "This computer does not share its agents now.",
        disambiguation: "",
        pl: "Ten komputer nie udostępnia teraz swoich agentów.",
        de: "Dieser Computer gibt seine Agenten gerade nicht frei.",
    },
    CatalogEntry {
        context: "brulion::send_failure",
        text: "That computer is no longer paired with this device. Pair it again.",
        disambiguation: "",
        pl: "Tamten komputer nie jest już sparowany z tym urządzeniem. Sparuj je ponownie.",
        de: "Dieser Computer ist nicht mehr mit diesem Gerät gekoppelt. Kopple ihn erneut.",
    },
    // src-tauri/src/cloud_import.rs — the desktop and Android app's cloud import commands
    // (Microsoft To Do, OneNote, Todoist, Airtable).
    CatalogEntry {
        context: "brulion::cloud_import",
        text: "Microsoft sign-in session not found or expired",
        disambiguation: "",
        pl: "Nie znaleziono sesji logowania do Microsoft albo już wygasła",
        de: "Die Microsoft-Anmeldesitzung wurde nicht gefunden oder ist abgelaufen",
    },
    CatalogEntry {
        context: "brulion::cloud_import",
        text: "Microsoft sign-in has not completed yet",
        disambiguation: "",
        pl: "Logowanie do Microsoft jeszcze się nie zakończyło",
        de: "Die Microsoft-Anmeldung ist noch nicht abgeschlossen",
    },
    CatalogEntry {
        context: "brulion::cloud_import",
        text: "No vault is currently open",
        disambiguation: "",
        pl: "Żaden notatnik nie jest teraz otwarty",
        de: "Zurzeit ist kein Notizbuch geöffnet",
    },
    CatalogEntry {
        context: "brulion::cloud_import",
        text: "Microsoft Account",
        disambiguation: "",
        pl: "Konto Microsoft",
        de: "Microsoft-Konto",
    },
    CatalogEntry {
        context: "brulion::cloud_import",
        text: "Microsoft sign-in ended unexpectedly",
        disambiguation: "",
        pl: "Logowanie do Microsoft nieoczekiwanie się zakończyło",
        de: "Die Microsoft-Anmeldung wurde unerwartet beendet",
    },
    CatalogEntry {
        context: "brulion::cloud_import",
        text: "Failed to start Microsoft auth thread: %1",
        disambiguation: "",
        pl: "Nie udało się rozpocząć logowania do Microsoft: %1",
        de: "Die Microsoft-Anmeldung ließ sich nicht starten: %1",
    },
    CatalogEntry {
        context: "brulion::cloud_import",
        text: "Timed out waiting for Microsoft device code",
        disambiguation: "",
        pl: "Upłynął czas oczekiwania na kod urządzenia od Microsoft",
        de: "Zeitüberschreitung beim Warten auf den Gerätecode von Microsoft",
    },
    CatalogEntry {
        context: "brulion::cloud_import",
        text: "Microsoft auth task failed: %1",
        disambiguation: "",
        pl: "Logowanie do Microsoft nie powiodło się: %1",
        de: "Die Microsoft-Anmeldung ist fehlgeschlagen: %1",
    },
    CatalogEntry {
        context: "brulion::cloud_import",
        text: "Sign-in session not found",
        disambiguation: "",
        pl: "Nie znaleziono sesji logowania",
        de: "Die Anmeldesitzung wurde nicht gefunden",
    },
    CatalogEntry {
        context: "brulion::cloud_import",
        text: "Microsoft To Do download returned no data",
        disambiguation: "",
        pl: "Pobieranie z Microsoft To Do nie zwróciło żadnych danych",
        de: "Der Download aus Microsoft To Do hat keine Daten geliefert",
    },
    CatalogEntry {
        context: "brulion::cloud_import",
        text: "Microsoft To Do import task failed: %1",
        disambiguation: "",
        pl: "Import z Microsoft To Do nie powiódł się: %1",
        de: "Der Import aus Microsoft To Do ist fehlgeschlagen: %1",
    },
    CatalogEntry {
        context: "brulion::cloud_import",
        text: "OneNote notebook listing ended without a response",
        disambiguation: "",
        pl: "Pobieranie listy notesów OneNote zakończyło się bez odpowiedzi",
        de: "Das Abrufen der OneNote-Notizbücher endete ohne Antwort",
    },
    CatalogEntry {
        context: "brulion::cloud_import",
        text: "OneNote list task failed: %1",
        disambiguation: "",
        pl: "Nie udało się pobrać listy notesów OneNote: %1",
        de: "Die OneNote-Notizbücher ließen sich nicht abrufen: %1",
    },
    CatalogEntry {
        context: "brulion::cloud_import",
        text: "OneNote download ended without a response",
        disambiguation: "",
        pl: "Pobieranie z OneNote zakończyło się bez odpowiedzi",
        de: "Der Download aus OneNote endete ohne Antwort",
    },
    CatalogEntry {
        context: "brulion::cloud_import",
        text: "OneNote import task failed: %1",
        disambiguation: "",
        pl: "Import z OneNote nie powiódł się: %1",
        de: "Der Import aus OneNote ist fehlgeschlagen: %1",
    },
    CatalogEntry {
        context: "brulion::cloud_import",
        text: "Enter the Todoist API token first.",
        disambiguation: "",
        pl: "Najpierw wpisz token API Todoist.",
        de: "Gib zuerst das API-Token von Todoist ein.",
    },
    CatalogEntry {
        context: "brulion::cloud_import",
        text: "Todoist token accepted",
        disambiguation: "",
        pl: "Todoist przyjął token",
        de: "Todoist hat das Token akzeptiert",
    },
    CatalogEntry {
        context: "brulion::cloud_import",
        text: "Todoist rejected the API token (401/403)",
        disambiguation: "",
        pl: "Todoist odrzucił token API (401/403)",
        de: "Todoist hat das API-Token abgelehnt (401/403)",
    },
    CatalogEntry {
        context: "brulion::cloud_import",
        text: "Could not reach Todoist",
        disambiguation: "",
        pl: "Nie udało się połączyć z Todoist",
        de: "Todoist ist nicht erreichbar",
    },
    CatalogEntry {
        context: "brulion::cloud_import",
        text: "Todoist returned HTTP %1",
        disambiguation: "",
        pl: "Todoist odpowiedział kodem HTTP %1",
        de: "Todoist hat mit HTTP %1 geantwortet",
    },
    CatalogEntry {
        context: "brulion::cloud_import",
        text: "Todoist verify task failed: %1",
        disambiguation: "",
        pl: "Nie udało się sprawdzić tokenu Todoist: %1",
        de: "Das Todoist-Token ließ sich nicht prüfen: %1",
    },
    CatalogEntry {
        context: "brulion::cloud_import",
        text: "Todoist download ended without a response",
        disambiguation: "",
        pl: "Pobieranie z Todoist zakończyło się bez odpowiedzi",
        de: "Der Download aus Todoist endete ohne Antwort",
    },
    CatalogEntry {
        context: "brulion::cloud_import",
        text: "Todoist import task failed: %1",
        disambiguation: "",
        pl: "Import z Todoist nie powiódł się: %1",
        de: "Der Import aus Todoist ist fehlgeschlagen: %1",
    },
    CatalogEntry {
        context: "brulion::cloud_import",
        text: "Enter your Airtable personal access token first.",
        disambiguation: "",
        pl: "Najpierw wpisz osobisty token dostępu Airtable.",
        de: "Gib zuerst dein persönliches Zugriffstoken von Airtable ein.",
    },
    CatalogEntry {
        context: "brulion::cloud_import",
        text: "Airtable base listing ended without a response",
        disambiguation: "",
        pl: "Pobieranie listy baz Airtable zakończyło się bez odpowiedzi",
        de: "Das Abrufen der Airtable-Basen endete ohne Antwort",
    },
    CatalogEntry {
        context: "brulion::cloud_import",
        text: "Airtable bases task failed: %1",
        disambiguation: "",
        pl: "Nie udało się pobrać listy baz Airtable: %1",
        de: "Die Airtable-Basen ließen sich nicht abrufen: %1",
    },
    CatalogEntry {
        context: "brulion::cloud_import",
        text: "Airtable token and base ID are required.",
        disambiguation: "",
        pl: "Potrzebny jest token Airtable i identyfikator bazy.",
        de: "Das Airtable-Token und die Basis-ID werden benötigt.",
    },
    CatalogEntry {
        context: "brulion::cloud_import",
        text: "Airtable table listing ended without a response",
        disambiguation: "",
        pl: "Pobieranie listy tabel Airtable zakończyło się bez odpowiedzi",
        de: "Das Abrufen der Airtable-Tabellen endete ohne Antwort",
    },
    CatalogEntry {
        context: "brulion::cloud_import",
        text: "Airtable tables task failed: %1",
        disambiguation: "",
        pl: "Nie udało się pobrać listy tabel Airtable: %1",
        de: "Die Airtable-Tabellen ließen sich nicht abrufen: %1",
    },
    CatalogEntry {
        context: "brulion::cloud_import",
        text: "Airtable download ended without a response",
        disambiguation: "",
        pl: "Pobieranie z Airtable zakończyło się bez odpowiedzi",
        de: "Der Download aus Airtable endete ohne Antwort",
    },
    CatalogEntry {
        context: "brulion::cloud_import",
        text: "Airtable import task failed: %1",
        disambiguation: "",
        pl: "Import z Airtable nie powiódł się: %1",
        de: "Der Import aus Airtable ist fehlgeschlagen: %1",
    },
    // src-tauri/src/remote_threads/links.rs — a failed AI reply, as the window writes it
    // (`agentsAiErrorReply` of web/src/i18n).
    CatalogEntry {
        context: "brulion::remote_threads",
        text: "AI provider error: %1",
        disambiguation: "",
        pl: "Błąd dostawcy AI: %1",
        de: "KI-Anbieterfehler: %1",
    },
    // src-tauri/src/reactions.rs — what the console of extensions says of their reactions.
    CatalogEntry {
        context: "brulion::reactions",
        text: "Extensions answering each other's changes stopped after %1 rounds. Changes not passed on: %2.",
        disambiguation: "",
        pl: "Rozszerzenia odpowiadające nawzajem na swoje zmiany zatrzymano po %1 rundach. Nieprzekazane zmiany: %2.",
        de: "Erweiterungen, die gegenseitig auf ihre Änderungen antworten, wurden nach %1 Runden angehalten. Nicht weitergegebene Änderungen: %2.",
    },
    CatalogEntry {
        context: "brulion::reactions",
        text: "An extension here and another device or program changed the same note in turns more than %1 times. Changes not passed on: %2.",
        disambiguation: "",
        pl: "Rozszerzenie na tym urządzeniu oraz inne urządzenie lub program zmieniały na przemian tę samą notatkę ponad %1 razy. Nieprzekazane zmiany: %2.",
        de: "Eine Erweiterung auf diesem Gerät und ein anderes Gerät oder Programm haben dieselbe Notiz mehr als %1 Mal abwechselnd geändert. Nicht weitergegebene Änderungen: %2.",
    },
    CatalogEntry {
        context: "brulion::reactions",
        text: "%1: its reactions wrote more than they may in an hour. They are off on this device until you switch the extension off and on.",
        disambiguation: "",
        pl: "%1: jego reakcje zapisały więcej, niż mogą w ciągu godziny. Są wyłączone na tym urządzeniu, dopóki nie wyłączysz i nie włączysz rozszerzenia.",
        de: "Die Reaktionen von %1 haben mehr geschrieben, als in einer Stunde erlaubt ist. Sie sind auf diesem Gerät aus, bis du die Erweiterung aus- und wieder einschaltest.",
    },
    CatalogEntry {
        context: "brulion::reactions",
        text: "%1: its reactions asked the AI model more often than they may in an hour. They are off on this device until you switch the extension off and on.",
        disambiguation: "",
        pl: "%1: jego reakcje pytały model AI częściej, niż mogą w ciągu godziny. Są wyłączone na tym urządzeniu, dopóki nie wyłączysz i nie włączysz rozszerzenia.",
        de: "Die Reaktionen von %1 haben das KI-Modell öfter gefragt, als in einer Stunde erlaubt ist. Sie sind auf diesem Gerät aus, bis du die Erweiterung aus- und wieder einschaltest.",
    },
    CatalogEntry {
        context: "brulion::reactions",
        text: "%1: its reactions kept making pages in answer to changes from another device or program. They are off on this device until you switch the extension off and on.",
        disambiguation: "",
        pl: "%1: jego reakcje wciąż tworzyły strony w odpowiedzi na zmiany z innego urządzenia lub programu. Są wyłączone na tym urządzeniu, dopóki nie wyłączysz i nie włączysz rozszerzenia.",
        de: "Die Reaktionen von %1 haben immer wieder Seiten als Antwort auf Änderungen von einem anderen Gerät oder Programm angelegt. Sie sind auf diesem Gerät aus, bis du die Erweiterung aus- und wieder einschaltest.",
    },
    CatalogEntry {
        context: "brulion::reactions",
        text: "Too much happened at once: a reaction hears of at most %1 events. Not passed on: %2.",
        disambiguation: "",
        pl: "Za dużo wydarzyło się naraz: reakcja dostaje najwyżej %1 zdarzeń. Nieprzekazane: %2.",
        de: "Zu viel ist auf einmal passiert: Eine Reaktion erfährt von höchstens %1 Ereignissen. Nicht weitergegeben: %2.",
    },
    CatalogEntry {
        context: "brulion::reactions",
        text: "%1: the reaction to “%2” failed three times in a row. It is off until the extension loads again.",
        disambiguation: "",
        pl: "%1: reakcja na „%2” nie powiodła się trzy razy z rzędu. Jest wyłączona, dopóki rozszerzenie nie wczyta się ponownie.",
        de: "%1: Die Reaktion auf „%2“ ist dreimal in Folge fehlgeschlagen. Sie ist aus, bis die Erweiterung neu geladen wird.",
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_tags() {
        let rows: &[(&str, Option<CatalogLanguage>)] = &[
            ("pl", Some(CatalogLanguage::Polish)),
            ("PL", Some(CatalogLanguage::Polish)),
            ("pl-PL", Some(CatalogLanguage::Polish)),
            ("pl_PL.UTF-8", Some(CatalogLanguage::Polish)),
            ("de", Some(CatalogLanguage::German)),
            ("de-AT", Some(CatalogLanguage::German)),
            ("de_DE@euro", Some(CatalogLanguage::German)),
            ("en", None),
            ("en-US", None),
            ("", None),
            ("plx", None),
            ("ąę", None),
        ];
        for &(tag, want) in rows {
            assert_eq!(CatalogLanguage::from_tag(tag), want, "{tag:?}");
        }
        for language in CatalogLanguage::ALL {
            assert_eq!(CatalogLanguage::from_tag(language.code()), Some(language));
        }
    }

    #[test]
    fn english_and_unknown_languages_have_no_translator() {
        assert!(catalog_translator("en").is_none());
        assert!(catalog_translator("fr-FR").is_none());
        assert!(catalog_translator("pl").is_some());
        assert!(catalog_translator("de").is_some());
    }

    #[test]
    fn a_key_must_match_exactly() {
        let translate = catalog_translator("pl").expect("Polish");
        assert_eq!(
            translate("CloudMessages", "Todoist's completed tasks", "").as_deref(),
            Some("Ukończone zadania z Todoist")
        );
        // Another context, another disambiguation, a changed text: not found.
        assert_eq!(translate("Cloud", "Todoist's completed tasks", ""), None);
        assert_eq!(
            translate("CloudMessages", "Todoist's completed tasks", "label"),
            None
        );
        assert_eq!(
            translate("CloudMessages", "Todoist's completed tasks.", ""),
            None
        );
    }
}
