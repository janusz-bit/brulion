//! `tst_automation_plan`: a brulion:// request worked out for a notebook and carried out — pages
//! named by path, name, alias, ISO date or a Polish phrase; daily notes made from the journal
//! template; appending and prepending under headings and blocks; tasks and quick capture with
//! dates; new pages from templates, never over an existing one; the routes of open, daily, search
//! and view; commands of extensions; unknown parameters refused; the outcome's JSON and callback
//! parameters; the notebook chosen by name or folder.

mod common;

use brulion_automation::{
    Access, KnownNotebook, MAX_PROMPT_LENGTH, NotebookWriter, execute, match_notebook, planned,
};
use brulion_qtjson::{Object, Value};
use common::Env;

fn files() -> Vec<(&'static str, &'static [u8])> {
    vec![
        (
            "Zakupy.md",
            "# Zakupy\n\n## Dziś\n- chleb\n\n## Jutro\n- ser\n".as_bytes(),
        ),
        (
            "Projekty/Dom i ogród.md",
            "---\naliases: [Ogród]\n---\n- Taras ^taras\n  - deski\n".as_bytes(),
        ),
        ("Plan/Poniedziałek.md", b"- plan\n"),
        ("Windows.md", b"# Windows\r\n\r\n- a\r\n"),
        ("templates/journal.md", "## Plan dnia\n- \n".as_bytes()),
        (
            "templates/Spotkanie.md",
            "# {{title}}\n\nData: {{date}}\n\n## Ustalenia\n-\n".as_bytes(),
        ),
        ("journals/2026-11-19.md", "- wczorajszy wpis\n".as_bytes()),
        ("assets/foto.png", b"\x89PNG"),
        (".trash/stara.md", "- w koszu\n".as_bytes()),
    ]
}

fn env() -> Env {
    let mut env = Env::new(&files());
    // The index is built (and follows the vault) from here on.
    let _ = env.notebook.vault_and_index();
    env
}

fn s(text: &str) -> Value {
    Value::from(text)
}

fn obj(pairs: &[(&str, Value)]) -> Object {
    let mut o = Object::new();
    for (k, v) in pairs {
        o.insert(*k, v.clone());
    }
    o
}

fn page(path: &str) -> Object {
    obj(&[("view", s("page")), ("path", s(path))])
}

