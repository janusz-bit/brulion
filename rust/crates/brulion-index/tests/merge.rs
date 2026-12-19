//! `tst_index_merge.cpp`: the merge of prepared notes — the keys a note is filed under and the
//! planned resolution of its links are derived on worker threads (`VaultIndex::prepare`,
//! `NoteKeys`, `ResolvePlan`), so the index's thread only looks up and inserts. A planned link
//! resolves as the resolution before plans did (a verbatim copy is the reference), and a generated
//! notebook merged from notes prepared on worker threads in the loader's order ends in exactly
//! the state of the same notes indexed one by one, with the same versions and change log.
//!
//! The generated notebooks come from `common::compare::Rng` (the C++'s `QRandomGenerator` gives
//! others): the same properties over other notebooks.

#![allow(clippy::type_complexity, clippy::needless_late_init)]

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use brulion_index::access::{describe_state, link_plans};
use brulion_index::resolve::*;
use brulion_index::smallsets::PathRc;
use brulion_index::textutil::{lower, nfc};
use brulion_index::*;
use brulion_util::paths;
use brulion_util::strings::{utf16_cmp, utf16_len};
use brulion_util::unicode::to_upper;
use common::compare::*;

/// The name tables and link resolution as they were before plans (resolve.cpp at 438d6eb7),
/// over plain hashes of sets: the oracle a planned resolution must agree with.
#[derive(Default)]
struct ReferenceNames {
    by_path: BTreeMap<String, BTreeSet<String>>,
    note_names: BTreeMap<String, BTreeSet<String>>,
    file_names: BTreeMap<String, BTreeSet<String>>,
    aliases: BTreeMap<String, BTreeSet<String>>,
}

fn better(a: &str, b: &str) -> bool {
    let (la, lb) = (utf16_len(a), utf16_len(b));
    la < lb || (la == lb && utf16_cmp(a, b) == std::cmp::Ordering::Less)
}

fn ends_with_segments(path: &str, suffix: &str) -> bool {
    path == suffix
        || (path.len() > suffix.len()
            && path.ends_with(suffix)
            && path.as_bytes()[path.len() - suffix.len() - 1] == b'/')
}

fn note_path_key(path: &str) -> String {
    paths::strip_markdown_extension(&path_key(path)).to_owned()
}

fn best(set: &BTreeSet<String>) -> String {
    let mut b: Option<&String> = None;
    for p in set {
        if b.is_none_or(|x| better(p, x)) {
            b = Some(p);
        }
    }
    b.cloned().unwrap_or_default()
}

fn pick_by_suffix(
    map: &BTreeMap<String, BTreeSet<String>>,
    key: &str,
    name: &str,
    key_of: impl Fn(&str) -> String,
) -> String {
    let Some(set) = map.get(key) else {
        return String::new();
    };
    if !name.contains('/') {
        return best(set);
    }
    let mut b: Option<&String> = None;
    for p in set {
        if b.is_none_or(|x| better(p, x)) && ends_with_segments(&key_of(p), name) {
            b = Some(p);
        }
    }
    b.cloned().unwrap_or_default()
}

impl ReferenceNames {
    fn add_note(&mut self, path: &str, aliases: &[String]) {
        self.by_path
            .entry(path_key(path))
            .or_default()
            .insert(path.into());
        self.note_names
            .entry(note_name_key(path))
            .or_default()
            .insert(path.into());
        for a in aliases {
            let k = alias_key(a);
            if !k.is_empty() {
                self.aliases.entry(k).or_default().insert(path.into());
            }
        }
    }

    fn add_attachment(&mut self, path: &str) {
        self.by_path
            .entry(path_key(path))
            .or_default()
            .insert(path.into());
        self.file_names
            .entry(file_name_key(path))
            .or_default()
            .insert(path.into());
    }

