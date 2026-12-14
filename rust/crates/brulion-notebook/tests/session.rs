//! `tst_notebook_session`: Notebook — a missing folder is never created and a file is refused;
//! the index is built on first use and follows the vault; edits are intents applied to the
//! current text — retried when another writer changes the file between reading and writing, a
//! conflict after the last attempt —, recorded in History with the reason "cli", refused on a
//! wrong expected hash or invalid UTF-8, and a dry run writes nothing (a new file starts from its
//! initial text in both); the write lock keeps a second writer out.

mod common;

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use brulion_notebook::{
    Notebook, NotebookOptions, OpenError, WriteOptions, WriteResult, WriteStatus, append_block,
    content_hash, decode_text, device_state_path, docs_notebook_folder, docs_notebook_language,
    index_cache_app_identity,
};
use brulion_vault::{MemFs, Vault, VaultFs};
use common::{TMP, TestClock};

const STATE: &str = "/tmp/t/state";

struct Env {
    fs: MemFs,
    root: String,
}

impl Env {
    fn new(files: &[(&str, &[u8])]) -> Env {
        let fs = MemFs::new();
        let root = format!("{TMP}/v");
        assert!(fs.mkdir_p(&root));
        for (path, bytes) in files {
            assert!(fs.write_file(&format!("{root}/{path}"), bytes, None));
        }
        Env { fs, root }
    }

    fn options(&self) -> NotebookOptions {
        NotebookOptions {
            state_dir: STATE.into(),
            temp_dir: format!("{TMP}/tmp"),
            ..NotebookOptions::default()
        }
    }

    fn open(&self, options: NotebookOptions) -> Notebook {
        Notebook::open(
            &self.root,
            options,
            Arc::new(self.fs.clone()),
            Arc::new(TestClock),
        )
        .map_err(|(_, e)| e)
        .expect("the notebook opens")
    }

    fn abs(&self, rel: &str) -> String {
        format!("{}/{rel}", self.root)
    }

    fn raw(&self, rel: &str) -> Vec<u8> {
        self.fs.file(&self.abs(rel)).unwrap_or_default()
    }

    fn write(&self, rel: &str, bytes: &[u8]) {
        assert!(self.fs.write_file(&self.abs(rel), bytes, None));
    }
}

fn opts(expect_hash: &str, dry_run: bool, may_create: bool, attempts: usize) -> WriteOptions {
    WriteOptions {
        expect_hash: expect_hash.into(),
        dry_run,
        may_create,
        attempts,
        ..WriteOptions::default()
    }
}

fn plain() -> WriteOptions {
    opts("", false, false, 3)
}

/// An edit that appends a block (what `journal append` does).
fn append(nb: &mut Notebook, path: &str, block: &str, options: &WriteOptions) -> WriteResult {
    nb.edit(
        path,
        &mut |current, _| Some(append_block(current, block)),
        options,
    )
}

#[test]
fn missing_folder_is_not_created() {
    let env = Env::new(&[]);
    let fs: Arc<dyn VaultFs> = Arc::new(env.fs.clone());
    let missing = format!("{TMP}/brak/Notatki");
    let (kind, error) = Notebook::open(&missing, env.options(), fs.clone(), Arc::new(TestClock))
        .expect_err("a missing folder");
    assert_eq!(kind, OpenError::Missing);
    assert!(env.fs.metadata(&missing).is_none());
    assert!(env.fs.metadata(&format!("{TMP}/brak")).is_none());
    assert!(!error.is_empty());
    let (kind, _) =
        Notebook::open("", env.options(), fs.clone(), Arc::new(TestClock)).expect_err("no folder");
    assert_eq!(kind, OpenError::Missing);
    // A file is no notebook.
    assert!(env.fs.write_file(&format!("{TMP}/plik.md"), b"x", None));
    let (kind, _) = Notebook::open(
        &format!("{TMP}/plik.md"),
        env.options(),
        fs,
        Arc::new(TestClock),
    )
    .expect_err("a file");
    assert_eq!(kind, OpenError::NotAFolder);
}

