//! The commands of extensions as the shell lists and runs them: every command it lists of a
//! built-in runs, with its questions (that the list is what the plugins register:
//! `brulion-wasm-plugins/tests/builtin_commands.rs`); a notebook extension
//! offers its own only while it is on and approved in the version on disk; "Run this version"
//! approves and switches on exactly the version that was shown.

use std::sync::Arc;

use brulion_app_shell::{
    AppShell, ExtensionAnswerQuestionResult, ExtensionAppOverlayDto, ExtensionApprovalReviewResult,
    ExtensionApproveVersionResult, ExtensionPaletteCommandDto, ExtensionQuestionDto,
    ExtensionSummary, ExtensionsListResult, ExtensionsRunCommandResult, PlatformKind, ShellConfig,
    ShellEvent, UiLanguage, one_line_label,
};
use brulion_extensions::CommandInfo;
use brulion_host::testing::FixedClock;
use brulion_vault::{MemFs, VaultFs};
use jiff::civil::date;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

const JOURNAL: &str = "/vault/journals/2026-12-22.md";

fn shell_of(fs: &Arc<MemFs>, platform: PlatformKind, language: UiLanguage) -> AppShell {
    let now = date(2026, 12, 22).at(12, 0, 0, 0);
    AppShell::new(
        Arc::clone(fs) as Arc<dyn VaultFs>,
        Arc::new(FixedClock::new(now, 1_797_937_200_000)),
        ShellConfig {
            platform,
            language,
            vault_path: Some("/vault".to_owned()),
            ..ShellConfig::default()
        },
    )
}

fn rpc<T: DeserializeOwned>(shell: &mut AppShell, method: &str, params: Value) -> T {
    let answer = shell
        .handle_rpc(method, params)
        .unwrap_or_else(|e| panic!("{method}: {e:?}"));
    serde_json::from_value(answer).unwrap_or_else(|e| panic!("{method}: {e}"))
}

fn list(shell: &mut AppShell) -> ExtensionsListResult {
    rpc(shell, "extensions.list", json!({}))
}

fn listed(shell: &mut AppShell, id: &str) -> ExtensionSummary {
    list(shell)
        .extensions
        .into_iter()
        .find(|e| e.id == id)
        .unwrap_or_else(|| panic!("{id} is not listed"))
}

fn run(shell: &mut AppShell, extension: &str, command: &str) -> ExtensionsRunCommandResult {
    rpc(
        shell,
        "extensions.runCommand",
        json!({ "extensionId": extension, "commandId": command }),
    )
}

fn text(fs: &MemFs, path: &str) -> String {
    match fs.read(path, 1 << 20) {
        Ok(Some(bytes)) => String::from_utf8(bytes).unwrap(),
        _ => String::new(),
    }
}

/// What a user could answer: the first choice, an exercise or a text, the form as it stands with
/// its empty fields filled in.
fn some_answer(question: &ExtensionQuestionDto) -> Value {
    match question.kind.as_str() {
        "choose" => json!({ "serial": question.serial, "choice": question.options[0] }),
        "ask" => json!({ "serial": question.serial, "text": "przysiad" }),
        "form" => {
            let values: serde_json::Map<String, Value> = question
                .fields
                .iter()
                .map(|f| {
                    let value = if f.kind == "number" {
                        json!(if f.number_value > 0.0 {
                            f.number_value
                        } else {
                            20.0
                        })
                    } else if f.text_value.is_empty() {
                        json!("codziennie")
                    } else {
                        json!(f.text_value)
                    };
                    (f.key.clone(), value)
                })
                .collect();
            json!({ "serial": question.serial, "formValues": values })
        }
        other => panic!("a question of kind {other}"),
    }
}

/// Answers a command's questions until it has ended.
fn finish(shell: &mut AppShell, first: ExtensionsRunCommandResult) -> (bool, String) {
    let mut question = first.question;
    let (mut ok, mut message) = (first.ok, first.message);
    for _ in 0..10 {
        let Some(asked) = question else {
            return (ok, message);
        };
        let next: ExtensionAnswerQuestionResult =
            rpc(shell, "extensions.answerQuestion", some_answer(&asked));
        (ok, message, question) = (next.ok, next.message, next.next_question);
    }
    panic!("the command asks for ever");
}

