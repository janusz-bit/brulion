//! `tasks.list` carries each task's dependency state (docs/SYNTAX.md "Dependencies"): `dependsOn`
//! (one entry per `⛔` id with the task it waits for), `blocked`, `blockingCount`,
//! `dependencyMissing` and `dependencyCycle`. The state is worked out once per list, and it is right
//! after a change of either task: made in the app (`tasks.toggle`, `tasks.update`) or on disk (a
//! sync, an external editor: `AppShell::apply_external_changes`).

#![forbid(unsafe_code)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use brulion_app_shell::{
    AppShell, ExternalChange, ExternalChangeKind, PlatformKind, ShellConfig, UiLanguage,
};
use brulion_host::testing::FixedClock;
use brulion_vault::{MemFs, VaultFs};
use jiff::civil::date;
use jiff::tz::TimeZone;
use serde_json::{Value, json};

const VAULT: &str = "/notatnik";

fn open(fs: &MemFs) -> AppShell {
    let clock = Arc::new(FixedClock::new(
        date(2026, 12, 14).at(10, 0, 0, 0),
        1_797_242_400_000,
    ));
    let shell = AppShell::new(
        Arc::new(fs.clone()),
        clock,
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            time_zone: TimeZone::UTC,
            vault_path: Some(VAULT.to_owned()),
            ..ShellConfig::default()
        },
    );
    assert_eq!(shell.active_vault_path(), Some(VAULT));
    shell
}

fn write(fs: &MemFs, rel: &str, text: &str) {
    fs.write_file(&format!("{VAULT}/{rel}"), text.as_bytes(), None);
}

fn rpc(shell: &mut AppShell, method: &str, params: Value) -> Value {
    shell
        .handle_rpc(method, params)
        .unwrap_or_else(|e| panic!("{method}: {e}"))
}

/// Every task of `tasks.list`: the open ones (`all`) and the finished ones (`done`).
fn tasks(shell: &mut AppShell) -> Vec<Value> {
    ["all", "done"]
        .into_iter()
        .flat_map(|filter| {
            let list = rpc(shell, "tasks.list", json!({ "filter": filter }));
            list["sections"]
                .as_array()
                .expect("sections")
                .iter()
                .flat_map(|s| s["items"].as_array().expect("items").clone())
                .collect::<Vec<_>>()
        })
        .collect()
}

fn task(shell: &mut AppShell, text: &str) -> Value {
    tasks(shell)
        .into_iter()
        .find(|t| t["text"] == text)
        .unwrap_or_else(|| panic!("no task {text:?}"))
}

