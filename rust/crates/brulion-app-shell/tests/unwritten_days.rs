//! Journal days, weeks and months that have no note yet (docs/guide "Journal": "A day's page is
//! created with your first change. Just looking at it doesn't create anything", the journal
//! template is "the template of a new journal day: an empty day shows it as starting text", and
//! a week's or month's note: "Like a day's page, the note is created with your first change —
//! from its own template").
//!
//! Such a note can be shown before it is written: it reads as what it starts with, and nothing
//! is written until the first change.

use std::sync::Arc;

use brulion_app_shell::{
    AppShell, EditorStateResult, EncryptionStatusResult, JournalDayPageResult, JournalListResult,
    PageBacklinksResult, PageDetail, PageFollowLinkResult, PageOutlineResult, PagePropertiesResult,
    PageRichBlocksResult, PeriodicListResult, PeriodicOpenResult, PlatformKind, RpcError,
    ShellConfig, ShellEvent, StatsSummaryResult, TableMutateResult, UiLanguage,
};
use brulion_host::testing::FixedClock;
use brulion_vault::MemFs;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

/// Monday 2026-12-07, 10:30, in a notebook with one page and yesterday's note.
fn make_shell() -> (AppShell, MemFs, Arc<FixedClock>) {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file(
        "/vault/Plan.md",
        "- Zajrzeć do [[2026-12-01]] i do [[2026-12-06]]\n".as_bytes(),
        None,
    );
    fs.write_file(
        "/vault/journals/2026-12-06.md",
        "- Wczorajszy wpis: żółw\n".as_bytes(),
        None,
    );

    let dt = jiff::civil::date(2026, 12, 7).at(10, 30, 0, 0);
    let clock = Arc::new(FixedClock::new(dt, 1_796_639_400_000));
    let shell = AppShell::new(
        Arc::new(fs.clone()),
        clock.clone(),
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    );
    (shell, fs, clock)
}

fn call<T: DeserializeOwned>(shell: &mut AppShell, method: &str, params: Value) -> T {
    let value = shell
        .handle_rpc(method, params)
        .unwrap_or_else(|e| panic!("{method} failed: {e:?}"));
    serde_json::from_value(value).unwrap_or_else(|e| panic!("{method}: unexpected result: {e}"))
}

fn fails(shell: &mut AppShell, method: &str, params: Value) -> RpcError {
    shell
        .handle_rpc(method, params)
        .expect_err("the call should have failed")
}

fn file(fs: &MemFs, path: &str) -> Option<String> {
    fs.file(path).map(|bytes| String::from_utf8(bytes).unwrap())
}

/// The journal's files, to see that looking made none.
fn journal_files(fs: &MemFs) -> Vec<String> {
    fs.files_below("/vault/journals")
}

fn use_template(shell: &mut AppShell, fs: &MemFs, text: &str) {
    fs.write_file("/vault/templates/journal.md", text.as_bytes(), None);
    shell.open_vault("/vault").unwrap();
    let _: Value = call(
        shell,
        "vault.setConfig",
        json!({ "journalTemplate": "templates/journal.md" }),
    );
    let _ = shell.drain_events();
}

