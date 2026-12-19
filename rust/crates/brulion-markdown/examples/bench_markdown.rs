//! Plain-timing benchmark of the markdown crate on the inputs of `tests/bench/bench_markdown.cpp`,
//! generated exactly as `tests/bench/benchdata.h` generates them (each input's size and SHA-256
//! prefix is printed as the C++ suite's `[bench] input …` lines, so the two can be checked for
//! identity): parse_note (`parseTypical`, `parsePathological`, the full profile), BlockDocument
//! (`blockDocLoad`, `blockDocOps`' typing rows: what one keystroke costs in the core) and the
//! InlineRenderer (`renderBlock`, `renderPage`). `scripts/markdown-bench.py` runs it against the
//! same benchmark compiled from the C++ at -O2.
//!
//! Run: `cargo run --release -p brulion-markdown --example bench_markdown [filter]`. Prints
//! `row<TAB>ns` per row: the median of seven timed batches of about 100 ms each.

use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use brulion_dates::UiLocale;
use brulion_markdown::{
    BlockDocument, BlockKind, InlineRenderer, RenderContext, VaultConfig, frontmatter_note_mode,
    journal_link_title, parse_note_shared,
};
use jiff::ToSpan;
use jiff::civil::{Date, date};
use jiff::tz::TimeZone;

// ---- benchdata.h --------------------------------------------------------------------------------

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

fn inline_html(n: usize) -> String {
    "<span>a</span>".repeat(n) + "\n"
}

fn long_list(items: usize) -> String {
    let mut r = Rng(7);
    let mut s = String::new();
    for _ in 0..items {
        s += "- ";
        s += &sentence(&mut r, 3, 6);
        s.push('\n');
    }
    s
}

fn many_links_tags(lines: usize) -> String {
    let mut r = Rng(11);
    let mut s = String::new();
    for i in 0..lines {
        let page1 = r.below(500);
        let page2 = r.below(500);
        let tag1 = r.pick(TAG_NAMES);
        let tag2 = r.pick(TAG_NAMES);
        s += &format!(
            "Wpis {i} [[Strona {page1}]] i [[Strona {page2}|alias]] oraz [[Projekty/Dom#Kuchnia]] #{tag1} #{tag2} koniec.\n"
        );
    }
    s
}

// ---- SHA-256 of the inputs (benchdata.h's digest(): first 16 hex digits) --------------------------

fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut msg = data.to_vec();
    let bits = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bits.to_be_bytes());
    for chunk in msg.chunks(64) {
        let mut w = [0u32; 64];
        for (i, word) in chunk.chunks(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(s0.wrapping_add(maj));
        }
        for (x, y) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *x = x.wrapping_add(y);
        }
    }
    let mut out = [0u8; 32];
    for (i, x) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&x.to_be_bytes());
    }
    out
}

fn digest(text: &str) -> String {
    sha256(text.as_bytes())[..8]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

// ---- the benchmark ------------------------------------------------------------------------------

fn rows() -> Vec<(String, String)> {
    let mut rows = Vec::new();
    for kb in [1i64, 5, 20, 50] {
        let mut r = Rng(kb as u64 * 31 + 1);
        rows.push((
            format!("document {kb} KB"),
            document_note(&mut r, kb, 500, kb as usize * 1024),
        ));
    }
    let mut r = Rng(1024 * 31 + 1);
    rows.push((
        "document 1 MB".into(),
        document_note(&mut r, 1024, 500, 1024 * 1024),
    ));
    let mut r = Rng(200);
    rows.push((
        "journal outline 200 blocks".into(),
        outline_note(&mut r, 200, 500, 0, 4),
    ));
    let mut r = Rng(5000);
    rows.push((
        "outline 5000 blocks".into(),
        outline_note(&mut r, 5000, 500, 0, 4),
    ));
    for n in [2000, 5000, 20000] {
        rows.push((format!("inline html x{n}"), inline_html(n)));
    }
    for n in [1000, 5000, 20000, 50000] {
        rows.push((format!("flat list {n} items"), long_list(n)));
    }
    for n in [1000, 5000, 20000] {
        rows.push((format!("links+tags {n} lines"), many_links_tags(n)));
    }
    for n in [1000, 5000] {
        let mut p = String::new();
        for i in 0..n {
            p += &format!("[[Strona {i}]] #tag{} ", i % 50);
        }
        rows.push((format!("one paragraph {n} links"), p + "\n"));
    }
    for n in [5000, 20000] {
        rows.push((format!("one paragraph {n} '<'"), "a < b ".repeat(n) + "\n"));
    }
    rows
}

/// Nanoseconds per call of `f`: the median of seven batches of about 100 ms each. The batch size
/// comes from timing doubling runs of at least 10 ms (an even count: the typing rows alternate
/// two bodies, one of which changes nothing).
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

/// A block index in the middle of `doc` that is a list item with a previous sibling (the C++'s
/// `middleItem`).
fn middle_item(doc: &BlockDocument) -> usize {
    for i in doc.count() / 2..doc.count() {
        if doc.at(i).kind != BlockKind::ListItem || doc.has_children(i) {
            continue;
        }
        for j in (0..i).rev() {
            if doc.at(j).depth < doc.at(i).depth {
                break;
            }
            if doc.at(j).depth == doc.at(i).depth && doc.at(j).parent == doc.at(i).parent {
                return i;
            }
        }
    }
    doc.count() / 2
}

fn outline(blocks: i64) -> String {
    let mut r = Rng(blocks as u64);
    outline_note(&mut r, blocks, 500, 0, 4)
}

/// The C++'s `renderContext()`.
fn render_context() -> RenderContext<'static> {
    let pages: std::collections::BTreeMap<String, String> = (0..500)
        .map(|i| {
            (
                format!("Strona {i}"),
                format!("Strony/Folder {}/Strona {i}.md", i % 50),
            )
        })
        .collect();
    RenderContext {
        resolve_page: Some(Rc::new(move |target: &str| pages.get(target).cloned())),
        block_text: Some(Rc::new(|id: &str| Some(format!("Tekst bloku {id}")))),
        inline_calc: Some(Rc::new(|_: &str| "42".to_string())),
        link_title: Some(journal_link_title(
            &VaultConfig::default(),
            UiLocale::Polish,
            Some(today()),
        )),
        today: Some(today()),
        ..RenderContext::default()
    }
}

