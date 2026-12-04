//! `tests/core/markdown/tst_markdown_model.cpp`: the golden digest of parse_note's output over the
//! frozen corpus (`tests/common/notecorpus.h`, dumped as `tests/common/notedump.h` does — the
//! same digest as the C++, `kParseDigest`), and the shared model types: `SharedText` (the C++
//! `BlockSource` / `BlockText`) and `Arc<Task>` (the C++ `Boxed<Task>` / `TaskList`).
//!
//! Functions: modelDigest, stringAndViewParsesAgree, blockSourceSlices, blockSourceCopies,
//! blockTextSlices, blockTextReadsLikeAString (the parts a `&str` has), blockTextEmptyAndNull,
//! boxedTask, taskListSharesTheBlocksTasks, boxedTaskAcrossThreads. Not applicable:
//! taskListOwnTasks (`TaskList`'s own API; the Rust list is a `Vec<Arc<Task>>`), and the
//! QString-only parts of the others (null strings, `isSharedWith` of a task's text and its
//! block's: a task's text is its own `String`).
//!
//! The C++ dump tells null strings ("∅") from empty ones (""); Rust strings have no null, so the
//! dump below writes "∅" for an empty value where the C++ parser gives a null string (every empty
//! field of the corpus but a link's target).

use std::sync::Arc;

use brulion_dates::{Date, DateSpec};
use brulion_markdown::*;
use brulion_util::strings::utf16_cmp;
use jiff::tz::TimeZone;

// ---- the frozen corpus (notecorpus.h) -------------------------------------------------------------

