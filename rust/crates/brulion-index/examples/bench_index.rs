//! Plain-timing benchmark of the index crate on the inputs of `tests/bench/bench_index.cpp`,
//! generated exactly as `tests/bench/benchdata.h` generates them (each input's size and SHA-256
//! prefix is printed as `[bench] input …` lines, so the two sides can be checked for identity),
//! the suite's rows in its order at its small profile's sizes (1000 / 10 000 notes,
//! relocationVault 1250 / 5000): building, the first search, preparing and merging, the index
//! cache (encode, snapshot, decode), incremental updates (with and without the search), one large
//! note in the full-text index, search, suggestions, the query language and its cache, links,
//! unlinked references on a long line, relocation plans (whole and stepped), tags as pages, the
//! vault-wide lists. Not here: `memory` (heap statistics: this crate forbids the `unsafe` a
//! counting allocator or glibc's `mallinfo2` needs), `openFromDisk` and `moveImpact` (a vault on
//! disk and the notebook module's loader and relocationImpact, not in Rust).
//! `scripts/index-bench.py` runs it against the same rows compiled from the C++ at -O2.
//!
//! Run: `cargo run --release -p brulion-index --example bench_index [filter]`. Prints
//! `row<TAB>ns` per row: the median of seven timed batches of about 100 ms each, or for work done
//! once (building, preparing, the cache) the median of three to five runs. relocationSteps' "turns"
//! rows print a count ×1000.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use brulion_index::indexcache::{FileStat, Identity, Reader};
use brulion_index::query::{QueryOptions, parse_query};
use brulion_index::relocate::RelocationPlanner;
use brulion_index::search::{FORMAT_VERSION, SearchIndex, decode_search};
use brulion_index::snapshot::{encode_index, take_snapshot};
use brulion_index::{
    DEFAULT_SEARCH_LIMIT, FileMove, Links, PreparedNote, QueryCache, VaultConfig, VaultIndex,
    run_query,
};
use brulion_util::strings::utf16_cmp;
use jiff::ToSpan;
use jiff::civil::{Date, Weekday, date};
use sha2::{Digest, Sha256};

// ---- benchdata.h (as brulion-markdown's bench_markdown ports it) ---------------------------------

/// splitmix64 — small, fast, deterministic.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: i64) -> i64 {
        if n <= 0 {
            0
        } else {
            (self.next() % n as u64) as i64
        }
    }
    fn range(&mut self, lo: i64, hi: i64) -> i64 {
        lo + self.below(hi - lo + 1)
    }
    fn chance(&mut self, percent: i64) -> bool {
        self.below(100) < percent
    }
    fn pick<'a>(&mut self, list: &[&'a str]) -> &'a str {
        list[self.below(list.len() as i64) as usize]
    }
}

const WORDS: &[&str] = &[
    "notatka",
    "zadanie",
    "żółw",
    "łódź",
    "projekt",
    "spotkanie",
    "raport",
    "zakupy",
    "kawa",
    "ogród",
    "dom",
    "praca",
    "źródło",
    "gęś",
    "jabłko",
    "książka",
    "rower",
    "wakacje",
    "budżet",
    "faktura",
    "umowa",
    "klient",
    "szkolenie",
    "prezentacja",
    "zespół",
    "termin",
    "pomysł",
    "plan",
    "lista",
    "pytanie",
    "odpowiedź",
    "wiadomość",
    "telefon",
    "mama",
    "tata",
    "dzieci",
    "szkoła",
    "lekarz",
    "apteka",
    "samochód",
    "przegląd",
    "ubezpieczenie",
    "podatek",
    "rachunek",
    "prąd",
    "gaz",
    "woda",
    "czynsz",
    "remont",
    "kuchnia",
    "łazienka",
    "farba",
    "ściana",
    "podłoga",
    "wycieczka",
    "góry",
    "morze",
    "pociąg",
    "bilet",
    "hotel",
    "przepis",
    "obiad",
    "kolacja",
    "śniadanie",
    "chleb",
    "masło",
    "ser",
    "mleko",
    "jajka",
    "pomidory",
    "ziemniaki",
    "cebula",
    "czosnek",
    "marchew",
    "truskawki",
    "czereśnie",
    "wiśnie",
    "śliwki",
    "gruszki",
    "orzechy",
    "miód",
    "herbata",
    "sok",
    "woda",
    "bieganie",
    "siłownia",
    "basen",
    "spacer",
    "pies",
    "kot",
    "weterynarz",
    "urodziny",
    "prezent",
    "kwiaty",
    "tort",
    "goście",
    "przyjęcie",
    "muzyka",
    "film",
    "serial",
    "teatr",
    "koncert",
    "wystawa",
    "muzeum",
    "biblioteka",
    "artykuł",
    "wpis",
    "blog",
    "kod",
    "błąd",
    "poprawka",
    "wydanie",
    "wersja",
    "testy",
    "serwer",
    "kopia",
    "synchronizacja",
    "hasło",
    "konto",
    "bank",
    "przelew",
    "oszczędności",
    "inwestycja",
    "emerytura",
    "zdrowie",
    "sen",
    "dieta",
    "witaminy",
    "wizyta",
    "badanie",
    "wynik",
    "recepta",
    "się",
    "jest",
    "oraz",
    "ale",
    "że",
    "też",
    "bardzo",
    "jutro",
    "dzisiaj",
    "później",
    "wcześniej",
    "zawsze",
    "trzeba",
    "można",
    "warto",
    "chyba",
    "może",
    "właśnie",
    "w",
    "z",
    "na",
    "do",
    "o",
    "i",
    "dla",
    "po",
    "przed",
    "między",
    "pod",
    "nad",
];