    fn resolve(&self, target: &str, from: &str, form: TargetForm) -> String {
        let t = clean_target(target, form);
        if t.is_empty() {
            return from.to_owned();
        }
        if !t.contains('/') && !t.starts_with('.') {
            return self.resolve_bare(&t, from);
        }
        let norm = paths::normalize(&t);
        if norm.is_empty() {
            return String::new();
        }
        let attachment_first = is_attachment_extension(&paths::extension(&norm));
        let explicit_relative = t.starts_with("./") || t.starts_with("../");
        let from_dir = if from.is_empty() {
            String::new()
        } else {
            paths::dirname(&paths::normalize(from)).to_owned()
        };
        if explicit_relative && !from.is_empty() {
            let hit = self.lookup_path(&paths::join(&from_dir, &t), attachment_first);
            if !hit.is_empty() {
                return hit;
            }
        }
        let exact = self.lookup_path(&norm, attachment_first);
        if !exact.is_empty() {
            return exact;
        }
        if !from_dir.is_empty() && !explicit_relative && !t.starts_with('/') {
            let hit = self.lookup_path(&paths::join(&from_dir, &t), attachment_first);
            if !hit.is_empty() {
                return hit;
            }
        }
        let by_name = self.lookup_name(&lower(&norm));
        if by_name.is_empty() {
            self.lookup_alias(&t)
        } else {
            by_name
        }
    }

    fn resolve_bare(&self, target: &str, from: &str) -> String {
        let lowered = lower(&nfc(target));
        let attachment_first = is_attachment_extension(&paths::extension(&lowered));
        let hit = self.lookup_path(target, attachment_first);
        if !hit.is_empty() {
            return hit;
        }
        let from_dir = paths::dirname(from);
        if !from_dir.is_empty() {
            let hit = self.lookup_path(&paths::join(from_dir, target), attachment_first);
            if !hit.is_empty() {
                return hit;
            }
        }
        let by_name = self.lookup_name(&lowered);
        if by_name.is_empty() {
            self.lookup_alias(target)
        } else {
            by_name
        }
    }

    fn lookup_path(&self, path: &str, attachment_first: bool) -> String {
        let spelled = nfc(path).into_owned();
        let key = lower(&spelled);
        if key.ends_with(".md") || key.ends_with(".markdown") {
            return self.lookup_exact(&key, &spelled);
        }
        if attachment_first {
            let file = self.lookup_exact(&key, &spelled);
            return if file.is_empty() {
                self.lookup_note(&key, &spelled)
            } else {
                file
            };
        }
        let note = self.lookup_note(&key, &spelled);
        if note.is_empty() {
            self.lookup_exact(&key, &spelled)
        } else {
            note
        }
    }

    fn lookup_exact(&self, key: &str, spelled: &str) -> String {
        let Some(set) = self.by_path.get(key) else {
            return String::new();
        };
        let mut b: Option<&String> = None;
        for p in set {
            match b {
                None => b = Some(p),
                Some(x) => {
                    let p_exact = nfc(p) == spelled;
                    let take = if p_exact != (nfc(x) == spelled) {
                        p_exact
                    } else {
                        better(p, x)
                    };
                    if take {
                        b = Some(p);
                    }
                }
            }
        }
        b.cloned().unwrap_or_default()
    }

    fn lookup_note(&self, key: &str, spelled: &str) -> String {
        let md = self.lookup_exact(&format!("{key}.md"), &format!("{spelled}.md"));
        if md.is_empty() {
            self.lookup_exact(&format!("{key}.markdown"), &format!("{spelled}.markdown"))
        } else {
            md
        }
    }

    fn lookup_name(&self, lower_path: &str) -> String {
        let ext = paths::extension(lower_path);
        let md = ext == ".md" || ext == ".markdown";
        let notes = || {
            let stem = if md {
                paths::strip_markdown_extension(lower_path)
            } else {
                lower_path
            };
            pick_by_suffix(&self.note_names, paths::basename(stem), stem, note_path_key)
        };
        let files = || {
            if md || self.file_names.is_empty() {
                return String::new();
            }
            pick_by_suffix(
                &self.file_names,
                paths::basename(lower_path),
                lower_path,
                path_key,
            )
        };
        if is_attachment_extension(&ext) {
            let f = files();
            if f.is_empty() { notes() } else { f }
        } else {
            let n = notes();
            if n.is_empty() { files() } else { n }
        }
    }

