//! Habits of pages and blocks in notebooks made at random from fixed seeds (docs/SYNTAX.md
//! "Habits"): what must hold whatever is defined where, and in whatever order habits are added,
//! renamed, deleted, ticked and given other schedules. A failure names its seed and the steps.

mod habit_harness;

use std::collections::BTreeMap;

use brulion_app_shell::{AppShell, HabitEntry, HabitScheduleKind};
use brulion_vault::MemFs;
use habit_harness::*;
use serde_json::{Value, json};

/// SplitMix64: the same notebook for a seed on every machine.
struct Random(u64);

impl Random {
    fn below(&mut self, end: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        usize::try_from((z ^ (z >> 31)) % end as u64).unwrap()
    }

    fn one_in(&mut self, n: usize) -> bool {
        self.below(n) == 0
    }

    fn pick<'a, T>(&mut self, of: &'a [T]) -> &'a T {
        &of[self.below(of.len())]
    }
}

type Files = BTreeMap<String, String>;

const NAMES: &[&str] = &["Bieg", "Medytacja", "Joga", "Ćwiczenia żółwia", "Czytanie"];
const SCHEDULES: &[&str] = &[
    "codziennie",
    "pn, śr, pt",
    "wt",
    "co 2 dni",
    "3 razy w tygodniu",
    "2x w miesiącu",
    "bzdura",
];
/// Within the 30 days that `agrees` compares.
const STARTS: &[&str] = &["2026-11-30", "2026-12-01", "2026-12-15"];
/// What is chosen in the form; none: every day.
const WEEKDAYS: &[&[u8]] = &[&[], &[1], &[1, 3, 5], &[2], &[6, 7]];
const KEYS: &[&str] = &["habit", "habit", "nawyk"];

/// A name as a block writes it: plain, with a tag, or as a link.
fn block_name(random: &mut Random) -> String {
    let name = random.pick(NAMES);
    match random.below(6) {
        0 | 1 => format!("{name} {}", random.pick(&["#rano", "#wieczór"])),
        2 => format!("[[{name}]]"),
        3 => format!("[[Inne/{name}|{name}]]"),
        _ => (*name).to_string(),
    }
}

/// What a name says without tags, a link as its label.
fn plain(name: &str) -> String {
    let words: Vec<&str> = name
        .split_whitespace()
        .filter(|word| !word.starts_with('#'))
        .collect();
    let name = words.join(" ");
    let link = name.strip_prefix("[[").and_then(|s| s.strip_suffix("]]"));
    let label = link.and_then(|link| link.rsplit(['|', '/']).next());
    label.unwrap_or(&name).to_lowercase()
}

/// `key: value` or `key:: value` lines that make a habit, with or without a start.
fn properties(random: &mut Random, separator: &str, indent: &str) -> String {
    let schedule = random.pick(SCHEDULES);
    let mut lines = vec![format!(
        "{indent}{}{separator} {schedule}\n",
        random.pick(KEYS)
    )];
    if random.one_in(3) {
        let start = format!("{indent}start{separator} {}\n", random.pick(STARTS));
        lines.insert(random.below(2), start);
    }
    lines.concat()
}

/// Pages that are habits by their frontmatter, their leading lines or both, blocks that define
/// habits, and two weeks of checks. A name is spelled in one way: of several spellings the view
/// makes several habits, the plugin one.
fn random_notebook(random: &mut Random) -> Files {
    let mut files = Files::new();
    let mut spelled: BTreeMap<String, String> = BTreeMap::new();
    for _ in 0..random.below(4) {
        let name = random.pick(NAMES);
        let mut page = String::new();
        let has_frontmatter = !random.one_in(4);
        if has_frontmatter {
            page = format!("---\ntags: [x]\n{}---\n", properties(random, ":", ""));
        }
        if !has_frontmatter || random.one_in(6) {
            page += &properties(random, "::", "");
        }
        let folder = random.pick(&["", "Zdrowie/"]);
        files.insert(format!("{folder}{name}.md"), page + "\nZażółć gęślą jaźń\n");
        spelled.insert(plain(name), (*name).to_string());
    }
    for path in ["Aaa.md", "Nawyki.md", "Żółw.md"] {
        for _ in 0..random.below(3) {
            let name = block_name(random);
            let known = spelled.entry(plain(&name)).or_insert_with(|| name.clone());
            if *known == name {
                let block = format!("- {name}\n{}", properties(random, "::", "  "));
                *files.entry(path.to_string()).or_default() += &block;
            }
        }
    }
    let mut names: Vec<String> = spelled.values().cloned().collect();
    names.extend(NAMES.iter().map(|name| (*name).to_string()));
    for day in 8..=22 {
        let checks: String = (0..random.below(4))
            .map(|_| {
                let mark = random.pick(&["x", "x", "-", " "]);
                format!("- [{mark}] {} #nawyk\n", random.pick(&names))
            })
            .collect();
        if !checks.is_empty() {
            files.insert(format!("journals/2026-12-{day:02}.md"), checks);
        }
    }
    files
}

fn opened(files: &Files) -> (AppShell, MemFs) {
    notebook(&borrowed(files))
}

fn borrowed(files: &Files) -> Vec<(&str, &str)> {
    let files = files.iter();
    files
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect()
}

#[test]
fn the_view_and_the_plugin_agree_on_random_notebooks() {
    for seed in 0..12 {
        let files = random_notebook(&mut Random(seed));
        let (mut shell, _) = opened(&files);
        let label = format!("seed {seed} {files:#?}");
        agrees(&label, &mut shell, &borrowed(&files), "pl");
    }
}