#[test]
fn every_command_the_builtins_offer_is_registered_and_runs() {
    let fs = Arc::new(MemFs::new());
    fs.mkdir_p("/vault/journals");
    fs.write_file(
        "/vault/Trening A.md",
        "---\ntags: [plan-treningowy]\n---\n- [[Przysiad ze sztangą]] 3x5 80kg\n".as_bytes(),
        None,
    );
    let mut shell = shell_of(&fs, PlatformKind::Web, UiLanguage::Pl);

    let mut offered = Vec::new();
    for language in ["en", "de", "pl"] {
        let _: Value = rpc(
            &mut shell,
            "settings.set",
            json!({ "patch": { "language": language } }),
        );
        offered.clear();
        for ext in list(&mut shell).extensions {
            assert!(ext.built_in, "{}", ext.id);
            for command in ext.commands {
                assert!(
                    !command.title.trim().is_empty() && command.title != command.id,
                    "{}/{} ({language}): {}",
                    ext.id,
                    command.id,
                    command.title
                );
                offered.push((ext.id.clone(), command.id));
            }
        }
    }
    for expected in [
        ("silownia", "start"),
        ("silownia", "from-catalog"),
        ("silownia", "weight"),
        ("nawyki", "tick"),
        ("nawyki", "add"),
    ] {
        assert!(
            offered
                .iter()
                .any(|(e, c)| (e.as_str(), c.as_str()) == expected),
            "{expected:?} is not offered: {offered:?}"
        );
    }

    for (extension, command) in offered {
        let first = run(&mut shell, &extension, &command);
        let (ok, message) = finish(&mut shell, first);
        assert!(ok, "{extension}/{command}: {message}");
        assert!(!message.is_empty(), "{extension}/{command}");
        assert!(!message.contains("no command"), "{message}");
        assert!(
            !message.starts_with('{'),
            "{extension}/{command}: {message}"
        );
    }
    // They did what they say: the workout and, ticked now that there is one, the habit stand in
    // the journal.
    let first = run(&mut shell, "nawyki", "tick");
    let (ok, message) = finish(&mut shell, first);
    assert!(ok, "{message}");
    let journal = text(&fs, JOURNAL);
    assert!(journal.contains("Przysiad ze sztangą"), "{journal}");
    assert!(
        journal
            .lines()
            .any(|l| l.starts_with("- [x] ") && l.contains("#nawyk")),
        "{journal}"
    );
}

fn hello_note(permissions: &[&str]) -> String {
    let wasm = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../brulion-wasm-plugins/tests/fixtures/example_hello.wasm");
    brulion_wasm_plugins::pack_wasm_plugin_note(
        &std::fs::read(wasm).expect("example_hello.wasm"),
        &brulion_wasm_plugins::PackPluginOptions {
            title: "Hello".into(),
            description: "Test".into(),
            permissions: permissions.iter().map(|p| (*p).to_owned()).collect(),
            overrides: String::new(),
            gzip: true,
            companion_file: None,
            ui_lang: "en".into(),
        },
    )
    .expect("pack")
}

const HELLO: &str = "wasm:Plugins/Hello.md";

fn review(shell: &mut AppShell, id: &str) -> ExtensionApprovalReviewResult {
    rpc(shell, "extensions.approvalReview", json!({ "id": id }))
}

fn run_this_version(shell: &mut AppShell, id: &str, hash: &str) -> ExtensionApproveVersionResult {
    rpc(
        shell,
        "extensions.approveVersion",
        json!({ "id": id, "expectedHash": hash, "enable": true }),
    )
}

