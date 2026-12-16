//! End-to-end flows of [`ReplaceSession`] on an in-memory vault: replace across several notes with
//! Polish names and CRLF line endings, undo after an external edit (never clobbered), literal
//! search of regex metacharacters next to Polish letters, case / diacritics / whole-word options,
//! notes the replace must never touch (`.mdenc` ciphertext, drawings, hidden, conflict copies,
//! invalid UTF-8), an empty vault, sliced progress, and cancellation.

use std::sync::Arc;

use brulion_app_workspace_ops::replacesession::{ReplaceEvent, ReplaceRowKind, ReplaceSession};
use brulion_notebook::WorkerPool;
use brulion_vault::{ChangeSource, MemFs, SystemClock, Vault};

const ROOT: &str = "/skrytka";

struct Fixture {
    fs: Arc<MemFs>,
    vault: Vault,
}

impl Fixture {
    fn new(files: &[(&str, &[u8])]) -> Self {
        let fs = Arc::new(MemFs::new());
        fs.mkdir_p(ROOT);
        for (path, bytes) in files {
            let abs = format!("{ROOT}/{path}");
            if let Some(slash) = abs.rfind('/') {
                fs.mkdir_p(&abs[..slash]);
            }
            assert!(fs.write_file(&abs, bytes, None), "seed {path}");
        }
        let mut vault = Vault::new(
            ROOT,
            &format!("{ROOT}-state"),
            fs.clone(),
            Arc::new(SystemClock),
        );
        vault.open().expect("open vault");
        let _ = vault.take_events();
        Self { fs, vault }
    }

    /// Raw bytes on the disk, not through the vault.
    fn bytes(&self, path: &str) -> Option<Vec<u8>> {
        self.fs.file(&format!("{ROOT}/{path}"))
    }

    /// An edit made by someone else (sync, another app): straight to the disk.
    fn external_write(&self, path: &str, bytes: &[u8]) {
        assert!(self.fs.write_file(&format!("{ROOT}/{path}"), bytes, None));
    }

    fn scan(&self, session: &mut ReplaceSession) {
        session.scan_now(Some(&self.vault), WorkerPool::default(), None, &mut || {
            false
        });
        while session.scanning() {
            session.on_slice_timer(None, &mut || false);
        }
    }

    /// Applies and runs every slice; returns the `Applied` event's fields.
    fn apply(&mut self, session: &mut ReplaceSession) -> Applied {
        let _ = session.take_events();
        assert!(session.apply(Some(&mut self.vault), &mut || false));
        while session.applying() {
            session.on_slice_timer(Some(&mut self.vault), &mut || false);
        }
        applied(&session.take_events())
    }

    /// Undoes and runs every slice; returns `(restored, left)`.
    fn undo(&mut self, session: &mut ReplaceSession, token: u64) -> (usize, Vec<String>) {
        let _ = session.take_events();
        assert!(session.undo(Some(&mut self.vault), token, &mut || false));
        while session.applying() {
            session.on_slice_timer(Some(&mut self.vault), &mut || false);
        }
        undone(&session.take_events())
    }
}

#[derive(Debug)]
struct Applied {
    token: u64,
    hits: usize,
    files: usize,
    changed: Vec<String>,
    failed: Vec<String>,
}

fn applied(events: &[ReplaceEvent]) -> Applied {
    let found: Vec<Applied> = events
        .iter()
        .filter_map(|e| match e {
            ReplaceEvent::Applied {
                token,
                hits,
                files,
                changed,
                failed,
            } => Some(Applied {
                token: *token,
                hits: *hits,
                files: *files,
                changed: changed.clone(),
                failed: failed.clone(),
            }),
            _ => None,
        })
        .collect();
    assert_eq!(found.len(), 1, "exactly one Applied event: {events:?}");
    found.into_iter().next().unwrap()
}