    fn lookup_alias(&self, target: &str) -> String {
        if self.aliases.is_empty() {
            return String::new();
        }
        self.aliases
            .get(&alias_key(target))
            .map(best)
            .unwrap_or_default()
    }
}

const TURTLE_NFD: &str = "Z\u{307}o\u{301}\u{142}w"; // Żółw
const LODZ_NFD: &str = "\u{141}o\u{301}dz\u{301}"; // Łódź
const PHOTO_NFD: &str = "zdje\u{328}cie"; // zdjęcie
const TURTLES_NFD: &str = "Z\u{307}o\u{301}\u{142}wie"; // Żółwie (a folder)

const NAMES: &[&str] = &[
    "Żółw",
    TURTLE_NFD,
    "Łódź",
    LODZ_NFD,
    "Gęś",
    "Dom",
    "dom",
    "DOM",
    "Plan",
    "Zażółć gęślą jaźń",
    "Ćma",
    "Projekt",
    "Spotkanie",
    "Dr. Smith",
    "Spotkanie 14.10",
    "C#",
    "raporty",
    "Żurek",
];
const FOLDERS: &[&str] = &[
    "",
    "Projekty",
    "projekty",
    "Archiwum/Stare",
    "Żółwie",
    TURTLES_NFD,
    "Praca",
    "Projekty/Dom",
    "Łąka/Głęboka",
    "x",
];
const TAGS: &[&str] = &[
    "projekt",
    "Praca/raporty",
    "[[Dom]]",
    "żółw",
    "Ćma",
    "[[Łódź]]",
];

fn pick<'a>(rng: &mut Rng, list: &[&'a str]) -> &'a str {
    list[rng.bounded(list.len())]
}

fn in_folder(folder: &str, file: &str) -> String {
    if folder.is_empty() {
        file.to_owned()
    } else {
        format!("{folder}/{file}")
    }
}

fn encode_md(s: &str) -> String {
    s.replace(' ', "%20").replace('#', "%23")
}

fn random_line(rng: &mut Rng) -> String {
    let kind = rng.bounded(24);
    let name = pick(rng, NAMES);
    let other = pick(rng, NAMES);
    let folder = pick(rng, FOLDERS);
    let id = rng.bounded(6);
    match kind {
        0 => format!("- [[{name}]] i [[{other}|inna nazwa]]"),
        1 => format!("- [[{}]]", in_folder(folder, name)),
        2 => format!("- [[./{name}]] oraz [[../{other}]]"),
        3 => format!("- [[/{name}]] i [[{}.md]]", to_upper(other)),
        4 => format!(
            "- [opis]({}.md) i [w górę](../{other}.md) [x]({})",
            encode_md(name),
            encode_md(&in_folder(folder, other))
        ),
        5 => format!("- ![[zdjęcie.png]] ![[Zdjęcie.PNG]] ![[{PHOTO_NFD}.png]] ![[plan.pdf]]"),
        6 => {
            let (a, b) = (pick(rng, TAGS), pick(rng, TAGS));
            format!("- #{a} i #{b}")
        }
        7 => format!("- tekst bloku o żółwiu ^id{id}"),
        8 => format!("- ((id{id})) i !((id{}))", (id + 1) % 6),
        9 => format!("- [[{name}#^id{id}]] i [[#^id{id}]]"),
        10 => format!(
            "- [ ] zadanie 🆔 t{id} ⛔ t{} 📅 2026-10-1{id}",
            (id + 2) % 6
        ),
        11 => format!("- przypomnienie ⏰ 2026-10-{} 08:00 [[{name}]]", 10 + id),
        12 => format!(
            "- [[2026-10-1{id}]] i [[journals/2026-10-1{}]]",
            (id + 3) % 10
        ),
        13 => format!("- [[{name}|{other}]] [[Nieistniejąca {id}]]"),
        14 => format!(
            "- [[Spotkanie 14.10]] [[Dr. Smith]] [[C#]] [[x/../{name}]] [C](C%23.md) [p](A%7CB.md)"
        ),
        15 => format!("- [[{name}#Nagłówek]] [[ {other} ]]"),
        16 => format!("  - podpunkt [[{other}]] #{}", pick(rng, TAGS)),
        17 => format!("- Akapit o {name} i {other}."),
        18 => {
            let f2 = pick(rng, FOLDERS);
            format!(
                "- [[{}]] [[{}]]",
                in_folder(folder, other),
                lower(&in_folder(f2, name))
            )
        }
        19 => format!("- [[c.markdown]] [[{name}.markdown]] ![[assets/zdjęcie.png]]"),
        20 => format!("- [[Remont]] [[Janek]] [[Alias {id}]]"),
        21 => format!("- [[{}/{name}]]", to_upper(pick(rng, FOLDERS))),
        22 => format!("- `[[nie link]]` [[{name}]]"),
        _ => format!("- zwykły tekst {id}"),
    }
}