fn note_corpus() -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut add = |path: &str, content: String| out.push((path.to_string(), content));

    add("Pusta.md", String::new());
    add("Tylko frontmatter.md", "---\n---".into());
    add(
        "BOM.md",
        "\u{feff}---\ntitle: Z BOM-em\ntags: [a, b]\n---\n# Nagłówek\n- punkt #tag\n".into(),
    );
    add(
        "CRLF.md",
        "# Zakupy\r\n\r\n- [ ] Mleko 📅 2026-10-20\r\n  - dziecko\r\n- [x] Chleb ✅ 2026-10-19\r\n"
            .into(),
    );
    add("CR.md", "- pierwszy\r- drugi #cr\r  ciąg dalszy\r".into());
    add("Mieszane.md", "- a\n- b\r\n- c\r- d".into());
    add("NUL.md", "- tekst z \u{0} znakiem NUL\n".into());
    // (The lone surrogate U+D800 of the C++ corpus reaches Rust as U+FFFD.)
    add(
        "Surogat.md",
        "- samotny \u{fffd} surogat i para 😀\n".into(),
    );
    add(
        "YAML.md",
        concat!(
            "---\n",
            "mapa:\n  zagnieżdżona:\n    klucz: wartość\n  lista:\n    - 1\n    - dwa\n",
            "pusto: null\nprawda: True\nliczba: -12\nwykładnik: 3.5e2\n",
            "cytat: \"cytat: z dwukropkiem\"\nlink: \"[[Łódź]]\"\naliases: [Alias Jeden, \"Alias, Dwa\"]\n",
            "tags:\n  - projekt\n  - Dom/Remont\n---\nTreść po YAML.\n"
        )
        .into(),
    );
    add(
        "Logseq/Książki.md",
        concat!(
            "alias:: Lektury, [[Czytanie]]\n",
            "tags:: Książki, fantastyka\n\n",
            "- Solaris\n  id:: 6523a1b2-0c3d-4e5f-8a9b-0123456789ab\n  collapsed:: true\n",
            "  - autor:: Lem\n    rok:: 1961\n",
            "- TODO Przeczytać Diunę\n  SCHEDULED: <2026-10-20 Tue>\n  DEADLINE: <2026-11-01>\n",
            "- Odwołanie ((6523a1b2-0c3d-4e5f-8a9b-0123456789ab)) i {{embed ((6523a1b2-0c3d-4e5f-8a9b-0123456789ab))}}\n",
            "- DONE Zrobione\n- LATER Później\n- NOW Teraz\n"
        )
        .into(),
    );
    {
        let mut nested = String::from("- lista\n");
        let mut prefix = String::new();
        for i in 0..16 {
            prefix += "> ";
            nested += &format!("{prefix}[!note] Poziom {i}\n{prefix}treść {i} #głęboko\n");
        }
        add("Callouty.md", nested);
    }
    add(
        "Tabela.md",
        "| Nazwa | Cena |\n|---|---:|\n| Łopata | 30 zł |\n| Suma | =sum(B2:B2) |\n^tabela\n\nZobacz [[#^tabela]].\n".into(),
    );
    add(
        "Płot.md",
        "- przed\n```python\nprint('niezamknięty')\n- nie lista\n".into(),
    );
    add(
        "Setext.md",
        "Tytuł\n=====\n\nPodtytuł\n--------\n\nAkapit.\n".into(),
    );
    add(
        "Nieciągłe.md",
        "- rodzic\n  - dziecko\n  ciąg dalszy rodzica\n- następny\n".into(),
    );
    add(
        "Zadania.md",
        concat!(
            "- [/] Zażółć 📅 2026-10-20 ⏳ 2026-10-18 🛫 2026-10-17 ➕ 2026-10-01 ✅ 2026-10-21 🔁 every week ⏫\n",
            "- [-] Anulowane ❌ 2026-10-02 🔽\n",
            "- [>] Odłożone ⏬ #później\n",
            "- [ ] Z przypomnieniem ⏰ 2026-10-21 08:30\n",
            "- [ ] Alarm ⏰! jutro\n",
            "- ⏰ 2026-10-22 bez zadania 🔁 every day\n",
            "1. [ ] numerowane 🔼\n"
        )
        .into(),
    );
    add(
        "Z\u{0307}o\u{0301}\u{0142}w.md",
        "- NFD w nazwie pliku [[Żółw]] #Żółw i [[Z\u{0307}o\u{0301}\u{0142}w]]\n".into(),
    );
    add("Długa linia.md", "słowo ".repeat(20000) + "#koniec\n");
    add(
        "Komentarze.md",
        "Akapit %%ukryty\nkomentarz%% widoczny `%%kod%%` [[Link %%nie%%]]\n\n%%\n- [ ] ukryte zadanie\n%%\n".into(),
    );
    add(
        "Wzory.md",
        "$$\n\\frac{a}{b} [[nie link]] #nietag\n$$\n\nTekst $x^2$ i $$y$$ w linii #tag\n\n- $$\n  z = 1\n  $$\n".into(),
    );
    add(
        "Linki.md",
        concat!(
            "[[Strona]] [[Strona|alias]] [[Strona#Nagłówek]] [[Strona#^blok]] ![[obraz.png]] ",
            "[md](Inna%20strona.md) <https://example.com> https://przykład.pl [C#](C%23.md) ",
            "![[Notatka#^id|osadzenie]] ((abc123)) [[ ]] [[]]\n"
        )
        .into(),
    );
    add(
        "Właściwości.md",
        concat!(
            "właściciel:: Łucja\nTyp:: #projekt\nTags:: a, b\ntags:: c\n\n",
            "- blok\n  klucz:: wartość\n  Klucz:: druga\n  pusty::\n"
        )
        .into(),
    );
    add(
        "journals/2026-10-28.md",
        "- dziennik ⏰ 21:30\n- [[Plan]] #dziennik\n".into(),
    );
    add(
        "Dziennik/2026-10-28 środa.md",
        "- inny folder dziennika\n".into(),
    );
    add(
        "HTML.md",
        "<div>\n[[nie link]] #nie\n</div>\n\n<details><summary>x</summary>\n\n- w środku #tak\n\n</details>\n".into(),
    );
    add(
        "Id.md",
        "Akapit ^akapit\n\n- punkt ^punkt\n- duplikat ^punkt\n- id:: logseq-id\n\n```\nkod\n```\n^kod\n".into(),
    );
    add(
        "Liczby.md",
        "```calc\ncena = 12,50 zł\nsuma = cena * 2\n```\n\n```query\ntask:todo tag:dom\n```\n"
            .into(),
    );
    add("Pusty blok.md", "-\n- \n-   \n  -\n".into());
    add("Tylko spacje.md", "   \n\t\n".into());
    add(
        "Frontmatter niezamknięty.md",
        "---\ntitle: brak końca\n- punkt\n".into(),
    );

    // Deterministic combinations of fragments (no random generator: the same on every run).
    let fragments = [
        "# Nagłówek %1\n",
        "- punkt %1 z [[Strona %1]] i #tag%1\n",
        "  - dziecko %1 ((id-%1))\n",
        "- [ ] zadanie %1 📅 2026-11-%1 ⏫\n",
        "- [x] zrobione %1 ✅ 2026-10-%1\n",
        "Akapit %1 z **pogrubieniem** i `kodem`. ^id-%1\n\n",
        "> [!tip] Wskazówka %1\n> treść\n\n",
        "- właściwość:: %1\n  collapsed:: true\n",
        "```js\nconst x = %1;\n```\n",
        "| a | %1 |\n|---|---|\n| b | c |\n",
        "- przypomnienie ⏰ 2026-12-%1 07:15\n",
        "---\n",
        "\r\n",
        "    wcięty kod %1\n",
    ];
    for n in 0..60usize {
        let mut content = String::new();
        for k in 0..6 + n % 7 {
            let fragment = fragments[(n * 7 + k * 5 + k * k) % fragments.len()];
            content += &fragment.replace("%1", &(1 + (n + k) % 28).to_string());
        }
        out.push((format!("Generowane/Notatka {n}.md"), content));
    }
    out
}

