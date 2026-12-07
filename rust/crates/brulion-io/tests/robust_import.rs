//! Robustness of the importers (`tst_io_robust.cpp`'s `importersSurviveHostileInput`): malformed,
//! hostile and pathological input for every importer. Nothing may crash or hang, and every
//! produced path must obey the path rules.

mod common;
mod imp;

use brulion_io::importer::{ImportResult, run_import};
use brulion_io::importers::builtin_registry;
use brulion_io::{FileEntry, InputFile, ZipWriteOptions, write_zip};
use brulion_util::paths;
use common::{member, tar_archive};
use imp::*;

/// A deterministic generator (the C++ seeds `QRandomGenerator` with 20261015).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn bounded(&mut self, low: u64, high: u64) -> u64 {
        low + self.next() % (high - low)
    }

    fn bytes(&mut self, size: usize) -> Vec<u8> {
        (0..size).map(|_| (self.next() >> 24) as u8).collect()
    }
}

/// Text a hostile note could contain.
fn pathological_texts() -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    out.push(format!("{}{}", "[[".repeat(5000), "]]".repeat(10)));
    out.push(format!("{}x", "((".repeat(5000)));
    out.push(format!("{}deep quote", "> ".repeat(300)));
    let mut list = String::new();
    for i in 0..300 {
        list.push_str(&format!("{}- [ ] item {i}\n", "\t".repeat(i)));
    }
    out.push(list);
    out.push("```\nunclosed fence\n[[link]]\n".to_owned());
    out.push(format!("---\n{}\n", "key: [".repeat(500)));
    out.push("#".repeat(10000));
    out.push("*_~=".repeat(5000));
    out.push(
        "- TODO 📅 2026-13-45 ⏰ 9999-99-99 🔁 every ⏳ ⏫⏫⏫ ^ ^^ ^-\n  SCHEDULED: <".repeat(200),
    );
    // (A lone surrogate cannot occur in a Rust string; the facade folds it to U+FFFD.)
    out.push("\u{FFFD}lone surrogate [[a\u{FFFD}]]".to_owned());
    out.push("nul\0byte [[x]]".to_owned());
    out.push(format!("| a | b |\n{}", "| --- |\n".repeat(1000)));
    out.push("#tag/".repeat(3000));
    out.push("![[](()))]]![](<>)[](#)[^]^^__**~~==%%".repeat(500));
    out.push("<script>alert(1)</script><img src=x onerror=alert(1)>".repeat(100));
    out
}