fn random_header(rng: &mut Rng) -> String {
    let kind = rng.bounded(6);
    let n = rng.bounded(4);
    let name = pick(rng, NAMES);
    match kind {
        0 => format!("---\naliases: [Alias {n}, \"{name}\"]\ntags: [projekt]\n---\n"),
        1 => format!("alias:: Janek, {name}\ntags:: praca\n\n"),
        2 => "---\naliases: [Remont]\n---\n".to_owned(),
        _ => String::new(),
    }
}

#[derive(Debug, Clone)]
struct GenFile {
    path: String,
    content: String,
    attachment: bool,
}

/// A notebook of tricky files.
fn generated_vault(seed: u64, pages: usize) -> Vec<GenFile> {
    let mut rng = Rng::new(seed);
    let mut notes: BTreeMap<String, String> = BTreeMap::new();
    let note = |rng: &mut Rng| {
        let mut text = random_header(rng);
        let lines = rng.bounded(8);
        for _ in 0..lines {
            text += &random_line(rng);
            text.push('\n');
        }
        text
    };
    for i in 0..pages {
        let folder = pick(&mut rng, FOLDERS);
        let name = pick(&mut rng, NAMES);
        let variant = rng.bounded(5);
        let suffix = if variant == 4 { ".markdown" } else { ".md" };
        let file = if variant == 3 {
            format!("{name} {}", i % 7)
        } else {
            name.to_owned()
        };
        let text = note(&mut rng);
        notes.insert(in_folder(folder, &format!("{file}{suffix}")), text);
    }
    for day in 0..10 {
        let text = note(&mut rng);
        notes.insert(format!("journals/2026-10-1{day}.md"), text);
    }
    let text = note(&mut rng);
    notes.insert("journals/2026_10_15.md".into(), text);
    for p in ["Projekt.md", "Praca/raporty.md", "Projekty.md"] {
        let text = note(&mut rng);
        notes.insert(p.into(), text);
    }
    notes.insert("Pusta.md".into(), String::new());
    notes.insert("CRLF.md".into(), "- [[Dom]]\r\n- ((id1)) ^id9\r\n".into());
    let mut out: Vec<GenFile> = notes
        .into_iter()
        .map(|(path, content)| GenFile {
            path,
            content,
            attachment: false,
        })
        .collect();
    for a in [
        "assets/zdjęcie.png".to_owned(),
        "assets/Zdjęcie.PNG".to_owned(),
        format!("assets/{PHOTO_NFD}.png"),
        "plan.pdf".into(),
        "Projekty/plan.pdf".into(),
        "Żółw.png".into(),
        "c.markdown.txt".into(),
    ] {
        out.push(GenFile {
            path: a,
            content: String::new(),
            attachment: true,
        });
    }
    out.sort_by(|a, b| utf16_cmp(&a.path, &b.path));
    out
}