#[test]
fn opens() {
    let chat = obj(&[
        ("view", s("chat")),
        ("new", Value::from(true)),
        ("fromLink", Value::from(true)),
    ]);
    let with = |base: &Object, extra: &[(&str, Value)]| {
        let mut o = base.clone();
        for (k, v) in extra {
            o.insert(*k, v.clone());
        }
        o
    };
    let draft = with(&chat, &[("draft", s("Co mam jutro do zrobienia?"))]);
    let long_uri = format!(
        "brulion://chat?prompt={}",
        "ż".repeat(MAX_PROMPT_LENGTH + 100)
    );
    let rows: Vec<(&str, String, Object)> = vec![
        ("name", "brulion://open?page=zakupy".into(), page("Zakupy.md")),
        (
            "path without .md",
            "brulion://open/Projekty/Dom%20i%20ogr%C3%B3d".into(),
            page("Projekty/Dom i ogród.md"),
        ),
        (
            "alias",
            "brulion://open?page=Ogr%C3%B3d".into(),
            page("Projekty/Dom i ogród.md"),
        ),
        (
            "heading in the name",
            "brulion://open?page=Zakupy%23Jutro".into(),
            with(&page("Zakupy.md"), &[("heading", s("Jutro"))]),
        ),
        (
            "raw hash",
            "brulion://open?page=Zakupy#Jutro".into(),
            with(&page("Zakupy.md"), &[("heading", s("Jutro"))]),
        ),
        (
            "block",
            "brulion://open?page=Ogr%C3%B3d&block=%5Etaras".into(),
            with(&page("Projekty/Dom i ogród.md"), &[("blockId", s("taras"))]),
        ),
        (
            "line",
            "brulion://open?page=Zakupy&line=3".into(),
            with(&page("Zakupy.md"), &[("line", Value::from(2))]),
        ),
        (
            "a page named like a day",
            "brulion://open?page=poniedzia%C5%82ek".into(),
            page("Plan/Poniedziałek.md"),
        ),
        (
            "a day",
            "brulion://open?page=wczoraj".into(),
            obj(&[
                ("view", s("journal")),
                ("date", s("2026-11-19")),
                ("path", s("journals/2026-11-19.md")),
            ]),
        ),
        (
            "a day without a note",
            "brulion://open?page=2026-12-24".into(),
            obj(&[
                ("view", s("journal")),
                ("date", s("2026-12-24")),
                ("path", s("journals/2026-12-24.md")),
            ]),
        ),
        (
            "daily",
            "brulion://daily".into(),
            obj(&[("view", s("journal")), ("date", s("2026-11-20"))]),
        ),
        (
            "daily, phrase",
            "brulion://daily?date=przedwczoraj".into(),
            obj(&[("view", s("journal")), ("date", s("2026-11-18"))]),
        ),
        (
            "search",
            "brulion://search?query=%C5%BC%C3%B3%C5%82w".into(),
            obj(&[("view", s("search")), ("query", s("żółw"))]),
        ),
        (
            "search, empty",
            "brulion://search".into(),
            obj(&[("view", s("search")), ("query", s(""))]),
        ),
        (
            "view",
            "brulion://view?name=Calendar&date=jutro&mode=week".into(),
            obj(&[
                ("view", s("calendar")),
                ("date", s("2026-11-21")),
                ("mode", s("week")),
            ]),
        ),
        (
            "view alias",
            "brulion://view?name=pages&folder=Projekty".into(),
            obj(&[("view", s("allPages")), ("path", s("Projekty"))]),
        ),
        (
            "settings section",
            "brulion://view?name=settings&section=automation".into(),
            obj(&[("view", s("settings")), ("section", s("automation"))]),
        ),
        (
            "capture dialog",
            "brulion://capture".into(),
            obj(&[("view", s("capture"))]),
        ),
        // A prompt link: a new conversation's draft, never sent (no `prompt`, which sends at once).
        (
            "chat",
            "brulion://chat?prompt=Co%20mam%20jutro%20do%20zrobienia%3F".into(),
            draft.clone(),
        ),
        ("chat, empty", "brulion://chat".into(), chat.clone()),
        (
            "chat about a page, with a partner",
            "brulion://chat?prompt=Co+mam+jutro+do+zrobienia%3F&page=Ogr%C3%B3d&partner=acp%3Aclaude".into(),
            with(
                &draft,
                &[("page", s("Dom i ogród")), ("partner", s("acp:claude"))],
            ),
        ),
        (
            "chat about a page not here",
            "brulion://chat?prompt=Co+mam+jutro+do+zrobienia%3F&page=Nieistniej%C4%85ca".into(),
            with(&draft, &[("pageMissing", s("Nieistniejąca"))]),
        ),
        // A zero-width space, a right-to-left override and two tag characters ("hi" no one sees).
        (
            "chat, hidden characters",
            "brulion://chat?prompt=Podsumuj%E2%80%8B%20t%C4%99%20%E2%80%AEstron%C4%99%F3%A0%81%A8%F3%A0%81%A9".into(),
            with(
                &chat,
                &[("draft", s("Podsumuj tę stronę")), ("hidden", Value::from(4))],
            ),
        ),
        (
            "chat, too long",
            long_uri,
            with(
                &chat,
                &[
                    ("draft", Value::from("ż".repeat(MAX_PROMPT_LENGTH))),
                    ("capped", Value::from(true)),
                ],
            ),
        ),
    ];
    for (name, uri, route) in rows {
        let mut env = env();
        let p = env.plan_of(&uri);
        assert!(p.ok(), "{name}: {}: {}", p.error, p.detail);
        assert_eq!(p.access, Access::Open, "{name}");
        assert_eq!(p.route, route, "{name}");
        // Opening writes nothing — not even the day's note.
        let o = env.run(&uri);
        assert!(o.ok, "{name}");
        assert_eq!(o.route, route, "{name}");
        assert!(!env.exists("journals/2026-12-24.md"), "{name}");
        assert!(!env.exists("journals/2026-11-20.md"), "{name}");
    }
}