#[test]
fn lazy_index_follows_the_vault() {
    let env = Env::new(&[
        ("Dom.md", "- [[Ogród]] #żółw\n".as_bytes()),
        ("Ogród.md", b"x"),
    ]);
    let mut nb = env.open(env.options());
    assert!(!nb.has_index());
    assert_eq!(nb.index().backlinks("Ogród.md").len(), 1);
    assert!(nb.has_index());
    let r = append(&mut nb, "Nowa.md", "- [[Ogród]]", &opts("", false, true, 3));
    assert_eq!(r.status, WriteStatus::Written);
    assert!(r.created);
    assert_eq!(nb.index().backlinks("Ogród.md").len(), 2); // the vault's change reached the index
    assert_eq!(nb.index().search("zolw", 50).len(), 1);
}

/// A clock in Warsaw's zone (the tests' `TestClock` is in UTC).
#[derive(Debug)]
struct WarsawClock;

impl brulion_vault::VaultClock for WarsawClock {
    fn now_ms(&self) -> i64 {
        1_791_972_672_000
    }
    fn time_zone(&self) -> jiff::tz::TimeZone {
        jiff::tz::TimeZone::get("Europe/Warsaw").expect("the bundled zones")
    }
}

/// The index of a headless notebook reads reminders in the zone of the host's clock, so a window
/// of local time holds the reminders of that local time (in UTC it would be cut two hours off).
#[test]
fn the_index_reads_reminders_in_the_clocks_zone() {
    let env = Env::new(&[(
        "Przypomnienia.md",
        "- [ ] Wczoraj późno ⏰ 2026-10-14 23:00\n- [ ] Rano ⏰ 2026-10-15 08:00\n- [ ] Późnym wieczorem ⏰ 2026-10-15 22:30\n"
            .as_bytes(),
    )]);
    let mut nb = Notebook::open(
        &env.root,
        env.options(),
        Arc::new(env.fs.clone()),
        Arc::new(WarsawClock),
    )
    .map_err(|(_, e)| e)
    .expect("the notebook opens");
    assert_eq!(nb.index().time_zone().iana_name(), Some("Europe/Warsaw"));
    // The reminders of one local day: both of the 15th, not the one of the evening before.
    let zone = jiff::tz::TimeZone::get("Europe/Warsaw").expect("the bundled zones");
    let day = jiff::civil::date(2026, 10, 15);
    let from = zone
        .to_zoned_datetime(day.at(0, 0, 0, 0))
        .expect("a local time");
    let to = zone
        .to_zoned_datetime(day.at(23, 59, 59, 0))
        .expect("a local time");
    let titles: Vec<String> = brulion_reminders::notifications_between(
        nb.index(),
        &from,
        &to,
        brulion_dates::UiLocale::Polish,
    )
    .into_iter()
    .map(|n| n.title)
    .collect();
    assert_eq!(titles, ["Rano", "Późnym wieczorem"]);
}

/// The index cache in the state folder: written when the notebook closes after a load that
/// parsed, used by the next process; a note changed on disk meanwhile is parsed; without a state
/// folder or with the cache off, no file.
#[test]
fn index_cache_across_notebooks() {
    let mut files: Vec<(String, Vec<u8>)> = (0..60)
        .map(|i| {
            (
                format!("Strony/Strona {i}.md"),
                "- [[Strona 0]] żółw #t\n".as_bytes().to_vec(),
            )
        })
        .collect();
    files.push(("Zadania.md".into(), "- [ ] stare\n".as_bytes().to_vec()));
    let refs: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(p, b)| (p.as_str(), b.as_slice()))
        .collect();
    let env = Env::new(&refs);
    let cache = format!("{STATE}/index-cache.bin");
    {
        let mut nb = env.open(env.options());
        nb.set_index_cache_min_notes(10);
        assert_eq!(nb.index_cache_path(), cache);
        assert_eq!(nb.index().paths().len(), 61);
        assert_eq!(nb.index_stats().cache, "absent");
        assert_eq!(nb.index_stats().parsed, 61);
    } // closed: saved
    assert!(env.fs.metadata(&cache).is_some());
    env.write("Zadania.md", "- [ ] nowe z innego programu\n".as_bytes());
    {
        let mut nb = env.open(env.options());
        nb.set_index_cache_min_notes(10);
        let tasks = nb.index().tasks();
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].task.text, "nowe z innego programu");
        assert_eq!(nb.index_stats().cache, "used");
        assert_eq!(nb.index_stats().from_cache, 60);
        assert_eq!(nb.index_stats().parsed, 1);
    }
    // Cache off: not read, not written.
    assert!(env.fs.remove_file(&cache));
    {
        let mut nb = env.open(NotebookOptions {
            index_cache: false,
            ..env.options()
        });
        nb.set_index_cache_min_notes(10);
        assert!(nb.index_cache_path().is_empty());
        assert_eq!(nb.index().paths().len(), 61);
        assert_eq!(nb.index_stats().cache, "disabled");
    }
    assert!(env.fs.metadata(&cache).is_none());
    // Small notebooks (the default minimum of 200 notes): none.
    {
        let mut nb = env.open(env.options());
        nb.index();
    }
    assert!(env.fs.metadata(&cache).is_none());
}