/// The loader's merge order: attachments, the journals newest first, the rest by path; `rank` =
/// the note's position in path order.
fn loader_order(files: &[GenFile], rank: &mut BTreeMap<usize, u64>) -> Vec<usize> {
    let (mut attachments, mut journals, mut rest) = (Vec::new(), Vec::new(), Vec::new());
    let mut position = 0u64;
    for (i, f) in files.iter().enumerate() {
        if f.attachment {
            attachments.push(i);
            continue;
        }
        rank.insert(i, position);
        position += 1;
        if f.path.starts_with("journals/") {
            journals.push(i);
        } else {
            rest.push(i);
        }
    }
    journals.reverse();
    attachments.extend(journals);
    attachments.extend(rest);
    attachments
}

/// Every note of `files` prepared on `threads` threads.
fn prepare_on_threads(
    files: &[GenFile],
    config: &VaultConfig,
    threads: usize,
) -> Vec<Option<PreparedNote>> {
    let mut prepared: Vec<Option<PreparedNote>> = (0..files.len()).map(|_| None).collect();
    std::thread::scope(|s| {
        let handles: Vec<_> = (0..threads)
            .map(|w| {
                s.spawn(move || {
                    let mut out = Vec::new();
                    let mut i = w;
                    while i < files.len() {
                        if !files[i].attachment {
                            out.push((
                                i,
                                VaultIndex::prepare(
                                    &files[i].path,
                                    &files[i].content,
                                    config,
                                    &jiff::tz::TimeZone::UTC,
                                ),
                            ));
                        }
                        i += threads;
                    }
                    out
                })
            })
            .collect();
        for h in handles {
            for (i, p) in h.join().expect("worker") {
                prepared[i] = Some(p);
            }
        }
    });
    prepared
}

fn serial_index(files: &[GenFile], config: &VaultConfig) -> VaultIndex {
    let mut index = VaultIndex::new(config.clone());
    index.begin_batch(Links::Now);
    for f in files {
        index.update(&f.path, if f.attachment { "" } else { &f.content });
    }
    index.end_batch(Links::Now);
    index
}

fn first_difference(a: &[String], b: &[String]) -> String {
    let sa: BTreeSet<&String> = a.iter().collect();
    let sb: BTreeSet<&String> = b.iter().collect();
    if let Some(l) = a.iter().find(|l| !sb.contains(l)) {
        return format!("only in the first: {l}");
    }
    if let Some(l) = b.iter().find(|l| !sa.contains(l)) {
        return format!("only in the second: {l}");
    }
    if a.len() == b.len() {
        String::new()
    } else {
        "duplicate lines".into()
    }
}

fn compare_states(a: &VaultIndex, b: &VaultIndex, what: &str) {
    let (sa, sb) = (describe_state(a), describe_state(b));
    assert!(sa == sb, "{what}: {}", first_difference(&sa, &sb));
}

/// Every note keeps the plans of exactly its links that resolve to nothing.
fn check_kept_plans(index: &VaultIndex, what: &str) {
    for p in link_plans(index) {
        let mut kept = Vec::new();
        if let Some(list) = &p.kept {
            assert!(
                !list.is_empty(),
                "{what}: an empty list kept for {}",
                p.path
            );
            for &(i, has_key) in list {
                kept.push(i);
                assert!(has_key, "{}", p.path);
            }
        }
        kept.sort_unstable();
        assert_eq!(
            kept, p.unresolved,
            "{what}: {} keeps plans for other links than the unresolved ones",
            p.path
        );
    }
}