#[test]
fn a_day_without_a_note_is_shown_and_nothing_is_written() {
    let (mut shell, fs, _clock) = make_shell();
    let _ = shell.drain_events();
    let before = journal_files(&fs);

    let day: JournalDayPageResult = call(
        &mut shell,
        "journal.dayPage",
        json!({ "date": "2026-12-01" }),
    );
    assert_eq!(day.date, "2026-12-01");
    assert_eq!(day.page_id, "journals/2026-12-01.md");
    assert!(!day.exists);

    let page: PageDetail = call(&mut shell, "page.read", json!({ "pageId": day.page_id }));
    assert_eq!(page.id, "journals/2026-12-01.md");
    assert_eq!(page.title, "2026-12-01");
    assert_eq!(page.unwritten, Some(true));
    assert!(page.blocks.is_empty());
    assert_eq!(page.content, "");
    assert!(!page.favorite);

    // Everything a page view asks for answers for the day too.
    let _: PageBacklinksResult = call(
        &mut shell,
        "page.backlinks",
        json!({ "pageId": day.page_id }),
    );
    let outline: PageOutlineResult =
        call(&mut shell, "page.outline", json!({ "pageId": day.page_id }));
    assert!(outline.items.is_empty());
    let _: PageRichBlocksResult = call(
        &mut shell,
        "page.richBlocks",
        json!({ "pageId": day.page_id }),
    );
    let opened: EditorStateResult =
        call(&mut shell, "editor.open", json!({ "pageId": day.page_id }));
    assert!(opened.blocks.is_empty());
    let blocks: EditorStateResult = call(
        &mut shell,
        "editor.blocks",
        json!({ "pageId": day.page_id }),
    );
    assert!(blocks.blocks.is_empty());
    let stats: StatsSummaryResult = call(
        &mut shell,
        "stats.summary",
        json!({ "pageId": day.page_id }),
    );
    assert_eq!(stats.page.map(|page| page.words), Some(0));
    let encryption: EncryptionStatusResult = call(
        &mut shell,
        "encryption.status",
        json!({ "pageId": day.page_id }),
    );
    assert!(!encryption.is_encrypted_note);
    assert!(encryption.inline_spans.is_empty());

    // Looked at from every side: no file, and nobody was told of a change.
    assert_eq!(journal_files(&fs), before);
    assert!(
        shell.drain_events().is_empty(),
        "looking at a day is no change"
    );

    // A day that has its note is that note, and says so.
    let written: JournalDayPageResult = call(
        &mut shell,
        "journal.dayPage",
        json!({ "date": "2026-12-06" }),
    );
    assert!(written.exists);
    let page: PageDetail = call(
        &mut shell,
        "page.read",
        json!({ "pageId": written.page_id }),
    );
    assert_eq!(page.unwritten, None);
    assert_eq!(page.blocks[0].text, "Wczorajszy wpis: żółw");
}

#[test]
fn only_a_day_of_the_journal_is_shown_before_it_exists() {
    let (mut shell, fs, _clock) = make_shell();

    // A page that does not exist is still an error, in the journal's folder too.
    for missing in ["Nie ma takiej.md", "journals/Notatki.md"] {
        let err = fails(&mut shell, "page.read", json!({ "pageId": missing }));
        assert_eq!(err.code, "not_found", "{missing}");
        let err = fails(
            &mut shell,
            "editor.command",
            json!({ "pageId": missing, "command": { "type": "appendBlock", "text": "x" } }),
        );
        assert_eq!(err.code, "not_found", "{missing}");
    }

    // A day's note has one place: another name the journal folder accepts (Logseq's) is not a
    // second page of the day, before the day is written and after.
    let err = fails(
        &mut shell,
        "page.read",
        json!({ "pageId": "journals/2026_12_01.md" }),
    );
    assert_eq!(err.code, "not_found");
    fs.write_file(
        "/vault/journals/2026_12_02.md",
        "- Z Logseqa\n".as_bytes(),
        None,
    );
    shell.open_vault("/vault").unwrap();
    let day: JournalDayPageResult = call(
        &mut shell,
        "journal.dayPage",
        json!({ "date": "2026-12-02" }),
    );
    assert_eq!(day.page_id, "journals/2026_12_02.md");
    assert!(day.exists);
    let err = fails(
        &mut shell,
        "page.read",
        json!({ "pageId": "journals/2026-12-02.md" }),
    );
    assert_eq!(err.code, "not_found");

    // Not a date.
    for bad in ["", "jutro", "2026-13-40"] {
        let err = fails(&mut shell, "journal.dayPage", json!({ "date": bad }));
        assert_eq!(err.code, "invalid_params", "{bad:?}");
    }
}

