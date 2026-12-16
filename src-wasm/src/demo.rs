//! Starter browser notebook seeding (`/brulion-web`) with localized Polish and English notes,
//! today's and yesterday's journal entries, tasks with due dates and alarms, nested `#tags`,
//! `[[wikilinks]]`, YAML frontmatter properties, and a daily template.

use brulion_app_shell::UiLanguage;
use brulion_vault::MemFs;
use jiff::civil::Date;

/// Default virtual vault path mounted in the browser's in-memory filesystem (`MemFs`).
pub const DEFAULT_VAULT_PATH: &str = "/brulion-web";

/// Default virtual folder used for ZIP backups created through `backups.create`.
pub const DEFAULT_BACKUPS_FOLDER: &str = "/brulion-web-backups";

/// Map an optional BCP-47 language tag (e.g. `"pl"`, `"pl-PL"`, `"en-US"`, `"de"`) to
/// [`UiLanguage`], defaulting to [`UiLanguage::Pl`].
pub fn parse_language(language: Option<&str>) -> UiLanguage {
    let Some(raw) = language else {
        return UiLanguage::Pl;
    };
    let normalized = raw.trim().to_ascii_lowercase();
    if normalized == "en" || normalized.starts_with("en-") || normalized.starts_with("en_") {
        UiLanguage::En
    } else if normalized == "de" || normalized.starts_with("de-") || normalized.starts_with("de_") {
        UiLanguage::De
    } else {
        UiLanguage::Pl
    }
}

/// Seed a rich starter notebook under `root` in `fs` anchored to `today` and `language`.
pub fn seed_demo_vault(fs: &MemFs, root: &str, today: Date, language: UiLanguage) {
    let root = root.trim_end_matches('/');
    let today_iso = format_iso_date(today);
    // At the first day jiff can hold there is no yesterday: the tasks then point at today, and
    // yesterday's journal is not written, so it cannot overwrite today's under the same name.
    let yesterday = today.yesterday().ok();
    let yesterday_iso = format_iso_date(yesterday.unwrap_or(today));
    let tomorrow_iso = format_iso_date(today.tomorrow().unwrap_or(today));

    fs.mkdir_p(root);

    let journal = match language {
        UiLanguage::Pl => seed_polish(fs, root, &today_iso, &yesterday_iso, &tomorrow_iso),
        UiLanguage::En | UiLanguage::De => {
            seed_english(fs, root, &today_iso, &yesterday_iso, &tomorrow_iso)
        }
    };
    if yesterday.is_some() {
        fs.write_file(
            &format!("{root}/journals/{yesterday_iso}.md"),
            journal.as_bytes(),
            None,
        );
    }
}

fn format_iso_date(date: Date) -> String {
    format!("{:04}-{:02}-{:02}", date.year(), date.month(), date.day())
}

