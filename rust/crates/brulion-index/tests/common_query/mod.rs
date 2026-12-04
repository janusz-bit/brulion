//! The sample vault of tests/core/index/fixture.h (fork F's copy for the query and search tests):
//! Polish journals and pages, aliases, block ids and references, tasks with dates and priorities,
//! reminders and alarms, tags, attachments, a duplicate page name, links to a missing page and code
//! that must be ignored. "Today" is Wednesday 2026-10-14 (weeks start on Monday).
#![allow(dead_code)]

use brulion_index::VaultIndex;
use jiff::civil::{Date, date};

pub const TODAY: Date = date(2026, 10, 14);

pub fn vault() -> Vec<(&'static str, String)> {
    let l = |lines: &[&str]| lines.join("\n");
    vec![
        (
            "journals/2026-10-12.md",
            l(&[
                "- Spotkanie z [[Jan Kowalski]] w sprawie [[Projekty/Dom|domu]] #praca",
                "  - [ ] Wysłać ofertę 📅 2026-10-13",
                "  - notatka o żółwiu i zółwiach",
                "- Przeczytałem artykuł o remont w gazecie",
            ]),
        ),
        (
            "journals/2026-10-13.md",
            l(&[
                "- [x] Zadzwonić do hydraulika 📅 2026-10-13 ✅ 2026-10-13",
                "- [ ] Kupić farbę ⏳ 2026-10-15 🔼 #zakupy",
                "- Pomysł na ((plan01))",
                "- DOING Pisanie raportu [#A] 📅 2026-10-20 #praca/raporty",
            ]),
        ),
        (
            "journals/2026-10-14.md",
            l(&[
                "- [ ] Odebrać paczkę 📅 2026-10-14 ⏰ 2026-10-14 17:30",
                "- [/] Malowanie salonu 📅 2026-10-16 🛫 2026-10-14 #dom",
                "- Dzisiaj rozmawiałem z Jan Kowalski o dom i Dom Jana.",
                "- Kod: `Dom` oraz https://example.com/Dom i #Dom",
                "- ⏰! 2026-10-15 06:30 Pobudka na lotnisko",
                "- Wczorajsze przypomnienie ⏰ 2026-10-13 08:00",
            ]),
        ),
        (
            "Projekty/Dom.md",
            l(&[
                "---",
                "aliases: [Remont, Dom Jana]",
                "tags: [Projekt]",
                "---",
                "# Dom",
                "",
                "Plan remontu domu w Krakowie. ^plan01",
                "",
                "- [ ] Kupić płytki 📅 2026-10-10 ⏫ #zakupy",
                "- [ ] Zamówić ekipę 📅 2026-10-18 ➕ 2026-10-01",
                "- [-] Anulowane zadanie 📅 2026-10-01",
                "- Lista: [[Budżet]] i [[Nieistniejąca strona]]",
                "- ![[salon.png]] oraz ![[plan.pdf]] i ![[brak.png]]",
                "- Sekcja #Remont/Łazienka",
                "  - [ ] Wybrać baterię 📅 2026-10-25",
            ]),
        ),
        (
            "Projekty/Budżet.md",
            l(&[
                "# Budżet",
                "",
                "```calc",
                "farba = 120",
                "[[Dom]] #nietag",
                "```",
                "",
                "- Koszty [[Dom]] razem",
                "- Zobacz [[Projekty/Dom#^plan01]]",
                "- Farba: [lista](../Zakupy.md) ^koszty",
            ]),
        ),
        (
            "Zakupy.md",
            l(&[
                "tags:: zakupy",
                "",
                "- [ ] Mleko",
                "- [ ] Chleb 🔽",
                "- Żółw dla dzieci",
                "- Wstęp: ((koszty))",
            ]),
        ),
        (
            "Ludzie/Jan Kowalski.md",
            l(&[
                "alias:: Janek",
                "",
                "- Telefon: 123 456 789",
                "- Pracuje przy [[Remont|remoncie]]",
            ]),
        ),
        (
            "Archiwum/Stare/Dom.md",
            l(&["# Stary dom", "", "- Stare notatki o domu"]),
        ),
        (
            "Notatki.md",
            l(&[
                "- Zobacz [[dom]], [[Remont]] i [[Janek]]",
                "- Zdjęcie ![](assets/salon.png)",
                "- Kolejny link do [[Nieistniejąca strona]]",
                "- [ ] Bez daty #praca",
            ]),
        ),
    ]
}

pub const ATTACHMENTS: [&str; 2] = ["assets/salon.png", "plan.pdf"];

/// Fills `index` with the whole vault (in the order above, attachments last).
pub fn build(index: &mut VaultIndex) {
    for (path, content) in vault() {
        index.update(path, &content);
    }
    for p in ATTACHMENTS {
        index.update(p, "");
    }
}

pub fn built() -> VaultIndex {
    let mut index = VaultIndex::default();
    build(&mut index);
    index
}

/// The text of the block an item points at.
pub fn block_text(index: &VaultIndex, path: &str, block: Option<usize>) -> String {
    let (Some(note), Some(b)) = (index.note(path), block) else {
        return String::new();
    };
    note.blocks
        .get(b)
        .map_or(String::new(), |b| b.text.as_str().to_owned())
}

/// A tiny deterministic generator (splitmix64) for scripted edits.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }
    pub fn bounded(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}