fn states(item: &Value) -> Vec<(String, String, Option<String>)> {
    item["dependsOn"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|d| {
                    (
                        d["id"].as_str().unwrap().to_owned(),
                        d["state"].as_str().unwrap().to_owned(),
                        d["text"].as_str().map(str::to_owned),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

fn notebook() -> MemFs {
    let fs = MemFs::new();
    fs.mkdir_p(VAULT);
    write(
        &fs,
        "Budowa.md",
        "- [ ] Wylać fundament 🆔 fund\n\
         - [ ] Postawić ściany 🆔 sciany ⛔ fund\n\
         - [ ] Dach żółwia ⛔ fund,sciany,brak 📅 2026-12-20\n\
         - [x] Projekt 🆔 proj\n\
         - [ ] Pozwolenie ⛔ proj\n",
    );
    write(
        &fs,
        "Kuchnia.md",
        "- [ ] Kura 🆔 kura ⛔ jajko\n\
         - [ ] Jajko 🆔 jajko ⛔ kura\n\
         - [ ] Sam 🆔 sam ⛔ sam\n\
         - [ ] Żwir z innej notatki ⛔ fund\n",
    );
    fs
}

#[test]
fn the_list_says_what_each_task_waits_for() {
    let mut shell = open(&notebook());

    let base = task(&mut shell, "Wylać fundament");
    assert_eq!(base["dependencyId"], "fund");
    assert_eq!(
        base["blockingCount"], 3,
        "the walls, the roof and the gravel"
    );
    assert!(base.get("blocked").is_none() && base.get("dependsOn").is_none());

    let walls = task(&mut shell, "Postawić ściany");
    assert_eq!(walls["blocked"], true);
    assert_eq!(
        states(&walls),
        [("fund".into(), "open".into(), Some("Wylać fundament".into()))]
    );
    // The chip leads to the task: its id is the list's own (`<page>#L<line>`).
    assert_eq!(walls["dependsOn"][0]["taskId"], "Budowa.md#L0");

    let roof = task(&mut shell, "Dach żółwia");
    assert_eq!(roof["blocked"], true);
    assert_eq!(roof["dependencyMissing"], true);
    assert!(roof.get("dependencyCycle").is_none());
    assert_eq!(
        states(&roof),
        [
            ("fund".into(), "open".into(), Some("Wylać fundament".into())),
            (
                "sciany".into(),
                "open".into(),
                Some("Postawić ściany".into())
            ),
            ("brak".into(), "missing".into(), None),
        ]
    );
    assert!(roof["dependsOn"][2].get("taskId").is_none());

    // A done blocker: the chip is there, finished, and nothing blocks.
    let permit = task(&mut shell, "Pozwolenie");
    assert!(permit.get("blocked").is_none());
    assert_eq!(
        states(&permit),
        [("proj".into(), "closed".into(), Some("Projekt".into()))]
    );

    // Another note's task waits for the foundation, too.
    let gravel = task(&mut shell, "Żwir z innej notatki");
    assert_eq!(gravel["blocked"], true);
    assert_eq!(gravel["dependsOn"][0]["taskId"], "Budowa.md#L0");

    for text in ["Kura", "Jajko", "Sam"] {
        assert_eq!(task(&mut shell, text)["dependencyCycle"], true, "{text}");
    }
    // Waiting for its own id, which nothing else has: the cycle says it, no chip of a
    // "finished" task.
    assert!(task(&mut shell, "Sam").get("dependsOn").is_none());
    assert!(
        task(&mut shell, "Dach żółwia")
            .get("dependencyCycle")
            .is_none()
    );
}

#[test]
fn it_is_right_after_a_task_is_done_in_the_app() {
    let mut shell = open(&notebook());
    assert_eq!(task(&mut shell, "Postawić ściany")["blocked"], true);

    let base = task(&mut shell, "Wylać fundament");
    rpc(&mut shell, "tasks.toggle", json!({ "taskId": base["id"] }));

    // The task that waited is free, and its chip says the blocker is finished.
    let walls = task(&mut shell, "Postawić ściany");
    assert!(walls.get("blocked").is_none());
    assert_eq!(states(&walls)[0].1, "closed");
    // The roof still waits for the walls.
    let roof = task(&mut shell, "Dach żółwia");
    assert_eq!(roof["blocked"], true);
    assert_eq!(states(&roof)[0].1, "closed");
    assert_eq!(states(&roof)[1].1, "open");
    assert!(
        task(&mut shell, "Wylać fundament")
            .get("blockingCount")
            .is_none()
    );

    // Reopened: it all comes back.
    rpc(&mut shell, "tasks.toggle", json!({ "taskId": base["id"] }));
    assert_eq!(task(&mut shell, "Postawić ściany")["blocked"], true);
    assert_eq!(task(&mut shell, "Wylać fundament")["blockingCount"], 3);
}

#[test]
fn a_cancelled_blocker_frees_the_task_and_a_cycle_ends_when_one_end_is_done() {
    let mut shell = open(&notebook());
    let hen = task(&mut shell, "Kura");
    rpc(
        &mut shell,
        "tasks.update",
        json!({ "taskId": hen["id"], "status": "cancelled" }),
    );
    let egg = task(&mut shell, "Jajko");
    assert!(egg.get("dependencyCycle").is_none(), "the cycle is broken");
    assert!(egg.get("blocked").is_none(), "the hen is cancelled");
    assert_eq!(states(&egg)[0].1, "closed");
    // A task that is cancelled flags nothing.
    let hen = task(&mut shell, "Kura");
    assert!(hen.get("blocked").is_none() && hen.get("dependencyCycle").is_none());
}

#[test]
fn it_is_right_after_a_change_made_on_disk() {
    let fs = notebook();
    let mut shell = open(&fs);
    assert_eq!(task(&mut shell, "Postawić ściany")["blocked"], true);

    // A sync marks the foundation done in the file.
    write(
        &fs,
        "Budowa.md",
        "- [x] Wylać fundament 🆔 fund ✅ 2026-12-14\n\
         - [ ] Postawić ściany 🆔 sciany ⛔ fund\n\
         - [ ] Dach żółwia ⛔ fund,sciany,brak 📅 2026-12-20\n\
         - [x] Projekt 🆔 proj\n\
         - [ ] Pozwolenie ⛔ proj\n",
    );
    shell
        .apply_external_changes(&[ExternalChange::new(
            ExternalChangeKind::Modified,
            format!("{VAULT}/Budowa.md"),
        )])
        .expect("apply");
    let walls = task(&mut shell, "Postawić ściany");
    assert!(walls.get("blocked").is_none(), "{walls}");
    assert_eq!(states(&walls)[0].1, "closed");
    // The task of another note that waited for it follows, too.
    assert!(
        task(&mut shell, "Żwir z innej notatki")
            .get("blocked")
            .is_none()
    );

    // The note that holds the ids goes: every id that pointed there is missing now.
    fs.remove_file(&format!("{VAULT}/Budowa.md"));
    shell
        .apply_external_changes(&[ExternalChange::new(
            ExternalChangeKind::Removed,
            format!("{VAULT}/Budowa.md"),
        )])
        .expect("apply");
    let gravel = task(&mut shell, "Żwir z innej notatki");
    assert_eq!(gravel["dependencyMissing"], true);
    assert_eq!(states(&gravel)[0].1, "missing");
    assert!(gravel.get("blocked").is_none());
}

#[test]
fn a_chain_of_five_thousand_tasks_is_listed_in_one_pass() {
    let fs = MemFs::new();
    fs.mkdir_p(VAULT);
    let mut text = String::from("- [ ] Zadanie 0 🆔 t0\n");
    for i in 1..5000 {
        text.push_str(&format!("- [ ] Zadanie {i} 🆔 t{i} ⛔ t{}\n", i - 1));
    }
    write(&fs, "Łańcuch.md", &text);
    let mut shell = open(&fs);
    let began = Instant::now();
    let all = tasks(&mut shell);
    let took = began.elapsed();
    assert_eq!(all.len(), 5000);
    assert_eq!(all.iter().filter(|t| t["blocked"] == true).count(), 4999);
    assert!(all.iter().all(|t| t.get("dependencyCycle").is_none()));
    assert!(
        took < Duration::from_secs(30),
        "listing 5000 chained tasks took {took:?}"
    );
}