#[test]
fn a_command_writes_once_its_questions_are_answered_and_not_before() {
    let fs = Arc::new(MemFs::new());
    fs.mkdir_p("/vault/Plugins");
    fs.write_file(
        "/vault/Plugins/Hello.md",
        hello_note(&["write"]).as_bytes(),
        None,
    );
    let mut shell = shell_of(&fs, PlatformKind::Web, UiLanguage::Pl);
    let shown = review(&mut shell, HELLO).hash;
    assert_eq!(run_this_version(&mut shell, HELLO, &shown).outcome, "ok");

    let asked = run(&mut shell, HELLO, "ask-note")
        .question
        .expect("a question");
    assert_eq!(
        (asked.kind.as_str(), asked.title.as_str()),
        ("ask", "What to note?")
    );
    assert_eq!(asked.extension_title, "Hello");
    assert_eq!(text(&fs, JOURNAL), "", "nothing before the answer");

    // Cancelled: nothing is written, and the question is gone.
    let cancelled: ExtensionAnswerQuestionResult = rpc(
        &mut shell,
        "extensions.answerQuestion",
        json!({ "serial": asked.serial, "cancelled": true }),
    );
    assert!(cancelled.ok && cancelled.next_question.is_none());
    assert_eq!(text(&fs, JOURNAL), "");

    let asked = run(&mut shell, HELLO, "ask-note")
        .question
        .expect("a question");
    let done: ExtensionAnswerQuestionResult = rpc(
        &mut shell,
        "extensions.answerQuestion",
        json!({ "serial": asked.serial, "text": "zażółć gęślą jaźń" }),
    );
    assert!(done.ok, "{}", done.message);
    assert_eq!(done.message, "Noted: zażółć gęślą jaźń");
    assert_eq!(text(&fs, JOURNAL).matches("zażółć gęślą jaźń").count(), 1);

    // Switched off while it waits: the answer writes nothing.
    let asked = run(&mut shell, HELLO, "ask-note")
        .question
        .expect("a question");
    let _: Value = rpc(
        &mut shell,
        "extensions.toggle",
        json!({ "id": HELLO, "enabled": false }),
    );
    let refused: ExtensionAnswerQuestionResult = rpc(
        &mut shell,
        "extensions.answerQuestion",
        json!({ "serial": asked.serial, "text": "po wyłączeniu" }),
    );
    assert!(!refused.ok, "{}", refused.message);
    assert!(!text(&fs, JOURNAL).contains("po wyłączeniu"));

    // Another notebook while it waits: likewise.
    let _: Value = rpc(
        &mut shell,
        "extensions.toggle",
        json!({ "id": HELLO, "enabled": true }),
    );
    let asked = run(&mut shell, HELLO, "ask-note")
        .question
        .expect("a question");
    fs.mkdir_p("/inny");
    let _: Value = rpc(&mut shell, "vault.open", json!({ "path": "/inny" }));
    let refused: ExtensionAnswerQuestionResult = rpc(
        &mut shell,
        "extensions.answerQuestion",
        json!({ "serial": asked.serial, "text": "w innym" }),
    );
    assert!(!refused.ok, "{}", refused.message);
    assert!(!text(&fs, JOURNAL).contains("w innym"));
}

#[test]
fn run_this_version_switches_on_the_version_shown_and_no_other() {
    let page = |code: &str| format!("---\ntags: [extension]\n---\n\n```luau\n{code}\n```\n");
    let id = "page:Rozszerzenia/Żółw.md";
    let file = "/vault/Rozszerzenia/Żółw.md";
    let fs = Arc::new(MemFs::new());
    fs.mkdir_p("/vault/Rozszerzenia");
    fs.write_file(
        file,
        page("brulion.command('a', function() end)").as_bytes(),
        None,
    );
    let mut shell = shell_of(&fs, PlatformKind::Linux, UiLanguage::Pl);
    let shown = review(&mut shell, id).hash;

    // Without the hash of what was shown nothing is approved.
    let refused = shell.handle_rpc(
        "extensions.approveVersion",
        json!({ "id": id, "expectedHash": "", "enable": true }),
    );
    assert_eq!(refused.unwrap_err().code, "invalid_params");
    let before = listed(&mut shell, id);
    assert!(!before.enabled && !before.trusted);

    // The file changed between the showing and the button.
    fs.write_file(
        file,
        page("brulion.command('zły', function() end)").as_bytes(),
        None,
    );
    let changed = run_this_version(&mut shell, id, &shown);
    assert_eq!(changed.outcome, "changed");
    let after = listed(&mut shell, id);
    assert!(!after.enabled && !after.trusted, "{after:?}");

    // The version shown now runs.
    let shown = review(&mut shell, id).hash;
    let _ = shell.drain_events();
    let ok = run_this_version(&mut shell, id, &shown);
    assert_eq!((ok.outcome.as_str(), ok.state.as_str()), ("ok", "on"));
    assert!(ok.message.contains("włączono „Żółw”"), "{}", ok.message);
    let on = listed(&mut shell, id);
    assert!(on.enabled && on.trusted, "{on:?}");
    assert!(
        shell
            .drain_events()
            .iter()
            .any(|e| matches!(e, ShellEvent::ExtensionsChanged { .. })),
        "the window is told"
    );

    // Changed again later: its switch stays, its approval does not.
    fs.write_file(
        file,
        page("brulion.command('b', function() end)").as_bytes(),
        None,
    );
    let stale = listed(&mut shell, id);
    assert!(stale.enabled && !stale.trusted, "{stale:?}");
}