#[test]
fn edit_keeps_bytes_and_history() {
    let mut original = b"\xEF\xBB\xBF".to_vec();
    original.extend_from_slice(b"- rano\r\n");
    let env = Env::new(&[("journals/2026-10-14.md", &original)]);
    let mut nb = env.open(env.options());
    let path = "journals/2026-10-14.md";
    let before = nb.read(path);
    assert!(before.exists);
    assert_eq!(before.text, "- rano\r\n");
    assert_eq!(before.hash, content_hash(&original));
    let r = append(&mut nb, path, "- [ ] Zadzwonić do Łukasza", &plain());
    assert_eq!(r.status, WriteStatus::Written);
    assert_eq!(r.hash_before, before.hash);
    let mut expected = b"\xEF\xBB\xBF".to_vec();
    expected.extend_from_slice("- rano\r\n- [ ] Zadzwonić do Łukasza\r\n".as_bytes());
    assert_eq!(env.raw(path), expected);
    assert_eq!(r.hash_after, content_hash(&env.raw(path)));
    // Every replaced text is kept, with the reason "cli" (no five-minute throttle).
    let again = append(&mut nb, path, "- drugi", &plain());
    assert_eq!(again.status, WriteStatus::Written);
    let history = nb.vault().history().expect("history").clone();
    let versions = history.list(path);
    assert_eq!(versions.len(), 2);
    assert_eq!(versions[0].reason, "cli");
    assert_eq!(versions[versions.len() - 1].reason, "cli");
    assert_eq!(
        history
            .read_bytes(&versions[versions.len() - 1].id)
            .unwrap_or_default(),
        original
    );
    // Unchanged: nothing written.
    let same = nb.edit(path, &mut |current, _| Some(current.to_owned()), &plain());
    assert_eq!(same.status, WriteStatus::Unchanged);
    assert_eq!(history.list(path).len(), 2);
}

/// A missing file created by an edit starts from `initial_text` (a daily note's template): the
/// dry run shows what the real run writes; an existing file never gets it.
#[test]
fn initial_text_of_a_new_file() {
    let env = Env::new(&[]);
    let mut nb = env.open(env.options());
    let path = "journals/2026-10-14.md";
    let mut o = opts("", true, true, 3);
    o.initial_text = "## środa\n- \n".into();
    let dry = append(&mut nb, path, "- żółw", &o);
    assert_eq!(dry.status, WriteStatus::DryRun);
    assert!(dry.created);
    assert_eq!(dry.before, "");
    assert_eq!(dry.after, "## środa\n- żółw\n");
    assert!(env.fs.metadata(&env.abs(path)).is_none());
    o.dry_run = false;
    let real = append(&mut nb, path, "- żółw", &o);
    assert_eq!(real.status, WriteStatus::Written);
    assert!(real.created);
    assert_eq!(real.after, dry.after);
    assert_eq!(env.raw(path), "## środa\n- żółw\n".as_bytes());
    let again = append(&mut nb, path, "- kot", &o);
    assert!(!again.created);
    assert_eq!(env.raw(path), "## środa\n- żółw\n- kot\n".as_bytes());
}

