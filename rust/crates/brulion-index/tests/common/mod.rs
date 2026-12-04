//! A small but realistic vault for index tests (`tests/core/index/fixture.h`): Polish journals and
//! pages, aliases (frontmatter and Logseq `alias::`), block ids and references, tasks with dates
//! and priorities, reminders and alarms, tags (frontmatter, inline, nested, Logseq `tags::`),
//! attachments, a duplicate page name, links to a missing page and code that must be ignored.
//!
//! "Today" for the fixture: Wednesday 2026-10-14.
//!
//! The C++ tests count `changed()` with a `QSignalSpy` and let the event loop deliver it; here the
//! host's side of that is explicit: `take_changed()` is the zero timer firing at the next turn of
//! the event loop (true when the C++ would emit), `end_batch()` returning true is the emission of
//! the outermost `endBatch()`. The full-text index's background timer is `flush_search()` /
//! `search_step()` called by the test.
#![allow(dead_code)]

pub mod compare;

use brulion_index::VaultIndex;
use jiff::civil::Date;

pub const TODAY: Date = jiff::civil::date(2026, 10, 14);

pub fn lines(l: &[&str]) -> String {
    l.join("\n")
}

pub fn vault() -> Vec<(&'static str, String)> {
    vec![
        (
            "journals/2026-10-12.md",
            lines(&[
                "- Spotkanie z [[Jan Kowalski]] w sprawie [[Projekty/Dom|domu]] #praca",
                "  - [ ] Wysłać ofertę 📅 2026-10-13",
                "  - notatka o żółwiu i zółwiach",
                "- Przeczytałem artykuł o remont w gazecie",
            ]),
        ),
        (
            "journals/2026-10-13.md",
            lines(&[
                "- [x] Zadzwonić do hydraulika 📅 2026-10-13 ✅ 2026-10-13",
                "- [ ] Kupić farbę ⏳ 2026-10-15 🔼 #zakupy",
                "- Pomysł na ((plan01))",
                "- DOING Pisanie raportu [#A] 📅 2026-10-20 #praca/raporty",
            ]),
        ),
        (
            "journals/2026-10-14.md",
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
            "Projekty/Dom.md",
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
            "Projekty/Budżet.md",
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
            "Zakupy.md",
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
            "Ludzie/Jan Kowalski.md",
            lines(&[
                "alias:: Janek",
                "",
                "- Telefon: 123 456 789",
                "- Pracuje przy [[Remont|remoncie]]",
            ]),
        ),
        (
            "Archiwum/Stare/Dom.md",
            lines(&["# Stary dom", "", "- Stare notatki o domu"]),
        ),
        (
            "Notatki.md",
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
        index.update(path, &content);
    }
    for p in ATTACHMENTS {
        index.update(p, "");
    }
}

/// A fresh index of the fixture.
pub fn built() -> VaultIndex {
    let mut index = VaultIndex::default();
    build(&mut index);
    index
}

/// The text of the block an item points at.
pub fn block_text(index: &VaultIndex, path: &str, block: usize) -> String {
    index
        .note(path)
        .and_then(|n| n.blocks.get(block))
        .map(|b| b.text.as_str().to_owned())
        .unwrap_or_default()
}

/// Paths as plain strings.
pub fn strs<T: AsRef<str>>(paths: &[T]) -> Vec<String> {
    paths.iter().map(|p| p.as_ref().to_owned()).collect()
}

pub fn date(y: i16, m: i8, d: i8) -> Date {
    jiff::civil::date(y, m, d)
}

/// The content of a note as a String ("" when unknown).
pub fn content(index: &VaultIndex, path: &str) -> String {
    index
        .content(path)
        .map(|c| c.to_string())
        .unwrap_or_default()
}
