//! Regression tests for Brulion's flashcards parser, SR scheduling comments, and nested deck tree
//! (`docs/SYNTAX.md` §15 "Flashcards").

use std::sync::Arc;

use brulion_app_shell::{
    AppShell, FlashcardDeckSummary, FlashcardsDueResult, FlashcardsStatsResult, PlatformKind,
    ShellConfig, UiLanguage,
};
use brulion_host::testing::FixedClock;
use brulion_vault::{MemFs, VaultFs};
use serde_json::json;

const HISZPANSKI_NOTE: &str = "\
---
tags: [fiszki/hiszpański]
---
# Hiszpański

Słówka na pierwszy tydzień. Każdy wiersz z `::` to fiszka — otwórz **Fiszki** na pasku bocznym, żeby się ich uczyć. Wiersz `:::` działa w obie strony, a pytanie z wierszem `?` i odpowiedzią pod nim to fiszka z kilku wierszy.

## Zwierzęta
el perro::pies <!--SR:!2026-12-10,4,250-->
el gato::kot <!--SR:!2026-12-11,6,260-->
la tortuga:::żółw
el caballo::koń

## Zwroty
¿Cómo estás?
?
Jak się masz? — odpowiedz: *Estoy bien, gracias.*

Hiszpańskie ==ser== to „być” na stałe, a ==estar== — „być” chwilowo.

## Liczby
#fiszki/hiszpański/liczby

uno::jeden
dos::dwa
tres::trzy
";

fn shell_on(fs: &MemFs, year: i16, month: i8, day: i8) -> AppShell {
    let dt = jiff::civil::date(year, month, day).at(12, 0, 0, 0);
    let clock = Arc::new(FixedClock::new(dt, 1_796_900_400_000));
    AppShell::new(
        Arc::new(fs.clone()),
        clock,
        ShellConfig {
            platform: PlatformKind::Web,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    )
}

#[test]
fn hiszpanski_note_matches_exact_cards_sr_dates_and_nested_deck_tree() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault/Nauka");
    fs.write_file(
        "/vault/Nauka/Hiszpański.md",
        HISZPANSKI_NOTE.as_bytes(),
        None,
    );

    // On 2026-12-10: el perro (due 2026-12-10) is due, el gato (due 2026-12-11) is not due yet,
    // and 9 cards are new -> 11 total cards, 1 due + 9 new = 10 ready to study.
    let mut shell = shell_on(&fs, 2026, 12, 10);

    let due: FlashcardsDueResult =
        serde_json::from_value(shell.handle_rpc("flashcards.due", json!({})).unwrap()).unwrap();
    let stats: FlashcardsStatsResult =
        serde_json::from_value(shell.handle_rpc("flashcards.stats", json!({})).unwrap()).unwrap();

    assert_eq!(stats.total_cards, 11);
    assert_eq!(stats.new_count, 9);
    assert_eq!(stats.review_count, 2);
    assert_eq!(stats.due_count, 10);

    assert_eq!(due.due_count, 10);
    assert_eq!(due.cards.len(), 10);

    // Exact deck tree from nested tags: parent includes children, counts match v0.38.3.
    assert_eq!(
        due.decks,
        vec![
            FlashcardDeckSummary {
                id: "fiszki".to_string(),
                name: "#fiszki".to_string(),
                depth: 0,
                total_count: 11,
                due_count: 1,
                new_count: 9,
            },
            FlashcardDeckSummary {
                id: "fiszki/hiszpański".to_string(),
                name: "hiszpański".to_string(),
                depth: 1,
                total_count: 11,
                due_count: 1,
                new_count: 9,
            },
            FlashcardDeckSummary {
                id: "fiszki/hiszpański/liczby".to_string(),
                name: "liczby".to_string(),
                depth: 2,
                total_count: 3,
                due_count: 0,
                new_count: 3,
            },
        ]
    );

    // Prose paragraph with inline code `::` / `:::` / `?` must NOT produce any card.
    assert!(
        !due.cards
            .iter()
            .any(|c| c.front.contains("Słówka") || c.back.contains("Słówka")),
        "inline code spans must never create cards"
    );

    // Exact fronts, backs, decks, and states for all 10 cards ready on 2026-12-10.
    let got: Vec<(&str, &str, &str, &str)> = due
        .cards
        .iter()
        .map(|c| {
            (
                c.front.as_str(),
                c.back.as_str(),
                c.deck.as_str(),
                c.state.as_deref().unwrap_or(""),
            )
        })
        .collect();
    assert_eq!(
        got,
        vec![
            ("el perro", "pies", "hiszpański", "review"),
            ("la tortuga", "żółw", "hiszpański", "new"),
            ("żółw", "la tortuga", "hiszpański", "new"),
            ("el caballo", "koń", "hiszpański", "new"),
            (
                "¿Cómo estás?",
                "Jak się masz? — odpowiedz: *Estoy bien, gracias.*",
                "hiszpański",
                "new",
            ),
            (
                "Hiszpańskie **[…]** to „być” na stałe, a estar — „być” chwilowo.",
                "Hiszpańskie ==ser== to „być” na stałe, a estar — „być” chwilowo.",
                "hiszpański",
                "new",
            ),
            (
                "Hiszpańskie ser to „być” na stałe, a **[…]** — „być” chwilowo.",
                "Hiszpańskie ser to „być” na stałe, a ==estar== — „być” chwilowo.",
                "hiszpański",
                "new",
            ),
            ("uno", "jeden", "hiszpański/liczby", "new"),
            ("dos", "dwa", "hiszpański/liczby", "new"),
            ("tres", "trzy", "hiszpański/liczby", "new"),
        ]
    );
    assert_eq!(due.cards[0].interval_days, 4);
    assert!(due.cards[0].reps >= 1);
    assert_eq!(due.cards[0].decks, vec!["fiszki/hiszpański"]);
    assert_eq!(due.cards[7].decks, vec!["fiszki/hiszpański/liczby"]);

    // Reviewing writes the plugin's inline FSRS comment on the reviewed card while leaving
    // the unreviewed card and surrounding Spanish/Polish UTF-8 text intact.
    shell
        .handle_rpc(
            "flashcards.review",
            json!({ "cardId": due.cards[0].id, "rating": 3 }),
        )
        .unwrap();
    let note_bytes = fs
        .read("/vault/Nauka/Hiszpański.md", 1024 * 1024)
        .unwrap()
        .unwrap();
    let note_after = String::from_utf8(note_bytes).unwrap();
    let perro_line = note_after
        .lines()
        .find(|l| l.starts_with("el perro::pies "))
        .expect("el perro line kept");
    assert!(
        perro_line.contains("<!--SR:!fsrs,"),
        "expected inline FSRS comment written by fiszki.wasm, got: {perro_line}"
    );
    assert!(note_after.contains("el gato::kot <!--SR:!2026-12-11,6,260-->"));
    assert!(note_after.contains("la tortuga:::żółw"));

    // On 2026-12-11: el gato (due 2026-12-11, interval 6) becomes due as well!
    let fs_next = MemFs::new();
    fs_next.mkdir_p("/vault/Nauka");
    fs_next.write_file(
        "/vault/Nauka/Hiszpański.md",
        HISZPANSKI_NOTE.as_bytes(),
        None,
    );
    let mut shell_next = shell_on(&fs_next, 2026, 12, 11);
    let due_next: FlashcardsDueResult =
        serde_json::from_value(shell_next.handle_rpc("flashcards.due", json!({})).unwrap())
            .unwrap();
    assert_eq!(due_next.due_count, 11);
    assert!(due_next.cards.iter().any(|c| c.front == "el gato"
        && c.back == "kot"
        && c.interval_days == 6
        && c.state.as_deref() == Some("review")));
    assert_eq!(due_next.decks[0].due_count, 2);
    assert_eq!(due_next.decks[0].new_count, 9);
    assert_eq!(due_next.decks[0].total_count, 11);
}