/// Writes the starter notes and today's journal; returns yesterday's journal for the caller.
fn seed_polish(
    fs: &MemFs,
    root: &str,
    today: &str,
    yesterday: &str,
    tomorrow: &str,
) -> &'static str {
    let today_journal = format!(
        concat!(
            "- Poranny przegląd notatnika w przeglądarce — zobacz [[Witaj w Brulionie]] #start\n",
            "  - Wszystko działa lokalnie w WebAssembly bez wysyłania danych na serwer\n",
            "- Omówić moduł [[Architektura WASM]] i eksport migawki do IndexedDB #brulion/wasm\n",
            "- [ ] Przejrzeć skróty outlinera i motyw Nocny 2 📅 {today} ⏰! {today} 18:00 ⏫ #brulion/wasm\n",
            "- [ ] Dopisać przykładową notatkę roboczą 📅 {yesterday} #start\n",
            "- [x] Uruchomić Brulion w przeglądarce ✅ {today} #start\n",
        ),
        today = today,
        yesterday = yesterday,
    );
    fs.write_file(
        &format!("{root}/journals/{today}.md"),
        today_journal.as_bytes(),
        None,
    );

    let yesterday_journal = concat!(
        "- Wczorajsze notatki o [[Architektura WASM]] i wspólnym rdzeniu w Rust #rust/wasm\n",
        "  - Edytor blokowy, wyszukiwanie pełnotekstowe i graf działają 100% offline\n",
    );

    let welcome = format!(
        concat!(
            "---\n",
            "status: aktywny\n",
            "typ: przewodnik\n",
            "platforma: web\n",
            "---\n",
            "- ## Pierwsze kroki\n",
            "- Brulion to szybki notatnik Markdown typu offline-first działający także w przeglądarce #start #brulion/wasm\n",
            "  - Pisz w trybie outlinera (Tab / Shift+Tab, zwijanie gałęzi, undo/redo)\n",
            "  - Łącz myśli przez [[Architektura WASM]] i porządkuj je zagnieżdżonymi tagami\n",
            "- ## Możliwości wersji WASM\n",
            "- Pełny indeks zapytań, zadania z terminami, kalendarz, graf powiązań i kopie ZIP\n",
            "- [ ] Wyeksportować kopię zapasową notatnika 📅 {tomorrow} #brulion/wasm\n",
        ),
        tomorrow = tomorrow,
    );
    fs.write_file(
        &format!("{root}/Witaj w Brulionie.md"),
        welcome.as_bytes(),
        None,
    );

    let architecture = format!(
        concat!(
            "---\n",
            "status: szkic\n",
            "silnik: brulion-app-shell\n",
            "---\n",
            "- ## Wspólny rdzeń w Rust\n",
            "- Powłoka `brulion-wasm` owija ten sam czysty rdzeń `brulion-app-shell`, z którego korzysta Tauri v2 #rust/wasm #brulion/wasm\n",
            "- Zobacz także wprowadzenie w [[Witaj w Brulionie]]\n",
            "- Migawki JSON pozwalają zapisać cały notatnik w pamięci przeglądarki (IndexedDB lub OPFS)\n",
            "- [ ] Przetestować przywracanie migawki po przeładowaniu karty 📅 {tomorrow} #rust/wasm\n",
            "- [x] Podłączyć mostek RPC zgodny z `WasmBridge` ✅ {today} #rust/wasm\n",
        ),
        tomorrow = tomorrow,
        today = today,
    );
    fs.write_file(
        &format!("{root}/Architektura WASM.md"),
        architecture.as_bytes(),
        None,
    );

    let template = concat!(
        "---\n",
        "tasks: ignore\n",
        "---\n",
        "- ## Priorytety na dziś\n",
        "- [ ] Jedno najważniejsze zadanie\n",
        "- ## Notatki i obserwacje\n",
        "- \n",
    );
    fs.write_file(
        &format!("{root}/templates/Szablon dnia.md"),
        template.as_bytes(),
        None,
    );
    yesterday_journal
}

/// Writes the starter notes and today's journal; returns yesterday's journal for the caller.
fn seed_english(
    fs: &MemFs,
    root: &str,
    today: &str,
    yesterday: &str,
    tomorrow: &str,
) -> &'static str {
    let today_journal = format!(
        concat!(
            "- Morning check-in inside the browser vault — see [[Welcome to Brulion]] #start\n",
            "  - Everything runs locally in WebAssembly with zero cloud dependency\n",
            "- Review [[WASM Architecture]] and IndexedDB snapshot persistence #brulion/wasm\n",
            "- [ ] Explore outliner shortcuts and Nocny 2 theme 📅 {today} ⏰! {today} 18:00 ⏫ #brulion/wasm\n",
            "- [ ] Capture a quick scratch note 📅 {yesterday} #start\n",
            "- [x] Launch Brulion in the browser ✅ {today} #start\n",
        ),
        today = today,
        yesterday = yesterday,
    );
    fs.write_file(
        &format!("{root}/journals/{today}.md"),
        today_journal.as_bytes(),
        None,
    );

    let yesterday_journal = concat!(
        "- Yesterday's notes on [[WASM Architecture]] and the shared Rust core #rust/wasm\n",
        "  - Outliner editing, full-text search, and link graph run 100% offline\n",
    );

    let welcome = format!(
        concat!(
            "---\n",
            "status: active\n",
            "kind: guide\n",
            "platform: web\n",
            "---\n",
            "- ## Getting started\n",
            "- Brulion is a fast offline-first Markdown notebook running directly in your browser #start #brulion/wasm\n",
            "  - Write in outline mode (Tab / Shift+Tab, folding, undo/redo)\n",
            "  - Connect ideas via [[WASM Architecture]] and organize with nested tags\n",
            "- ## Browser capabilities\n",
            "- Live VaultIndex search, tasks with due dates, calendar, link graph, and ZIP backups\n",
            "- [ ] Create a ZIP backup of the browser notebook 📅 {tomorrow} #brulion/wasm\n",
        ),
        tomorrow = tomorrow,
    );
    fs.write_file(
        &format!("{root}/Welcome to Brulion.md"),
        welcome.as_bytes(),
        None,
    );

    let architecture = format!(
        concat!(
            "---\n",
            "status: draft\n",
            "engine: brulion-app-shell\n",
            "---\n",
            "- ## Shared Rust core\n",
            "- `brulion-wasm` wraps the exact same pure-Rust `brulion-app-shell` crate used by Tauri v2 #rust/wasm #brulion/wasm\n",
            "- Also read the starter guide in [[Welcome to Brulion]]\n",
            "- JSON snapshots let the browser persist the entire notebook into IndexedDB or OPFS\n",
            "- [ ] Verify snapshot restoration across page reloads 📅 {tomorrow} #rust/wasm\n",
            "- [x] Wire the typed RPC bridge matching `WasmBridge` ✅ {today} #rust/wasm\n",
        ),
        tomorrow = tomorrow,
        today = today,
    );
    fs.write_file(
        &format!("{root}/WASM Architecture.md"),
        architecture.as_bytes(),
        None,
    );

    let template = concat!(
        "---\n",
        "tasks: ignore\n",
        "---\n",
        "- ## Priorities for today\n",
        "- [ ] One top priority\n",
        "- ## Notes & observations\n",
        "- \n",
    );
    fs.write_file(
        &format!("{root}/templates/Daily Template.md"),
        template.as_bytes(),
        None,
    );
    yesterday_journal
}