/// The notes of the notebook, without what Brulion keeps in `.brulion/`.
fn notes(fs: &MemFs) -> Files {
    let paths = fs.files_below("/vault").into_iter();
    paths
        .filter(|path| path.ends_with(".md"))
        .map(|path| {
            let text = note(fs, &path);
            (path, text)
        })
        .collect()
}

fn by_id(shell: &mut AppShell) -> BTreeMap<String, HabitEntry> {
    let habits = summary(shell).habits.into_iter();
    habits.map(|habit| (habit.id.clone(), habit)).collect()
}

/// All that is shown of a habit but its name: beside a new habit another may get its tags.
fn shows_beside_the_name(habit: &HabitEntry) -> String {
    shows(habit)[habit.name.len()..].to_string()
}

/// Something done in the view: the method, its parameters, and what it may write.
struct Action {
    method: &'static str,
    params: Value,
}

fn random_action(
    random: &mut Random,
    habits: &BTreeMap<String, HabitEntry>,
    deleted: &[String],
    step: usize,
) -> Option<Action> {
    let schedule = *random.pick(WEEKDAYS);
    let kind = if schedule.is_empty() {
        "daily"
    } else {
        "weekdays"
    };
    if random.one_in(5) {
        // As often as not under the name a deleted one was shown with.
        let name = match deleted {
            [_, ..] if random.one_in(2) => random.pick(deleted).clone(),
            _ => block_name(random),
        };
        let is_taken = habits.values().any(|h| plain(&h.name) == plain(&name));
        return (!is_taken).then(|| Action {
            method: "habits.create",
            params: json!({
                "name": name, "scheduleKind": kind, "weekdays": schedule,
                "writeToMarkdown": !random.one_in(4),
            }),
        });
    }
    let of: Vec<&HabitEntry> = habits.values().collect();
    if of.is_empty() {
        return None;
    }
    let habit = random.pick(&of);
    let id = &habit.id;
    Some(match random.below(6) {
        0 => Action {
            method: "habits.update",
            params: json!({ "habitId": id, "name": format!("Nowy {step}") }),
        },
        1 => Action {
            method: "habits.delete",
            params: json!({ "habitId": id }),
        },
        // The form sends the name it shows.
        2 | 3 => Action {
            method: "habits.update",
            params: json!({
                "habitId": id, "name": habit.name, "scheduleKind": kind, "weekdays": schedule,
            }),
        },
        _ if habit.schedule_kind == HabitScheduleKind::Invalid => return None,
        _ => Action {
            method: "habits.log",
            params: json!({
                "habitId": id, "date": format!("2026-12-{:02}", 5 + random.below(18)),
                "state": random.pick(&["done", "done", "skipped", "clear"]),
            }),
        },
    })
}

#[test]
fn an_action_changes_its_own_habit_alone_and_shows_what_it_answered() {
    for seed in 0..24 {
        let random = &mut Random(1000 + seed);
        let files = random_notebook(random);
        let (mut shell, fs) = opened(&files);
        let mut deleted: Vec<String> = Vec::new();
        let mut steps: Vec<String> = Vec::new();
        for step in 0..14 {
            let before = by_id(&mut shell);
            let notes_before = notes(&fs);
            let Some(Action { method, params }) = random_action(random, &before, &deleted, step)
            else {
                continue;
            };
            steps.push(format!("{method} {params}"));
            let label = format!("seed {seed} {files:#?}\n{steps:#?}");
            let answer = rpc(&mut shell, method, params.clone());

            let after = by_id(&mut shell);
            reopen(&mut shell);
            let lines =
                |habits: &BTreeMap<_, HabitEntry>| habits.values().map(shows).collect::<Vec<_>>();
            assert_eq!(
                lines(&after),
                lines(&by_id(&mut shell)),
                "opened again: {label}"
            );

            let id = if method == "habits.delete" {
                let id = params["habitId"].as_str().unwrap().to_string();
                deleted.push(before[&id].name.clone());
                assert!(!after.contains_key(&id), "{label}");
                id
            } else {
                let answered: HabitEntry = serde_json::from_value(answer["habit"].clone()).unwrap();
                let shown = after.get(&answered.id).map(shows);
                assert_eq!(shown, Some(shows(&answered)), "answered: {label}");
                answered.id
            };
            let others = |habits: &BTreeMap<String, HabitEntry>| -> BTreeMap<String, String> {
                let others = habits.iter().filter(|(other, _)| **other != id);
                others
                    .map(|(id, habit)| (id.clone(), shows_beside_the_name(habit)))
                    .collect()
            };
            assert_eq!(others(&before), others(&after), "other habits: {label}");

            // A tick goes into the note of its day, a new habit into one definition; a definition
            // in a frontmatter changes in one line.
            let notes_after = notes(&fs);
            let changed: Vec<&String> = notes_after
                .iter()
                .filter(|(path, text)| notes_before.get(*path) != Some(text))
                .map(|(path, _)| path)
                .collect();
            let may_change = match method {
                "habits.log" => changed.iter().all(|path| path.starts_with("journals/")),
                "habits.create" => changed.iter().all(|path| !path.starts_with("journals/")),
                _ => changed.is_empty(),
            };
            assert!(may_change && changed.len() <= 1, "{changed:?}: {label}");
            for path in changed {
                let Some(old) = notes_before.get(path).filter(|t| t.starts_with("---\n")) else {
                    continue;
                };
                let new = &notes_after[path];
                let (_, body) = old[4..].split_once("---\n").unwrap();
                if new.ends_with(body) {
                    let lines = old.lines().zip(new.lines());
                    let differ = lines.filter(|(old, new)| old != new).count();
                    assert_eq!(old.lines().count(), new.lines().count(), "{label}");
                    assert_eq!(differ, 1, "{old:?} {new:?}: {label}");
                }
            }
        }
    }
}