#[test]
fn ignores_markers_in_inline_code_fenced_blocks_html_comments_and_math_with_polish_diacritics() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    let content = "\
---
tags: [fiszki/języki/polski]
---
# Ćwiczenia z ąćęłńóśźż

Znak `::` oraz `:::` i ``a`b::c`` w kodzie śródliniowym nie tworzy fiszki, ani `==luka==`, ani `{{c1::żółw}}`.
<!-- ukryte::komentarz -->
Tekst z <!-- wstawka::komentarz --> w środku oraz <!-- ==ukryta luka== --> nie tworzy fiszki.
<!--
wielowierszowe pytanie
?
ukryta odpowiedź
-->

```rust
// Kod w bloku nie tworzy fiszek ani podtalii
#fiszki/fałszywa
let a = std::mem::size_of::<u8>();
pytanie::odpowiedź
góra
?
dół
```

~~~markdown
tylda:::nie
~~~

Wzór śródliniowy $f :: A \\to B$ oraz $x == y$ i blokowy $$g :: X \\to Y$$ nie tworzą fiszek.

$$
h :: M \\to N
?
odpowiedź w matematyce
$$

Stolica:: Warszawa

Gżegżółka::kukułka <!--SR:!2026-12-10,3,250-->
Cena $5 i $10 :: piętnaście złotych
Jak zapisać typ `Vec<T>` :: wektor elementów typu T
#fiszki/języki/polski/gwara łąka:::błonie
";
    fs.write_file("/vault/Polski.md", content.as_bytes(), None);

    let mut shell = shell_on(&fs, 2026, 12, 10);
    let due: FlashcardsDueResult =
        serde_json::from_value(shell.handle_rpc("flashcards.due", json!({})).unwrap()).unwrap();

    // Expected cards:
    // 1. Gżegżółka -> kukułka (review, due 2026-12-10, deck języki/polski)
    // 2. Cena $5 i $10 -> piętnaście złotych (new, deck języki/polski)
    // 3. Jak zapisać typ `Vec<T>` -> wektor elementów typu T (new, deck języki/polski)
    // 4. łąka -> błonie (new, inline override deck języki/polski/gwara)
    // 5. błonie -> łąka (new, inline override deck języki/polski/gwara)
    let got: Vec<(&str, &str, &str)> = due
        .cards
        .iter()
        .map(|c| (c.front.as_str(), c.back.as_str(), c.deck.as_str()))
        .collect();
    assert_eq!(
        got,
        vec![
            ("Gżegżółka", "kukułka", "języki/polski"),
            ("Cena $5 i $10", "piętnaście złotych", "języki/polski"),
            (
                "Jak zapisać typ `Vec<T>`",
                "wektor elementów typu T",
                "języki/polski",
            ),
            ("łąka", "błonie", "języki/polski/gwara"),
            ("błonie", "łąka", "języki/polski/gwara"),
        ]
    );

    // Verify nested deck hierarchy includes Polish diacritics and excludes #fiszki/fałszywa from code fence.
    assert!(
        !due.decks.iter().any(|d| d.id.contains("fałszywa")),
        "tags inside fenced code blocks must not create decks"
    );
    assert_eq!(
        due.decks,
        vec![
            FlashcardDeckSummary {
                id: "fiszki".to_string(),
                name: "#fiszki".to_string(),
                depth: 0,
                total_count: 5,
                due_count: 1,
                new_count: 4,
            },
            FlashcardDeckSummary {
                id: "fiszki/języki".to_string(),
                name: "języki".to_string(),
                depth: 1,
                total_count: 5,
                due_count: 1,
                new_count: 4,
            },
            FlashcardDeckSummary {
                id: "fiszki/języki/polski".to_string(),
                name: "polski".to_string(),
                depth: 2,
                total_count: 5,
                due_count: 1,
                new_count: 4,
            },
            FlashcardDeckSummary {
                id: "fiszki/języki/polski/gwara".to_string(),
                name: "gwara".to_string(),
                depth: 3,
                total_count: 2,
                due_count: 0,
                new_count: 2,
            },
        ]
    );
}

#[test]
fn sr_comments_on_next_line_multi_segment_and_fsrs_format_are_honored() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    let content = "\
---
tags: [fiszki/sr]
---
źdźbło::blade of grass
<!--SR:!2026-12-10,5,250-->

ćma:::moth <!--SR:!2026-12-10,4,250!2026-12-15,7,260-->
święto::holiday <!--SR:!fsrs,2026-12-20T08:00:00.000Z,10,9.5,4.8,2,3,0,0,2026-12-10T08:00:00.000Z-->
";
    fs.write_file("/vault/SR.md", content.as_bytes(), None);

    let mut shell = shell_on(&fs, 2026, 12, 10);
    let due: FlashcardsDueResult =
        serde_json::from_value(shell.handle_rpc("flashcards.due", json!({})).unwrap()).unwrap();
    let stats: FlashcardsStatsResult =
        serde_json::from_value(shell.handle_rpc("flashcards.stats", json!({})).unwrap()).unwrap();

    // 4 total cards:
    // - źdźbło (due 2026-12-10 -> DUE)
    // - ćma -> moth (due 2026-12-10 -> DUE)
    // - moth -> ćma (due 2026-12-15 -> NOT DUE)
    // - święto -> holiday (FSRS due 2026-12-20 -> NOT DUE)
    assert_eq!(stats.total_cards, 4);
    assert_eq!(stats.review_count, 4);
    assert_eq!(stats.new_count, 0);
    assert_eq!(due.due_count, 2);

    let fronts: Vec<&str> = due.cards.iter().map(|c| c.front.as_str()).collect();
    assert_eq!(fronts, vec!["źdźbło", "ćma"]);
    assert_eq!(due.cards[0].interval_days, 5);
    assert_eq!(due.cards[1].interval_days, 4);

    assert_eq!(
        due.decks,
        vec![
            FlashcardDeckSummary {
                id: "fiszki".to_string(),
                name: "#fiszki".to_string(),
                depth: 0,
                total_count: 4,
                due_count: 2,
                new_count: 0,
            },
            FlashcardDeckSummary {
                id: "fiszki/sr".to_string(),
                name: "sr".to_string(),
                depth: 1,
                total_count: 4,
                due_count: 2,
                new_count: 0,
            },
        ]
    );
}
