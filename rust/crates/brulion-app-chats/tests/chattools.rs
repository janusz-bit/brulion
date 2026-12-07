//! Port of `tests/app/shell/tst_chattools.cpp`: tool call summaries and tool-only fallback
//! answers in both English and Polish (all 19 summary rows + 6 answer cases).

use std::sync::{Arc, Mutex};

use brulion_acp::ToolCall;
use brulion_app_chats::tools::{
    ToolStep, done_count, ended_tools, tool_calls_summary, tool_summary, tools_answer,
};
use brulion_tr::Translator;

static TR_LOCK: Mutex<()> = Mutex::new(());

fn polish_translator(context: &str, source: &str, _disambig: &str) -> Option<String> {
    if context != "ChatTools" {
        return None;
    }
    let s = match source {
        "read %n file(s)" => "przeczytano %n plik|przeczytano %n pliki|przeczytano %n plików",
        "edited %n file(s)" => "zmieniono %n plik|zmieniono %n pliki|zmieniono %n plików",
        "deleted %n file(s)" => "usunięto %n plik|usunięto %n pliki|usunięto %n plików",
        "moved %n file(s)" => "przeniesiono %n plik|przeniesiono %n pliki|przeniesiono %n plików",
        "searched %n time(s)" => "szukano %n raz|szukano %n razy|szukano %n razy",
        "ran %n command(s)" => {
            "uruchomiono %n polecenie|uruchomiono %n polecenia|uruchomiono %n poleceń"
        }
        "fetched %n web page(s)" => {
            "pobrano %n stronę internetową|pobrano %n strony internetowe|pobrano %n stron internetowych"
        }
        "took %n step(s)" => "wykonano %n krok|wykonano %n kroki|wykonano %n kroków",
        "%n other step(s)" => "%n inny krok|%n inne kroki|%n innych kroków",
        "%n step(s) failed" => {
            "%n krok się nie powiódł|%n kroki się nie powiodły|%n kroków się nie powiodło"
        }
        "Done." => "Gotowe.",
        "Done:" => "Zrobione:",
        _ => return None,
    };
    Some(s.to_owned())
}

fn steps_of(spec: &[&str]) -> Vec<ToolStep> {
    spec.iter()
        .map(|s| {
            let (kind, status) = s.split_once(':').unwrap_or((s, "completed"));
            ToolStep::new(kind, status)
        })
        .collect()
}

fn times(n: usize, kind: &str, status: &str) -> Vec<ToolStep> {
    (0..n).map(|_| ToolStep::new(kind, status)).collect()
}

fn concat(parts: &[Vec<ToolStep>]) -> Vec<ToolStep> {
    parts.iter().flat_map(|v| v.iter().cloned()).collect()
}