const TAG_NAMES: &[&str] = &[
    "praca",
    "dom",
    "zakupy",
    "projekt/brulion",
    "zdrowie",
    "ogród",
    "finanse",
    "książki",
    "podróże",
    "rodzina",
    "pomysły",
    "do-przeczytania",
    "ważne",
    "spotkania",
    "projekt/kuchnia",
    "nauka",
];

fn today() -> Date {
    date(2026, 10, 17)
}

fn capitalized(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(first) => first.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

fn sentence(r: &mut Rng, min_words: i64, max_words: i64) -> String {
    let n = r.range(min_words, max_words);
    let mut s = String::new();
    for i in 0..n {
        if i > 0 {
            s.push(' ');
        }
        s += r.pick(WORDS);
        if i + 1 < n && r.chance(6) {
            s.push(',');
        }
    }
    let mut end = ".";
    if !r.chance(85) {
        end = if r.chance(50) { "!" } else { "?" };
    }
    capitalized(&s) + end
}

fn iso(d: Date) -> String {
    d.strftime("%Y-%m-%d").to_string()
}

fn add_days(d: Date, n: i64) -> Date {
    d.checked_add(n.days()).unwrap()
}

fn page_target(r: &mut Rng, pages: i64) -> String {
    if pages <= 0 {
        return "Strona 0".into();
    }
    let popular = r.chance(25);
    let n = if popular {
        r.below(pages.min(10))
    } else {
        r.below(pages)
    };
    format!("Strona {n}")
}

fn item_text(r: &mut Rng, pages: i64, note_index: i64, block_index: i64) -> String {
    let shift = r.range(-60, 60);
    let base = add_days(today(), shift);
    let kind = r.below(100);
    let mut t = if kind < 14 {
        format!("[ ] {} 📅 {}", sentence(r, 3, 8), iso(base))
    } else if kind < 18 {
        let text = sentence(r, 3, 8);
        let days_ago = r.below(10);
        format!("[x] {text} ✅ {}", iso(add_days(base, -days_ago)))
    } else if kind < 20 {
        format!("[ ] {} 📅 {} 🔁 every week", sentence(r, 3, 6), iso(base))
    } else if kind < 24 {
        let text = sentence(r, 3, 8);
        let hour = r.range(7, 21);
        let on_the_hour = r.chance(50);
        format!(
            "{text} ⏰ {} {hour}:{}",
            iso(base),
            if on_the_hour { "00" } else { "30" }
        )
    } else if kind < 26 {
        format!("TODO {}", sentence(r, 3, 8))
    } else {
        sentence(r, 4, 16)
    };
    if r.chance(22) {
        t += &format!(" [[{}]]", page_target(r, pages));
    }
    if r.chance(18) {
        t += &format!(" #{}", r.pick(TAG_NAMES));
    }
    if r.chance(8) {
        t = format!("**{t}**");
    }
    if r.chance(3) {
        t += &format!(" https://example.com/{note_index}/{block_index}");
    }
    if r.chance(3) {
        let ref_page = r.below(pages.max(1));
        let ref_block = r.below(5);
        t += &format!(" ((b{ref_page}x{ref_block}))");
    }
    if block_index < 5 && r.chance(20) {
        t += &format!(" ^b{note_index}x{block_index}");
    }
    t
}

fn outline_note(r: &mut Rng, blocks: i64, pages: i64, note_index: i64, max_depth: i64) -> String {
    let mut out = String::new();
    let mut depth = 0;
    for b in 0..blocks {
        let mv = r.below(10);
        if mv < 3 && depth + 1 < max_depth && b > 0 {
            depth += 1;
        } else if mv < 5 && depth > 0 {
            depth -= r.range(1, depth);
        }
        out += &" ".repeat(depth as usize * 2);
        out += "- ";
        out += &item_text(r, pages, note_index, b);
        out.push('\n');
        if r.chance(4) {
            out += &" ".repeat(depth as usize * 2 + 2);
            out += "collapsed:: true\n";
        }
    }
    out
}

fn table_block(r: &mut Rng, rows: i64) -> String {
    let mut t = String::from("| Pozycja | Ilość | Cena | Razem |\n|---|--:|--:|--:|\n");
    for _ in 0..rows {
        let item = capitalized(r.pick(WORDS));
        let quantity = r.range(1, 9);
        let zloty = r.range(1, 120);
        let grosze = r.range(10, 99);
        t += &format!("| {item} | {quantity} | {zloty},{grosze} zł | =[Ilość]*[Cena] |\n");
    }
    t + "| Suma | | | =sum(above) |\n"
}

fn calc_block(r: &mut Rng, lines: i64) -> String {
    let mut c = String::from("```calc\n");
    for i in 0..lines {
        match i % 5 {
            0 => c += &format!("czynsz = {} zł\n", r.range(1500, 3200)),
            1 => {
                let zloty = r.range(80, 300);
                let grosze = r.range(10, 99);
                c += &format!("prąd = {zloty},{grosze} zł + 23%\n");
            }
            2 => c += &format!("dojazd = {} km * 0,85 zł/km\n", r.range(10, 400)),
            3 => c += &format!("Jedzenie: {} zł * 4\n", r.range(200, 500)),
            _ => c += "suma\n",
        }
    }
    c + "```\n"
}

fn document_note(r: &mut Rng, note_index: i64, pages: i64, target_bytes: usize) -> String {
    let mut out = String::new();
    if r.chance(20) {
        let tag1 = r.pick(TAG_NAMES);
        let tag2 = r.pick(TAG_NAMES);
        let mut fm = format!("---\ntags: [{tag1}, {tag2}]\n");
        if r.chance(50) {
            fm += &format!("aliases: [Alias {note_index}]\n");
        }
        out += &fm;
        out += "status: aktywny\n---\n";
    }
    let title1 = capitalized(r.pick(WORDS));
    let title2 = r.pick(WORDS);
    out += &format!("# {title1} {title2} {note_index}\n\n");
    let mut section = 0;
    while out.len() < target_bytes {
        let kind = r.below(100);
        if kind < 30 {
            let mut p = String::new();
            let n = r.range(2, 6);
            for s in 0..n {
                if s > 0 {
                    p.push(' ');
                }
                p += &sentence(r, 5, 14);
                if r.chance(15) {
                    p += &format!(" Zobacz [[{}]].", page_target(r, pages));
                }
                if r.chance(10) {
                    p += &format!(" #{}", r.pick(TAG_NAMES));
                }
            }
            out += &p;
            out += "\n\n";
        } else if kind < 65 {
            let blocks = r.range(3, 12);
            out += &outline_note(r, blocks, pages, note_index, 3);
            out.push('\n');
        } else if kind < 75 {
            section += 1;
            out += &format!("## {} {section}\n\n", capitalized(r.pick(WORDS)));
        } else if kind < 80 {
            let rows = r.range(3, 8);
            out += &table_block(r, rows);
            out.push('\n');
        } else if kind < 84 {
            let lines = r.range(4, 10);
            out += &calc_block(r, lines);
            out.push('\n');
        } else if kind < 88 {
            out += &format!(
                "```cpp\nint main() {{\n    return {};\n}}\n```\n\n",
                r.below(100)
            );
        } else if kind < 92 {
            let title = sentence(r, 2, 5);
            let body = sentence(r, 5, 14);
            out += &format!("> [!note] {title}\n> {body}\n\n");
        } else {
            let text = sentence(r, 3, 8);
            let due = r.range(-20, 40);
            let remind = r.range(-5, 20);
            out += &format!(
                "- [ ] {text} 📅 {} ⏰ {} 09:00\n\n",
                iso(add_days(today(), due)),
                iso(add_days(today(), remind))
            );
        }
    }
    out
}

/// A file of a synthetic vault.
struct VaultFile {
    path: String,
    content: String,
}

/// `bench::makeVault`: one third daily notes (outlines, newest 2026-10-17 backwards), the rest
/// pages "Strony/Folder F/Strona N.md" (50 folders) with document content.
fn make_vault(notes: i64, seed: u64) -> Vec<VaultFile> {
    let mut r = Rng(seed);
    let mut out = Vec::with_capacity(notes as usize);
    let pages = notes - notes / 3;
    let mut journal = 0;
    let mut page = 0;
    for i in 0..notes {
        let size_class = r.below(100);
        let bytes = if size_class < 70 {
            r.range(300, 1500)
        } else if size_class < 95 {
            r.range(1500, 5000)
        } else {
            r.range(5000, 20000)
        };
        if i % 3 == 0 {
            let d = add_days(today(), -journal);
            journal += 1;
            out.push(VaultFile {
                path: format!("journals/{}.md", iso(d)),
                content: outline_note(&mut r, (bytes / 80).max(3), pages, i, 4),
            });
        } else {
            let n = page;
            page += 1;
            out.push(VaultFile {
                path: format!("Strony/Folder {}/Strona {n}.md", n % 50),
                content: document_note(&mut r, n, pages, bytes as usize),
            });
        }
    }
    out
}

/// `bench::digest(files)`: SHA-256 over every path, "\n", content, "\0" (first 16 hex digits).
fn digest(files: &[VaultFile]) -> String {
    let mut h = Sha256::new();
    for f in files {
        h.update(f.path.as_bytes());
        h.update(b"\n");
        h.update(f.content.as_bytes());
        h.update([0u8]);
    }
    h.finalize()[..8]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn report(name: &str, files: &[VaultFile]) {
    let bytes: usize = files.iter().map(|f| f.content.len()).sum();
    println!(
        "[bench] input {name}: {bytes} bytes, sha256 {}",
        digest(files)
    );
}

/// The moved page "Strona n" of relocationVault(): pages with n % 20 < 3 are in "Projekty".
fn in_projekty(n: i64) -> bool {
    n % 20 < 3
}

/// `^Strony/(Folder \d+)/Strona (\d+)\.md$`: the folder and the page number.
fn page_of(path: &str) -> Option<(&str, i64)> {
    let rest = path.strip_prefix("Strony/")?;
    let (folder, file) = rest.split_once('/')?;
    let digits = folder.strip_prefix("Folder ")?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let n = file.strip_prefix("Strona ")?.strip_suffix(".md")?;
    if n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some((folder, n.parse().ok()?))
}

/// bench_index.cpp's `relocationVault(notes)`.
fn relocation_vault(notes: i64) -> Vec<VaultFile> {
    let mut files = make_vault(notes, 77);
    let mut page_count = 0;
    for f in &mut files {
        let Some((folder, n)) = page_of(&f.path) else {
            continue;
        };
        page_count += 1;
        if in_projekty(n) {
            f.path = format!("Projekty/{folder}/Strona {n}.md");
        }
    }
    let steps = (page_count / 20).max(1);
    for (i, f) in files.iter_mut().enumerate() {
        let i = i as i64;
        if i % 10 == 5 {
            let n = 20 * ((i * 7) % steps) + i % 3;
            let target = format!("Projekty/Folder {}/Strona {n}", n % 50);
            f.content += &format!(
                "- Zobacz [[{target}]] i #[[{target}]] oraz [[Strona {}]]\n",
                n + 1
            );
        }
        if i % 200 == 7 {
            f.content += "\n```query\ntag:praca path:Projekty/ ref:[[Projekty/Folder 1/Strona 1]]\n```\n\n```query\ntag:[[Projekty/Folder 1/Strona 1]] -tag:dom\n```\n";
        }
    }
    files.push(VaultFile {
        path: "Projekty/Praca.md".into(),
        content: "# Praca\n\n- strona tagu #ważne\n".into(),
    });
    files.push(VaultFile {
        path: "Dom.md".into(),
        content: "- dom i ogród\n".into(),
    });
    files.push(VaultFile {
        path: "Projekt/Kuchnia.md".into(),
        content: "- przepisy #dom\n".into(),
    });
    files
}

fn moves_of(files: &[VaultFile], from: &str, to: &str) -> Vec<FileMove> {
    let prefix = format!("{from}/");
    files
        .iter()
        .filter_map(|f| {
            if f.path == from {
                Some(FileMove {
                    from: f.path.clone(),
                    to: to.to_owned(),
                })
            } else {
                f.path.strip_prefix(&prefix).map(|rest| FileMove {
                    from: f.path.clone(),
                    to: format!("{to}/{rest}"),
                })
            }
        })
        .collect()
}

fn build(files: &[VaultFile]) -> VaultIndex {
    let mut index = VaultIndex::default();
    index.begin_batch(Links::Now);
    for f in files {
        index.update(&f.path, &f.content);
    }
    index.end_batch(Links::Now);
    index
}

/// Nanoseconds per call of `f`: the median of seven batches of about 100 ms each.
fn measure(mut f: impl FnMut()) -> f64 {
    let mut n: u64 = 2;
    let per_batch = loop {
        let t = Instant::now();
        for _ in 0..n {
            f();
        }
        let took = t.elapsed();
        if took >= Duration::from_millis(10) {
            let k =
                (n as u128 * Duration::from_millis(100).as_nanos() / took.as_nanos().max(1)) as u64;
            break (k.max(2) + 1) & !1;
        }
        n *= 2;
    };
    let mut samples: Vec<f64> = Vec::new();
    for _ in 0..7 {
        let t = Instant::now();
        for _ in 0..per_batch {
            f();
        }
        samples.push(t.elapsed().as_nanos() as f64 / per_batch as f64);
    }
    samples.sort_by(f64::total_cmp);
    samples[samples.len() / 2]
}

fn row(name: &str, ns: f64) {
    println!("{name}\t{ns:.0}");
}

/// The median of `k` timed runs of `run`, each after an untimed `setup` (benchdata.h's `timeOnce`,
/// repeated).
fn once<S>(k: usize, mut setup: impl FnMut() -> S, mut run: impl FnMut(&mut S)) -> (f64, S) {
    let mut last = None;
    let mut samples: Vec<f64> = (0..k)
        .map(|_| {
            let mut state = setup();
            let t = Instant::now();
            run(&mut state);
            let ns = t.elapsed().as_nanos() as f64;
            last = Some(state);
            ns
        })
        .collect();
    samples.sort_by(f64::total_cmp);
    (samples[samples.len() / 2], last.expect("k > 0"))
}

fn report_text(name: &str, text: &str) {
    let d: String = Sha256::digest(text.as_bytes())[..8]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    println!("[bench] input {name}: {} bytes, sha256 {d}", text.len());
}

const POPULAR: &str = "Strony/Folder 1/Strona 1.md";

fn identity() -> Identity {
    Identity::current(
        &VaultConfig::default(),
        "bench",
        FORMAT_VERSION,
        "6.12.0",
        "",
    )
}

/// The generated vaults and their indexes, made when a row first needs them.
#[derive(Default)]
struct Fixtures {
    vaults: BTreeMap<i64, Vec<VaultFile>>,
    indexes: BTreeMap<i64, VaultIndex>,
    relocation: BTreeMap<i64, (Vec<VaultFile>, VaultIndex)>,
}

impl Fixtures {
    fn files(&mut self, n: i64) -> &Vec<VaultFile> {
        self.vaults.entry(n).or_insert_with(|| {
            let files = make_vault(n, 42);
            report(&format!("makeVault {n} notes"), &files);
            files
        })
    }

    /// The index of `files(n)`, its full-text index built.
    fn index(&mut self, n: i64) -> (&Vec<VaultFile>, &mut VaultIndex) {
        self.files(n);
        let files = &self.vaults[&n];
        let index = self.indexes.entry(n).or_insert_with(|| {
            let mut index = build(files);
            index.flush_search();
            index
        });
        (files, index)
    }

    /// relocationVault(n) and its index (no full-text index).
    fn relocation(&mut self, n: i64) -> &mut (Vec<VaultFile>, VaultIndex) {
        self.relocation.entry(n).or_insert_with(|| {
            let files = relocation_vault(n);
            report(&format!("relocationVault {n} notes"), &files);
            let index = build(&files);
            (files, index)
        })
    }
}

fn largest(files: &[VaultFile], pages_only: bool) -> String {
    // By UTF-16 length (the C++'s QString::size()); the first of the largest.
    let mut path = POPULAR.to_owned();
    let mut best = 0;
    for f in files {
        if pages_only && f.path.starts_with("journals/") {
            continue;
        }
        let len = f.content.encode_utf16().count();
        if len > best {
            best = len;
            path = f.path.clone();
        }
    }
    path
}

fn main() {
    let filter = std::env::args().nth(1).unwrap_or_default();
    let wanted = |name: &str| name.contains(filter.as_str());
    let mut fx = Fixtures::default();
    let config = VaultConfig::default();
    let today = date(2026, 10, 17);

    // ---- building ---------------------------------------------------------------------------
    for n in [1000, 10000] {
        let name = format!("buildInMemory {n} notes");
        if !wanted(&name) {
            continue;
        }
        let files = fx.files(n);
        let (ns, index) = once(5, VaultIndex::default, |index| *index = build(files));
        assert_eq!(index.paths().len(), n as usize);
        row(&name, ns);
    }
    for n in [1000, 10000] {
        let name = format!("firstSearch {n} notes");
        if !wanted(&name) {
            continue;
        }
        let files = fx.files(n);
        let (ns, index) = once(3, || build(files), |index| index.flush_search());
        assert_eq!(index.pending_search_documents(), 0);
        row(&name, ns);
    }
    for n in [1000, 10000] {
        let name = format!("prepare {n} notes");
        if !wanted(&name) {
            continue;
        }
        let files = fx.files(n);
        let (ns, prepared) = once(
            3,
            || Vec::<PreparedNote>::with_capacity(files.len()),
            |prepared| {
                for f in files {
                    prepared.push(VaultIndex::prepare(
                        &f.path,
                        &f.content,
                        &config,
                        &jiff::tz::TimeZone::UTC,
                    ));
                }
            },
        );
        assert_eq!(prepared.len(), n as usize);
        row(&name, ns);
    }
    for n in [1000, 10000] {
        let name = format!("mergePrepared {n} notes");
        if !wanted(&name) {
            continue;
        }
        let files = fx.files(n);
        // The loader's order: the journals newest first, then the rest by path; recency by path.
        let mut by_path: Vec<usize> = (0..files.len()).collect();
        by_path.sort_by(|&a, &b| utf16_cmp(&files[a].path, &files[b].path));
        let mut rank = vec![0u64; files.len()];
        let mut journals = Vec::new();
        let mut order = Vec::new();
        let prefix = format!("{}/", config.journals_folder);
        for (r, &i) in by_path.iter().enumerate() {
            rank[i] = r as u64;
            if files[i].path.starts_with(&prefix) {
                journals.push(i);
            } else {
                order.push(i);
            }
        }
        journals.reverse();
        journals.extend(order);
        let order = journals;
        let (ns, (_, index)) = once(
            3,
            || {
                let prepared: Vec<Option<PreparedNote>> = files
                    .iter()
                    .map(|f| {
                        Some(VaultIndex::prepare(
                            &f.path,
                            &f.content,
                            &config,
                            &jiff::tz::TimeZone::UTC,
                        ))
                    })
                    .collect();
                (prepared, VaultIndex::new(config.clone()))
            },
            |(prepared, index)| {
                index.begin_batch(Links::AtEnd);
                let base = index.reserve_sequence(files.len());
                for &i in &order {
                    let p = prepared[i].take().expect("prepared");
                    index.update_prepared(p, Some(base + rank[i]));
                }
                index.end_batch(Links::AtEnd);
            },
        );
        assert_eq!(index.paths().len(), n as usize);
        row(&name, ns);
    }

    // ---- the index cache ------------------------------------------------------------------------
    let stat_one = |_: &str| {
        Some(FileStat {
            size: 1,
            mtime_ms: 1,
        })
    };
    for n in [1000, 10000] {
        let name = format!("cacheEncode {n} notes");
        if !wanted(&name) {
            continue;
        }
        let (_, index) = fx.index(n);
        let (ns, out) = once(3, Vec::new, |out| {
            *out = encode_index(index, identity(), &stat_one)
        });
        assert!(out.len() > n as usize * 100);
        eprintln!("[bench] index cache {n} notes: {} bytes", out.len());
        row(&name, ns);
    }
    for n in [1000, 10000] {
        let name = format!("cacheSnapshot {n} notes");
        if !wanted(&name) {
            continue;
        }
        let (_, index) = fx.index(n);
        let (ns, snapshot) = once(
            3,
            || None,
            |snapshot| *snapshot = Some(take_snapshot(index, identity(), &stat_one)),
        );
        let snapshot = snapshot.expect("taken");
        assert_eq!(snapshot.note_count(), n as usize);
        assert!(snapshot.has_search());
        row(&name, ns);
    }
    for n in [1000, 10000] {
        let name = format!("cacheDecode {n} notes");
        if !wanted(&name) {
            continue;
        }
        let (files, index) = fx.index(n);
        let sizes: BTreeMap<&str, i64> = files
            .iter()
            .map(|f| (f.path.as_str(), f.content.len() as i64))
            .collect();
        let bytes = encode_index(index, identity(), &|p: &str| {
            Some(FileStat {
                size: sizes.get(p).copied().unwrap_or(0),
                mtime_ms: 1,
            })
        });
        let contents: Vec<(&str, Arc<str>)> = files
            .iter()
            .map(|f| (f.path.as_str(), Arc::from(f.content.as_str())))
            .collect();
        let (ns, decoded) = once(
            3,
            || 0usize,
            |decoded| {
                let reader = Reader::open(bytes.clone(), &identity()).expect("valid");
                for (path, content) in &contents {
                    if let Some(r) = reader.find(path) {
                        *decoded +=
                            usize::from(reader.decode_note(r, path, content, &config).is_some());
                    }
                }
                let search = decode_search(reader.search_body().expect("a search section"));
                assert!(search.is_some());
            },
        );
        assert_eq!(decoded, n as usize);
        row(&name, ns);
    }

    // ---- incremental updates ------------------------------------------------------------------
    for change in [
        "append to journal",
        "edit popular page",
        "edit 20 KB page",
        "rename popular page",
    ] {
        for flush in [false, true] {
            let name = format!(
                "incrementalUpdate 10000 notes {change}{}",
                if flush { " + search" } else { "" }
            );
            if !wanted(&name) {
                continue;
            }
            let (files, index) = fx.index(10000);
            let mut path = files[0].path.clone();
            if change.contains("popular") {
                path = POPULAR.to_owned();
            }
            if change.contains("20 KB") {
                path = largest(files, true);
            }
            let original = index.content(&path).expect("indexed").to_string();
            let edited =
                format!("{original}\n- nowy wpis o [[Strona 3]] #praca ⏰ 2026-10-20 09:00\n");
            let renamed = "Strony/Folder 1/Strona pierwsza.md";
            let mut flip = 0u64;
            let ns = measure(|| {
                if change.starts_with("rename") {
                    if flip & 1 == 1 {
                        index.rename(renamed, &path, &original);
                    } else {
                        index.rename(&path, renamed, &original);
                    }
                } else {
                    index.update(&path, if flip & 1 == 1 { &original } else { &edited });
                }
                flip += 1;
                if flush {
                    index.flush_search();
                }
            });
            if change.starts_with("rename") {
                if index.contains(renamed) {
                    index.rename(renamed, &path, &original);
                }
            } else {
                index.update(&path, &original);
            }
            index.flush_search();
            row(&name, ns);
        }
    }

    // ---- one large note in the full-text index ------------------------------------------------
    for kb in [50i64, 200, 1000] {
        let name = format!("searchLargeNote {kb} KB note");
        if !wanted(&name) {
            continue;
        }
        let big = document_note(&mut Rng(kb as u64), 99999, 500, kb as usize * 1024);
        report_text(&format!("searchLargeNote {kb} KB"), &big);
        let (_, index) = fx.index(1000);
        let path = "Strony/Duża notatka.md";
        let other = format!("{big}\nkoniec\n");
        let mut flip = 0u64;
        let ns = measure(|| {
            index.update(path, if flip & 1 == 1 { &big } else { &other });
            flip += 1;
            index.flush_search();
        });
        index.remove(path);
        index.flush_search();
        row(&name, ns);
    }
    for kb in [50i64, 200, 1000] {
        let name = format!("searchApplyLargeNote {kb} KB note");
        if !wanted(&name) {
            continue;
        }
        let (_, index) = fx.index(1000);
        let mut search = SearchIndex::default();
        for p in index.paths().iter() {
            let content = index.content(p).expect("indexed");
            search.set::<&str>(p, p, &[], &content);
        }
        let big = document_note(&mut Rng(kb as u64), 99999, 500, kb as usize * 1024);
        let path = "Strony/Duża notatka.md";
        let a = SearchIndex::prepare::<&str>(path, &[], &big);
        let b = SearchIndex::prepare::<&str>(path, &[], &format!("{big}\nkoniec\n"));
        search.set_document(path, a.clone(), 0);
        let mut flip = 0u64;
        // (The C++ passes the Document by value too: a QList copy is shared, this clone is not;
        // the clone is a small part of the set.)
        let ns = measure(|| {
            search.set_document(path, if flip & 1 == 1 { a.clone() } else { b.clone() }, 0);
            flip += 1;
        });
        row(&name, ns);
    }

    // ---- search and suggestions -----------------------------------------------------------------
    for (label, q) in [
        ("exact", "spotkanie"),
        ("prefix", "spot"),
        ("folded", "zolw"),
        ("diacritics", "żółw"),
        ("fuzzy", "spotkanei"),
        ("two words", "budżet faktura"),
        ("common word", "się"),
        ("one letter", "s"),
        ("no hits", "xyzzyqwerty"),
        ("title", "Strona 1234"),
        ("five words", "kupić farbę do ogrodu jutro"),
    ] {
        let name = format!("search 10000 notes {label}");
        if wanted(&name) {
            let (_, index) = fx.index(10000);
            row(
                &name,
                measure(|| drop(index.search(q, DEFAULT_SEARCH_LIMIT))),
            );
        }
    }
    for (label, prefix) in [
        ("'stro'", "stro"),
        ("empty", ""),
        ("'Strona 12'", "Strona 12"),
        ("fuzzy 'sotrna'", "sotrna"),
    ] {
        let name = format!("suggestPages 10000 notes {label}");
        if wanted(&name) {
            let (_, index) = fx.index(10000);
            row(&name, measure(|| drop(index.suggest_pages(prefix, 20))));
        }
    }
    for (label, text) in [("'kawa ogród'", "kawa ogród"), ("empty", "")] {
        let name = format!("suggestBlocks 10000 notes {label}");
        if wanted(&name) {
            let (_, index) = fx.index(10000);
            row(&name, measure(|| drop(index.suggest_blocks(text, 20))));
        }
    }

    // ---- the query language ---------------------------------------------------------------------
    let options = QueryOptions::default();
    for (label, source) in [
        ("open due this week", "status:open due:<=+7d sort:due"),
        ("overdue", "status:open due:overdue sort:due limit:20"),
        ("tag praca", "tag:praca"),
        ("tag + -tag", "type:tasks tag:zakupy -tag:dom"),
        ("all tasks sorted", "type:tasks sort:due,-priority,page"),
        ("text group page", "type:blocks \"łódź\" group:page"),
        ("reminders week", "remind:this-week"),
        ("ref popular", "type:blocks ref:[[Strona 1]]"),
    ] {
        let name = format!("query 10000 notes {label}");
        if !wanted(&name) {
            continue;
        }
        let (_, index) = fx.index(10000);
        assert!(parse_query(source).is_ok(), "{source}");
        row(
            &name,
            measure(|| {
                let q = parse_query(source).expect("valid");
                drop(run_query(&q, index, today, Weekday::Monday, &options));
            }),
        );
    }
    for (label, source) in [
        ("tag praca", "tag:praca"),
        ("all tasks sorted", "type:tasks sort:due,-priority,page"),
    ] {
        for cached in [true, false] {
            let name = format!(
                "queryCache 10000 notes {label}, one note edited, {}",
                if cached { "QueryCache" } else { "runQuery" }
            );
            if !wanted(&name) {
                continue;
            }
            let (files, index) = fx.index(10000);
            let path = files[0].path.clone();
            let original = index.content(&path).expect("indexed").to_string();
            let edited = format!("{original}\n- [ ] nowe zadanie #praca 📅 2026-10-20\n");
            let query = parse_query(source).expect("valid");
            let mut cache = QueryCache::default();
            cache.run(&query, index, today, Weekday::Monday, &options);
            let mut flip = 0u64;
            let mut sink = 0usize;
            let ns = measure(|| {
                index.update(&path, if flip & 1 == 1 { &original } else { &edited });
                flip += 1;
                sink += if cached {
                    cache
                        .run(&query, index, today, Weekday::Monday, &options)
                        .total
                } else {
                    run_query(&query, index, today, Weekday::Monday, &options).total
                };
            });
            index.update(&path, &original);
            index.flush_search();
            std::hint::black_box(sink);
            row(&name, ns);
        }
    }

    // ---- links ----------------------------------------------------------------------------------
    for what in [
        "backlinks popular",
        "backlinks journal",
        "linksTo popular",
        "unlinked popular",
        "outgoing 20 KB page",
        "resolveLink",
    ] {
        let name = format!("links 10000 notes {what}");
        if !wanted(&name) {
            continue;
        }
        let (files, index) = fx.index(10000);
        let journal = files[0].path.clone();
        let big = largest(files, false);
        let mut sink = 0usize;
        let ns = measure(|| {
            sink += match what {
                "backlinks popular" => index.backlinks(POPULAR).len(),
                "backlinks journal" => index.backlinks(&journal).len(),
                "linksTo popular" => index.links_to(POPULAR).len(),
                "unlinked popular" => index.unlinked_references(POPULAR).len(),
                "outgoing 20 KB page" => index.outgoing_links(&big).len(),
                _ => usize::from(index.resolve_link("strona 4321", &journal).is_some()),
            };
        });
        std::hint::black_box(sink);
        row(&name, ns);
    }
    for mentions in [1000, 5000, 20000] {
        let name = format!("unlinkedLongLine {mentions} partial mentions on one line");
        if !wanted(&name) {
            continue;
        }
        let mut index = VaultIndex::default();
        index.update("Strona 1.md", "# Strona 1\n");
        let mut line = String::new();
        for i in 0..mentions {
            line += &format!("Strona 1{} ", i % 10);
        }
        index.update("Długa notatka.md", &format!("{line}i na końcu Strona 1.\n"));
        row(
            &name,
            measure(|| assert_eq!(index.unlinked_references("Strona 1.md").len(), 1)),
        );
    }

    // ---- moving, renaming, tags as pages (relocationVault) -------------------------------------
    for n in [1250, 5000] {
        for what in ["folder rename", "folder move", "page rename"] {
            let name = format!("planRelocation {n} notes {what}");
            if !wanted(&name) {
                continue;
            }
            let (files, index) = fx.relocation(n);
            let moves = match what {
                "folder rename" => moves_of(files, "Projekty", "Archiwum"),
                "folder move" => moves_of(files, "Projekty", "Archiwum/Projekty"),
                _ => vec![FileMove {
                    from: "Projekty/Folder 1/Strona 1.md".into(),
                    to: "Projekty/Folder 1/Strona pierwsza.md".into(),
                }],
            };
            let mut plan = index.plan_relocation(&moves);
            let ns = measure(|| plan = index.plan_relocation(&moves));
            assert!(!plan.moves().is_empty() && !plan.files().is_empty());
            eprintln!(
                "[bench] planRelocation {n} notes {what}: {} moves, {} notes rewritten, {} links, {} tags, {} queries",
                plan.moves().len(),
                plan.files().len(),
                plan.links(),
                plan.tags(),
                plan.queries()
            );
            row(&name, ns);
        }
        for what in [
            "folder move prepare",
            "folder move longest step",
            "folder move turns",
            "folder rename prepare",
            "folder rename longest step",
        ] {
            let name = format!("relocationSteps {n} notes {what}");
            if !wanted(&name) {
                continue;
            }
            let (files, index) = fx.relocation(n);
            let moves = if what.contains("rename") {
                moves_of(files, "Projekty", "Archiwum")
            } else {
                moves_of(files, "Projekty", "Archiwum/Projekty")
            };
            if what.ends_with("prepare") {
                row(
                    &name,
                    measure(|| assert!(!RelocationPlanner::new(index, &moves).done())),
                );
                continue;
            }
            // One planner per run, 8 ms per step: the longest step (or the number of steps) of
            // the median of seven runs. A count is printed ×1000 (the script's µs column shows it).
            let mut results: Vec<f64> = (0..7)
                .map(|_| {
                    let mut planner = RelocationPlanner::new(index, &moves);
                    let mut longest = 0f64;
                    let mut turns = 0;
                    loop {
                        let t = Instant::now();
                        let done =
                            planner.step(index, &mut || t.elapsed() >= Duration::from_millis(8));
                        longest = longest.max(t.elapsed().as_nanos() as f64);
                        turns += 1;
                        if done {
                            break;
                        }
                    }
                    assert!(!planner.plan().files().is_empty());
                    if what.ends_with("turns") {
                        f64::from(turns) * 1000.0
                    } else {
                        longest
                    }
                })
                .collect();
            results.sort_by(f64::total_cmp);
            row(&name, results[3]);
        }
        for what in ["warm", "after a save", "save"] {
            let name = format!("tagPageOpen {n} notes {what}");
            if !wanted(&name) {
                continue;
            }
            let (files, index) = fx.relocation(n);
            let page = "Projekty/Praca.md";
            let journal = files[0].path.clone();
            let original = index.content(&journal).expect("indexed").to_string();
            let edited = format!("{original}- nowy wpis #praca\n");
            let mut flip = 0u64;
            let mut references = 0usize;
            let ns = measure(|| {
                if what != "warm" {
                    index.update(&journal, if flip & 1 == 1 { &original } else { &edited });
                    flip += 1;
                }
                if what != "save" {
                    let mut k = index.tags().len() + index.tags_naming(page).len();
                    references = index.tag_references(page).len();
                    k += index.backlinks(page).len();
                    assert!(k > 0);
                }
            });
            index.update(&journal, &original);
            if what != "save" {
                assert!(references > 0);
            }
            row(&name, ns);
        }
        for (label, prefix) in [
            ("'pra'", "pra"),
            ("empty", ""),
            ("'stro'", "stro"),
            ("'kuch'", "kuch"),
        ] {
            let name = format!("suggestTags {n} notes {label}");
            if !wanted(&name) {
                continue;
            }
            let (_, index) = fx.relocation(n);
            let mut count = 0;
            let ns = measure(|| count = index.suggest_tags(prefix, 20).len());
            assert!(count > 0);
            row(&name, ns);
        }
    }

    // ---- the vault-wide lists ---------------------------------------------------------------------
    for what in [
        "tasks",
        "tags",
        "reminders",
        "journals",
        "missingPages",
        "paths",
        "graph",
    ] {
        let name = format!("lists 10000 notes {what}");
        if !wanted(&name) {
            continue;
        }
        let (_, index) = fx.index(10000);
        let mut sink = 0usize;
        let ns = measure(|| {
            sink += match what {
                "tasks" => index.tasks().len(),
                "tags" => index.tags().len(),
                "reminders" => index.reminders().len(),
                "journals" => index.journals().len(),
                "missingPages" => index.missing_pages().len(),
                "paths" => index.paths().len(),
                _ => index.graph(true, true).edges.len(),
            };
        });
        std::hint::black_box(sink);
        row(&name, ns);
    }
}