/// The keys of the approvals this device keeps.
fn approved_keys(fs: &MemFs) -> Vec<String> {
    let file: Value =
        serde_json::from_str(&text(fs, "/vault/.brulion/ext-approvals.json")).unwrap_or_default();
    file["approvals"]
        .as_object()
        .map(|o| o.keys().cloned().collect())
        .unwrap_or_default()
}

#[test]
fn a_version_is_approved_and_switched_on_only_as_the_file_its_id_names() {
    let page = |code: &str| format!("---\ntags: [extension]\n---\n\n```luau\n{code}\n```\n");
    let fs = Arc::new(MemFs::new());
    fs.mkdir_p("/vault/Plugins");
    fs.mkdir_p("/obok");
    let good = page("brulion.command('dobry', function() end)");
    fs.write_file("/vault/Good.md", good.as_bytes(), None);
    fs.write_file(
        "/vault/Evil.md",
        page("brulion.command('zły', function() end)").as_bytes(),
        None,
    );
    fs.write_file("/vault/Plugins/lib.luau", b"return 1", None);
    fs.write_file("/obok/Good.md", good.as_bytes(), None);
    // Its title reads like the other page's path, and it is found before it.
    fs.write_file(
        "/vault/A/Evil.md.md",
        page("brulion.command('udaje', function() end)").as_bytes(),
        None,
    );
    let mut shell = shell_of(&fs, PlatformKind::Linux, UiLanguage::Pl);
    let good_hash = review(&mut shell, "page:Good.md").hash;

    // The hash of the harmless page does not switch the other one on; nor does a path that leads
    // out of the notebook, for the review and the approval alike.
    for (id, path) in [
        ("page:Evil.md", "Good.md"),
        ("Evil.md", "Good.md"),
        ("evil", "Good.md"),
        ("file:Plugins/lib.luau", "Good.md"),
        ("silownia", "Good.md"),
        ("page:Good.md", "../vault/Good.md"),
        ("page:Good.md", "/vault/Good.md"),
        ("page:../obok/Good.md", "../obok/Good.md"),
        ("page:/obok/Good.md", ""),
        ("page:..\\obok\\Good.md", ""),
        ("C:/obok/Good.md", ""),
    ] {
        for method in ["extensions.approveVersion", "extensions.approvalReview"] {
            let refused = shell.handle_rpc(
                method,
                json!({ "id": id, "path": path, "expectedHash": good_hash, "enable": true }),
            );
            assert_eq!(
                refused.as_ref().map_err(|e| e.code.as_str()),
                Err("invalid_params"),
                "{method} {id} as {path}: {refused:?}"
            );
        }
    }
    // Another way to write a path is no other id for it.
    for id in ["page:./Good.md", "page:Plugins/../Good.md", "page:/Good.md"] {
        let res = shell.handle_rpc(
            "extensions.approveVersion",
            json!({ "id": id, "expectedHash": good_hash, "enable": true }),
        );
        let approved = res.is_ok_and(|res| res["outcome"] == "ok");
        assert!(!approved, "{id}");
    }
    assert_eq!(approved_keys(&fs), Vec::<String>::new());
    for ext in list(&mut shell).extensions {
        assert!(ext.built_in || !(ext.enabled || ext.trusted), "{ext:?}");
    }

    // The path the id names is taken, and an id names the file it is, not one of a like title.
    assert_eq!(review(&mut shell, "page:Evil.md").path, "Evil.md");
    let res: ExtensionApproveVersionResult = rpc(
        &mut shell,
        "extensions.approveVersion",
        json!({ "id": "page:Good.md", "path": "Good.md", "expectedHash": good_hash }),
    );
    assert_eq!(res.outcome, "ok");
    assert_eq!(approved_keys(&fs), ["Good.md", "page:Good.md"]);
}