#[test]
fn the_first_change_writes_the_day() {
    let (mut shell, fs, _clock) = make_shell();
    let _ = shell.drain_events();
    let path = "journals/2026-12-01.md";
    let _: PageDetail = call(&mut shell, "page.read", json!({ "pageId": path }));

    let state: EditorStateResult = call(
        &mut shell,
        "editor.command",
        json!({ "pageId": path, "command": { "type": "appendBlock", "text": "Kupić żółty ser" } }),
    );
    assert_eq!(state.blocks.len(), 1);
    assert_eq!(
        file(&fs, "/vault/journals/2026-12-01.md").as_deref(),
        Some("- Kupić żółty ser\n")
    );
    assert!(
        shell
            .drain_events()
            .iter()
            .any(|e| matches!(e, ShellEvent::VaultChanged { .. })),
        "the first change is told"
    );

    let page: PageDetail = call(&mut shell, "page.read", json!({ "pageId": path }));
    assert_eq!(page.unwritten, None);
    let day: JournalDayPageResult = call(
        &mut shell,
        "journal.dayPage",
        json!({ "date": "2026-12-01" }),
    );
    assert!(day.exists);

    // The link that named the day before it was written leads to it now.
    let links: PageBacklinksResult = call(&mut shell, "page.backlinks", json!({ "pageId": path }));
    assert_eq!(links.linked.len(), 1);
    assert_eq!(links.linked[0].page_id, "Plan.md");
}

#[test]
fn a_property_and_the_source_are_first_changes_too() {
    let (mut shell, fs, _clock) = make_shell();

    let props: PagePropertiesResult = call(
        &mut shell,
        "page.setProperty",
        json!({ "pageId": "journals/2026-12-01.md", "key": "nastrój", "value": "dobry" }),
    );
    assert_eq!(props.properties.len(), 1);
    let text = file(&fs, "/vault/journals/2026-12-01.md").unwrap();
    assert!(text.contains("nastrój"), "{text}");

    let page: PageDetail = call(
        &mut shell,
        "page.write",
        json!({ "pageId": "journals/2026-12-02.md", "content": "- Ze źródła: gęś\n" }),
    );
    assert_eq!(page.unwritten, None);
    assert_eq!(
        file(&fs, "/vault/journals/2026-12-02.md").as_deref(),
        Some("- Ze źródła: gęś\n")
    );

    // Taking away a property the day does not have is no change: still no file.
    let _: PagePropertiesResult = call(
        &mut shell,
        "page.deleteProperty",
        json!({ "pageId": "journals/2026-12-03.md", "key": "nastrój" }),
    );
    assert_eq!(file(&fs, "/vault/journals/2026-12-03.md"), None);
}

#[test]
fn a_table_cell_of_the_template_is_a_first_change_too() {
    let (mut shell, fs, _clock) = make_shell();
    use_template(
        &mut shell,
        &fs,
        "- Nawyki\n\n| Co | Ile |\n| --- | --- |\n| Źdźbło | 1 |\n",
    );
    let path = "journals/2026-12-01.md";
    let result: TableMutateResult = call(
        &mut shell,
        "table.mutate",
        json!({
            "pageId": path,
            "tableIndex": 0,
            "op": {
                "type": "setCell", "row": 0, "col": 1, "value": "7",
                "base": { "headers": ["Co", "Ile"], "rows": [["Źdźbło", "1"]] },
            },
        }),
    );
    assert_eq!(result.page.unwritten, None);
    assert_eq!(result.rich_blocks.tables[0].rows, [["Źdźbło", "7"]]);
    let text = file(&fs, "/vault/journals/2026-12-01.md").expect("the day is written");
    assert!(text.starts_with("- Nawyki\n"), "{text}");
    assert!(text.contains("| Źdźbło | 7"), "{text}");
}