#[cfg(test)]
mod tests {
    use brulion_host::Clock;
    use jiff::civil::date;

    use super::*;
    use crate::clock::BrowserClock;

    const ROOT: &str = DEFAULT_VAULT_PATH;

    fn text(fs: &MemFs, rel: &str) -> String {
        let bytes = fs
            .file(&format!("{ROOT}/{rel}"))
            .unwrap_or_else(|| panic!("missing {rel}"));
        String::from_utf8(bytes).expect("UTF-8")
    }

    fn seeded(today: Date, language: UiLanguage) -> MemFs {
        let fs = MemFs::new();
        seed_demo_vault(&fs, ROOT, today, language);
        fs
    }

    #[test]
    fn parse_language_maps_tags_case_and_whitespace_insensitively() {
        let cases: [(Option<&str>, UiLanguage); 24] = [
            (None, UiLanguage::Pl),
            (Some("pl"), UiLanguage::Pl),
            (Some("PL"), UiLanguage::Pl),
            (Some("pl-PL"), UiLanguage::Pl),
            (Some("pl_PL"), UiLanguage::Pl),
            (Some("en"), UiLanguage::En),
            (Some("EN"), UiLanguage::En),
            (Some("En-gb"), UiLanguage::En),
            (Some("en-US"), UiLanguage::En),
            (Some("en_US"), UiLanguage::En),
            (Some("  en\n"), UiLanguage::En),
            (Some("de"), UiLanguage::De),
            (Some("DE"), UiLanguage::De),
            (Some("de-DE"), UiLanguage::De),
            (Some("de_AT"), UiLanguage::De),
            (Some("\tde-CH "), UiLanguage::De),
            // Unknown, empty, or merely en/de-prefixed words fall back to Polish.
            (Some(""), UiLanguage::Pl),
            (Some("   "), UiLanguage::Pl),
            (Some("fr"), UiLanguage::Pl),
            (Some("english"), UiLanguage::Pl),
            (Some("deu"), UiLanguage::Pl),
            (Some("e n"), UiLanguage::Pl),
            (Some("zażółć-ĘN"), UiLanguage::Pl),
            (Some("-en"), UiLanguage::Pl),
        ];
        for (raw, want) in cases {
            assert_eq!(parse_language(raw), want, "{raw:?}");
        }
    }