#[test]
fn an_id_without_a_prefix_is_the_extension_the_list_names() {
    let fs = Arc::new(MemFs::new());
    fs.mkdir_p("/vault/Plugins");
    fs.write_file(
        "/vault/Żółw.md",
        "---\ntags: [extension]\n---\n\n```luau\nreturn 1\n```\n".as_bytes(),
        None,
    );
    fs.write_file("/vault/Plugins/lib.luau", b"return 1", None);
    fs.write_file("/vault/Plugins/Hello.md", hello_note(&[]).as_bytes(), None);
    let mut shell = shell_of(&fs, PlatformKind::Linux, UiLanguage::Pl);

    for (given, id) in [
        ("Żółw.md", "page:Żółw.md"),
        ("Plugins/lib.luau", "file:Plugins/lib.luau"),
        ("Plugins/Hello.md", HELLO),
    ] {
        let shown = review(&mut shell, given);
        assert_eq!(shown.id, id);
        let res = run_this_version(&mut shell, given, &shown.hash);
        assert_eq!((res.outcome.as_str(), res.state.as_str()), ("ok", "on"));
        let on = listed(&mut shell, id);
        assert!(on.enabled && on.trusted, "{on:?}");
    }
    assert_eq!(
        approved_keys(&fs),
        [
            "Plugins/Hello.md",
            "Plugins/lib.luau",
            "file:Plugins/lib.luau",
            "page:Żółw.md",
            "wasm:Plugins/Hello.md",
            "Żółw.md",
        ]
    );
}

#[test]
fn approved_but_not_an_extension_says_that_it_could_not_be_switched_on() {
    let fs = Arc::new(MemFs::new());
    fs.mkdir_p("/vault");
    // No `#extension` tag: the review can read it, the list does not know it.
    fs.write_file(
        "/vault/Zwykła.md",
        "```luau\nprint(1)\n```\n".as_bytes(),
        None,
    );
    let mut shell = shell_of(&fs, PlatformKind::Linux, UiLanguage::Pl);
    let id = "page:Zwykła.md";
    let shown = review(&mut shell, id).hash;
    let res = run_this_version(&mut shell, id, &shown);
    assert_eq!(
        (res.outcome.as_str(), res.state.as_str()),
        ("not_enabled", "off")
    );
    assert!(
        res.message.contains("nie udało się włączyć"),
        "{}",
        res.message
    );
}

fn palette_command(extension: &str, id: &str, label: &str) -> ExtensionPaletteCommandDto {
    ExtensionPaletteCommandDto {
        extension: extension.to_owned(),
        extension_title: "Żółw".to_owned(),
        command_id: id.to_owned(),
        label: label.to_owned(),
    }
}

/// The commands the palette is told of, as (extension, command).
fn offered(shell: &mut AppShell) -> Vec<(String, String)> {
    list(shell)
        .overlay
        .expect("overlay")
        .commands
        .into_iter()
        .map(|c| (c.extension, c.command_id))
        .collect()
}