#[test]
fn a_day_without_a_note_starts_from_the_journal_template() {
    let (mut shell, fs, _clock) = make_shell();
    use_template(&mut shell, &fs, "## {{date}} — {{weekday}}\n- \n");
    let path = "journals/2026-12-01.md";

    // The template filled in for that day (a Tuesday), not for today.
    let page: PageDetail = call(&mut shell, "page.read", json!({ "pageId": path }));
    assert_eq!(page.unwritten, Some(true));
    assert_eq!(page.content, "## 2026-12-01 — wtorek\n- \n");
    let texts: Vec<&str> = page.blocks.iter().map(|b| b.text.as_str()).collect();
    assert_eq!(texts, ["## 2026-12-01 — wtorek", ""]);
    assert_eq!(file(&fs, "/vault/journals/2026-12-01.md"), None);

    // Today in the journal's stream shows its own.
    let journal: JournalListResult = call(&mut shell, "journal.list", json!({}));
    let today = &journal.days[0];
    assert!(today.is_today);
    assert_eq!(today.page_id, "journals/2026-12-07.md");
    let texts: Vec<&str> = today.blocks.iter().map(|b| b.text.as_str()).collect();
    assert_eq!(texts, ["## 2026-12-07 — poniedziałek", ""]);
    assert_eq!(journal.total_days_with_notes, 1);
    assert_eq!(file(&fs, "/vault/journals/2026-12-07.md"), None);

    // Typing into the template's empty bullet writes the template with it.
    let bullet = page.blocks[1].id.clone();
    let _: EditorStateResult = call(
        &mut shell,
        "editor.command",
        json!({ "pageId": path, "command": { "type": "updateBlock", "blockId": bullet, "text": "Kupić żółty ser" } }),
    );
    assert_eq!(
        file(&fs, "/vault/journals/2026-12-01.md").as_deref(),
        Some("## 2026-12-01 — wtorek\n- Kupić żółty ser\n")
    );

    // Undo goes back to the template the day started from, not to an empty page.
    let undone: EditorStateResult = call(
        &mut shell,
        "editor.command",
        json!({ "pageId": path, "command": { "type": "undo" } }),
    );
    assert_eq!(undone.source, "## 2026-12-01 — wtorek\n- \n");
}

#[test]
fn the_starting_text_stays_as_the_clock_moves_and_follows_the_template_and_the_language() {
    let (mut shell, fs, clock) = make_shell();
    use_template(&mut shell, &fs, "- Początek o {{time}}, {{weekday}}\n- \n");
    let path = "journals/2026-12-01.md";

    let first: PageDetail = call(&mut shell, "page.read", json!({ "pageId": path }));
    assert_eq!(first.content, "- Początek o 10:30, wtorek\n- \n");

    // Seven minutes later the day reads the same, block for block: what is being typed into one
    // of them is not pulled from under the cursor.
    clock.advance(7 * 60 * 1000);
    let later: PageDetail = call(&mut shell, "page.read", json!({ "pageId": path }));
    assert_eq!(later.content, first.content);
    let ids = |page: &PageDetail| page.blocks.iter().map(|b| b.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(&later), ids(&first));

    // ... and that is the text its first change writes.
    let _: EditorStateResult = call(
        &mut shell,
        "editor.command",
        json!({ "pageId": path, "command": { "type": "updateBlock", "blockId": first.blocks[1].id, "text": "gęś" } }),
    );
    assert_eq!(
        file(&fs, "/vault/journals/2026-12-01.md").as_deref(),
        Some("- Początek o 10:30, wtorek\n- gęś\n")
    );

    // Another day, not shown yet: a changed template is what it starts with from then on.
    let other = "journals/2026-12-02.md";
    let shown: PageDetail = call(&mut shell, "page.read", json!({ "pageId": other }));
    assert_eq!(shown.content, "- Początek o 10:37, środa\n- \n");
    fs.write_file(
        "/vault/templates/journal.md",
        "- Plan na {{weekday}}\n".as_bytes(),
        None,
    );
    shell.open_vault("/vault").unwrap();
    let shown: PageDetail = call(&mut shell, "page.read", json!({ "pageId": other }));
    assert_eq!(shown.content, "- Plan na środa\n");

    // The names follow the language the app speaks.
    let _: Value = call(
        &mut shell,
        "settings.set",
        json!({ "patch": { "language": "en" } }),
    );
    let shown: PageDetail = call(&mut shell, "page.read", json!({ "pageId": other }));
    assert_eq!(shown.content, "- Plan na Wednesday\n");
    assert_eq!(file(&fs, "/vault/journals/2026-12-02.md"), None);
}

