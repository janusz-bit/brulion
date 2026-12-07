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
    let yesterday_iso = format_iso_date(today.yesterday().unwrap_or(today));
    let tomorrow_iso = format_iso_date(today.tomorrow().unwrap_or(today));

    fs.mkdir_p(root);

    match language {
        UiLanguage::Pl => seed_polish(fs, root, &today_iso, &yesterday_iso, &tomorrow_iso),
        UiLanguage::En | UiLanguage::De => {
            seed_english(fs, root, &today_iso, &yesterday_iso, &tomorrow_iso)
        }
    }
}

fn format_iso_date(date: Date) -> String {
    format!("{:04}-{:02}-{:02}", date.year(), date.month(), date.day())
}

fn seed_polish(fs: &MemFs, root: &str, today: &str, yesterday: &str, tomorrow: &str) {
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
    fs.write_file(
        &format!("{root}/journals/{yesterday}.md"),
        yesterday_journal.as_bytes(),
        None,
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
}

fn seed_english(fs: &MemFs, root: &str, today: &str, yesterday: &str, tomorrow: &str) {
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
    fs.write_file(
        &format!("{root}/journals/{yesterday}.md"),
        yesterday_journal.as_bytes(),
        None,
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
}