#[test]
fn retries_when_another_writer_changes_the_file() {
    let env = Env::new(&[("a.md", b"- 1\n")]);
    let mut nb = env.open(env.options());
    // Between reading and writing another program appends (twice): the intent is applied to its
    // text each time and nothing is lost.
    let calls = Rc::new(Cell::new(0));
    {
        let (fs, abs, calls) = (env.fs.clone(), env.abs("a.md"), calls.clone());
        nb.set_before_write(Some(Box::new(move |_, attempt| {
            calls.set(calls.get() + 1);
            if attempt < 2 {
                let mut bytes = fs.file(&abs).unwrap_or_default();
                bytes.extend_from_slice(format!("- z Syncthinga {attempt}\n").as_bytes());
                assert!(fs.write_file(&abs, &bytes, None));
            }
        })));
    }
    let r = append(&mut nb, "a.md", "- od agenta", &plain());
    assert_eq!(r.status, WriteStatus::Written);
    assert_eq!(calls.get(), 3);
    assert_eq!(
        env.raw("a.md"),
        b"- 1\n- z Syncthinga 0\n- z Syncthinga 1\n- od agenta\n"
    );
    // A writer that never stops: a conflict, the file left to it.
    {
        let (fs, abs) = (env.fs.clone(), env.abs("a.md"));
        nb.set_before_write(Some(Box::new(move |_, attempt| {
            assert!(fs.write_file(&abs, format!("- inny {attempt}\n").as_bytes(), None));
        })));
    }
    let conflict = append(&mut nb, "a.md", "- moje", &opts("", false, false, 3));
    assert_eq!(conflict.status, WriteStatus::Conflict);
    assert_eq!(env.raw("a.md"), b"- inny 2\n");
}

#[test]
fn refusals() {
    let env = Env::new(&[("a.md", b"- a\n"), ("zly.md", b"\xFF\xFE- z\xC5\x82y\n")]);
    let mut nb = env.open(env.options());
    let hash = nb.read("a.md").hash;
    // A wrong expected hash.
    let r = append(
        &mut nb,
        "a.md",
        "- b",
        &opts("0000000000000000", false, false, 3),
    );
    assert_eq!(r.status, WriteStatus::HashMismatch);
    let r = append(&mut nb, "a.md", "- b", &opts(&hash, false, false, 3));
    assert_eq!(r.status, WriteStatus::Written);
    // A dry run computes, writes nothing.
    let now = env.raw("a.md");
    let r = append(&mut nb, "a.md", "- c", &opts("", true, false, 3));
    assert_eq!(r.status, WriteStatus::DryRun);
    assert_eq!(r.after, "- a\n- b\n- c\n");
    assert_eq!(env.raw("a.md"), now);
    // Missing and not allowed to create.
    assert_eq!(
        append(&mut nb, "brak.md", "- x", &plain()).status,
        WriteStatus::NotFound
    );
    assert!(env.fs.metadata(&env.abs("brak.md")).is_none());
    // Not UTF-8: rewriting would change bytes nobody touched.
    assert_eq!(
        append(&mut nb, "zly.md", "- x", &plain()).status,
        WriteStatus::Encoding
    );
    assert_eq!(env.raw("zly.md"), b"\xFF\xFE- z\xC5\x82y\n");
    assert!(!nb.read("zly.md").valid_utf8);
    // The edit itself refuses.
    assert_eq!(
        nb.edit("a.md", &mut |_, _| None, &plain()).status,
        WriteStatus::Refused
    );
}