fn describe_changes(c: &IndexChanges) -> String {
    let notes: Vec<&str> = c.notes.iter().map(|p| &**p).collect();
    format!(
        "{} {} [{}]",
        u8::from(c.complete),
        u8::from(c.names),
        notes.join("|")
    )
}

#[test]
fn planned_resolution_as_before() {
    let rows: &[(&str, u64, bool, bool)] = &[
        ("notes only", 1, false, false),
        ("notes and aliases", 2, false, true),
        ("notes and attachments", 3, true, false),
        ("everything", 4, true, true),
        ("everything, other files", 5, true, true),
    ];
    for &(row, seed, attachments, aliases) in rows {
        let mut rng = Rng::new(seed);
        let mut table = NameTable::new();
        let mut reference = ReferenceNames::default();
        let mut froms: Vec<String> = vec![String::new(), "Notatka.md".into()];
        for f in generated_vault(seed, 120) {
            let p: PathRc = Arc::from(f.path.as_str());
            if f.attachment {
                if !attachments {
                    continue;
                }
                table.add_attachment(&p);
                reference.add_attachment(&f.path);
                continue;
            }
            let names = if aliases {
                brulion_markdown::parse_note(
                    &f.path,
                    &f.content,
                    &VaultConfig::default(),
                    &jiff::tz::TimeZone::UTC,
                )
                .aliases
            } else {
                Vec::new()
            };
            table.add_note(&p, &names);
            reference.add_note(&f.path, &names);
            froms.push(f.path.clone());
        }
        let mut targets: Vec<String> = [
            "",
            "#^id1",
            "  ",
            "/",
            "./",
            "..",
            "../..",
            "[[Dom]]",
            "[[Dom|domek]]",
            "Dom#Nagłówek",
            "Dom\\|x",
            "a\\b",
            ".hidden",
            "Remont",
            "Janek",
            "Alias 2",
            "plan.pdf",
            "PLAN.PDF",
            "zdjęcie.png",
            &format!("{PHOTO_NFD}.png"),
            "assets/zdjęcie",
            "c.markdown",
        ]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
        for n in NAMES {
            targets.extend([
                (*n).to_owned(),
                to_upper(n),
                format!("{n}.md"),
                format!("{n}.markdown"),
                format!("{n}.png"),
                format!("./{n}"),
                format!("../{n}"),
                format!("/{n}"),
                format!(" {n} "),
            ]);
            for folder in FOLDERS {
                targets.push(in_folder(folder, n));
                targets.push(format!("{}.md", in_folder(&lower(folder), n)));
            }
        }
        for _ in 0..200 {
            let base = targets[rng.bounded(targets.len())].clone();
            let ends = ["/", "#x", " ", ".md", "/../x"];
            targets.push(base + ends[rng.bounded(ends.len())]);
        }
        let mut sampled: Vec<String> = vec![
            String::new(),
            "Notatka.md".into(),
            "x/y/z.md".into(),
            format!("{TURTLES_NFD}/Plan.md"),
        ];
        for _ in 0..12 {
            sampled.push(froms[rng.bounded(froms.len())].clone());
        }
        let mut cases: Vec<(String, String, TargetForm)> = Vec::new();
        let mut plans: Vec<ResolvePlan> = Vec::new();
        for t in &targets {
            for from in &sampled {
                for form in [TargetForm::Raw, TargetForm::Parsed] {
                    cases.push((t.clone(), from.clone(), form));
                    plans.push(ResolvePlan::new(t, from, form));
                }
            }
        }
        // Completed on another thread.
        let plans = std::thread::spawn(move || {
            for p in &plans {
                p.complete();
            }
            plans
        })
        .join()
        .expect("worker");
        for (i, (target, from, form)) in cases.iter().enumerate() {
            let expected = reference.resolve(target, from, *form);
            let lazily = table.resolve(target, from, *form);
            let planned = table.resolve_plan(&plans[i]);
            let again = table.resolve_plan(&plans[i]);
            let s = |p: &Option<PathRc>| p.as_deref().unwrap_or("").to_owned();
            assert!(
                s(&lazily) == expected && s(&planned) == expected && s(&again) == expected,
                "{row}: {target} from {from} ({form:?}): {} / {} / {}, before: {expected}",
                s(&lazily),
                s(&planned),
                s(&again)
            );
        }
    }
}

