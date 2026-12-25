//! The `NotebookHost`'s dry run (`tst_extensions_host.cpp`; `brulion-cli extension check / run /
//! eval`): an extension's writes are computed with the same edits as real ones — a page replaced
//! or created, a line appended to a daily note (created from the journal template), a block's
//! text and status replaced — and kept in `dry_writes()`; nothing reaches the disk, `read()` and
//! later writes of the run see the computed texts, a stale block is still refused. And
//! `brulion.checkExtension` (`sandbox`): a page text loaded in an engine of its own, never nested.

mod common;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use brulion_extensions::notebookhost::{NotebookHost, Options};
use brulion_extensions::{Engine, Extension, Limits, Status, Variant, VariantExt};
use brulion_notebook::line_hash;
use common::nb::{Nb, nov_14, options_at};

const ZAKUPY: &str = "- [ ] mleko\n- [ ] chleb\r\n";

fn open(dry_run: bool) -> Nb {
    let nb = Nb::open(
        &[
            ("Zakupy.md", ZAKUPY),
            ("templates/Dziennik.md", "## Plan na {{date}}\n"),
            (
                ".brulion/config.json",
                "{\"journalTemplate\": \"templates/Dziennik.md\"}",
            ),
        ],
        options_at(nov_14(), dry_run),
    );
    nb.load_writer("t");
    nb
}

fn texts(v: &Variant) -> Vec<String> {
    v.to_string_list()
}