#[test]
fn refuses() {
    let rows = [
        ("no page", "brulion://open", "missing_parameter"),
        (
            "missing page",
            "brulion://open?page=Nieistniej%C4%85ca",
            "page_not_found",
        ),
        (
            "an attachment",
            "brulion://open?page=assets/foto.png",
            "not_a_page",
        ),
        ("outside", "brulion://open?page=../sekret", "page_not_found"),
        (
            "absolute",
            "brulion://open?page=/etc/passwd",
            "page_not_found",
        ),
        (
            "a hidden folder",
            "brulion://append?page=.trash/stara&text=x",
            "not_a_page",
        ),
        (
            "a hidden new page",
            "brulion://append?page=.obsidian/x&create=yes&text=x",
            "not_a_page",
        ),
        (
            "new page in a hidden folder",
            "brulion://new?title=x&folder=.git",
            "not_a_page",
        ),
        (
            "bad line",
            "brulion://open?page=Zakupy&line=zero",
            "missing_parameter",
        ),
        (
            "typo",
            "brulion://append?page=Zakupy&heding=Dzi%C5%9B&text=a",
            "unknown_parameter",
        ),
        (
            "daily, no date",
            "brulion://daily?date=kiedy%C5%9B",
            "date_not_understood",
        ),
        ("unknown view", "brulion://view?name=kosmos", "unknown_view"),
        (
            "view's parameter",
            "brulion://view?name=graph&date=dzi%C5%9B",
            "unknown_parameter",
        ),
        (
            "append without text",
            "brulion://append?page=Zakupy",
            "missing_text",
        ),
        (
            "append to a missing page",
            "brulion://append?page=Brak&text=a",
            "page_not_found",
        ),
        (
            "page and date",
            "brulion://append?page=Zakupy&date=dzi%C5%9B&text=a",
            "unknown_parameter",
        ),
        (
            "heading and block",
            "brulion://append?page=Zakupy&heading=a&block=b&text=a",
            "unknown_parameter",
        ),
        (
            "task without text",
            "brulion://task?due=jutro",
            "missing_text",
        ),
        (
            "task, bad date",
            "brulion://task?text=a&due=nigdy",
            "date_not_understood",
        ),
        (
            "task, remind and alarm",
            "brulion://task?text=a&remind=jutro&alarm=pojutrze",
            "unknown_parameter",
        ),
        (
            "new without a title",
            "brulion://new?text=a",
            "missing_title",
        ),
        (
            "new over a page",
            "brulion://new?title=Zakupy&text=a",
            "exists",
        ),
        (
            "new over a page, other case",
            "brulion://new?title=ZAKUPY",
            "exists",
        ),
        (
            "new, no template",
            "brulion://new?title=X&template=Brak",
            "template_not_found",
        ),
        (
            "new, bad mode",
            "brulion://new?title=X&mode=tabela",
            "unknown_parameter",
        ),
        (
            "run without a command",
            "brulion://run?extension=silownia",
            "missing_parameter",
        ),
        (
            "run, bad args",
            "brulion://run?extension=a&command=b&args=%5B1%5D",
            "bad_args",
        ),
        (
            "chat, a typo",
            "brulion://chat?promt=Cze%C5%9B%C4%87",
            "unknown_parameter",
        ),
    ];
    for (name, uri, error) in rows {
        let mut env = env();
        let before = env.read("Zakupy.md");
        let p = env.plan_of(uri);
        assert_eq!(p.error, error, "{name}");
        let o = env.run(uri);
        assert!(!o.ok, "{name}");
        assert_eq!(o.error, error, "{name}");
        assert_eq!(env.read("Zakupy.md"), before, "{name}");
    }
}