#[test]
fn prepared_keys_as_on_the_index_thread() {
    for f in generated_vault(7, 80) {
        if f.attachment {
            continue;
        }
        let parsed = brulion_markdown::parse_note(
            &f.path,
            &f.content,
            &VaultConfig::default(),
            &jiff::tz::TimeZone::UTC,
        );
        let e = Arc::new(make_entry(&f.path, Arc::from(f.content.as_str()), parsed));
        let e2 = e.clone();
        let on_worker = std::thread::spawn(move || {
            let keys = make_note_keys(&e2, true);
            (
                keys.names.path_key.clone(),
                keys.names.name_key.clone(),
                keys.names.alias_keys.clone(),
                keys.folders.clone(),
                keys.name_link_keys.clone(),
                keys.tag_blocks.clone(),
                keys.plans.len(),
            )
        })
        .join()
        .expect("worker");
        let here = make_note_keys(&e, false);
        let what = &f.path;
        assert_eq!(on_worker.0, path_key(&f.path), "{what}");
        assert_eq!(on_worker.1, note_name_key(&f.path), "{what}");
        assert_eq!(on_worker.2, here.names.alias_keys, "{what}");
        assert_eq!(on_worker.3, here.folders, "{what}");
        assert_eq!(on_worker.3, note_folder_keys(&f.path), "{what}");
        assert_eq!(on_worker.4, here.name_link_keys, "{what}");
        assert!(on_worker.4.contains(&note_name_key(&f.path)), "{what}");
        assert_eq!(on_worker.5, here.tag_blocks, "{what}");
        assert_eq!(on_worker.6, e.link_keys.len(), "{what}");
    }
}

#[test]
fn changes_since_asked_again() {
    let mut index = VaultIndex::default();
    index.update("Żółw.md", "- [[Łódź]]\n");
    let before = index.version();
    index.update("Łódź.md", "- tekst ^id1\n");
    let first = index.changes_since(before);
    assert_eq!(
        describe_changes(&index.changes_since(before)),
        describe_changes(&first)
    );
    assert_eq!(common::strs(&first.notes), ["Łódź.md", "Żółw.md"]); // relinked too
    assert!(first.names);
    index.update("Gęś.md", "- ((id1))\n");
    assert_eq!(
        common::strs(&index.changes_since(before).notes),
        ["Gęś.md", "Łódź.md", "Żółw.md"]
    );
    let now = index.version();
    assert_eq!(describe_changes(&index.changes_since(now)), "1 0 []");
    index.update("Łódź.md", "- inny tekst ^id1\n");
    assert_eq!(
        common::strs(&index.changes_since(now).notes),
        ["Gęś.md", "Łódź.md"]
    );
    assert!(!index.changes_since(now).names);
    index.clear();
    assert!(!index.changes_since(now).complete);
}

#[test]
fn load_equals_serial() {
    for (row, seed, pages) in [
        ("small", 11u64, 40usize),
        ("medium", 12, 250),
        ("dense", 13, 400),
    ] {
        let files = generated_vault(seed, pages);
        let config = VaultConfig::default();
        let mut prepared = prepare_on_threads(&files, &config, 4);
        let mut loaded = VaultIndex::new(config.clone());
        let mut rank = BTreeMap::new();
        let order = loader_order(&files, &mut rank);
        let base = loaded.reserve_sequence(rank.len());
        for chunk in order.chunks(16) {
            loaded.begin_batch(Links::Now);
            for &i in chunk {
                if files[i].attachment {
                    loaded.update(&files[i].path, "");
                } else {
                    let p = prepared[i].take().expect("prepared");
                    loaded.update_prepared(p, Some(base + rank[&i]));
                }
            }
            loaded.end_batch(Links::Now);
        }
        let serial = serial_index(&files, &config);
        check_kept_plans(&loaded, &format!("{row}: loaded"));
        check_kept_plans(&serial, &format!("{row}: serial"));
        compare_states(&loaded, &serial, &format!("{row}: loaded"));
        compare_indexes(&loaded, &serial, &format!("{row}: loaded"));
        assert_eq!(
            describe_recency(&loaded),
            describe_recency(&serial),
            "{row}"
        );
    }
}