fn report(name: &str, content: &str) {
    println!(
        "[bench] input {name}: {} bytes, sha256 {}",
        content.len(),
        digest(content)
    );
}

fn main() {
    let filter = std::env::args().nth(1).unwrap_or_default();
    let wanted = |name: &str| name.contains(&filter);
    let config = VaultConfig::default();
    // parse_note
    for (name, content) in rows() {
        let name = format!("parse {name}");
        if !wanted(&name) {
            continue;
        }
        report(&name, &content);
        let shared: Arc<str> = Arc::from(content.as_str());
        let ns = measure(|| {
            std::hint::black_box(parse_note_shared(
                "Strony/Notatka.md",
                std::hint::black_box(&shared),
                &config,
                &TimeZone::UTC,
            ));
        });
        println!("{name}\t{ns:.0}");
    }
    // BlockDocument
    for n in [500i64, 5000] {
        let content = outline(n);
        let name = format!("blockdoc load outline {n} blocks");
        if wanted(&name) {
            let ns = measure(|| {
                std::hint::black_box(BlockDocument::new(std::hint::black_box(&content)));
            });
            println!("{name}\t{ns:.0}");
        }
        for op in ["setBody", "setBody the long way", "keystroke"] {
            let name = format!("blockdoc {n} blocks {op}");
            if !wanted(&name) {
                continue;
            }
            let mut doc = BlockDocument::new(&content);
            let i = middle_item(&doc);
            let body = doc.at(i).body.clone();
            let longer = if op == "keystroke" {
                format!("{body}x")
            } else {
                format!("{body} x")
            };
            if op == "setBody the long way" {
                doc.set_typing_shortcut(false);
            }
            let mut flip = 0u32;
            let mut sink = 0usize;
            let ns = measure(|| {
                flip += 1;
                doc.set_body(i, if flip & 1 == 1 { &body } else { &longer });
                if op == "keystroke" {
                    // One typed character as PageController handles it: the block's new body,
                    // the whole text (dirty check, later the save) and the frontmatter mode key.
                    let text = doc.text();
                    sink += text.len() + usize::from(frontmatter_note_mode(&text).is_some());
                }
            });
            std::hint::black_box(sink);
            println!("{name}\t{ns:.0}");
        }
    }
    // InlineRenderer
    let renderer = InlineRenderer::new(render_context());
    let mut r = Rng(2);
    let mut long_para = String::new();
    for _ in 0..20 {
        let text = sentence(&mut r, 5, 14);
        let target = page_target(&mut r, 500);
        let tag = r.pick(TAG_NAMES);
        long_para += &format!("{text} [[{target}]] #{tag} ");
    }
    let blocks = [
        ("plain sentence", "Kupić farbę do łazienki i zadzwonić do mamy w sprawie obiadu.".to_string()),
        (
            "link + tag + bold",
            "Spotkanie o **budżecie** z [[Strona 12]] i [[Strona 7|zespołem]] #praca #projekt/brulion".into(),
        ),
        (
            "task with dates",
            "[ ] Opłacić rachunek za prąd 📅 2026-10-20 🔁 every month ⏰ 2026-10-19 18:00".into(),
        ),
        (
            "journal link + url + code",
            "Notatki z [[2026-10-13]]: `kod` i https://example.com/a/b?c=d oraz ((b12x3))".into(),
        ),
        ("paragraph 2 KB, 20 links", long_para),
    ];
    for (row, body) in &blocks {
        let name = format!("renderBlock {row}");
        if !wanted(&name) {
            continue;
        }
        report(&name, body);
        let kind = if body.starts_with("[ ]") {
            BlockKind::ListItem
        } else {
            BlockKind::Paragraph
        };
        let ns = measure(|| {
            std::hint::black_box(renderer.render_block(std::hint::black_box(body), kind));
        });
        println!("{name}\t{ns:.0}");
    }
    for n in [200i64, 5000] {
        let name = format!("renderPage {n} blocks");
        if !wanted(&name) {
            continue;
        }
        let doc = BlockDocument::new(&outline(n));
        let ns = measure(|| {
            let mut total = 0;
            for i in 0..doc.count() {
                total += renderer.render_block(&doc.at(i).body, doc.at(i).kind).len();
            }
            std::hint::black_box(total);
        });
        println!("{name}\t{ns:.0}");
    }
}