#[test]
fn writes() {
    // (name, uri, path, content, line, kind)
    let rows: Vec<(&str, &str, &str, &str, usize, &str)> = vec![
        (
            "append to today's note, from the template",
            "brulion://append?text=Kupi%C4%87+%C5%BC%C3%B3%C5%82ty+ser",
            "journals/2026-11-20.md",
            "## Plan dnia\n- Kupić żółty ser\n",
            1,
            "note",
        ),
        (
            "append under a heading",
            "brulion://append?page=Zakupy&heading=Dzi%C5%9B&text=mleko",
            "Zakupy.md",
            "# Zakupy\n\n## Dziś\n- chleb\n- mleko\n\n## Jutro\n- ser\n",
            4,
            "note",
        ),
        (
            "prepend under a heading in the name",
            "brulion://prepend?page=Zakupy%23Jutro&text=jajka",
            "Zakupy.md",
            "# Zakupy\n\n## Dziś\n- chleb\n\n## Jutro\n- jajka\n- ser\n",
            6,
            "note",
        ),
        (
            "prepend to a page",
            "brulion://prepend?page=Zakupy&text=najpierw",
            "Zakupy.md",
            "# Zakupy\n\n- najpierw\n\n## Dziś\n- chleb\n\n## Jutro\n- ser\n",
            2,
            "note",
        ),
        (
            "CRLF kept",
            "brulion://append?page=Windows&text=b%0Ac",
            "Windows.md",
            "# Windows\r\n\r\n- a\r\n- b\r\n  c\r\n",
            3,
            "note",
        ),
        (
            "a block's child",
            "brulion://append?page=Ogr%C3%B3d&block=taras&text=szlifowanie",
            "Projekty/Dom i ogród.md",
            "---\naliases: [Ogród]\n---\n- Taras ^taras\n  - deski\n  - szlifowanie\n",
            5,
            "note",
        ),
        (
            "a day by phrase",
            "brulion://append?date=wczoraj&text=dopisek",
            "journals/2026-11-19.md",
            "- wczorajszy wpis\n- dopisek\n",
            1,
            "note",
        ),
        (
            "a new page with create",
            "brulion://append?page=Pomys%C5%82y&create=yes&text=pierwszy",
            "Pomysły.md",
            "- pierwszy\n",
            0,
            "note",
        ),
        (
            "task with a reminder",
            "brulion://task?text=Zadzwoni%C4%87+do+mamy&remind=jutro+o+18",
            "journals/2026-11-20.md",
            "## Plan dnia\n- [ ] Zadzwonić do mamy ⏰ 2026-11-21 18:00\n",
            1,
            "reminder",
        ),
        (
            "task, date from the text, on a page",
            "brulion://task?page=Zakupy&heading=Jutro&text=Odebra%C4%87+paczk%C4%99+w+poniedzia%C5%82ek",
            "Zakupy.md",
            "# Zakupy\n\n## Dziś\n- chleb\n\n## Jutro\n- ser\n- [ ] Odebrać paczkę 📅 2026-11-23\n",
            7,
            "due",
        ),
        (
            "task, alarm",
            "brulion://task?text=Poci%C4%85g&alarm=jutro+5:40",
            "journals/2026-11-20.md",
            "## Plan dnia\n- [ ] Pociąg ⏰! 2026-11-21 05:40\n",
            1,
            "alarm",
        ),
        (
            "capture",
            "brulion://capture?text=Kupi%C4%87+mleko+jutro+o+18",
            "journals/2026-11-20.md",
            "## Plan dnia\n- [ ] Kupić mleko ⏰ 2026-11-21 18:00\n",
            1,
            "reminder",
        ),
        (
            "capture, a note",
            "brulion://capture?text=Pomys%C5%82+na+prezent",
            "journals/2026-11-20.md",
            "## Plan dnia\n- Pomysł na prezent\n",
            1,
            "note",
        ),
        (
            "new page",
            "brulion://new?title=Notatka+z+podr%C3%B3%C5%BCy&text=Krak%C3%B3w",
            "Notatka z podróży.md",
            "Kraków\n",
            0,
            "page",
        ),
        (
            "new page in a folder",
            "brulion://new?title=Lista&folder=Projekty",
            "Projekty/Lista.md",
            "",
            0,
            "page",
        ),
        (
            "new page from a template",
            "brulion://new?title=Spotkanie+z+Ann%C4%85&template=spotkanie&text=-+Bud%C5%BCet",
            "Spotkanie z Anną.md",
            "# Spotkanie z Anną\n\nData: 2026-11-20\n\n## Ustalenia\n-\n\n- Budżet\n",
            0,
            "page",
        ),
        (
            "new page, outline",
            "brulion://new?title=Konspekt&mode=outline",
            "Konspekt.md",
            "---\nbrulion: outline\n---\n",
            0,
            "page",
        ),
    ];
    for (name, uri, path, content, line, kind) in rows {
        let mut env = env();
        let o = env.run(uri);
        assert!(o.ok, "{name}: {}: {}", o.error, o.message);
        assert_eq!(o.path, path, "{name}");
        assert_eq!(String::from_utf8_lossy(&env.read(path)), content, "{name}");
        assert_eq!(o.line, Some(line), "{name}");
        assert_eq!(o.kind, kind, "{name}");
    }
}