#[test]
fn prepared_merge_changes_like_update() {
    let files = generated_vault(21, 150);
    let config = VaultConfig::default();
    let mut prepared = prepare_on_threads(&files, &config, 3);
    let mut by_update = VaultIndex::new(config.clone());
    let mut by_prepared = VaultIndex::new(config.clone());
    assert_eq!(by_prepared.version(), by_update.version());
    let mut step = 0;
    let mut rank = BTreeMap::new();
    for i in loader_order(&files, &mut rank) {
        let before = by_update.version();
        assert_eq!(by_prepared.version(), before);
        if files[i].attachment {
            by_update.update(&files[i].path, "");
            by_prepared.update(&files[i].path, "");
        } else {
            by_update.update(&files[i].path, &files[i].content);
            by_prepared.update_prepared(prepared[i].take().expect("prepared"), None);
        }
        assert_eq!(by_prepared.version(), by_update.version());
        assert_eq!(
            describe_changes(&by_prepared.changes_since(before)),
            describe_changes(&by_update.changes_since(before))
        );
        step += 1;
        if step % 25 == 0 {
            compare_states(&by_prepared, &by_update, &format!("step {step}"));
        }
    }
    compare_states(&by_prepared, &by_update, "merged");
    check_kept_plans(&by_prepared, "merged");
    let mut rng = Rng::new(99);
    let mut present: Vec<String> = files
        .iter()
        .filter(|f| !f.attachment)
        .map(|f| f.path.clone())
        .collect();
    for edit in 0..90 {
        let path = present[rng.bounded(present.len())].clone();
        let kind = rng.bounded(6);
        let before = by_update.version();
        if kind == 0 {
            by_update.remove(&path);
            by_prepared.remove(&path);
            present.retain(|p| *p != path);
        } else if kind == 1 {
            let folder = pick(&mut rng, FOLDERS);
            let name = pick(&mut rng, NAMES);
            let to = in_folder(folder, &format!("{name}.md"));
            if present.contains(&to) {
                continue;
            }
            let text = random_line(&mut rng) + "\n";
            by_update.rename(&path, &to, &text);
            by_prepared.rename(&path, &to, &text);
            present.retain(|p| *p != path);
            present.push(to);
        } else {
            let text = format!(
                "{}{}\n{}\n",
                random_header(&mut rng),
                random_line(&mut rng),
                random_line(&mut rng)
            );
            by_update.update(&path, &text);
            let (p2, t2, c2) = (path.clone(), text.clone(), config.clone());
            let p = std::thread::spawn(move || {
                VaultIndex::prepare(&p2, &t2, &c2, &jiff::tz::TimeZone::UTC)
            })
            .join()
            .expect("worker");
            by_prepared.update_prepared(p, None);
        }
        assert_eq!(by_prepared.version(), by_update.version());
        assert_eq!(
            describe_changes(&by_prepared.changes_since(before)),
            describe_changes(&by_update.changes_since(before)),
            "edit {edit}"
        );
        if edit % 15 == 0 {
            check_kept_plans(&by_prepared, &format!("edit {edit}"));
            check_kept_plans(&by_update, &format!("edit {edit}"));
        }
    }
    check_kept_plans(&by_prepared, "edited");
    check_kept_plans(&by_update, "edited");
    compare_states(&by_prepared, &by_update, "edited");
    compare_indexes(&by_prepared, &by_update, "edited");
}