#[test]
fn a_link_to_a_day_opens_it_without_making_its_note() {
    let (mut shell, fs, _clock) = make_shell();
    use_template(&mut shell, &fs, "- Plan dnia\n");
    let _ = shell.drain_events();

    let followed: PageFollowLinkResult = call(
        &mut shell,
        "page.followLink",
        json!({ "target": "2026-12-01", "fromPageId": "Plan.md" }),
    );
    assert_eq!(followed.page_id, "journals/2026-12-01.md");
    assert!(!followed.created);
    assert_eq!(file(&fs, "/vault/journals/2026-12-01.md"), None);
    assert!(shell.drain_events().is_empty());

    // The day opens as what it starts with.
    let page: PageDetail = call(
        &mut shell,
        "page.read",
        json!({ "pageId": followed.page_id }),
    );
    assert_eq!(page.unwritten, Some(true));
    assert_eq!(page.content, "- Plan dnia\n");

    // A day that has its note is that note.
    let followed: PageFollowLinkResult = call(
        &mut shell,
        "page.followLink",
        json!({ "target": "2026-12-06", "fromPageId": "Plan.md" }),
    );
    assert_eq!(followed.page_id, "journals/2026-12-06.md");
    assert!(!followed.created);
}

#[test]
fn a_ref_to_a_day_leads_to_the_day() {
    let (mut shell, fs, _clock) = make_shell();
    let before = journal_files(&fs);

    // Today is the top of the journal.
    let today = shell.resolve_open_ref("today", None, None, None).unwrap();
    assert_eq!(today.view, "journal");
    assert_eq!(today.date.as_deref(), Some("2026-12-07"));
    let today = shell
        .resolve_open_ref("2026-12-07", None, None, None)
        .unwrap();
    assert_eq!(today.view, "journal");

    // Any other day is its page, written or not, by date and by a phrase.
    let past = shell
        .resolve_open_ref("2026-12-01", None, None, None)
        .unwrap();
    assert_eq!(past.view, "page");
    assert_eq!(past.path, "journals/2026-12-01.md");
    assert_eq!(past.title, "2026-12-01");
    assert_eq!(past.date.as_deref(), Some("2026-12-01"));

    let yesterday = shell.resolve_open_ref("wczoraj", None, None, None).unwrap();
    assert_eq!(yesterday.view, "page");
    assert_eq!(yesterday.path, "journals/2026-12-06.md");

    let tomorrow = shell.resolve_open_ref("jutro", None, None, None).unwrap();
    assert_eq!(tomorrow.view, "page");
    assert_eq!(tomorrow.path, "journals/2026-12-08.md");

    assert_eq!(journal_files(&fs), before);
}