#[test]
fn a_new_page_never_overwrites() {
    // The page appears between the plan and the write (another device's sync): left alone.
    let mut env = env();
    let p = env.plan_of("brulion://new?title=Nowa&text=moja");
    assert!(p.ok());
    env.put("Nowa.md", b"cudza\n");
    let mut writer = NotebookWriter::new(&mut env.notebook);
    let o = execute(&p, &mut writer, "");
    assert!(!o.ok);
    assert_eq!(o.error, "exists");
    assert_eq!(env.read("Nowa.md"), b"cudza\n");
}

#[test]
fn a_heading_gone_meanwhile() {
    let mut env = env();
    let p = env.plan_of("brulion://append?page=Zakupy&heading=Jutro&text=x");
    assert!(p.ok());
    env.put("Zakupy.md", b"# Zakupy\n");
    let mut writer = NotebookWriter::new(&mut env.notebook);
    let o = execute(&p, &mut writer, "");
    assert!(!o.ok);
    assert_eq!(o.error, "heading_not_found");
    assert_eq!(env.read("Zakupy.md"), b"# Zakupy\n");
}

#[test]
fn not_utf8() {
    let mut env = env();
    // "zażółć" in windows-1250.
    env.put("Stara.md", b"- za\xbf\xf3\xb3\xe6\n");
    let _ = env.notebook.index();
    let o = env.run("brulion://append?page=Stara.md&text=x");
    assert_eq!(o.error, "not_utf8");
    assert_eq!(env.read("Stara.md"), b"- za\xbf\xf3\xb3\xe6\n");
}

#[test]
fn run_commands() {
    let mut env = env();
    let p =
        env.plan_of("brulion://run?extension=silownia/rekord&args=%7B%22n%22%3A3%7D&page=Zakupy");
    assert!(p.ok(), "{}", p.error);
    assert_eq!(p.access, Access::Run);
    assert_eq!(p.extension, "silownia");
    assert_eq!(p.command, "rekord");
    assert_eq!(p.args, obj(&[("n", Value::from(3))]));
    assert_eq!(p.page, "Zakupy.md");
    // Commands run in the app (approval, questions): never headless.
    let o = env.run("brulion://run?extension=silownia&command=rekord");
    assert!(!o.ok);
    assert_eq!(o.error, "needs_app");
}

#[test]
fn outcome() {
    let mut env = env();
    let o = env.run("brulion://task?text=Zadzwoni%C4%87&remind=jutro+o+18&id=r-7");
    assert!(o.ok);
    let json = o.to_json();
    assert!(json.value("ok").to_bool());
    assert_eq!(json.value("action").to_qstring(), "task");
    assert_eq!(json.value("path").to_qstring(), "journals/2026-11-20.md");
    assert_eq!(json.value("line").to_int(), 2); // 1-based for callers
    assert!(json.value("created").to_bool());
    assert_eq!(json.value("reminder").to_qstring(), "2026-11-21 18:00");
    assert_eq!(json.value("id").to_qstring(), "r-7");
    assert_eq!(
        o.callback_params(),
        vec![
            ("path".to_owned(), "journals/2026-11-20.md".to_owned()),
            ("line".to_owned(), "2".to_owned()),
            ("id".to_owned(), "r-7".to_owned()),
        ]
    );
    let bad = env.run("brulion://open?page=Brak");
    assert_eq!(
        bad.callback_params()[0],
        ("errorCode".to_owned(), "page_not_found".to_owned())
    );
    assert!(!bad.to_json().value("ok").to_bool());
}

#[test]
fn history() {
    // The replaced text is in the device's History, as for brulion-cli's edits.
    let mut env = env();
    assert!(env.run("brulion://append?page=Zakupy&text=mleko").ok);
    assert!(!env.fs.files_below(common::STATE).is_empty());
}