#[test]
fn check_extension_in_a_sandbox() {
    let nb = open(true);
    // A page that loads: what it registers; its top-level write is reported, not made.
    let r = nb.run_ok(
        r#"return brulion.checkExtension("Licznik", "---\ntags: [extension]\npermissions: [write]\n---\n```luau\nbrulion.write(\"Zakupy\", \"x\")\nprint(\"wczytane\")\nbrulion.command(\"ile\", function() return 1 end, { label = \"Ile\" })\nbrulion.view(\"lista\", function() return brulion.ui.text(\"x\") end)\nbrulion.on(\"save\", function() end)\n```\n")"#,
    );
    let report = r.value.clone();
    assert!(report.get("ok").to_bool());
    assert_eq!(report.get("id").to_qstring(), "licznik");
    assert_eq!(report.get("path").to_qstring(), "Licznik.md");
    assert_eq!(
        report.get("commands").to_list()[0]
            .get("label")
            .to_qstring(),
        "Ile"
    );
    assert_eq!(report.get("views").to_list().len(), 1);
    assert_eq!(texts(&report.get("hooks")), vec!["save"]);
    assert_eq!(texts(&report.get("printed")), vec!["wczytane"]);
    assert_eq!(
        report.get("writes").to_list()[0].get("path").to_qstring(),
        "Zakupy.md"
    );
    assert_eq!(nb.on_disk("Zakupy.md"), ZAKUPY);
    assert!(nb.engine.commands().is_empty()); // nothing stays registered
    // An error with the page's line; a page that is no extension; a check inside a check.
    let r = nb.run(
        r#"return brulion.checkExtension("Zły", "---\ntags: [extension]\n---\nTekst.\n\n```luau\nlocal = 1\n```")"#,
    );
    let report = r.value.clone();
    assert!(!report.get("ok").to_bool());
    assert_eq!(report.get("line").to_i64(), 7);
    let error = report.get("error").to_qstring();
    assert!(error.starts_with("Zły:7:"), "{error}");
    let r = nb.run(r#"return brulion.checkExtension("Zwykła", "```luau\nreturn 1\n```")"#);
    assert!(!r.value.get("ok").to_bool());
    assert!(!r.value.get("isExtension").to_bool());
    let r = nb.run_ok(
        r#"return brulion.checkExtension("Gniazdo", "tags:: extension\n\n```luau\nprint(brulion.checkExtension(\"Ptak\", \"tags:: extension\\n\\n```luau\\nreturn 1\\n```\").error)\n```")"#,
    );
    let printed = texts(&r.value.get("printed"));
    assert!(
        printed[0].contains("while another check runs"),
        "{}",
        printed.join("|")
    );
    // Top-level code that never ends: the check's own time limit.
    let r = nb.run_ok(
        r#"return brulion.checkExtension("Pętla", "tags:: extension\n\n```luau\nwhile true do end\n```")"#,
    );
    assert_eq!(r.value.get("status").to_qstring(), "timeout");
}

#[test]
fn writes_are_computed_not_made() {
    let nb = open(true);
    // brulion.write of an existing page and of a new one; later reads of the run see them.
    let r = nb.run_ok(
        r#"brulion.write("Zakupy", "- [x] mleko\n"); brulion.write("Nowa strona", "Żółw\n"); return brulion.read("Zakupy") .. brulion.read("Nowa strona")"#,
    );
    assert_eq!(r.value.to_qstring(), "- [x] mleko\nŻółw\n");
    {
        let host = nb.host.borrow();
        let writes = host.dry_writes();
        assert_eq!(writes.len(), 2);
        assert_eq!(writes[0].path, "Zakupy.md");
        assert!(writes[0].existed);
        assert_eq!(writes[0].before, ZAKUPY);
        assert_eq!(writes[1].path, "Nowa strona.md");
        assert!(!writes[1].existed);
        assert_eq!(writes[1].after, "Żółw\n");
    }
    // Written again: still one entry, its newest text.
    nb.run_ok(r#"brulion.write("Nowa strona", "Ćma\n")"#);
    {
        let host = nb.host.borrow();
        let writes = host.dry_writes();
        assert_eq!(writes.len(), 2);
        assert_eq!(writes[1].after, "Ćma\n");
    }
    assert_eq!(nb.on_disk("Zakupy.md"), ZAKUPY);
    assert_eq!(nb.on_disk("Nowa strona.md"), "<missing>");
}

#[test]
fn journal_from_its_template() {
    let nb = open(true);
    nb.run_ok(
        r#"brulion.appendToJournal(brulion.today(), "- pierwsza"); brulion.appendToJournal(brulion.today(), "- druga")"#,
    );
    let host = nb.host.borrow();
    let writes = host.dry_writes();
    assert_eq!(writes.len(), 1);
    assert_eq!(writes[0].path, "journals/2026-11-14.md");
    assert!(!writes[0].existed);
    assert_eq!(
        writes[0].after,
        "## Plan na 2026-11-14\n- pierwsza\n- druga\n"
    );
    assert_eq!(nb.on_disk("journals/2026-11-14.md"), "<missing>");
}

#[test]
fn blocks_replaced_and_stale() {
    let nb = open(true);
    let r = nb.run_ok(
        r#"local t = brulion.blocks({ page = "Zakupy" })[2]; brulion.replaceBlock(t.ref, t.text, "x"); return t.ref"#,
    );
    let reference = r.value.to_qstring();
    {
        let host = nb.host.borrow();
        let writes = host.dry_writes();
        assert_eq!(writes.len(), 1);
        assert!(
            writes[0].after.starts_with("- [ ] mleko\n- [x] chleb"),
            "{}",
            writes[0].after
        );
        assert!(writes[0].after.ends_with("\r\n")); // the line's own ending stays
    }
    // The same ref after the computed change: the block changed, so it is stale.
    let r = nb.run(&format!(r#"brulion.replaceBlock("{reference}", "bułki")"#));
    assert_eq!(r.status, Status::Error);
    assert!(r.error.contains("stale"), "{}", r.error);
    assert_eq!(nb.on_disk("Zakupy.md"), ZAKUPY);
}

#[test]
fn refs_name_notes_only() {
    // A block's ref names a note of the notebook. Whatever a script makes of one — the path of
    // another file in the notebook's folder (a git repository's configuration, the notebook's
    // own, a file among the attachments), with the right hash for its line or with none —
    // brulion.replaceBlock reads and writes nothing but notes. (An extension allowed to change
    // notes must not reach .git/config, where a line is a command git runs.)
    let nb = open(true);
    let others: [(&str, &str); 3] = [
        (".git/config", "[core]\n\trepositoryformatversion = 0\n"),
        (
            ".brulion/config.json",
            "{\"journalTemplate\": \"templates/Dziennik.md\"}",
        ),
        ("assets/dane.csv", "a;b\n1;2\n"),
    ];
    for (path, content) in others {
        assert!(nb.fs.write_file(
            &format!("{}/{path}", common::nb::ROOT),
            content.as_bytes(),
            None
        ));
    }
    // A host that really writes, as the app's, and the dry run of the command line.
    let real = Rc::new(RefCell::new(NotebookHost::new(
        nb.vault.clone(),
        nb.index.clone(),
        Options {
            update_index: true,
            ..options_at(nov_14(), false)
        },
    )));
    let writing = Engine::new();
    writing
        .start(
            real.clone(),
            Limits {
                timeout_ms: 5000,
                memory_bytes: 64 << 20,
            },
        )
        .expect("the engine starts");
    let mut e = Extension::new("t", "");
    e.permissions = vec!["write".into()];
    assert!(writing.load(&e).ok());
    let eval = |engine: &Engine, code: &str| engine.evaluate("t", code, "test");
    for (path, content) in others {
        let hash = line_hash(content.split('\n').next().unwrap_or(""));
        let refs = [
            format!("{path}#L1"),
            format!("{path}#L1@"),
            format!("{path}#L1@{hash}"),
            format!("Zakupy.md/../{path}#L1@{hash}"),
            format!("./{path}#L2"),
        ];
        for reference in refs {
            let code = format!(r#"return brulion.replaceBlock("{reference}", "zmienione")"#);
            for engine in [&writing, &nb.engine] {
                let r = eval(engine, &code);
                assert_eq!(r.status, Status::Error, "{reference}");
                assert!(
                    r.error.contains(&format!(
                        "brulion.replaceBlock: not a block reference: {reference}"
                    )),
                    "{}",
                    r.error
                );
            }
            assert_eq!(nb.on_disk(path), content);
        }
    }
    assert!(nb.host.borrow().dry_writes().is_empty());
    // A page that is not there (deleted since, or never there): stale, as before.
    let r = eval(
        &writing,
        r#"return brulion.replaceBlock("Nie ma.md#L1@00000000", "x")"#,
    );
    assert!(
        r.error
            .contains("brulion.replaceBlock: stale: the page is gone"),
        "{}",
        r.error
    );
    // A note's line without its hash is not a ref a block had: nothing is written over a line
    // the script did not see.
    let r = eval(
        &writing,
        r#"return brulion.replaceBlock("Zakupy.md#L1", "x")"#,
    );
    assert!(
        r.error
            .contains("brulion.replaceBlock: not a block reference: Zakupy.md#L1"),
        "{}",
        r.error
    );
    assert_eq!(nb.on_disk("Zakupy.md"), ZAKUPY);
    // And the ref a block has still works: the real host writes the file.
    let r = eval(
        &writing,
        r#"local t = brulion.blocks({ page = "Zakupy" })[1]; return brulion.replaceBlock(t.ref, "kefir")"#,
    );
    assert!(r.ok(), "{}", r.error);
    assert_eq!(nb.on_disk("Zakupy.md"), "- [ ] kefir\n- [ ] chleb\r\n");
    assert_eq!(
        r.value.to_qstring(),
        format!("Zakupy.md#L1@{}", line_hash("- [ ] kefir"))
    );

    // The same for names: brulion.read and brulion.blocks know notes only, and brulion.write
    // makes pages — a name's leading dots and ".." are taken out, so the page lands beside those
    // files, never on them and never outside the notebook.
    let r = eval(
        &writing,
        r#"return tostring(brulion.read(".git/config")) .. tostring(brulion.read(".brulion/config.json")) ..  tostring(brulion.read("assets/dane.csv")) .. #brulion.blocks({ page = ".git/config" })"#,
    );
    assert!(r.ok(), "{}", r.error);
    assert_eq!(r.value.to_qstring(), "nilnilnil0");
    let r = eval(
        &writing,
        r#"brulion.write(".git/config", "x") brulion.write(".brulion/config.json", "x") brulion.write("../../Poza", "x") return true"#,
    );
    assert!(r.ok(), "{}", r.error);
    for (path, content) in others {
        assert_eq!(nb.on_disk(path), content);
    }
    assert_eq!(nb.on_disk("git/config.md"), "x");
    assert_eq!(nb.on_disk("brulion/config.json.md"), "x");
    // Nothing outside the notebook and its device state.
    for file in nb.fs.files_below("/tmp") {
        assert!(!file.contains("Poza.md") || file.contains("/v/"), "{file}");
    }
    assert_eq!(nb.fs.file("/tmp/t/Poza.md"), None);
    assert_eq!(nb.fs.file("/tmp/Poza.md"), None);
}

/// Runs `code` while somebody else gives the page at `path` the text `theirs`, between the
/// extension's reading of it and its write.
fn run_while_written(
    nb: &Nb,
    code: &str,
    path: &str,
    theirs: &str,
) -> brulion_extensions::CallResult {
    let (fs, file) = (nb.fs.clone(), format!("{}/{path}", common::nb::ROOT));
    let text = theirs.to_owned();
    let write = Arc::new(move || assert!(fs.write_file(&file, text.as_bytes(), None)));
    nb.fs
        .refuse_replaces(Some(path), 1, true, "in use", Some(write));
    let result = nb.run(code);
    nb.fs.refuse_replaces(None, 0, false, "", None);
    result
}

#[test]
fn a_line_added_while_the_page_is_written_keeps_both() {
    let nb = open(false);
    let typed = "- [ ] mleko\n- [ ] chleb\r\n- [ ] żółty ser\r\n";
    let r = run_while_written(
        &nb,
        r#"brulion.appendToPage("Zakupy", "- [ ] jabłka")"#,
        "Zakupy.md",
        typed,
    );
    assert!(r.ok(), "{}", r.error);
    assert_eq!(
        nb.on_disk("Zakupy.md"),
        format!("{typed}- [ ] jabłka\n"),
        "what was typed meanwhile stays"
    );

    nb.run_ok(r#"brulion.appendToJournal("2026-11-14", "- rano")"#);
    let day = "journals/2026-11-14.md";
    let typed = format!("{}- południe\n", nb.on_disk(day));
    let r = run_while_written(
        &nb,
        r#"brulion.appendToJournal("2026-11-14", "- wieczór")"#,
        day,
        &typed,
    );
    assert!(r.ok(), "{}", r.error);
    assert_eq!(nb.on_disk(day), format!("{typed}- wieczór\n"));
}

#[test]
fn an_edit_of_a_block_never_takes_back_what_was_written_meanwhile() {
    for edit in [
        r#"brulion.setTask(t.ref, "x")"#,
        r#"brulion.replaceBlock(t.ref, "kefir")"#,
        r#"brulion.insertBlock(t.ref, "- [ ] masło")"#,
        r#"brulion.setProperty(t.ref, "ile", "2")"#,
        "brulion.removeBlock(t.ref)",
        "brulion.removeLine(t.ref)",
    ] {
        let nb = open(false);
        let typed = "- [ ] mleko\n- [ ] chleb\r\n- [ ] żółty ser\r\n";
        let r = run_while_written(
            &nb,
            &format!(r#"local t = brulion.blocks({{ page = "Zakupy" }})[1]; return {edit}"#),
            "Zakupy.md",
            typed,
        );
        assert!(
            r.error
                .contains("stale: the page changed meanwhile (Zakupy.md)"),
            "{edit}: {:?}",
            r
        );
        assert_eq!(nb.on_disk("Zakupy.md"), typed, "{edit}");
    }
}

/// A day whose page the user encrypted: an extension has no key, so its addition is refused by
/// name, in a real run and a dry one, and no plain page appears.
#[test]
fn an_encrypted_day_takes_nothing_from_an_extension() {
    for dry_run in [false, true] {
        let nb = Nb::open(
            &[
                ("journals/2026-11-14.mdenc", "{}"),
                ("templates/journal.md", "## {{date}}\n"),
            ],
            options_at(nov_14(), dry_run),
        );
        nb.load_writer("t");
        let refused = nb.run(r#"brulion.appendToJournal("2026-11-14", "- tajne")"#);
        assert_ne!(refused.status, Status::Ok, "{dry_run}");
        assert!(
            refused.error.contains(
                "the daily note of 2026-11-14 is encrypted (journals/2026-11-14.mdenc): nothing \
                 was written"
            ),
            "{}",
            refused.error
        );
        assert!(nb.host.borrow().dry_writes().is_empty());
        let days = nb.fs.files_below(&format!("{}/journals", common::nb::ROOT));
        assert_eq!(days, ["2026-11-14.mdenc"]);
        nb.run_ok(r#"brulion.appendToJournal("2026-11-15", "- jawne")"#);
    }
}

/// A page is found by its path whatever stands in it (docs/EXTENSIONS.md: every function that takes
/// a page takes a path, as `brulion.pages({ paths = true })` gives them): a `#` in a folder's name
/// is no heading of a link there, and another page of the same title is not taken for it.
#[test]
fn a_page_is_found_by_its_path() {
    let nb = Nb::open(
        &[
            ("Bieg.md", "a\n"),
            ("C# i ja/Bieg.md", "---\nrok: 2026\n---\nb\n"),
            (" X/Bieg.md", "c\n"),
        ],
        options_at(nov_14(), false),
    );
    let host = nb.host.borrow();
    assert_eq!(host.path_of("C# i ja/Bieg.md"), "C# i ja/Bieg.md");
    assert_eq!(host.path_of("Bieg.md"), "Bieg.md");
    assert_eq!(host.path_of(" X/Bieg.md"), " X/Bieg.md");
    assert_eq!(host.path_of(" Bieg.md "), "Bieg.md");
    assert_eq!(host.path_of("Bieg"), "Bieg.md");
    // A link with a heading stays a link.
    assert_eq!(host.path_of("Bieg#Plan"), "Bieg.md");
}

#[test]
fn an_encrypted_day_is_refused_before_the_write_is_counted() {
    let nb = Nb::open(
        &[("journals/2026-11-14.mdenc", "{}")],
        options_at(nov_14(), false),
    );
    nb.load_writer("t");
    let asked = std::rc::Rc::new(std::cell::Cell::new(0));
    let count = std::rc::Rc::clone(&asked);
    nb.host.borrow_mut().on_may_write = Some(Box::new(move |_, _| {
        count.set(count.get() + 1);
        Ok(())
    }));
    for _ in 0..10 {
        let refused = nb.run(r#"brulion.appendToJournal("2026-11-14", "- tajne")"#);
        assert!(refused.error.contains("is encrypted"), "{}", refused.error);
    }
    assert_eq!(asked.get(), 0);
    let days = nb.fs.files_below(&format!("{}/journals", common::nb::ROOT));
    assert_eq!(days, ["2026-11-14.mdenc"]);
}