#[test]
fn a_ref_to_a_pdf_or_attachment_resolves_to_its_viewer() {
    let (mut shell, fs, _clock) = make_shell();
    fs.mkdir_p("/vault/zasoby");
    fs.mkdir_p("/vault/assets");
    fs.write_file("/vault/zasoby/Wykład żółwia.pdf", b"%PDF-1.4\n", None);
    fs.write_file("/vault/zasoby/zdjęcie.png", b"\x89PNG\r\n\x1a\n", None);
    fs.write_file(
        "/vault/assets/logo.svg",
        b"<svg xmlns=\"http://www.w3.org/2000/svg\"><circle r=\"10\"/></svg>",
        None,
    );
    fs.write_file(
        "/vault/zasoby/dane.geojson",
        b"{\"type\":\"FeatureCollection\"}",
        None,
    );
    fs.write_file("/vault/zasoby/kopia.7z", b"7z\xbc\xaf\x27\x1c", None);
    fs.write_file("/vault/Sejf.mdenc", b"BRL1-encrypted-stub", None);
    fs.write_file("/vault/Tajne.encrypted", b"MELD-encrypted-stub", None);
    fs.write_file(
        "/vault/Notatka.markdown",
        "- Zwykła notatka z rozszerzeniem .markdown: żółw\n".as_bytes(),
        None,
    );
    fs.write_file(
        "/vault/schemat.excalidraw.md",
        "- Zwykły tekst bez sceny rysunku\n".as_bytes(),
        None,
    );
    fs.write_file("/vault/zasoby/pusty.excalidraw", b"not-a-scene", None);
    fs.write_file("/vault/assets/zamknięty szkic.svg", b"<svg></svg>", None);
    let over_limit = vec![b' '; 16 * 1024 * 1024 + 1];
    fs.write_file("/vault/zasoby/ogromny.excalidraw", &over_limit, None);
    shell.open_vault("/vault").unwrap();
    let _: Value = call(
        &mut shell,
        "drawing.save",
        json!({ "name": "szkic", "width": 800.0, "height": 600.0, "elements": [] }),
    );

    let pdf = shell
        .resolve_open_ref("Wykład żółwia.pdf", None, None, None)
        .unwrap();
    assert_eq!(pdf.view, "pdf");
    assert_eq!(pdf.path, "zasoby/Wykład żółwia.pdf");

    let pdf_page = shell
        .resolve_open_ref("Wykład żółwia.pdf#page=3", None, None, None)
        .unwrap();
    assert_eq!(pdf_page.view, "pdf");
    assert_eq!(pdf_page.path, "zasoby/Wykład żółwia.pdf");
    assert_eq!(pdf_page.heading.as_deref(), Some("page=3"));

    let img = shell
        .resolve_open_ref("zdjęcie.png", None, None, None)
        .unwrap();
    assert_eq!(img.view, "attachments");
    assert_eq!(img.path, "zasoby/zdjęcie.png");

    // Plain SVG picture (even under assets/) goes to attachments; Excalidraw SVG goes to drawing.
    let plain_svg = shell
        .resolve_open_ref("logo.svg", None, None, None)
        .unwrap();
    assert_eq!(plain_svg.view, "attachments");
    assert_eq!(plain_svg.path, "assets/logo.svg");

    let drawing_svg = shell
        .resolve_open_ref("szkic.svg", None, None, None)
        .unwrap();
    assert_eq!(drawing_svg.view, "drawing");
    assert_eq!(drawing_svg.path, "assets/szkic.svg");

    // Arbitrary non-note extensions resolve to attachments.
    assert_eq!(
        shell
            .resolve_open_ref("dane.geojson", None, None, None)
            .unwrap()
            .view,
        "attachments"
    );
    assert_eq!(
        shell
            .resolve_open_ref("kopia.7z", None, None, None)
            .unwrap()
            .view,
        "attachments"
    );

    // Encrypted notes, `.markdown` notes and an `.excalidraw.md` without a drawing stay pages.
    assert_eq!(
        shell
            .resolve_open_ref("Sejf.mdenc", None, None, None)
            .unwrap()
            .view,
        "page"
    );
    assert_eq!(
        shell
            .resolve_open_ref("Tajne.encrypted", None, None, None)
            .unwrap()
            .view,
        "page"
    );
    assert_eq!(
        shell
            .resolve_open_ref("Notatka.markdown", None, None, None)
            .unwrap()
            .view,
        "page"
    );
    assert_eq!(
        shell
            .resolve_open_ref("schemat.excalidraw.md", None, None, None)
            .unwrap()
            .view,
        "page"
    );

    // A damaged drawing, and one the disk refuses, opens in the board, which says why it cannot be
    // read. One too large is a file like any other.
    assert!(fs.set_permissions("/vault/assets/zamknięty szkic.svg", false, true, false));
    for (name, view) in [
        ("pusty.excalidraw", "drawing"),
        ("zamknięty szkic.svg", "drawing"),
        ("ogromny.excalidraw", "attachments"),
    ] {
        let opened = shell.resolve_open_ref(name, None, None, None).unwrap();
        assert_eq!(opened.view, view, "{name}");
    }
}

/// A day's file that is there and cannot be read is no empty day: an edit would replace it.
#[test]
fn a_note_that_cannot_be_read_is_not_taken_for_an_empty_day() {
    let (mut shell, fs, _clock) = make_shell();
    let disk = "/vault/journals/2026-12-03.md";
    fs.write_file(disk, "- Ważne: gęślą jaźń\n".as_bytes(), None);
    shell.open_vault("/vault").unwrap();
    assert!(fs.set_permissions(disk, false, true, false));

    let path = "journals/2026-12-03.md";
    let err = fails(&mut shell, "page.read", json!({ "pageId": path }));
    assert_eq!(err.code, "not_found");
    let err = fails(&mut shell, "editor.open", json!({ "pageId": path }));
    assert_eq!(err.code, "not_found");
    let err = fails(
        &mut shell,
        "editor.command",
        json!({ "pageId": path, "command": { "type": "appendBlock", "text": "nadpisane" } }),
    );
    // An edit says why it wrote nothing: the file is there and cannot be read.
    assert_eq!(err.code, "io_error");

    assert!(fs.set_permissions(disk, true, true, false));
    assert_eq!(file(&fs, disk).as_deref(), Some("- Ważne: gęślą jaźń\n"));
}