// ---- dumpNote (notedump.h) ------------------------------------------------------------------------

/// `str()`: quoted and escaped; `null` writes "∅".
fn qs(s: &str, null: bool) -> String {
    if null {
        return "∅".into();
    }
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\x{:02x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A string the C++ parser gives as null when empty.
fn qn(s: &str) -> String {
    qs(s, s.is_empty())
}

fn list(l: &[String]) -> String {
    format!(
        "[{}]",
        l.iter().map(|s| qs(s, false)).collect::<Vec<_>>().join(",")
    )
}

/// `QString::number(d, 'g', 17)`.
fn number_g17(d: f64) -> String {
    if d == 0.0 {
        return "0".into();
    }
    let e = format!("{d:.16e}");
    let (mantissa, exp) = e.split_once('e').unwrap();
    let exp: i32 = exp.parse().unwrap();
    let negative = mantissa.starts_with('-');
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let digits = digits.trim_end_matches('0');
    let digits = if digits.is_empty() { "0" } else { digits };
    let mut out = String::new();
    if negative {
        out.push('-');
    }
    if (-4..17).contains(&exp) {
        if exp >= 0 {
            let int_len = exp as usize + 1;
            if digits.len() <= int_len {
                out += digits;
                out += &"0".repeat(int_len - digits.len());
            } else {
                out += &digits[..int_len];
                out.push('.');
                out += &digits[int_len..];
            }
        } else {
            out += "0.";
            out += &"0".repeat((-exp - 1) as usize);
            out += digits;
        }
    } else {
        out += &digits[..1];
        if digits.len() > 1 {
            out.push('.');
            out += &digits[1..];
        }
        out += &format!("e{}{:02}", if exp < 0 { '-' } else { '+' }, exp.abs());
    }
    out
}

fn variant(v: &Value) -> String {
    match v {
        Value::Null => "0:".into(),
        Value::Bool(b) => format!("1:{}", qs(if *b { "true" } else { "false" }, false)),
        Value::Int(i) => format!("4:{}", qs(&i.to_string(), false)),
        Value::Double(d) => format!("6:{}", number_g17(*d)),
        Value::String(s) => format!("10:{}", qn(s)),
        Value::StringList(l) => format!("11:{}", list(l)),
        Value::List(l) => format!(
            "9:[{}]",
            l.iter().map(variant).collect::<Vec<_>>().join(",")
        ),
        Value::Map(m) => format!(
            "8:{{{}}}",
            m.iter()
                .map(|(k, v)| format!("{}={}", qs(k, false), variant(v)))
                .collect::<Vec<_>>()
                .join(",")
        ),
        other => panic!("not in the corpus: {other:?}"),
    }
}

fn properties(p: &Properties) -> String {
    let mut keys: Vec<&String> = p.keys().collect();
    keys.sort_by(|a, b| utf16_cmp(a, b));
    format!(
        "{{{}}}",
        keys.iter()
            .map(|k| format!("{}={}", qs(k, false), variant(&p[*k])))
            .collect::<Vec<_>>()
            .join(",")
    )
}

fn date(d: Date) -> String {
    d.strftime("%Y-%m-%d").to_string()
}

fn spec(s: &Option<DateSpec>) -> String {
    match s {
        None => "-".into(),
        Some(s) => {
            let mut out = date(s.date);
            if let Some(t) = s.time {
                out += &format!("T{}", t.strftime("%H:%M:%S.%3f"));
            }
            out
        }
    }
}

fn opt_date(d: Option<Date>) -> String {
    d.map_or("-".into(), date)
}

fn task(t: &Task) -> String {
    format!(
        "task{{{} {} {} L{} due={} sch={} start={} cr={} done={} canc={} rec={} prio={}}} id={} deps={} clock={}/{}",
        t.status as i32,
        qn(&t.marker),
        qn(&t.text),
        t.line,
        spec(&t.due),
        spec(&t.scheduled),
        spec(&t.start),
        opt_date(t.created),
        opt_date(t.done_date),
        opt_date(t.cancelled_date),
        qn(&t.recurrence),
        t.priority as i32,
        qn(&t.id),
        qn(&t.depends_on.join(",")),
        t.clocked_seconds,
        t.clock_start
            .map_or("-".into(), |c| c.strftime("%Y-%m-%dT%H:%M:%S").to_string())
    )
}

fn reminder(r: &Reminder) -> String {
    format!(
        "rem{{{} alarm={} rec={} {} L{}}}",
        spec(&Some(r.at)),
        if r.alarm { "1" } else { "0" },
        qn(&r.recurrence),
        qn(&r.text),
        r.line
    )
}

fn link(l: &Link) -> String {
    format!(
        "link{{{} {} {} {} {} L{} {}-{}}}",
        l.kind as i32,
        qs(&l.target, false),
        qn(&l.display),
        qn(&l.heading),
        qn(&l.block_id),
        l.line,
        l.from,
        l.to
    )
}

/// `dumpNote()` of a note parsed from `content` (link offsets in UTF-16 units, as the C++ has them).
fn dump_note(note: &ParsedNote, content: &str) -> String {
    let utf16 = |b: usize| content[..b].encode_utf16().count();
    let mut out = vec![
        format!("path {}", qs(&note.path, false)),
        format!("title {}", qs(&note.title, false)),
        format!(
            "frontmatter {}",
            variant(&Value::Map(note.frontmatter.clone()))
        ),
        format!("properties {}", properties(&note.properties)),
        format!("aliases {}", list(&note.aliases)),
        format!("tags {}", list(&note.tags)),
        format!("journal {}", opt_date(note.journal_date)),
    ];
    for (i, b) in note.blocks.iter().enumerate() {
        let mut line = format!(
            "block {i} id={} kind={} L{}-{} own={} depth={} h={} lang={}",
            qn(&b.id),
            b.kind as i32,
            b.line,
            b.end_line,
            b.own_end_line,
            b.depth,
            b.heading_level,
            qn(&b.lang)
        );
        line += &format!(
            " raw={} text={} props={}",
            qs(&b.raw, false),
            qn(&b.text),
            properties(&b.properties)
        );
        line += &format!(" task={}", b.task.as_ref().map_or("-".into(), |t| task(t)));
        for r in &b.reminders {
            line += &format!(" {}", reminder(r));
        }
        line += &format!(
            " tags={} children=[{}] parent={}",
            list(&b.tags),
            b.children
                .iter()
                .map(|c| c.to_string())
                .collect::<Vec<_>>()
                .join(","),
            b.parent.map_or(-1, |p| p as i64)
        );
        out.push(line);
    }
    for l in &note.links {
        let mut l = l.clone();
        l.from = utf16(l.from);
        l.to = utf16(l.to);
        out.push(link(&l));
    }
    for h in &note.headings {
        out.push(format!(
            "heading {} {} L{}",
            h.level,
            qs(&h.text, false),
            h.line
        ));
    }
    for t in &note.tasks {
        out.push(task(t));
    }
    for r in &note.reminders {
        out.push(reminder(r));
    }
    let mut ids: Vec<String> = note
        .block_ids
        .iter()
        .map(|(k, v)| format!("{}={v}", qs(k, false)))
        .collect();
    ids.sort_by(|a, b| utf16_cmp(a, b));
    out.push(format!("blockIds {}", ids.join(",")));
    out.join("\n")
}

// ---- SHA-256 (the digest's hash), small and test-only --------------------------------------------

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
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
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

/// `dumpDigest()`: SHA-256 (hex, first 16 bytes) of the dumps, in order.
fn dump_digest(dumps: &[String]) -> String {
    let mut data = Vec::new();
    for d in dumps {
        data.extend_from_slice(d.as_bytes());
        data.extend_from_slice(b"\n\x1e\n");
    }
    sha256(&data)[..16]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// `kParseDigest` of tst_markdown_model.cpp.
const PARSE_DIGEST: &str = "05109a55abc5e6c28a1bf1008ee82769";

fn parse(path: &str, content: &str) -> ParsedNote {
    parse_note(path, content, &VaultConfig::default(), &TimeZone::UTC)
}

#[test]
fn sha256_known_values() {
    let hex = |d: [u8; 32]| d.iter().map(|b| format!("{b:02x}")).collect::<String>();
    assert_eq!(
        hex(sha256(b"")),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        hex(sha256(b"abc")),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

// ---- golden digest ----------------------------------------------------------------------------------

#[test]
fn model_digest() {
    let corpus = note_corpus();
    assert!(corpus.len() > 80);
    let dumps: Vec<String> = corpus
        .iter()
        .map(|(path, content)| {
            let dump = dump_note(&parse(path, content), content);
            // The C++ corpus has a lone surrogate there (U+FFFD here, from the facade); Qt's
            // `toUtf8()` writes no bytes for it into the hashed dump.
            if path == "Surogat.md" {
                dump.replace('\u{fffd}', "")
            } else {
                dump
            }
        })
        .collect();
    assert_eq!(
        dump_digest(&dumps),
        PARSE_DIGEST,
        "parse_note() output differs from the C++ parser's"
    );
    assert_eq!(PARSER_VERSION, 3);
}

/// The `&str` entry (its own shared copy) and the shared one parse alike.
#[test]
fn string_and_view_parses_agree() {
    for (path, content) in note_corpus() {
        let a = parse(&path, &content);
        let shared: Arc<str> = Arc::from(content.as_str());
        let b = parse_note_shared(&path, &shared, &VaultConfig::default(), &TimeZone::UTC);
        assert_eq!(dump_note(&a, &content), dump_note(&b, &content), "{path}");
    }
}

// ---- SharedText as Block::raw (BlockSource) -----------------------------------------------------------

#[test]
fn block_source_slices() {
    let rows: &[(&str, &str, usize, &str, bool)] = &[
        (
            "LF lines",
            "- pierwszy\n  ciąg dalszy\n- drugi\n",
            0,
            "- pierwszy\n  ciąg dalszy",
            true,
        ),
        ("last line without LF", "- a\n- żółw", 1, "- żółw", true),
        (
            "CRLF",
            "- pierwszy\r\n  ciąg\r\n",
            0,
            "- pierwszy\n  ciąg",
            false,
        ),
        ("CRLF one line", "- jeden\r\n- dwa\r\n", 0, "- jeden", true),
        ("lone CR", "Akapit\rdalej\r", 0, "Akapit\ndalej", false),
        (
            "non-consecutive own lines",
            "- rodzic\n  - dziecko\n  ciąg dalszy rodzica\n",
            0,
            "- rodzic\n  ciąg dalszy rodzica",
            false,
        ),
        ("quote", "> cytat\n> dalej\n", 0, "> cytat\n> dalej", true),
        ("callout", "> [!note] Uwaga\n> treść\n", 1, "> treść", true),
        (
            "BOM first line",
            "\u{feff}# Tytuł\nAkapit\n",
            0,
            "\u{feff}# Tytuł",
            true,
        ),
        (
            "code fence",
            "```\nkod\n\nkod\n```\n",
            0,
            "```\nkod\n\nkod\n```",
            true,
        ),
        (
            "frontmatter",
            "---\ntytuł: Łódź\n---\ntekst\n",
            0,
            "---\ntytuł: Łódź\n---",
            true,
        ),
    ];
    for &(name, content, block, raw, slice) in rows {
        let shared: Arc<str> = Arc::from(content);
        let note = parse_note_shared(
            "Notatka.md",
            &shared,
            &VaultConfig::default(),
            &TimeZone::UTC,
        );
        assert!(block < note.blocks.len(), "{name}");
        let source = &note.blocks[block].raw;
        assert_eq!(source.as_str(), raw, "{name}");
        assert_eq!(source.len(), raw.len(), "{name}");
        assert_eq!(source.is_slice(), slice, "{name}");
        if slice {
            // The slice shares the caller's text: no copy of the note.
            assert!(Arc::ptr_eq(source.buffer(), &shared), "{name}");
            assert_eq!(&content[source.from()..source.to()], raw, "{name}");
        }
        // Parsed from a `&str`: valid slices of the parser's own copy.
        let from_str = parse("Notatka.md", content);
        assert_eq!(from_str.blocks[block].raw, raw, "{name}");
        assert!(
            !Arc::ptr_eq(from_str.blocks[block].raw.buffer(), &shared),
            "{name}"
        );
        assert_eq!(*source, SharedText::own(raw), "{name}");
    }
}

#[test]
fn block_source_copies() {
    let empty = SharedText::default();
    assert!(empty.is_empty());
    assert!(!empty.is_slice());
    assert_eq!(empty.as_str(), "");
    let doc: Arc<str> = Arc::from("- jeden\n- dwa\n");
    let slice = SharedText::slice(&doc, 8, 13);
    assert_eq!(slice.as_str(), "- dwa");
    assert!(slice.starts_with("- d"));
    let copy = slice.clone();
    assert!(Arc::ptr_eq(copy.buffer(), &doc));
    assert_eq!(copy, slice);
    let own = SharedText::own("- dwa");
    assert_eq!(own, slice);
    assert!(!own.is_slice());
    assert_eq!(own.from(), 0);
    assert_eq!(own.to(), 5);
}

// ---- SharedText as Block::text (BlockText) ------------------------------------------------------------

#[test]
fn block_text_slices() {
    let rows: &[(&str, &str, usize, &str, bool)] = &[
        (
            "list item",
            "- Zażółć gęślą jaźń\n",
            0,
            "Zażółć gęślą jaźń",
            true,
        ),
        (
            "paragraph lines",
            "Pierwsza linia\ndruga linia\n",
            0,
            "Pierwsza linia\ndruga linia",
            true,
        ),
        ("heading closing hashes", "## Łódź ##\n", 0, "Łódź", true),
        (
            "task trailing tokens",
            "- [ ] Kupić farbę 📅 2026-11-25\n",
            0,
            "Kupić farbę",
            true,
        ),
        ("Logseq marker", "- TODO żółw\n", 0, "żółw", true),
        (
            "token inside",
            "- jeden 📅 2026-11-25 dwa\n",
            0,
            "jeden dwa",
            false,
        ),
        (
            "indented continuation",
            "- rodzic\n  ciąg dalszy\n",
            0,
            "rodzic\nciąg dalszy",
            false,
        ),
        ("CRLF one line", "- ąć\r\n- ęł\r\n", 1, "ęł", true),
        (
            "CRLF two lines",
            "Akapit\r\ndalej\r\n",
            0,
            "Akapit\ndalej",
            false,
        ),
        ("block id", "- tekst ^abc123\n", 0, "tekst", true),
        (
            "comment inside",
            "- przed %%uwaga%% po\n",
            0,
            "przed po",
            false,
        ),
        (
            "code fence",
            "```calc\n2 + 2\nx = 3\n```\n",
            0,
            "2 + 2\nx = 3",
            true,
        ),
        ("quote", "> cytat\n", 0, "cytat", true),
        (
            "table",
            "| a | b |\n|---|---|\n| 1 | 2 |\n",
            0,
            "| a | b |\n|---|---|\n| 1 | 2 |",
            true,
        ),
        ("BOM heading", "\u{feff}# Tytuł\n", 0, "Tytuł", true),
        ("empty item", "- \n", 0, "", false),
        (
            "tabs before",
            "-\tpo tabulatorze\n",
            0,
            "po tabulatorze",
            true,
        ),
    ];
    for &(name, content, block, text, slice) in rows {
        let shared: Arc<str> = Arc::from(content);
        let note = parse_note_shared(
            "Notatka.md",
            &shared,
            &VaultConfig::default(),
            &TimeZone::UTC,
        );
        assert!(block < note.blocks.len(), "{name}");
        let t = &note.blocks[block].text;
        assert_eq!(t.as_str(), text, "{name}");
        assert_eq!(t.to_string(), text, "{name}");
        assert_eq!(t.len(), text.len(), "{name}");
        assert_eq!(t.is_empty(), text.is_empty(), "{name}");
        assert_eq!(t.is_slice(), slice, "{name}");
        if slice {
            // The slice shares the caller's text: no copy.
            assert!(Arc::ptr_eq(t.buffer(), &shared), "{name}");
            assert_eq!(&content[t.from()..t.to()], text, "{name}");
        }
        assert!(*t == text, "{name}");
        assert_eq!(*t, SharedText::own(text), "{name}");
    }
}

#[test]
fn block_text_reads_like_a_string() {
    let doc: Arc<str> = Arc::from("- Zażółć gęślą jaźń\n");
    let t = SharedText::slice(&doc, 2, doc.len() - 1);
    assert!(t.is_slice());
    assert_eq!(t.chars().next(), Some('Z'));
    assert_eq!(t.chars().next_back(), Some('ń'));
    assert!(t.contains("gęślą"));
    assert!(t.contains('ż'));
    assert!(
        brulion_util::unicode::to_lower(&t).contains(&brulion_util::unicode::to_lower("GĘŚLĄ"))
    );
    assert!(t.starts_with("Zażółć"));
    assert!(t.ends_with('ń'));
    assert_eq!(t.find("gęślą"), Some(11)); // the C++'s 7 UTF-16 units
    assert_eq!(t.rfind('ź'), Some(t.len() - 4)); // the C++'s size() - 2
    assert_eq!(t.matches('ż').count(), 1);
    assert_eq!(&t[..11], "Zażółć ");
    assert_eq!(
        t.split(' ').collect::<Vec<_>>(),
        ["Zażółć", "gęślą", "jaźń"]
    );
    assert_eq!(brulion_util::unicode::to_lower(&t), "zażółć gęślą jaźń");
    assert_eq!(brulion_util::unicode::to_upper(&t), "ZAŻÓŁĆ GĘŚLĄ JAŹŃ");
    assert_eq!(t.as_bytes(), "Zażółć gęślą jaźń".as_bytes());
    assert_eq!(t.trim(), "Zażółć gęślą jaźń");
    assert_eq!(
        SharedText::slice(&doc, 0, doc.len()).trim(),
        "- Zażółć gęślą jaźń"
    );
    assert_eq!(format!("[{t}]"), "[Zażółć gęślą jaźń]");
    assert!(*t < *"Zb");
    assert!(*"Za" < *t);
    assert!(t == "Zażółć gęślą jaźń");
    assert!(t != "Zażółć");
    // A copy of the slice shares the document; assigning a string makes it its own.
    let mut copy = t.clone();
    assert!(Arc::ptr_eq(copy.buffer(), &doc));
    copy = SharedText::own("własny");
    assert!(!copy.is_slice());
    assert_eq!(copy, "własny");
    assert_eq!(t, "Zażółć gęślą jaźń");
}

#[test]
fn block_text_empty_and_null() {
    let none = SharedText::default();
    assert!(none.is_empty());
    let empty = SharedText::own("");
    assert!(empty.is_empty());
    // An empty range is no slice (it would keep the whole note alive for nothing).
    let doc: Arc<str> = Arc::from("abc");
    let empty_range = SharedText::slice(&doc, 1, 1);
    assert!(!empty_range.is_slice());
    assert!(empty_range.is_empty());
    assert!(!Arc::ptr_eq(empty_range.buffer(), &doc));
    assert!(none.is_empty() && none.as_str() == String::new());
    assert!(empty.is_empty() && empty.as_str() == String::new());
}

// ---- Arc<Task> (Boxed<Task>, TaskList) ----------------------------------------------------------------

fn sample_task(text: &str) -> Task {
    Task {
        status: TaskStatus::Doing,
        marker: "/".into(),
        text: text.into(),
        line: 3,
        due: Some(DateSpec {
            date: jiff::civil::date(2026, 10, 20),
            time: Some(jiff::civil::time(8, 30, 0, 0)),
        }),
        recurrence: "every week".into(),
        priority: Priority::High,
        ..Task::default()
    }
}

#[test]
fn boxed_task() {
    let a = Arc::new(sample_task("Zażółć gęślą jaźń"));
    assert_eq!(a.text, "Zażółć gęślą jaźń");
    // A copy shares until one side changes it.
    let mut b = Arc::clone(&a);
    assert!(Arc::ptr_eq(&a, &b));
    assert_eq!(b.priority, Priority::High); // reading never detaches
    assert!(Arc::ptr_eq(&a, &b));
    Arc::make_mut(&mut b).text = "Łódź".into();
    assert!(!Arc::ptr_eq(&a, &b));
    assert_eq!(a.text, "Zażółć gęślą jaźń");
    assert_eq!(b.text, "Łódź");
    // In a Block: copies of blocks share the task.
    let mut block = Block {
        task: Some(Arc::new(sample_task("w bloku"))),
        ..Block::default()
    };
    let copy = block.clone();
    assert!(Arc::ptr_eq(
        copy.task.as_ref().unwrap(),
        block.task.as_ref().unwrap()
    ));
    Arc::make_mut(block.task.as_mut().unwrap()).status = TaskStatus::Done;
    assert_eq!(copy.task.as_ref().unwrap().status, TaskStatus::Doing);
    assert_eq!(
        copy.task.as_ref().unwrap().due.unwrap().time,
        Some(jiff::civil::time(8, 30, 0, 0))
    );
}

#[test]
fn task_list_shares_the_blocks_tasks() {
    let rows: &[(&str, &str, &[&str], &[bool])] = &[
        ("none", "# Nagłówek\nAkapit\n", &[], &[]),
        (
            "one line",
            "- [ ] Zapłacić czynsz\n",
            &["Zapłacić czynsz"],
            &[true],
        ),
        (
            "tokens",
            "- [x] Kupić farbę 📅 2026-11-25 ✅ 2026-11-24\n",
            &["Kupić farbę"],
            &[true],
        ),
        (
            "Logseq marker",
            "- TODO żółw\n- DONE łódź\n",
            &["żółw", "łódź"],
            &[true, true],
        ),
        // A task's text is its first line; the block's holds every line.
        (
            "two lines",
            "- [ ] pierwsza\n  druga linia\n",
            &["pierwsza"],
            &[false],
        ),
        (
            "nested",
            "- [ ] rodzic\n  - [/] dziecko ⏳ 2026-12-01\n",
            &["rodzic", "dziecko"],
            &[true, true],
        ),
        (
            "CRLF",
            "- [ ] ąć\r\n- [-] ęł\r\n",
            &["ąć", "ęł"],
            &[true, true],
        ),
        ("empty task", "- [ ] \n", &[""], &[true]),
    ];
    for &(name, content, texts, same_as_block_text) in rows {
        let note = parse("Zadania.md", content);
        assert_eq!(note.tasks.len(), texts.len(), "{name}");
        let mut t = 0;
        for b in &note.blocks {
            let Some(task) = &b.task else {
                continue;
            };
            assert!(t < note.tasks.len(), "{name}");
            assert!(Arc::ptr_eq(&note.tasks[t], task), "{name}"); // the block's object, not a copy
            assert_eq!(note.tasks[t].text, texts[t], "{name}");
            if same_as_block_text[t] {
                assert_eq!(task.text, b.text.as_str(), "{name}");
            } else {
                assert_ne!(task.text, b.text.as_str(), "{name}");
            }
            t += 1;
        }
        assert_eq!(t, note.tasks.len(), "{name}");
        let seen: Vec<&str> = note.tasks.iter().map(|x| x.text.as_str()).collect();
        assert_eq!(seen, texts, "{name}");
        // A copy of the note shares the tasks too.
        let copy = note.clone();
        for (a, b) in copy.tasks.iter().zip(&note.tasks) {
            assert!(Arc::ptr_eq(a, b), "{name}");
        }
    }
}

// Copies made on other threads while the original is read: the reference count is atomic.
#[test]
fn boxed_task_across_threads() {
    let original = Arc::new(sample_task("wspólne"));
    let seen = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..2 {
            s.spawn(|| {
                for i in 0..10000 {
                    let mut copy = Arc::clone(&original);
                    if copy.text.chars().count() == 7 {
                        seen.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    }
                    if i % 3 == 0 {
                        Arc::make_mut(&mut copy).line = i; // detaches: the original is untouched
                    }
                }
            });
        }
        for _ in 0..10000 {
            assert_eq!(original.line, 3);
        }
    });
    assert_eq!(seen.load(std::sync::atomic::Ordering::Relaxed), 20000);
    assert_eq!(original.line, 3);
}

#[test]
fn number_g17_as_qt() {
    assert_eq!(number_g17(350.0), "350");
    assert_eq!(number_g17(0.1), "0.10000000000000001");
    assert_eq!(number_g17(-12.5), "-12.5");
    assert_eq!(number_g17(1e20), "1e+20");
    assert_eq!(number_g17(0.0001), "0.0001");
}