/// A note that is there and cannot be read (permissions, an I/O error, over the read limit) is
/// neither missing nor empty: `read` says why, and an edit fails at once, naming the note, and
/// writes nothing — never `NotFound`, never a new file over it, never a conflict.
#[test]
fn an_unreadable_note_is_not_a_missing_one() {
    let note = "Zakupy/Środa — żółć.md";
    let content = "# Środa\r\n- [ ] Kupić źdźbło i gęślą jaźń\r\n".as_bytes();
    let env = Env::new(&[(note, content)]);
    assert!(env.fs.set_permissions(&env.abs(note), false, true, false));
    let mut nb = env.open(env.options());
    let writes = Rc::new(Cell::new(0));
    let seen = writes.clone();
    nb.set_before_write(Some(Box::new(move |_, _| seen.set(seen.get() + 1))));
    let current = nb.read(note);
    assert!(!current.exists);
    assert!(current.text.is_empty() && current.bytes.is_empty() && current.hash.is_empty());
    let error = current
        .read_error
        .expect("a read error, not a missing note");
    assert!(error.contains("Permission denied"), "{error}");
    for (dry_run, may_create) in [(false, false), (false, true), (true, false), (true, true)] {
        let r = append(&mut nb, note, "- żółw", &opts("", dry_run, may_create, 3));
        assert_eq!(
            r.status,
            WriteStatus::Failed,
            "dry {dry_run}, create {may_create}"
        );
        assert!(r.error.contains(note), "{}", r.error);
        assert!(r.error.contains("Permission denied"), "{}", r.error);
        assert!(!r.created && r.before.is_empty() && r.after.is_empty());
        assert!(r.hash_before.is_empty() && r.hash_after.is_empty());
    }
    // An expected hash changes nothing: the note is not read, so it is not compared.
    let hash = content_hash(content);
    let r = append(&mut nb, note, "- żółw", &opts(&hash, false, true, 3));
    assert_eq!(r.status, WriteStatus::Failed);
    assert_eq!(writes.get(), 0, "no write was attempted");
    assert_eq!(env.raw(note), content);
    // Readable again, it is edited as ever.
    assert!(env.fs.set_permissions(&env.abs(note), true, true, false));
    assert!(nb.read(note).read_error.is_none());
    let r = append(&mut nb, note, "- żółw", &plain());
    assert_eq!(r.status, WriteStatus::Written);
    // A missing note and a link are no read errors.
    assert!(nb.read("brak.md").read_error.is_none());
    // A note over the read limit (2 GiB) is one too.
    assert!(env.fs.write_sparse(&env.abs("Wielki.md"), (1 << 31) + 1));
    let big = nb.read("Wielki.md");
    assert!(!big.exists);
    assert!(big.read_error.is_some_and(|e| e.contains("too large")));
    let r = append(&mut nb, "Wielki.md", "- x", &opts("", false, true, 3));
    assert_eq!(r.status, WriteStatus::Failed);
    assert!(r.error.contains("Wielki.md"), "{}", r.error);
}

#[test]
fn reading_never_follows_a_link_out_of_the_notebook() {
    let env = Env::new(&[("Dom.md", "dom\n".as_bytes())]);
    // A file and a folder outside the notebook, linked into it (a synced or cloned notebook, an
    // unpacked archive can carry such links), and a link to one of its own files.
    let outside = format!("{TMP}/poza");
    let secret = "zażółć gęślą jaźń\n".as_bytes();
    assert!(env.fs.mkdir_p(&outside));
    assert!(
        env.fs
            .write_file(&format!("{outside}/sekret.md"), secret, None)
    );
    assert!(
        env.fs
            .symlink(&format!("{outside}/sekret.md"), &env.abs("link.md"))
    );
    assert!(env.fs.symlink(&outside, &env.abs("teczka")));
    assert!(env.fs.symlink(&env.abs("Dom.md"), &env.abs("skrót.md")));
    let mut nb = env.open(env.options());
    assert_eq!(nb.read("Dom.md").text, "dom\n");
    for path in ["link.md", "teczka/sekret.md", "skrót.md"] {
        let through = nb.read(path);
        assert!(!through.exists, "{path}");
        assert!(through.read_error.is_none(), "{path}");
        assert!(
            through.text.is_empty() && through.bytes.is_empty() && through.hash.is_empty(),
            "{path}"
        );
        // Nothing is appended through the link, nothing created over it, and a dry run shows
        // nothing of what it leads to.
        assert_eq!(
            append(&mut nb, path, "- x", &plain()).status,
            WriteStatus::NotFound,
            "{path}"
        );
        for dry_run in [true, false] {
            let r = append(&mut nb, path, "- x", &opts("", dry_run, true, 3));
            assert_eq!(r.status, WriteStatus::Failed, "{path}");
            assert!(r.error.contains("links are not followed"), "{}", r.error);
            assert!(r.before.is_empty() && r.after.is_empty(), "{path}");
        }
    }
    assert_eq!(
        env.fs
            .file(&format!("{outside}/sekret.md"))
            .unwrap_or_default(),
        secret
    );
    assert_eq!(env.raw("Dom.md"), b"dom\n");
    // With the links followed (the app's device setting) the linked folder is the notebook's.
    let following = env.open(NotebookOptions {
        follow_outside_links: true,
        ..env.options()
    });
    assert_eq!(following.read("teczka/sekret.md").bytes, secret);
    assert!(!following.read("link.md").exists); // a link to a file never is
    drop(following);
    // A notebook that itself is reached through a link is read as ever: what is refused is
    // leaving its folder.
    assert!(env.fs.symlink(&env.root, &format!("{TMP}/skrót")));
    let linked = Env {
        fs: env.fs.clone(),
        root: format!("{TMP}/skrót"),
    };
    env.write("Projekty/Plan.md", "plan\n".as_bytes());
    let mut nb = linked.open(linked.options());
    assert_eq!(nb.read("Dom.md").text, "dom\n");
    assert_eq!(nb.read("Projekty/Plan.md").text, "plan\n");
    let r = append(&mut nb, "Projekty/Plan.md", "- x", &plain());
    assert_eq!(r.status, WriteStatus::Written);
    assert_eq!(env.raw("Projekty/Plan.md"), "plan\n- x\n".as_bytes());
    let r = append(&mut nb, "Nowa.md", "- żółw", &opts("", false, true, 3));
    assert_eq!((r.status, r.created), (WriteStatus::Written, true));
    assert_eq!(env.raw("Nowa.md"), "- żółw\n".as_bytes());
    assert!(!nb.read("link.md").exists);
}