/// Monday 2026-12-07 is the first day of ISO week 50. The notebook's weekly template is
/// `templates/weekly.md` unless its settings say otherwise.
#[test]
fn a_week_and_a_month_without_a_note_open_without_making_one() {
    let (mut shell, fs, _clock) = make_shell();
    fs.write_file(
        "/vault/templates/weekly.md",
        "- Tydzień {{week}}: {{date}} – {{end}}\n- \n".as_bytes(),
        None,
    );
    shell.open_vault("/vault").unwrap();
    let _ = shell.drain_events();
    let before = journal_files(&fs);

    // This week's note: where it will be, and nothing made by asking or by looking.
    let week: PeriodicOpenResult = call(&mut shell, "periodic.open", json!({ "period": "weekly" }));
    assert_eq!(week.page_id, "journals/2026-W50.md");
    assert!(!week.created);
    let page: PageDetail = call(&mut shell, "page.read", json!({ "pageId": week.page_id }));
    assert_eq!(page.unwritten, Some(true));
    assert_eq!(page.content, "- Tydzień 50: 2026-12-07 – 2026-12-13\n- \n");
    let _: PageBacklinksResult = call(
        &mut shell,
        "page.backlinks",
        json!({ "pageId": week.page_id }),
    );
    let listed: PeriodicListResult = call(&mut shell, "periodic.list", json!({}));
    assert!(!listed.current_weekly.exists);
    assert_eq!(journal_files(&fs), before);
    assert!(
        shell.drain_events().is_empty(),
        "opening a week's note is no change"
    );

    // Its first change writes it, from the week's template.
    let bullet = page.blocks[1].id.clone();
    let _: EditorStateResult = call(
        &mut shell,
        "editor.command",
        json!({ "pageId": week.page_id, "command": { "type": "updateBlock", "blockId": bullet, "text": "Przegląd: żółw" } }),
    );
    assert_eq!(
        file(&fs, "/vault/journals/2026-W50.md").as_deref(),
        Some("- Tydzień 50: 2026-12-07 – 2026-12-13\n- Przegląd: żółw\n")
    );
    let listed: PeriodicListResult = call(&mut shell, "periodic.list", json!({}));
    assert!(listed.current_weekly.exists);
    let page: PageDetail = call(&mut shell, "page.read", json!({ "pageId": week.page_id }));
    assert_eq!(page.unwritten, None);

    // A month by a day of it, with no template: an empty page, written by its source.
    let month: PeriodicOpenResult = call(
        &mut shell,
        "periodic.open",
        json!({ "period": "monthly", "date": "2027-01-15" }),
    );
    assert_eq!(month.page_id, "journals/2027-01.md");
    assert!(!month.created);
    let page: PageDetail = call(&mut shell, "page.read", json!({ "pageId": month.page_id }));
    assert_eq!(page.unwritten, Some(true));
    assert_eq!(page.content, "");
    assert_eq!(file(&fs, "/vault/journals/2027-01.md"), None);
    let page: PageDetail = call(
        &mut shell,
        "page.write",
        json!({ "pageId": month.page_id, "content": "- Styczeń: gęś\n" }),
    );
    assert_eq!(page.unwritten, None);
    assert_eq!(
        file(&fs, "/vault/journals/2027-01.md").as_deref(),
        Some("- Styczeń: gęś\n")
    );

    // A week's name that is not where that week's note goes is no page.
    let err = fails(
        &mut shell,
        "page.read",
        json!({ "pageId": "journals/2026-W99.md" }),
    );
    assert_eq!(err.code, "not_found");
}