#[test]
fn the_vms_commands_are_offered_while_their_extension_may_run() {
    let page = |code: &str| format!("---\ntags: [extension]\n---\n\n```luau\n{code}\n```\n");
    let id = "page:Żółw.md";
    let fs = Arc::new(MemFs::new());
    fs.mkdir_p("/vault");
    fs.write_file("/vault/Żółw.md", page("local a").as_bytes(), None);
    let mut shell = shell_of(&fs, PlatformKind::Linux, UiLanguage::Pl);
    let shown = review(&mut shell, id).hash;
    assert_eq!(run_this_version(&mut shell, id, &shown).outcome, "ok");
    assert!(offered(&mut shell).is_empty(), "no VM told anything yet");

    let told = ExtensionAppOverlayDto {
        commands: vec![
            palette_command(id, "pozdrów", "Pozdrów"),
            palette_command("na-żywo", "x", "Na żywo"),
            palette_command("silownia", "edited", "Edytowana"),
        ],
        running: vec![id.to_owned(), "na-żywo".to_owned(), "silownia".to_owned()],
        live: vec!["na-żywo".to_owned()],
        ..ExtensionAppOverlayDto::default()
    };
    shell.set_host_extension_overlay(Some(told.clone()));
    let pair = |e: &str, c: &str| (e.to_owned(), c.to_owned());
    assert_eq!(
        offered(&mut shell),
        [pair(id, "pozdrów"), pair("na-żywo", "x")]
    );
    // A built-in whose edited source the VM runs offers what that source registers.
    let gym: Vec<String> = listed(&mut shell, "silownia")
        .commands
        .into_iter()
        .map(|c| c.id)
        .collect();
    assert_eq!(gym, ["edited"]);
    assert!(list(&mut shell).overlay.unwrap().running.is_empty());

    // The same overlay told again is no news.
    let _ = shell.drain_events();
    shell.update_host_extension_overlay(Some(told.clone()));
    assert!(shell.drain_events().is_empty());
    let mut other = told;
    other.commands.remove(1);
    shell.update_host_extension_overlay(Some(other));
    assert!(!shell.drain_events().is_empty());

    // Changed since the approval: nothing, before the VM has followed.
    fs.write_file("/vault/Żółw.md", page("local b").as_bytes(), None);
    assert!(offered(&mut shell).is_empty());
    fs.write_file("/vault/Żółw.md", page("local a").as_bytes(), None);
    assert_eq!(offered(&mut shell), [pair(id, "pozdrów")]);

    // Switched off: nothing.
    let _: Value = rpc(
        &mut shell,
        "extensions.toggle",
        json!({ "id": id, "enabled": false }),
    );
    assert!(offered(&mut shell).is_empty());

    // Luau has no engine in the shell: running it says so instead of reporting a success.
    let _: Value = rpc(
        &mut shell,
        "extensions.toggle",
        json!({ "id": id, "enabled": true }),
    );
    let res = run(&mut shell, id, "pozdrów");
    assert!(!res.ok && res.message.contains("Luau"), "{res:?}");
}

#[test]
fn a_users_plugin_offers_its_palette_commands_only() {
    let fs = Arc::new(MemFs::new());
    fs.mkdir_p("/vault/Plugins");
    fs.write_file(
        "/vault/Plugins/Hello.md",
        hello_note(&["write"]).as_bytes(),
        None,
    );
    let mut shell = shell_of(&fs, PlatformKind::Web, UiLanguage::En);
    assert!(offered(&mut shell).is_empty(), "not approved, not on");
    let shown = review(&mut shell, HELLO).hash;
    run_this_version(&mut shell, HELLO, &shown);
    let commands: Vec<String> = offered(&mut shell).into_iter().map(|(_, c)| c).collect();
    assert_eq!(
        commands,
        ["hello", "ask-note"],
        "not the ones with palette = false"
    );
}

#[test]
fn labels_of_extensions_are_one_clean_short_line() {
    assert_eq!(one_line_label("  Zapisz\n\tserię  ", "x"), "Zapisz serię");
    assert_eq!(
        one_line_label("a\u{202e}b\u{200b}c\u{0}\u{7}d", "x"),
        "abc d"
    );
    assert_eq!(one_line_label("\n\u{200b}\t", " start\n"), "start");
    assert_eq!(one_line_label("👩‍💻 kod", "x"), "👩‍💻 kod");
    let hundred = "ż".repeat(100);
    assert_eq!(one_line_label(&hundred, "x"), hundred);
    let cut = one_line_label(&"ż".repeat(101), "x");
    assert_eq!(cut.chars().count(), 100);
    assert!(cut.ends_with('…'));
    let words = one_line_label(&"ab ".repeat(60), "x");
    assert!(
        words.chars().count() <= 100 && words.ends_with('…'),
        "{words}"
    );

    let command = |name: &str, palette: bool, needs_block: bool| CommandInfo {
        extension: "page:X.md".into(),
        name: name.into(),
        label: format!("Usuń\nwszystko {name}"),
        needs_block,
        palette,
        key: String::new(),
        chat: false,
    };
    let commands = [
        command("a", true, false),
        command("ukryte", false, false),
        command("na-bloku", true, true),
    ];
    let shown = brulion_app_shell::palette_commands("page:X.md", "Zły\ntytuł", &commands);
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].label, "Usuń wszystko a");
    assert_eq!(shown[0].extension_title, "Zły tytuł");
    let many: Vec<CommandInfo> = (0..1000)
        .map(|i| command(&i.to_string(), true, false))
        .collect();
    assert_eq!(
        brulion_app_shell::palette_commands("x", "x", &many).len(),
        256
    );
}