#[test]
fn matches_a_notebook() {
    let known = vec![
        KnownNotebook {
            root: "/home/ala/notatki-domowe".into(),
            name: "Mój Brulion".into(),
        },
        KnownNotebook {
            root: "/home/ala/Praca".into(),
            name: "Praca".into(),
        },
        KnownNotebook {
            root: "/home/ala/a/Wspólny".into(),
            name: "Wspólny".into(),
        },
        KnownNotebook {
            root: "/home/ala/b/Wspólny".into(),
            name: "Wspólny".into(),
        },
    ];
    let rows: [(&str, &str, Option<usize>, &str); 9] = [
        ("name", "praca", Some(1), ""),
        ("folder's name", "notatki-domowe", Some(0), ""),
        ("name without diacritics", "moj brulion", Some(0), ""),
        ("folder", "/home/ala/Praca", Some(1), ""),
        ("folder, slash at the end", "/home/ala/Praca/", Some(1), ""),
        ("ambiguous", "Wspólny", None, "ambiguous_notebook"),
        ("unknown", "Inny", None, "unknown_notebook"),
        ("unknown folder", "/tmp/x", None, "unknown_notebook"),
        ("empty", "", None, "unknown_notebook"),
    ];
    for (name, wanted, index, error) in rows {
        let m = match_notebook(wanted, &known);
        assert_eq!(m.index, index, "{name}");
        assert_eq!(m.error, error, "{name}");
        if error == "ambiguous_notebook" {
            assert_eq!(m.names.len(), 2, "{name}");
        }
    }
}

// ---- Beyond the C++ rows ----

#[test]
fn a_folder_that_differs_only_in_case_matches_on_the_second_try() {
    let known = vec![KnownNotebook {
        root: "/home/ala/Praca".into(),
        name: "Praca".into(),
    }];
    assert_eq!(match_notebook("/HOME/ala/praca", &known).index, Some(0));
}

/// A day whose page is encrypted: an address opens that page, and one that writes into the day
/// says so. Only the app has the key, so no headless writer carries it out: nothing plain goes
/// beside the page nor into its file.
#[test]
fn an_encrypted_day() {
    let encrypted = "journals/2026-11-20.mdenc";
    let mut env = env();
    env.put(encrypted, b"{}");
    env.put(
        ".brulion/config.json",
        br#"{"journalFileFormat": "yyyy-MM-dd"}"#,
    );
    let _ = env.notebook.index();
    for uri in [
        "brulion://append?text=tajne",
        "brulion://append?date=dzisiaj&text=tajne",
        "brulion://append?page=2026-11-20&text=tajne",
        "brulion://append?page=journals/2026-11-20&create=yes&text=tajne",
        "brulion://prepend?page=today&text=tajne",
        "brulion://task?text=tajne&due=jutro",
        "brulion://capture?text=tajne+jutro+o+18",
    ] {
        let p = env.plan_of(uri);
        assert!(p.ok(), "{uri}: {} {}", p.error, p.detail);
        assert!(p.encrypted, "{uri}");
        assert_eq!(p.path, encrypted, "{uri}");
        assert!(p.exists, "{uri}");
        assert_eq!(p.initial_text, "", "{uri}");
        // (What the app writes while the page is unlocked there.)
        let text = planned(&p, "- wpis\n", true).expect(uri).text;
        assert!(text.contains("tajne") && text.contains("- wpis"), "{text}");

        let o = env.run(uri);
        assert!(!o.ok, "{uri}");
        assert_eq!(o.error, "note_encrypted", "{uri}");
        assert_eq!(o.message, encrypted, "{uri}");
        assert!(!env.exists("journals/2026-11-20.md"), "{uri}");
        assert_eq!(env.read(encrypted), b"{}", "{uri}");
    }

    let open = env.run("brulion://open?page=today");
    assert!(open.ok);
    assert_eq!(open.path, encrypted);

    // With both files the day is its plain one, as the app shows it.
    env.put("journals/2026-11-20.md", b"- jawne\n");
    let o = env.run("brulion://append?text=dopisane");
    assert!(o.ok, "{}", o.error);
    assert_eq!(
        env.read("journals/2026-11-20.md"),
        "- jawne\n- dopisane\n".as_bytes()
    );
    assert_eq!(env.read(encrypted), b"{}");
}