fn undone(events: &[ReplaceEvent]) -> (usize, Vec<String>) {
    let found: Vec<(usize, Vec<String>)> = events
        .iter()
        .filter_map(|e| match e {
            ReplaceEvent::Undone { restored, left } => Some((*restored, left.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(found.len(), 1, "exactly one Undone event: {events:?}");
    found.into_iter().next().unwrap()
}

fn session_for(query: &str, replacement: &str) -> ReplaceSession {
    let mut session = ReplaceSession::new();
    session.set_query(query);
    session.set_replacement(replacement);
    session
}

fn hit_texts(session: &ReplaceSession) -> Vec<(String, String)> {
    session
        .rows()
        .into_iter()
        .filter(|r| r.kind == ReplaceRowKind::Hit)
        .map(|r| (r.path, r.matched))
        .collect()
}

// ---- Several notes, CRLF, Polish names; undo after an external edit -----------------------------

const LAKA: &[u8] = b"# \xc5\x81\xc4\x85ka\r\n- \xc5\xbc\xc3\xb3\xc5\x82w na \xc5\x82\xc4\x85ce\r\n- bez zmian: \xc4\x85\xc4\x87\xc4\x99\xc5\x82\xc5\x84\xc3\xb3\xc5\x9b\xc5\xba\xc5\xbc\r\n";

#[test]
fn replace_across_polish_notes_keeps_crlf_and_untouched_bytes_then_undo_spares_external_edit() {
    // Ending without a newline, mixed LF / CRLF, a trailing space, a tab and a BOM-less emoji:
    // every byte outside the hits must survive the replace and the undo.
    let zrodla = "- Żółw\tpije\r\n- ŻÓŁW \r\n\n- żółwie jajo 🐢".as_bytes();
    let notatka = "Żółw na początku.\r\nKoniec bez nowej linii: żółw".as_bytes();
    let bez = "- nic tu nie ma: zolw bez ogonków? nie, bo diakrytyki są ważne\r\n".as_bytes();
    let mut fx = Fixture::new(&[
        ("Łąka.md", LAKA),
        ("Notatki/Źródła.md", zrodla),
        ("Sejf/Notatka żółw.md", notatka),
        ("Bez trafień.md", bez),
    ]);
    let mut session = session_for("żółw", "jeż");
    session.set_match_diacritics(true);
    fx.scan(&mut session);

    assert_eq!(session.file_count(), 3);
    assert_eq!(session.hit_count(), 1 + 3 + 2);
    assert_eq!(session.skipped_notes(), 0);
    let titles: Vec<(String, String)> = session
        .rows()
        .into_iter()
        .filter(|r| r.kind == ReplaceRowKind::File)
        .map(|r| (r.title, r.folder))
        .collect();
    assert!(titles.contains(&("Źródła".to_owned(), "Notatki".to_owned())));
    assert!(titles.contains(&("Notatka żółw".to_owned(), "Sejf".to_owned())));
    assert!(titles.contains(&("Łąka".to_owned(), String::new())));
    // Line numbers count CRLF lines once.
    let laka_hit = session
        .rows()
        .into_iter()
        .find(|r| r.kind == ReplaceRowKind::Hit && r.path == "Łąka.md")
        .unwrap();
    assert_eq!(laka_hit.line, 2);
    assert_eq!(laka_hit.matched, "żółw");
    assert!(!laka_hit.after.contains('\r'), "{:?}", laka_hit.after);

    let done = fx.apply(&mut session);
    assert_eq!(done.hits, 6);
    assert_eq!(done.files, 3);
    assert!(
        done.changed.is_empty() && done.failed.is_empty(),
        "{done:?}"
    );
    assert_eq!(
        fx.bytes("Notatki/Źródła.md").unwrap(),
        "- jeż\tpije\r\n- jeż \r\n\n- jeżie jajo 🐢".as_bytes()
    );
    assert_eq!(
        fx.bytes("Sejf/Notatka żółw.md").unwrap(),
        "jeż na początku.\r\nKoniec bez nowej linii: jeż".as_bytes()
    );
    assert_eq!(
        fx.bytes("Łąka.md").unwrap(),
        "# Łąka\r\n- jeż na łące\r\n- bez zmian: ąćęłńóśźż\r\n".as_bytes()
    );
    assert_eq!(fx.bytes("Bez trafień.md").unwrap(), bez);

    // Someone else edits one of the replaced notes before the undo.
    let external =
        "- jeż\tpije\r\n- jeż \r\n\n- jeżie jajo 🐢\r\n- dopisane z telefonu: źdźbło".as_bytes();
    fx.external_write("Notatki/Źródła.md", external);

    assert!(session.can_undo(done.token, true));
    let (restored, left) = fx.undo(&mut session, done.token);
    assert_eq!(restored, 2);
    assert_eq!(left, vec!["Notatki/Źródła.md".to_owned()]);
    // The external edit is never clobbered; the others are back byte for byte (CRLF included).
    assert_eq!(fx.bytes("Notatki/Źródła.md").unwrap(), external);
    assert_eq!(fx.bytes("Sejf/Notatka żółw.md").unwrap(), notatka);
    assert_eq!(fx.bytes("Łąka.md").unwrap(), LAKA);
    assert_eq!(fx.bytes("Bez trafień.md").unwrap(), bez);

    // An undo happens once: the same token no longer undoes anything.
    assert!(!session.can_undo(done.token, true));
    assert!(!session.undo(Some(&mut fx.vault), done.token, &mut || false));
}

#[test]
fn an_edit_between_scan_and_apply_is_reported_and_left_alone() {
    let mut fx = Fixture::new(&[
        ("Gęś.md", "- gęś i gęsi\r\n".as_bytes()),
        ("Kaczka.md", "- kaczka i gęś\r\n".as_bytes()),
    ]);
    let mut session = session_for("gęś", "łabędź");
    session.set_match_diacritics(true);
    session.set_whole_word(true);
    fx.scan(&mut session);
    assert_eq!(session.hit_count(), 2);

    let edited = "- gęś, gęś, gęś — zmienione gdzie indziej\r\n".as_bytes();
    fx.external_write("Gęś.md", edited);

    let done = fx.apply(&mut session);
    assert_eq!(done.changed, vec!["Gęś.md".to_owned()]);
    assert!(done.failed.is_empty());
    assert_eq!(done.files, 1);
    assert_eq!(done.hits, 1);
    assert_eq!(fx.bytes("Gęś.md").unwrap(), edited);
    assert_eq!(
        fx.bytes("Kaczka.md").unwrap(),
        "- kaczka i łabędź\r\n".as_bytes()
    );
}

#[test]
fn undo_does_not_recreate_a_note_deleted_meanwhile() {
    let mut fx = Fixture::new(&[
        ("Ćma.md", "- ćma nocą\n".as_bytes()),
        ("Inna ćma.md", "- druga ćma\n".as_bytes()),
    ]);
    let mut session = session_for("ćma", "motyl");
    session.set_match_diacritics(true);
    fx.scan(&mut session);
    let done = fx.apply(&mut session);
    assert_eq!(done.files, 2);

    assert!(fx.vault.remove("Ćma.md", ChangeSource::External));
    assert!(fx.bytes("Ćma.md").is_none());

    let (restored, left) = fx.undo(&mut session, done.token);
    assert_eq!(restored, 1);
    assert_eq!(left, vec!["Ćma.md".to_owned()]);
    assert!(fx.bytes("Ćma.md").is_none(), "undo must not bring it back");
    assert_eq!(fx.bytes("Inna ćma.md").unwrap(), "- druga ćma\n".as_bytes());
}

// ---- Regex metacharacters are literal; Polish case, diacritics and word boundaries -------------

#[test]
fn regex_metacharacters_next_to_polish_letters_are_matched_and_replaced_literally() {
    let text = "- wzór: (ż+ł)?.*[ą]$ ^start \\d{2} | a|b\r\n- (ż+ł) bez reszty\r\n- żł żżł ż+ł\r\n";
    let mut fx = Fixture::new(&[("Wzory.md", text.as_bytes())]);

    // Every metacharacter of a regex is a plain character here.
    let mut session = session_for("(ż+ł)?.*[ą]$", "$1 \\0 ${x}");
    session.set_match_diacritics(true);
    fx.scan(&mut session);
    assert_eq!(session.hit_count(), 1);
    assert_eq!(
        hit_texts(&session),
        vec![("Wzory.md".to_owned(), "(ż+ł)?.*[ą]$".to_owned())]
    );

    // "(ż+ł)" is found twice; "ż+ł" alone would also find the third line's literal "ż+ł".
    let mut groups = session_for("(ż+ł)", "[grupa]");
    groups.set_match_diacritics(true);
    fx.scan(&mut groups);
    assert_eq!(groups.hit_count(), 2);
    let mut plus = session_for("ż+ł", "x");
    plus.set_match_diacritics(true);
    fx.scan(&mut plus);
    assert_eq!(plus.hit_count(), 3, "no regex: '+' never repeats 'ż'");

    for (query, hits) in [
        ("^start", 1),
        ("\\d{2}", 1),
        ("a|b", 1),
        (".*", 1),
        ("$", 1),
    ] {
        let mut s = session_for(query, "_");
        s.set_match_diacritics(true);
        fx.scan(&mut s);
        assert_eq!(s.hit_count(), hits, "query {query:?}");
    }

    // The replacement is inserted as typed: no "$1" capture expansion, no escapes.
    let done = fx.apply(&mut session);
    assert_eq!(done.hits, 1);
    assert_eq!(
        fx.bytes("Wzory.md").unwrap(),
        "- wzór: $1 \\0 ${x} ^start \\d{2} | a|b\r\n- (ż+ł) bez reszty\r\n- żł żżł ż+ł\r\n"
            .as_bytes()
    );
}

#[test]
fn polish_case_diacritics_and_whole_word_options() {
    let text = "Łąka ŁĄKA łąka łąkach Łąkowa łaka\nŻaba ŻABA żaba zaba żabą\n";
    let fx = Fixture::new(&[("Słownik.md", text.as_bytes())]);
    let count = |query: &str, case: bool, diacritics: bool, word: bool| {
        let mut s = session_for(query, "");
        s.set_match_case(case);
        s.set_match_diacritics(diacritics);
        s.set_whole_word(word);
        fx.scan(&mut s);
        let matched: Vec<String> = hit_texts(&s).into_iter().map(|(_, m)| m).collect();
        (s.hit_count(), matched)
    };

    // Case folding of Polish capitals ("Ł"/"ł", "Ą"/"ą", "Ż"/"ż").
    assert_eq!(
        count("łąka", false, true, true),
        (3, vec!["Łąka".into(), "ŁĄKA".into(), "łąka".into()])
    );
    assert_eq!(count("łąka", true, true, true), (1, vec!["łąka".into()]));
    assert_eq!(count("ŁĄKA", true, true, true), (1, vec!["ŁĄKA".into()]));
    // Whole word: Polish letters are word characters ("łąk" is no word in "łąkach").
    assert_eq!(count("łąk", false, true, true).0, 0);
    assert_eq!(count("łąk", false, true, false).0, 5);
    // Diacritics off: "laka" finds every form, "łaka" (no ogonek) too; on: only exact letters.
    let laka = count("laka", false, false, true);
    assert_eq!(laka.0, 4, "{laka:?}");
    assert_eq!(count("laka", false, true, true).0, 0);
    assert_eq!(count("łaka", false, true, true), (1, vec!["łaka".into()]));
    // "żabą" folds to "zaba" too.
    assert_eq!(count("zaba", false, false, true).0, 5);
    assert_eq!(count("żaba", false, true, true).0, 3);
    assert_eq!(count("ŻABA", true, true, true), (1, vec!["ŻABA".into()]));
    // "żabą" ends with "ą": whole word "żaba" with diacritics on does not take it.
    assert_eq!(count("żabą", false, true, true), (1, vec!["żabą".into()]));
}

#[test]
fn decomposed_polish_letters_are_one_letter_and_replaced_whole() {
    // "żółw" written with combining marks (z + U+0307, o + U+0301; "ł" has no decomposition):
    // the match must cover the whole letters, marks included.
    let decomposed = "- z\u{307}o\u{301}łw w trawie\r\n";
    let mut fx = Fixture::new(&[("Rozłożone.md", decomposed.as_bytes())]);
    let mut session = session_for("żółw", "jeż");
    session.set_match_diacritics(true);
    fx.scan(&mut session);
    assert_eq!(session.hit_count(), 1);
    let done = fx.apply(&mut session);
    assert_eq!(done.hits, 1);
    assert_eq!(
        fx.bytes("Rozłożone.md").unwrap(),
        "- jeż w trawie\r\n".as_bytes(),
        "no orphaned combining mark may stay behind"
    );
    let (restored, left) = fx.undo(&mut session, done.token);
    assert_eq!((restored, left.len()), (1, 0));
    assert_eq!(fx.bytes("Rozłożone.md").unwrap(), decomposed.as_bytes());
}

// ---- Notes the replace never touches ------------------------------------------------------------

#[test]
fn encrypted_drawing_hidden_conflict_and_invalid_notes_are_never_written() {
    // The `.mdenc` hint is plaintext JSON that holds the query: the ciphertext file must stay
    // byte for byte as it is.
    let mdenc = br#"{"version":"2.0","hint":"zolw","encodedData":"zolwzolwzolw=="}"#;
    let invalid_utf8: &[u8] = b"- zolw \xff\xfe niepoprawny UTF-8\n";
    let files: Vec<(&str, &[u8])> = vec![
        ("Jawna.md", b"- zolw\n"),
        ("Sejf/Tajna.mdenc", mdenc),
        ("Sejf/Stara.encrypted", mdenc),
        ("Rysunek.excalidraw.md", b"zolw w rysunku\n"),
        (".ukryte/Notatka.md", b"zolw ukryty\n"),
        (
            "Plan.sync-conflict-20261216-120000-ABCDEFG.md",
            b"zolw w kopii\n",
        ),
        ("Plan.conflict-laptop-1765880000.md", b"zolw w kopii\n"),
        ("Zepsuta.md", invalid_utf8),
        ("obraz.txt", b"zolw w tekscie\n"),
    ];
    let mut fx = Fixture::new(&files);
    let mut session = session_for("zolw", "ŻÓŁW");
    fx.scan(&mut session);
    assert_eq!(session.file_count(), 1, "{:?}", session.rows());
    assert_eq!(session.hit_count(), 1);
    assert_eq!(session.skipped_notes(), 1, "the invalid UTF-8 note is told");

    let done = fx.apply(&mut session);
    assert_eq!(done.files, 1);
    assert_eq!(fx.bytes("Jawna.md").unwrap(), "- ŻÓŁW\n".as_bytes());
    for (path, bytes) in &files[1..] {
        assert_eq!(
            fx.bytes(path).unwrap(),
            *bytes,
            "{path} must stay untouched"
        );
    }
}

#[test]
fn an_empty_vault_or_empty_query_applies_nothing() {
    let mut fx = Fixture::new(&[]);
    let mut session = session_for("żółw", "jeż");
    fx.scan(&mut session);
    assert!(!session.scanning());
    assert_eq!(
        (
            session.file_count(),
            session.hit_count(),
            session.row_count()
        ),
        (0, 0, 0)
    );
    assert_eq!(session.scan_progress(), 0.0);
    assert!(!session.apply(Some(&mut fx.vault), &mut || false));
    assert!(!session.applying());

    // A query of line breaks only becomes spaces, and nothing is ticked without a scan.
    let mut blank = ReplaceSession::new();
    blank.set_query("\r\n");
    assert_eq!(blank.query(), "  ");
    blank.set_replacement("a\nb");
    assert_eq!(blank.replacement(), "a b");
    assert!(!blank.apply(Some(&mut fx.vault), &mut || false));

    // No vault: a scan does nothing, apply refuses.
    let mut closed = session_for("x", "y");
    closed.scan_now(None, WorkerPool::default(), None, &mut || false);
    assert!(!closed.scanning());
    assert!(!closed.apply(None, &mut || false));
}

// ---- Sliced progress and cancellation -----------------------------------------------------------

#[test]
fn sliced_apply_and_undo_report_progress_one_file_per_slice() {
    let names = ["Źdźbło 1.md", "Źdźbło 2.md", "Źdźbło 3.md", "Źdźbło 4.md"];
    let files: Vec<(&str, &[u8])> = names
        .iter()
        .map(|n| (*n, "- źdźbło trawy\r\n".as_bytes()))
        .collect();
    let mut fx = Fixture::new(&files);
    let mut session = session_for("źdźbło", "kłos");
    session.set_match_diacritics(true);
    fx.scan(&mut session);
    assert_eq!(session.ticked_files(), 4);
    // Leave one whole file out.
    session.set_file_ticked("Źdźbło 3.md", false);
    assert_eq!(session.ticked_files(), 3);

    let _ = session.take_events();
    assert!(session.apply(Some(&mut fx.vault), &mut || true));
    assert!(session.applying());
    assert!(session.slices_active());
    let mut progress = vec![session.apply_progress()];
    let mut events = session.take_events();
    assert!(events.contains(&ReplaceEvent::StartSliceTimer));
    assert!(events.contains(&ReplaceEvent::SaveOpenEditorsRequested));
    // A second apply while one runs is refused.
    assert!(!session.apply(Some(&mut fx.vault), &mut || true));
    while session.applying() {
        session.on_slice_timer(Some(&mut fx.vault), &mut || true);
        progress.push(session.apply_progress());
        events.extend(session.take_events());
    }
    assert_eq!(progress[0], 1.0 / 3.0);
    assert!(progress.windows(2).all(|w| w[0] <= w[1]), "{progress:?}");
    assert!(events.contains(&ReplaceEvent::StopSliceTimer));
    assert!(!session.slices_active());
    let done = applied(&events);
    assert_eq!((done.files, done.hits), (3, 3));
    assert_eq!(
        fx.bytes("Źdźbło 3.md").unwrap(),
        "- źdźbło trawy\r\n".as_bytes()
    );

    let _ = session.take_events();
    assert!(session.undo(Some(&mut fx.vault), done.token, &mut || true));
    assert!(session.applying());
    assert_eq!(session.apply_progress(), 1.0 / 3.0);
    let mut events = session.take_events();
    while session.applying() {
        session.on_slice_timer(Some(&mut fx.vault), &mut || true);
        events.extend(session.take_events());
    }
    assert_eq!(undone(&events), (3, Vec::new()));
    for name in names {
        assert_eq!(fx.bytes(name).unwrap(), "- źdźbło trawy\r\n".as_bytes());
    }
}

#[test]
fn closing_the_notebook_mid_apply_stops_and_drops_the_undo() {
    let names = ["A ąę.md", "B ąę.md", "C ąę.md"];
    let files: Vec<(&str, &[u8])> = names.iter().map(|n| (*n, "ąę\n".as_bytes())).collect();
    let mut fx = Fixture::new(&files);
    let mut session = session_for("ąę", "ae");
    session.set_match_diacritics(true);
    fx.scan(&mut session);

    assert!(session.apply(Some(&mut fx.vault), &mut || true));
    assert!(session.applying());
    // Only the first file is written in the first slice.
    let written = names
        .iter()
        .filter(|n| fx.bytes(n).unwrap() == b"ae\n")
        .count();
    assert_eq!(written, 1);
    let _ = session.take_events();
    session.on_open_changed();
    assert!(session.take_events().contains(&ReplaceEvent::StateChanged));
    assert!(!session.applying());
    assert_eq!(session.file_count(), 0);
    // Further slices do nothing; nothing more is written; no undo for the cancelled replace.
    session.on_slice_timer(Some(&mut fx.vault), &mut || false);
    let still_plain = names
        .iter()
        .filter(|n| fx.bytes(n).unwrap() == "ąę\n".as_bytes())
        .count();
    assert_eq!(still_plain, 2);
    for token in 0..8 {
        assert!(!session.can_undo(token, true));
    }
}

#[test]
fn a_stale_token_or_a_running_scan_cannot_undo() {
    let mut fx = Fixture::new(&[("Ósemka.md", "ó ó\n".as_bytes())]);
    let mut session = session_for("ó", "o");
    session.set_match_diacritics(true);
    session.set_match_case(true);
    fx.scan(&mut session);
    let first = fx.apply(&mut session);
    assert_eq!(fx.bytes("Ósemka.md").unwrap(), b"o o\n");
    assert!(!session.can_undo(first.token.wrapping_add(1), true));
    assert!(!session.can_undo(first.token, false), "no vault open");
    assert!(!session.undo(None, first.token, &mut || false));

    // A second replace takes over the undo: the first token is stale.
    session.set_query("o");
    session.set_replacement("ö");
    fx.scan(&mut session);
    let second = fx.apply(&mut session);
    assert_ne!(first.token, second.token);
    assert!(!session.can_undo(first.token, true));
    let (restored, left) = fx.undo(&mut session, second.token);
    assert_eq!((restored, left.len()), (1, 0));
    assert_eq!(fx.bytes("Ósemka.md").unwrap(), b"o o\n");
}