    #[test]
    fn polish_seed_writes_its_notes_with_diacritics_and_dated_journals() {
        let fs = seeded(date(2026, 12, 16), UiLanguage::Pl);
        assert_eq!(
            fs.files_below(ROOT),
            [
                "Architektura WASM.md",
                "Witaj w Brulionie.md",
                "journals/2026-12-15.md",
                "journals/2026-12-16.md",
                "templates/Szablon dnia.md",
            ]
        );
        let today = text(&fs, "journals/2026-12-16.md");
        assert!(today.starts_with("- Poranny przegląd notatnika"), "{today}");
        assert!(
            today.contains("📅 2026-12-16 ⏰! 2026-12-16 18:00 ⏫"),
            "{today}"
        );
        assert!(today.contains("Dopisać przykładową notatkę roboczą 📅 2026-12-15"));
        assert!(today.contains("- [x] Uruchomić Brulion w przeglądarce ✅ 2026-12-16"));
        assert!(text(&fs, "journals/2026-12-15.md").starts_with("- Wczorajsze notatki"));
        let welcome = text(&fs, "Witaj w Brulionie.md");
        assert!(welcome.starts_with("---\nstatus: aktywny\n"), "{welcome}");
        assert!(welcome.contains("Wyeksportować kopię zapasową notatnika 📅 2026-12-17"));
        let architecture = text(&fs, "Architektura WASM.md");
        assert!(architecture.contains("📅 2026-12-17 #rust/wasm"));
        assert!(architecture.contains("✅ 2026-12-16 #rust/wasm"));
        assert!(text(&fs, "templates/Szablon dnia.md").contains("Priorytety na dziś"));
        let all: String = fs
            .files_below(ROOT)
            .iter()
            .map(|rel| text(&fs, rel))
            .collect();
        // Every Polish diacritic the starter notes use (they have no 'ź').
        for letter in ['ą', 'ć', 'ę', 'ł', 'ń', 'ó', 'ś', 'ż', 'Ł'] {
            assert!(all.contains(letter), "no {letter}");
        }
        assert!(!all.contains('\r'), "LF line endings only");
        assert!(
            all.lines().all(|line| !line.contains('{')),
            "unformatted placeholder"
        );
    }

    #[test]
    fn english_and_german_seeds_write_the_english_notebook() {
        for language in [UiLanguage::En, UiLanguage::De] {
            let fs = seeded(date(2026, 12, 16), language);
            assert_eq!(
                fs.files_below(ROOT),
                [
                    "WASM Architecture.md",
                    "Welcome to Brulion.md",
                    "journals/2026-12-15.md",
                    "journals/2026-12-16.md",
                    "templates/Daily Template.md",
                ],
                "{language:?}"
            );
            let today = text(&fs, "journals/2026-12-16.md");
            assert!(today.starts_with("- Morning check-in"), "{today}");
            assert!(today.contains("📅 2026-12-16 ⏰! 2026-12-16 18:00 ⏫"));
            assert!(today.contains("Capture a quick scratch note 📅 2026-12-15"));
            assert!(text(&fs, "Welcome to Brulion.md").contains("📅 2026-12-17"));
            assert!(text(&fs, "WASM Architecture.md").contains("✅ 2026-12-16"));
            assert!(text(&fs, "journals/2026-12-15.md").starts_with("- Yesterday's notes"));
        }
        // An unknown language parses to Polish and seeds the Polish notebook.
        let fs = seeded(date(2026, 12, 16), parse_language(Some("fr-FR")));
        assert!(fs.file(&format!("{ROOT}/Witaj w Brulionie.md")).is_some());
    }

    #[test]
    fn journals_follow_the_fixed_clocks_date_across_leap_days_and_years() {
        // (UTC ms of the fixed clock, yesterday, today, tomorrow)
        let cases = [
            (1_835_481_599_999, "2028-02-28", "2028-02-29", "2028-03-01"),
            (1_835_308_800_000, "2028-02-27", "2028-02-28", "2028-02-29"),
            (1_798_761_599_999, "2026-12-30", "2026-12-31", "2027-01-01"),
            (1_798_761_600_000, "2026-12-31", "2027-01-01", "2027-01-02"),
            (1_772_323_200_000, "2026-02-28", "2026-03-01", "2026-03-02"),
            (-1, "1969-12-30", "1969-12-31", "1970-01-01"),
        ];
        for (ms, yesterday, today, tomorrow) in cases {
            let clock = BrowserClock::fixed_utc_ms(ms);
            let fs = seeded(clock.now_local().date(), UiLanguage::Pl);
            let journal = text(&fs, &format!("journals/{today}.md"));
            assert!(
                journal.contains(&format!("📅 {today} ⏰! {today} 18:00")),
                "{ms}"
            );
            assert!(journal.contains(&format!("📅 {yesterday} #start")), "{ms}");
            assert!(text(&fs, &format!("journals/{yesterday}.md")).starts_with("- Wczorajsze"));
            assert!(text(&fs, "Witaj w Brulionie.md").contains(&format!("📅 {tomorrow}")));
        }
    }