fn hostile_inputs() -> Vec<Vec<InputFile>> {
    let mut rng = Rng(20_261_015);
    let mut sets: Vec<Vec<InputFile>> = Vec::new();
    let names = [
        "a.md",
        "notes.json",
        "export.enex",
        "cal.ics",
        "x.zip",
        "x.jex",
        "index.html",
        "db.csv",
        "n.txt",
        "B.textbundle/text.md",
        "logseq/config.edn",
        "pages/a.md",
        "journals/2026_10_14.md",
        "Keep/n.json",
        "0123456789abcdef0123456789abcdef.md",
        "Page 0123456789abcdef0123456789abcdef.md",
    ];
    // Random bytes under every interesting name.
    for _ in 0..3 {
        let set: Vec<InputFile> = names
            .iter()
            .map(|n| {
                let size = rng.bounded(1, 3000) as usize;
                bytes(n, &rng.bytes(size))
            })
            .collect();
        sets.push(set);
    }
    // Truncated archives.
    let entries: Vec<FileEntry> = names
        .iter()
        .map(|n| FileEntry::new(*n, rng.bytes(500)))
        .collect();
    let zip = write_zip(&entries, &ZipWriteOptions::default());
    for cut in [0.1, 0.5, 0.9, 0.99] {
        sets.push(vec![bytes(
            "cut.zip",
            &zip[..(zip.len() as f64 * cut) as usize],
        )]);
    }
    let members: Vec<_> = names
        .iter()
        .map(|n| member(n, &rng.bytes(700), b'0', ""))
        .collect();
    let tar = tar_archive(&members);
    sets.push(vec![bytes("cut.jex", &tar[..tar.len() / 2])]);
    // A tar header claiming a huge size.
    let mut huge = tar_archive(&[member("big.md", b"x", b'0', "")]);
    huge[124..135].copy_from_slice(b"77777777777");
    sets.push(vec![bytes("huge.tar", &huge)]);
    // Deeply nested archives.
    let mut nested = zip_bytes(&[entry("deep.md", "# głęboko".as_bytes())]);
    for _ in 0..8 {
        nested = zip_bytes(&[entry("level.zip", &nested)]);
    }
    sets.push(vec![bytes("nested.zip", &nested)]);
    // Hostile structures for the structured formats.
    sets.push(vec![text(
        "a.enex",
        &format!("<en-export>{}", "<note><title>x".repeat(1000)),
    )]);
    sets.push(vec![text(
        "a.ics",
        &format!(
            "BEGIN:VCALENDAR\n{}",
            "BEGIN:VEVENT\nDTSTART:2026".repeat(2000)
        ),
    )]);
    sets.push(vec![text("Keep/a.json", &"[".repeat(10000))]);
    sets.push(vec![text(
        "roam.json",
        &"[{\"title\":\"a\",\"children\":".repeat(2000),
    )]);
    sets.push(vec![text(
        "site.html",
        &format!(
            "{}{}{}",
            "<script>".repeat(5000),
            "<div>".repeat(3000),
            "<table><tr><td>".repeat(500)
        ),
    )]);
    sets.push(vec![text(
        "source/notes.json",
        "{\"activeNotes\":[1,\"x\",null,{\"content\":42}]}",
    )]);
    sets.push(vec![text(
        "g.json",
        "[{\"title\":5,\"children\":[{\"string\":7,\"children\":\"x\"}]}]",
    )]);
    // Trilium: a meta of the wrong types, a deep tree pointing out of the archive, random content.
    sets.push(vec![text(
        "!!!meta.json",
        "{\"formatVersion\":\"2\",\"files\":[1,\"x\",null,{\"children\":5,\"title\":7,\"attributes\":\"x\",\"attachments\":[3],\"dataFileName\":[\"a\"]}]}",
    )]);
    sets.push(vec![
        text(
            "!!!meta.json",
            &format!(
                "{{\"formatVersion\":2,\"files\":[{}{{\"dataFileName\":\"../../x.html\"}}{}]}}",
                "{\"title\":\"../..\",\"dirFileName\":\"../..\",\"children\":[".repeat(300),
                "]}".repeat(300)
            ),
        ),
        text("x.html", "<p>liść</p>"),
    ]);
    let texts = pathological_texts();
    sets.push(vec![
        text(
            "!!!meta.json",
            "{\"formatVersion\":2,\"files\":[{\"noteId\":\"a\",\"title\":\"a\",\"type\":\"text\",\"format\":\"markdown\",\"dataFileName\":\"a.md\"},{\"noteId\":\"b\",\"title\":\"b\",\"dataFileName\":\"b.html\"}]}",
        ),
        text("a.md", &texts.join("\n")),
        text("b.html", &texts.join("<br>")),
    ]);
    sets.push(vec![
        bytes("!!!meta.json", &rng.bytes(2000)),
        bytes("a.html", &rng.bytes(2000)),
    ]);
    // Pathological Markdown under the names the importers look at.
    let mut notes: Vec<InputFile> = Vec::new();
    for (k, t) in texts.iter().enumerate() {
        notes.push(text(&format!("pages/p{k}.md"), t));
        notes.push(text(&format!("journals/2026_10_{}.md", 10 + k % 10), t));
    }
    notes.push(text(
        "logseq/config.edn",
        "{:journal/page-title-format \"''''\"}",
    ));
    sets.push(notes);
    // Paths trying to escape the vault.
    sets.push(vec![
        text("../../../etc/passwd.md", "x"),
        text("/abs/olute.md", "y"),
        text(".brulion/config.json", "{}"),
        text("a/../../b.md", "z"),
        text("C:\\Windows\\x.md", "w"),
        text("con.md", "c"),
    ]);
    sets
}

fn verify_paths(r: &ImportResult, context: &str) {
    for f in &r.files {
        let msg = format!("{context}: {}", f.path);
        assert!(!f.path.is_empty(), "{msg}");
        assert!(!f.path.starts_with('/'), "{msg}");
        assert!(!f.path.split('/').any(|s| s == ".."), "{msg}");
        assert!(!paths::is_ignored(&f.path), "{msg}");
        assert_eq!(paths::normalize(&f.path), f.path, "{msg}");
        assert!(!f.path.contains('\\'), "{msg}");
    }
}

#[test]
fn importers_survive_hostile_input() {
    let sets = hostile_inputs();
    let registry = builtin_registry();
    for importer in registry.importers() {
        for (s, set) in sets.iter().enumerate() {
            let r = run_import(importer.as_ref(), set, &options("Import"));
            verify_paths(&r, &format!("{} set {s}", importer.id()));
        }
    }
    // Detection on hostile input never crashes either.
    for set in &sets {
        registry.detect_importer(set, false);
    }
}