#[test]
fn write_lock() {
    let env = Env::new(&[]);
    let a = env.open(env.options());
    let lock = a.lock(1000).expect("the lock");
    assert!(env.fs.metadata(&format!("{STATE}/cli.lock")).is_some());
    let b = env.open(env.options());
    let error = b.lock(50).expect_err("held");
    assert!(error.contains("cli.lock"), "{error}");
    drop(lock);
    assert!(b.lock(1000).is_ok());
    // Without a state folder the lock is in the temp folder, named by the vault.
    assert!(env.fs.mkdir_p(&format!("{TMP}/tmp")));
    let c = env.open(NotebookOptions {
        state_dir: String::new(),
        ..env.options()
    });
    assert!(c.lock(1000).is_ok());
}

/// The index cache is of the zone its notes were parsed in, named as the app names it
/// (`index_cache_app_identity`): a notebook opened in another zone parses again instead of
/// taking task clocks measured in the other zone's local time.
#[test]
fn the_index_cache_is_of_one_time_zone() {
    let warsaw = jiff::tz::TimeZone::get("Europe/Warsaw").expect("the bundled zones");
    assert_eq!(
        index_cache_app_identity("0.48.0", &warsaw),
        "0.48.0 Europe/Warsaw"
    );
    assert_ne!(
        index_cache_app_identity("0.48.0", &warsaw),
        index_cache_app_identity("0.48.0", &jiff::tz::TimeZone::UTC)
    );

    let files: Vec<(String, Vec<u8>)> = (0..12)
        .map(|i| {
            (
                format!("Strona {i}.md"),
                "- zażółć gęślą jaźń\n".as_bytes().to_vec(),
            )
        })
        .collect();
    let refs: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(p, b)| (p.as_str(), b.as_slice()))
        .collect();
    let env = Env::new(&refs);
    {
        let mut nb = env.open(env.options());
        nb.set_index_cache_min_notes(10);
        nb.index();
        assert_eq!(nb.index_stats().parsed, 12);
    } // closed: saved in UTC
    let open_in_warsaw = || {
        let mut nb = Notebook::open(
            &env.root,
            env.options(),
            Arc::new(env.fs.clone()),
            Arc::new(WarsawClock),
        )
        .map_err(|(_, e)| e)
        .expect("the notebook opens");
        nb.set_index_cache_min_notes(10);
        nb
    };
    {
        let mut nb = open_in_warsaw();
        nb.index();
        let stats = nb.index_stats();
        assert_eq!((stats.parsed, stats.from_cache), (12, 0), "{stats:?}");
        assert!(stats.cache.starts_with("invalid"), "{}", stats.cache);
    } // closed: saved in Warsaw's zone
    let mut nb = open_in_warsaw();
    nb.index();
    let stats = nb.index_stats();
    assert_eq!((stats.parsed, stats.from_cache), (0, 12), "{stats:?}");
    assert_eq!(stats.cache, "used");
}