    #[test]
    fn seeding_at_the_ends_of_the_calendar_keeps_todays_journal() {
        for language in [UiLanguage::Pl, UiLanguage::En] {
            // No tomorrow: the dates fall back to today, nothing panics.
            let fs = seeded(Date::MAX, language);
            assert!(fs.file(&format!("{ROOT}/journals/9999-12-30.md")).is_some());
            let today = text(&fs, "journals/9999-12-31.md");
            assert!(
                today.contains("📅 9999-12-31 ⏰! 9999-12-31 18:00"),
                "{today}"
            );

            // No yesterday: today's journal must not be overwritten by yesterday's.
            let fs = seeded(Date::MIN, language);
            let files = fs.files_below(ROOT);
            assert_eq!(
                files.iter().filter(|f| f.starts_with("journals/")).count(),
                1
            );
            let today = text(&fs, "journals/-9999-01-01.md");
            assert!(
                today.contains("📅 -9999-01-01 ⏰! -9999-01-01 18:00"),
                "{today}"
            );
            assert!(!today.contains("- Wczorajsze") && !today.contains("- Yesterday"));
            let welcome = fs
                .files_below(ROOT)
                .into_iter()
                .find(|f| f.starts_with("W"))
                .unwrap();
            assert!(text(&fs, &welcome).contains("📅 -9999-01-02"), "tomorrow");
        }
    }

    #[test]
    fn root_trailing_slashes_are_ignored_and_the_root_is_created() {
        for root in ["/brulion-web/", "/brulion-web//"] {
            let fs = MemFs::new();
            seed_demo_vault(&fs, root, date(2026, 12, 16), UiLanguage::En);
            assert_eq!(fs.files_below(ROOT).len(), 5, "{root}");
            assert!(fs.file("/brulion-web/Welcome to Brulion.md").is_some());
        }
        let fs = MemFs::new();
        seed_demo_vault(&fs, "/a/b/ćma", date(2026, 12, 16), UiLanguage::Pl);
        assert_eq!(fs.files_below("/a/b/ćma").len(), 5);
    }

    #[test]
    fn reseeding_rewrites_the_seed_notes_and_keeps_every_other_file() {
        // `seed_demo_vault` builds a fresh demo notebook (the browser shell calls it once on an
        // empty `MemFs`); seeding again restores the starter notes and leaves the rest alone.
        let fs = seeded(date(2026, 12, 16), UiLanguage::Pl);
        let before: Vec<(String, Vec<u8>)> = fs
            .files_below(ROOT)
            .into_iter()
            .map(|rel| {
                let bytes = fs.file(&format!("{ROOT}/{rel}")).unwrap();
                (rel, bytes)
            })
            .collect();
        fs.write_file(
            &format!("{ROOT}/Witaj w Brulionie.md"),
            b"moja zmiana",
            None,
        );
        fs.write_file(
            &format!("{ROOT}/Moja notatka ż.md"),
            "- własna\n".as_bytes(),
            None,
        );
        seed_demo_vault(&fs, ROOT, date(2026, 12, 16), UiLanguage::Pl);
        for (rel, bytes) in &before {
            assert_eq!(&fs.file(&format!("{ROOT}/{rel}")).unwrap(), bytes, "{rel}");
        }
        assert_eq!(text(&fs, "Moja notatka ż.md"), "- własna\n");

        // A later day adds its journals beside the earlier ones; a second language adds its notes.
        seed_demo_vault(&fs, ROOT, date(2026, 12, 17), UiLanguage::En);
        let files = fs.files_below(ROOT);
        for rel in [
            "journals/2026-12-15.md",
            "journals/2026-12-16.md",
            "journals/2026-12-17.md",
            "Witaj w Brulionie.md",
            "Welcome to Brulion.md",
            "Moja notatka ż.md",
        ] {
            assert!(files.iter().any(|f| f == rel), "{rel}: {files:?}");
        }
        // The English seed for 12-17 rewrote 12-16 as its "yesterday".
        assert!(text(&fs, "journals/2026-12-16.md").starts_with("- Yesterday's notes"));
    }
}
