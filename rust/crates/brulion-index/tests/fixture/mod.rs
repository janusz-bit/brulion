//! The sample vault of `tests/core/index/fixture.h` (ported from the TypeScript v1 fixture):
//! Polish journals and pages, aliases, block ids and references, tasks, reminders, tags,
//! attachments, a duplicate page name, links to a missing page and code that must be ignored.
//!
//! "Today" for the fixture: Wednesday 2026-10-14.
#![allow(dead_code)]

use brulion_index::VaultIndex;
use jiff::civil::{Date, date};

pub const TODAY: Date = date(2026, 10, 14);

pub fn lines(l: &[&str]) -> String {
    l.join("\n")
}

pub fn vault() -> Vec<(String, String)> {
    vec![
        (
            "journals/2026-10-12.md".into(),
            lines(&[
                "- Spotkanie z [[Jan Kowalski]] w sprawie [[Projekty/Dom|domu]] #praca",
                "  - [ ] Wysłać ofertę 📅 2026-10-13",
                "  - notatka o żółwiu i zółwiach",
                "- Przeczytałem artykuł o remont w gazecie",
            ]),
        ),
        (
            "journals/2026-10-13.md".into(),
            lines(&[
                "- [x] Zadzwonić do hydraulika 📅 2026-10-13 ✅ 2026-10-13",
                "- [ ] Kupić farbę ⏳ 2026-10-15 🔼 #zakupy",
                "- Pomysł na ((plan01))",
                "- DOING Pisanie raportu [#A] 📅 2026-10-20 #praca/raporty",
            ]),
        ),
        (
            "journals/2026-10-14.md".into(),
            lines(&[
                "- [ ] Odebrać paczkę 📅 2026-10-14 ⏰ 2026-10-14 17:30",
                "- [/] Malowanie salonu 📅 2026-10-16 🛫 2026-10-14 #dom",
                "- Dzisiaj rozmawiałem z Jan Kowalski o dom i Dom Jana.",
                "- Kod: `Dom` oraz https://example.com/Dom i #Dom",
                "- ⏰! 2026-10-15 06:30 Pobudka na lotnisko",
                "- Wczorajsze przypomnienie ⏰ 2026-10-13 08:00",
            ]),
        ),
        (
            "Projekty/Dom.md".into(),
            lines(&[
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
            "Projekty/Budżet.md".into(),
            lines(&[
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
            "Zakupy.md".into(),
            lines(&[
                "tags:: zakupy",
                "",
                "- [ ] Mleko",
                "- [ ] Chleb 🔽",
                "- Żółw dla dzieci",
                "- Wstęp: ((koszty))",
            ]),
        ),
        (
            "Ludzie/Jan Kowalski.md".into(),
            lines(&[
                "alias:: Janek",
                "",
                "- Telefon: 123 456 789",
                "- Pracuje przy [[Remont|remoncie]]",
            ]),
        ),
        (
            "Archiwum/Stare/Dom.md".into(),
            lines(&["# Stary dom", "", "- Stare notatki o domu"]),
        ),
        (
            "Notatki.md".into(),
            lines(&[
                "- Zobacz [[dom]], [[Remont]] i [[Janek]]",
                "- Zdjęcie ![](assets/salon.png)",
                "- Kolejny link do [[Nieistniejąca strona]]",
                "- [ ] Bez daty #praca",
            ]),
        ),
    ]
}

pub const ATTACHMENTS: [&str; 2] = ["assets/salon.png", "plan.pdf"];

/// Fills `index` with the whole fixture vault (in the order above, attachments last).
pub fn build(index: &mut VaultIndex) {
    for (path, content) in vault() {
        index.update(&path, &content);
    }
    for p in ATTACHMENTS {
        index.update(p, "");
    }
}

/// A new index holding the fixture vault.
pub fn built() -> VaultIndex {
    let mut index = VaultIndex::default();
    build(&mut index);
    index
}

/// The text of the block an item points at.
pub fn block_text(index: &VaultIndex, path: &str, block: Option<usize>) -> String {
    let Some(note) = index.note(path) else {
        return String::new();
    };
    match block.and_then(|b| note.blocks.get(b)) {
        Some(b) => b.text.as_str().to_owned(),
        None => String::new(),
    }
}