#[test]
fn device_state_path_is_the_apps() {
    let env = Env::new(&[]);
    assert_eq!(
        device_state_path(&env.fs, "/home/ala/.local/share/Brulion/Brulion", &env.root),
        format!(
            "/home/ala/.local/share/Brulion/Brulion/vaults/{}",
            Vault::id_for_path(&env.fs, &env.root)
        )
    );
    assert_eq!(
        decode_text(b"\xEF\xBB\xBF\xC5\xBC\xC3\xB3\xC5\x82w"),
        "żółw"
    );
}

#[cfg(unix)]
#[test]
fn the_device_state_is_the_owners_alone() {
    // The history, the texts a sync merges with and the search index hold the notes: their folder
    // is closed to other users of the device — a new one, and one an older version left open.
    use std::os::unix::fs::PermissionsExt;
    let base = std::env::temp_dir().join(format!("brulion-notebook-state-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let open = base.join("dane/vaults/żółw");
    std::fs::create_dir_all(&open).expect("a folder");
    std::fs::set_permissions(&open, std::fs::Permissions::from_mode(0o777)).expect("chmod");
    std::fs::write(open.join("store.json"), b"{}").expect("a file");
    brulion_notebook::keep_device_state_private(open.to_str().expect("utf-8"));
    let mode = std::fs::metadata(&open).expect("meta").permissions().mode();
    assert_eq!(mode & 0o077, 0);
    assert_eq!(mode & 0o700, 0o700);
    assert!(open.join("store.json").exists()); // what was there stays
    let fresh = base.join("dane/vaults/nowy");
    brulion_notebook::keep_device_state_private(fresh.to_str().expect("utf-8"));
    assert!(fresh.is_dir());
    assert_eq!(
        std::fs::metadata(&fresh)
            .expect("meta")
            .permissions()
            .mode()
            & 0o077,
        0
    );
    // The folders above it are as the system makes them: only the notebook's state is closed.
    assert_eq!(
        std::fs::metadata(base.join("dane"))
            .expect("meta")
            .permissions()
            .mode()
            & 0o700,
        0o700
    );
    // No state folder (brulion-cli --no-history): nothing is made.
    brulion_notebook::keep_device_state_private("");
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn documentation_notebook_folders() {
    // Each language's documentation has its own folder; both are recognised whatever the UI
    // language is now (a Polish notebook stays the documentation after a switch to English).
    let data = "/home/ala/.local/share/Brulion/Brulion";
    assert_eq!(docs_notebook_folder("pl"), "Dokumentacja Brulionu");
    assert_eq!(docs_notebook_folder("en"), "Brulion Documentation");
    assert_eq!(docs_notebook_folder("de"), "Brulion-Dokumentation");
    assert_eq!(docs_notebook_folder("fr"), "Brulion Documentation");
    assert_eq!(
        docs_notebook_language(data, &format!("{data}/Dokumentacja Brulionu")),
        "pl"
    );
    assert_eq!(
        docs_notebook_language(data, &format!("{data}/Brulion Documentation/")),
        "en"
    );
    assert_eq!(
        docs_notebook_language(data, &format!("{data}/./Brulion Documentation")),
        "en"
    );
    assert_eq!(
        docs_notebook_language(data, &format!("{data}/Brulion-Dokumentation")),
        "de"
    );
    assert_eq!(
        docs_notebook_language(data, &format!("{data}/Przykładowy brulion")),
        ""
    );
    assert_eq!(
        docs_notebook_language(data, "/home/ala/Dokumentacja Brulionu"),
        ""
    );
    assert_eq!(docs_notebook_language(data, ""), "");
    assert_eq!(docs_notebook_language("", "/Dokumentacja Brulionu"), "");
}

#[test]
fn with_shared_parts_lends_and_restores_vault_and_index() {
    let env = Env::new(&[("Żółw.md", "- cześć\n".as_bytes())]);
    let mut nb = env.open(env.options());
    let title = nb.with_shared_parts(|vault, index| {
        assert!(vault.borrow_mut().exists("Żółw.md"));
        index
            .borrow()
            .note("Żółw.md")
            .map(|n| n.title.clone())
            .unwrap_or_default()
    });
    assert_eq!(title, "Żółw");
    assert_eq!(nb.read("Żółw.md").text, "- cześć\n");
    assert!(nb.index().note("Żółw.md").is_some());
}