#[test]
fn summary_rows_english_and_polish() {
    let _guard = TR_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let rows: Vec<(&str, Vec<ToolStep>, &str, &str)> = vec![
        ("none", vec![], "", ""),
        (
            "one read",
            times(1, "read", "completed"),
            "Read 1 file",
            "Przeczytano 1 plik",
        ),
        (
            "reads, commands, an edit",
            concat(&[
                times(3, "read", "completed"),
                times(2, "execute", "completed"),
                times(1, "edit", "completed"),
            ]),
            "Read 3 files · ran 2 commands · edited 1 file",
            "Przeczytano 3 pliki · uruchomiono 2 polecenia · zmieniono 1 plik",
        ),
        (
            "5 and 22",
            concat(&[
                times(5, "read", "completed"),
                times(22, "edit", "completed"),
            ]),
            "Read 5 files · edited 22 files",
            "Przeczytano 5 plików · zmieniono 22 pliki",
        ),
        (
            "12 and 14",
            concat(&[
                times(12, "execute", "completed"),
                times(14, "delete", "completed"),
            ]),
            "Ran 12 commands · deleted 14 files",
            "Uruchomiono 12 poleceń · usunięto 14 plików",
        ),
        (
            "in the order done",
            steps_of(&["edit:completed", "read:completed", "edit:completed"]),
            "Edited 2 files · read 1 file",
            "Zmieniono 2 pliki · przeczytano 1 plik",
        ),
        (
            "moves, searches",
            concat(&[
                times(1, "move", "completed"),
                times(2, "search", "completed"),
            ]),
            "Moved 1 file · searched 2 times",
            "Przeniesiono 1 plik · szukano 2 razy",
        ),
        (
            "searched once, 5 times",
            concat(&[
                times(1, "search", "completed"),
                times(5, "fetch", "completed"),
            ]),
            "Searched 1 time · fetched 5 web pages",
            "Szukano 1 raz · pobrano 5 stron internetowych",
        ),
        (
            "web pages 1",
            times(1, "fetch", "completed"),
            "Fetched 1 web page",
            "Pobrano 1 stronę internetową",
        ),
        (
            "web pages 23",
            times(23, "fetch", "completed"),
            "Fetched 23 web pages",
            "Pobrano 23 strony internetowe",
        ),
        (
            "more than three kinds",
            concat(&[
                times(1, "read", "completed"),
                times(1, "execute", "completed"),
                times(1, "edit", "completed"),
                times(2, "search", "completed"),
                times(1, "fetch", "completed"),
            ]),
            "Read 1 file · ran 1 command · edited 1 file · 3 other steps",
            "Przeczytano 1 plik · uruchomiono 1 polecenie · zmieniono 1 plik · 3 inne kroki",
        ),
        (
            "other steps last",
            steps_of(&["think:completed", "read:completed"]),
            "Read 1 file · 1 other step",
            "Przeczytano 1 plik · 1 inny krok",
        ),
        (
            "other steps, 5",
            concat(&[
                times(1, "read", "completed"),
                times(5, "other", "completed"),
            ]),
            "Read 1 file · 5 other steps",
            "Przeczytano 1 plik · 5 innych kroków",
        ),
        (
            "only other steps",
            steps_of(&[
                "think:completed",
                "other:completed",
                ":completed",
                "żółć:completed",
            ]),
            "Took 4 steps",
            "Wykonano 4 kroki",
        ),
        (
            "one unknown step",
            times(1, "switch_mode", "completed"),
            "Took 1 step",
            "Wykonano 1 krok",
        ),
        (
            "failed apart",
            concat(&[times(1, "read", "completed"), times(2, "execute", "failed")]),
            "Read 1 file · 2 steps failed",
            "Przeczytano 1 plik · 2 kroki się nie powiodły",
        ),
        (
            "only failed, 1",
            times(1, "edit", "failed"),
            "1 step failed",
            "1 krok się nie powiódł",
        ),
        (
            "only failed, 5",
            times(5, "execute", "failed"),
            "5 steps failed",
            "5 kroków się nie powiodło",
        ),
        (
            "running",
            steps_of(&["read:in_progress", "execute:pending"]),
            "Read 1 file · ran 1 command",
            "Przeczytano 1 plik · uruchomiono 1 polecenie",
        ),
    ];

    brulion_tr::set_translator(None);
    for (label, steps, english, _) in &rows {
        assert_eq!(tool_summary(steps), *english, "english row: {label}");
        let calls: Vec<ToolCall> = steps
            .iter()
            .map(|s| ToolCall {
                title: "Krok".to_owned(),
                kind: s.kind.clone(),
                status: s.status.clone(),
                ..ToolCall::default()
            })
            .collect();
        assert_eq!(tool_calls_summary(&calls), *english, "calls row: {label}");
    }

    brulion_tr::set_translator(Some(Arc::new(polish_translator) as Arc<Translator>));
    for (label, steps, _, polish) in &rows {
        assert_eq!(tool_summary(steps), *polish, "polish row: {label}");
    }
    brulion_tr::set_translator(None);
}

#[test]
fn tools_answer_english_and_polish() {
    let _guard = TR_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let steps = concat(&[times(1, "read", "completed"), times(1, "edit", "completed")]);

    brulion_tr::set_translator(None);
    assert_eq!(
        tools_answer(
            &steps,
            &["Read Dom.md".to_owned(), " Edit Dom.md ".to_owned()]
        ),
        "Read 1 file · edited 1 file\n\n- Read Dom.md\n- Edit Dom.md"
    );
    assert_eq!(tools_answer(&[], &[]), "Done.");
    assert_eq!(
        tools_answer(
            &times(2, "", "completed"),
            &["Read Zakupy.md".to_owned(), String::new()]
        ),
        "Took 2 steps\n\n- Read Zakupy.md"
    );

    brulion_tr::set_translator(Some(Arc::new(polish_translator) as Arc<Translator>));
    assert_eq!(
        tools_answer(
            &steps,
            &["Read Dom.md".to_owned(), "Edit Dom.md".to_owned()]
        ),
        "Przeczytano 1 plik · zmieniono 1 plik\n\n- Read Dom.md\n- Edit Dom.md"
    );
    assert_eq!(tools_answer(&[], &[]), "Gotowe.");
    assert_eq!(
        tools_answer(&[], &["Zapisz „Dom”".to_owned()]),
        "Zrobione:\n\n- Zapisz „Dom”"
    );
    brulion_tr::set_translator(None);
}

#[test]
fn ended_tools_and_done_count() {
    let calls = vec![
        ToolCall {
            title: "Read Dom.md".to_owned(),
            kind: "read".to_owned(),
            status: "completed".to_owned(),
            ..ToolCall::default()
        },
        ToolCall {
            title: "Run tests".to_owned(),
            kind: "execute".to_owned(),
            status: "failed".to_owned(),
            ..ToolCall::default()
        },
    ];
    let (steps, titles) = ended_tools(&calls);
    assert_eq!(steps.len(), 2);
    assert_eq!(titles, vec!["Read Dom.md", "Run tests"]);
    assert_eq!(done_count(&steps), 1);
}
