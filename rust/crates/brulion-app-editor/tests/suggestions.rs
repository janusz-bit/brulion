//! SuggestionModel (`tst_editor_suggestions.cpp`, every function and row): pages, blocks, tags,
//! slash commands, dates and templates — Polish text, diacritic-insensitive filtering, the
//! "create page" item and the natural-language date suggestions with a fixed clock.
//!
//! Not ported: the `QAbstractItemModelTester` checks (no Qt model here: the rows change as a whole,
//! `Reset`) and `listViewWhileTyping`'s QML ListView and incubation (Qt Quick); its rows are
//! checked in `list_view_while_typing_rows`.

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

use brulion_app_editor::blocktext::{slash_command, slash_command_rank, slash_commands};
use brulion_app_editor::fake_host::FakeEditorHost;
use brulion_app_editor::host::{
    BlockSuggestion, EditorHost, EmbeddableView, HostEvent, PageSuggestion, TagSuggestion,
    TemplateInfo, ValueMap,
};
use brulion_app_editor::suggestions::{SlashContribution, SuggestionEvent, SuggestionModel};

/// A row of the page tests: name, filter, titles, kinds, the default index.
type PageRow = (
    &'static str,
    &'static str,
    &'static [&'static str],
    &'static [&'static str],
    usize,
);

fn titles(m: &SuggestionModel) -> Vec<String> {
    m.items().iter().map(|i| i.title.clone()).collect()
}

fn kinds(m: &SuggestionModel) -> Vec<String> {
    m.items().iter().map(|i| i.kind.clone()).collect()
}

fn commands(m: &SuggestionModel) -> Vec<String> {
    m.items().iter().map(|i| i.command.clone()).collect()
}

fn index_of(list: &[String], s: &str) -> Option<usize> {
    list.iter().position(|t| t == s)
}

fn sample() -> Rc<FakeEditorHost> {
    let host = Rc::new(FakeEditorHost::new());
    host.populate_sample();
    host
}

fn model(host: &Rc<FakeEditorHost>) -> SuggestionModel {
    let mut m = SuggestionModel::new();
    m.set_host(Some(host.clone() as Rc<dyn EditorHost>));
    m
}

fn count_of(events: &[SuggestionEvent], e: SuggestionEvent) -> usize {
    events.iter().filter(|x| **x == e).count()
}

/// A host counting what the popup asks of the index.
struct CountingHost {
    inner: FakeEditorHost,
    page_asks: Cell<usize>,
    block_asks: Cell<usize>,
}

impl EditorHost for CountingHost {
    fn read(&self, path: &str) -> Option<String> {
        self.inner.read(path)
    }
    fn write(&self, path: &str, content: &str) -> bool {
        self.inner.write(path, content)
    }
    fn suggest_pages(&self, prefix: &str, limit: usize) -> Vec<PageSuggestion> {
        self.page_asks.set(self.page_asks.get() + 1);
        self.inner.suggest_pages(prefix, limit)
    }
    fn suggest_blocks(&self, text: &str, limit: usize) -> Vec<BlockSuggestion> {
        self.block_asks.set(self.block_asks.get() + 1);
        self.inner.suggest_blocks(text, limit)
    }
    fn suggest_tags(&self, prefix: &str, limit: usize) -> Vec<TagSuggestion> {
        self.inner.suggest_tags(prefix, limit)
    }
    fn resolve_link(&self, target: &str, from_path: &str) -> String {
        self.inner.resolve_link(target, from_path)
    }
    fn block_text(&self, block_id: &str) -> String {
        self.inner.block_text(block_id)
    }
    fn ensure_block_id(&self, path: &str, line: usize) -> String {
        self.inner.ensure_block_id(path, line)
    }
    fn templates(&self) -> Vec<TemplateInfo> {
        self.inner.templates()
    }
    fn asset_url(&self, path: &str) -> String {
        self.inner.asset_url(path)
    }
    fn save_attachment(&self, file_name: &str, data: &[u8]) -> String {
        self.inner.save_attachment(file_name, data)
    }
    fn now(&self) -> jiff::civil::DateTime {
        self.inner.now()
    }
    fn vault_config(&self) -> ValueMap {
        self.inner.vault_config()
    }
    fn navigate(&self, route: &ValueMap, new_pane: bool) {
        self.inner.navigate(route, new_pane)
    }
    fn open_url(&self, url: &str) {
        self.inner.open_url(url)
    }
}

#[test]
fn pages() {
    let host = sample();
    let mut m = model(&host);
    m.set_mode("pages");
    m.set_filter("remont");
    // The best existing match first and highlighted, "Create page" last.
    assert_eq!(titles(&m), ["Remont kuchni", "Remont łazienki", "remont"]);
    assert_eq!(m.get(2).unwrap().kind, "create");
    assert_eq!(m.default_index(), 0);
    assert_eq!(m.get(0).unwrap().subtitle, "Projekty");
    assert_eq!(m.get(1).unwrap().insert_text, "Remont łazienki");
    assert_eq!(m.get(1).unwrap().path, "Projekty/Remont łazienki.md");
    // Without diacritics, any case.
    m.set_filter("LAZIENKI");
    assert_eq!(titles(&m)[m.default_index()], "Remont łazienki");
    // Aliases.
    m.set_filter("Łazienka");
    let alias = m.get(m.default_index() as isize).unwrap();
    assert_eq!(alias.kind, "alias");
    assert_eq!(alias.insert_text, "Remont łazienki|Łazienka");
    assert_eq!(alias.subtitle, "→ Remont łazienki");
    // An exact match: no "create" item.
    m.set_filter("zakupy");
    assert!(!kinds(&m).contains(&"create".to_owned()));
    assert_eq!(m.get(0).unwrap().title, "Zakupy");
    // Templates are not pages.
    m.set_filter("Spotkanie");
    assert!(!m.items().iter().any(|i| i.path == "templates/Spotkanie.md"));
    // Limit.
    m.set_limit(2);
    m.set_filter("");
    assert_eq!(m.count(), 2);
}

// `[[`: "Create page" is the last row whenever the typed name is no page or alias yet (on top of
// `limit` matches, so a long list never drops it); an exact or prefix match ranks above it and
// Enter takes the first row (defaultIndex).
#[test]
fn create_page_item() {
    let rows: &[PageRow] = &[
        (
            "prefix of a page",
            "Proj",
            &["Projekty", "Proj"],
            &["page", "create"],
            0,
        ),
        (
            "trimmed",
            "  Proj ",
            &["Projekty", "Proj"],
            &["page", "create"],
            0,
        ),
        (
            "no match",
            "Nowa strona ąę",
            &["Nowa strona ąę"],
            &["create"],
            0,
        ),
        ("exact, other case", "zakupy", &["Zakupy"], &["page"], 0),
        ("exact, upper case", "ZAKUPY", &["Zakupy"], &["page"], 0),
        ("exact, diacritics", "Łódź", &["Łódź"], &["page"], 0),
        ("exact, without diacritics", "lodz", &["Łódź"], &["page"], 0),
        (
            "prefix, without diacritics",
            "lod",
            &["Łódź", "lod"],
            &["page", "create"],
            0,
        ),
        ("exact alias", "telefony", &["Telefony"], &["alias"], 0),
        (
            "alias prefix",
            "Tele",
            &["Telefony", "Tele"],
            &["alias", "create"],
            0,
        ),
        (
            "nothing typed",
            "",
            &["Kontakty", "Projekty", "Zakupy", "Łódź"],
            &["page", "page", "page", "page"],
            0,
        ),
    ];
    for &(name, filter, expected_titles, expected_kinds, expected_default) in rows {
        let host = Rc::new(FakeEditorHost::new());
        host.set_file("Projekty.md", "- plan\n");
        host.set_file("Zakupy.md", "- [ ] Mleko\n");
        host.set_file("Łódź.md", "- Piotrkowska\n");
        host.set_file(
            "Kontakty.md",
            "---\naliases: [Telefony]\n---\n- Hydraulik\n",
        );
        let mut m = model(&host);
        m.set_mode("pages");
        m.set_filter(filter);
        assert_eq!(titles(&m), expected_titles, "{name}");
        assert_eq!(kinds(&m), expected_kinds, "{name}");
        assert_eq!(m.default_index(), expected_default, "{name}");
        if *expected_kinds.last().unwrap() == "create" {
            assert_eq!(
                m.get(m.count() as isize - 1).unwrap().insert_text,
                filter.trim(),
                "{name}"
            );
        }
    }
}

// Many matching pages: the create row is still there (last), on top of `limit` pages; the default
// index follows the model (defaultIndexChanged before the popup reads it).
#[test]
fn create_page_item_with_many_matches() {
    let host = Rc::new(FakeEditorHost::new());
    for i in 1..=20 {
        host.set_file(&format!("Projekt {i:02}.md"), "");
    }
    let mut m = model(&host);
    m.set_mode("pages");
    m.set_limit(12);
    m.take_events();
    m.set_filter("Projekt");
    assert_eq!(m.count(), 13);
    assert_eq!(m.get(12).unwrap().kind, "create");
    assert_eq!(m.get(12).unwrap().title, "Projekt");
    assert_eq!(m.get(0).unwrap().title, "Projekt 01");
    assert_eq!(m.get(11).unwrap().title, "Projekt 12");
    assert_eq!(m.default_index(), 0);
    let events = m.take_events();
    assert!(events.contains(&SuggestionEvent::Reset));
    assert_eq!(count_of(&events, SuggestionEvent::DefaultIndexChanged), 0);
    // An exact name: no create row, the page first.
    m.set_filter("projekt 07");
    assert_eq!(titles(&m), ["Projekt 07"]);
    assert_eq!(m.default_index(), 0);
    assert_eq!(
        count_of(&m.take_events(), SuggestionEvent::DefaultIndexChanged),
        0
    );
    // Other modes never offer creation: the first row is the default.
    m.set_mode("blocks");
    assert_eq!(m.default_index(), 0);
    m.set_mode("tags");
    m.set_filter("Proj");
    assert!(m.count() > 0);
    assert!(!kinds(&m).contains(&"create".to_owned()));
    assert_eq!(m.default_index(), 0);
    // A page of exactly that name ranked below the limit: still no create row.
    host.set_file("Projekt.md", "");
    m.set_mode("pages");
    m.set_filter("projekt");
    assert_eq!(m.count(), 12);
    assert!(!kinds(&m).contains(&"create".to_owned()));
    assert!(!titles(&m).contains(&"Projekt".to_owned()));
    assert_eq!(m.default_index(), 0);
}

// Other spellings of an existing page (its folder path, runs of spaces) are no new page.
#[test]
fn create_page_item_for_existing_spellings() {
    let rows: &[PageRow] = &[
        (
            "folder path",
            "Projekty/Remont kuchni",
            &["Remont kuchni"],
            &["page"],
            0,
        ),
        (
            "folder path, other case",
            "projekty/REMONT kuchni",
            &["Remont kuchni"],
            &["page"],
            0,
        ),
        (
            "folder path, without diacritics",
            "Miasta/Lodz",
            &["Łódź"],
            &["page"],
            0,
        ),
        (
            "folder path prefix",
            "Projekty/Remont",
            &["Remont kuchni", "Projekty/Remont"],
            &["page", "create"],
            0,
        ),
        (
            "folder path, no page",
            "Projekty/Ogród",
            &["Projekty/Ogród"],
            &["create"],
            0,
        ),
        (
            "doubled space",
            "Remont  kuchni",
            &["Remont kuchni"],
            &["page"],
            0,
        ),
        (
            "tab and spaces",
            " remont \t kuchni ",
            &["Remont kuchni"],
            &["page"],
            0,
        ),
        (
            "doubled space, prefix",
            "Remont  kuch",
            &["Remont kuchni", "Remont  kuch"],
            &["page", "create"],
            0,
        ),
    ];
    for &(name, filter, expected_titles, expected_kinds, expected_default) in rows {
        let host = Rc::new(FakeEditorHost::new());
        host.set_file("Projekty/Remont kuchni.md", "- płytki\n");
        host.set_file("Miasta/Łódź.md", "");
        host.set_file("Notatka.md", "");
        let mut m = model(&host);
        m.set_mode("pages");
        m.set_current_path("Notatka.md");
        m.set_filter(filter);
        assert_eq!(titles(&m), expected_titles, "{name}");
        assert_eq!(kinds(&m), expected_kinds, "{name}");
        assert_eq!(m.default_index(), expected_default, "{name}");
        if expected_kinds[0] == "page" {
            assert_eq!(m.get(0).unwrap().insert_text, expected_titles[0], "{name}");
        }
    }
}

// Two pages called "Dom": the one the bare title does not reach is linked by its path (the folder
// is shown as the subtitle), from wherever the link is written.
#[test]
fn pages_with_the_same_name() {
    let host = Rc::new(FakeEditorHost::new());
    host.set_file("Dom.md", "# Dom\n");
    host.set_file("Projekty/Dom.md", "---\naliases: [Chata]\n---\n");
    host.set_file("Notatka.md", "");
    let mut m = model(&host);
    m.set_mode("pages");
    m.set_current_path("Notatka.md");
    m.set_filter("dom");
    let inserted: HashMap<String, String> = m
        .items()
        .iter()
        .map(|i| (i.path.clone(), i.insert_text.clone()))
        .collect();
    let subtitles: HashMap<String, String> = m
        .items()
        .iter()
        .map(|i| (i.path.clone(), i.subtitle.clone()))
        .collect();
    assert_eq!(inserted["Dom.md"], "Dom");
    assert_eq!(inserted["Projekty/Dom.md"], "Projekty/Dom");
    assert_eq!(subtitles["Projekty/Dom.md"], "Projekty");
    // An alias keeps its text, the target names the page.
    m.set_filter("chata");
    assert_eq!(m.get(0).unwrap().insert_text, "Projekty/Dom|Chata");
}

#[test]
fn blocks_and_tags() {
    let host = sample();
    let mut m = model(&host);
    m.set_mode("blocks");
    m.set_filter("plytki");
    assert!(m.count() >= 1);
    let first = m.get(0).unwrap();
    assert!(first.title.to_lowercase().contains("płytki"));
    assert_eq!(first.subtitle, "Remont łazienki");
    assert!(first.line > 0);
    assert_eq!(first.kind, "block");
    assert_eq!(first.icon, "link");
    m.set_filter("hydraulik");
    assert!(m.items().iter().any(|i| i.block_id == "hydr"));

    m.set_mode("tags");
    m.set_filter("zak");
    assert_eq!(m.get(0).unwrap().title, "#zakupy");
    assert_eq!(m.get(0).unwrap().insert_text, "zakupy");
    assert!(!m.get(0).unwrap().subtitle.is_empty());
    m.set_filter("ogrod");
    assert_eq!(titles(&m), ["#ogród"]);
    m.set_filter("zakupy"); // typed completely: nothing left to complete
    assert!(!titles(&m).contains(&"#zakupy".to_owned()));
}

// `#` offers tags and pages (a tag names a page): a tag naming a page is one item; a page no tag
// names yet is offered with its folder.
#[test]
fn tags_and_pages() {
    let host = Rc::new(FakeEditorHost::new());
    host.set_file("Żółw.md", "- zwierzę\n");
    host.set_file("Ludzie/Jan Kowalski.md", "- tel.\n");
    host.set_file("C++.md", "- język\n");
    host.set_file("Notatki.md", "- #żółw i #praca\n");
    let mut m = model(&host);
    m.set_mode("tags");
    m.set_filter("zolw");
    assert_eq!(titles(&m), ["#żółw"]);
    assert_eq!(m.get(0).unwrap().path, "Żółw.md");
    assert_eq!(m.get(0).unwrap().icon, "hash");
    assert_eq!(m.get(0).unwrap().subtitle, "1 block(s)");
    m.set_filter("jan");
    assert_eq!(titles(&m), ["#Jan Kowalski"]);
    assert_eq!(m.get(0).unwrap().icon, "file-text");
    assert_eq!(m.get(0).unwrap().subtitle, "Page in Ludzie");
    assert_eq!(m.get(0).unwrap().insert_text, "Jan Kowalski");
    assert_eq!(m.get(0).unwrap().path, "Ludzie/Jan Kowalski.md");
    m.set_filter("c+");
    assert_eq!(titles(&m), ["#C++"]);
    assert_eq!(m.get(0).unwrap().subtitle, "Page");
    m.set_filter("praca"); // typed out: nothing to complete
    assert!(titles(&m).is_empty());
    m.set_filter(""); // tags first, then pages
    assert_eq!(titles(&m)[..2], ["#praca", "#żółw"]);
    assert!(titles(&m).contains(&"#Notatki".to_owned()));
}

#[test]
fn slash_views_in_each_language() {
    // An extension's view offered in the slash menu: named in the UI language, every view listed
    // for that language's word ("/ansicht").
    for (locale, word, title) in [
        ("pl", "widok", "Widok: Nawyki dnia"),
        ("en", "view", "View: Nawyki dnia"),
        ("de", "ansicht", "Ansicht: Nawyki dnia"),
    ] {
        let host = Rc::new(FakeEditorHost::new());
        host.set_embeddable_views(vec![EmbeddableView {
            source: "nawyki/dzien".into(),
            title: "Nawyki dnia".into(),
            icon: "flame".into(),
        }]);
        let mut m = model(&host);
        m.set_locale(locale);
        m.set_trigger("slash", word, "/");
        let all = titles(&m);
        assert!(
            all.contains(&title.to_owned()),
            "{locale}: {}",
            all.join(", ")
        );
        let view = m.items().iter().find(|i| i.title == title).unwrap();
        assert_eq!(view.command, "view:nawyki/dzien");
        assert_eq!(view.subtitle, "```view nawyki/dzien");
        assert_eq!(view.icon, "flame");
        // By its title, and not for another word.
        m.set_filter("nawyk");
        assert!(titles(&m).contains(&title.to_owned()));
        m.set_filter("zażółć");
        assert!(!titles(&m).contains(&title.to_owned()));
    }
}

#[test]
fn slash() {
    let mut m = SuggestionModel::new();
    m.set_trigger("slash", "przyp", "/");
    let first = m.get(0).unwrap();
    assert_eq!(first.command, "reminder");
    assert_eq!(first.title, "Przypomnienie…");
    // The subtitle shows what the command writes, not its name in the other language.
    assert_eq!(first.subtitle, "⏰ data godzina");
    assert_eq!(first.hint, "⏰");
    assert_eq!(first.icon, "bell");
    m.set_locale("en");
    assert_eq!(m.get(0).unwrap().title, "Reminder…");
    assert_eq!(m.get(0).unwrap().subtitle, "⏰ date time");
    m.set_locale("de");
    assert_eq!(m.get(0).unwrap().title, "Erinnerung…");
    assert_eq!(m.get(0).unwrap().subtitle, "⏰ Datum Uhrzeit");
    m.set_locale("pl");
    m.set_filter("zadanie");
    assert_eq!(m.get(0).unwrap().command, "task");
    assert_eq!(m.get(0).unwrap().subtitle, "- [ ] zadanie");
    m.set_filter("obliczenia");
    assert_eq!(m.get(0).unwrap().subtitle, "blok ```calc");
    // Every command has a syntax line in every language, never the other language's name.
    for c in slash_commands() {
        assert!(
            !c.syntax_pl.is_empty() && !c.syntax_en.is_empty() && !c.syntax_de.is_empty(),
            "{}",
            c.id
        );
        assert!(!c.name_de.is_empty(), "{}", c.id);
        assert!(
            c.syntax_pl != c.name_en && c.syntax_en != c.name_pl,
            "{}",
            c.id
        );
        assert!(
            c.syntax_de != c.name_en && c.syntax_de != c.name_pl,
            "{}",
            c.id
        );
    }
    m.set_filter("naglowek");
    assert_eq!(commands(&m)[..3], ["h1", "h2", "h3"]);
    m.set_filter("zażółć");
    assert_eq!(m.count(), 0);
    // A bare "/" lists every command, past `limit`: its first screen mixes the kinds used most,
    // the other task statuses come last in their own order.
    m.set_filter("");
    assert!(slash_commands().len() > m.limit());
    assert_eq!(m.count(), slash_commands().len());
    let all = commands(&m);
    assert_eq!(
        all[..8],
        [
            "task", "h1", "h2", "table", "reminder", "due", "fileLink", "image"
        ]
    );
    assert_eq!(
        all[all.len() - 5..],
        [
            "taskDoing",
            "taskDone",
            "taskWaiting",
            "taskCancelled",
            "taskNone"
        ]
    );
    // A filter matching more than `limit` commands lists them all too.
    m.set_filter("a");
    assert!(m.count() > m.limit());
    assert!(count_of(&m.take_events(), SuggestionEvent::CountChanged) >= 2);
    // The commands this build cannot run are left out.
    m.set_unavailable_slash_commands(vec!["reminder".into()]);
    m.set_filter("przyp");
    assert!(!commands(&m).contains(&"reminder".to_owned()));
}

fn contribution(
    extension: &str,
    title: &str,
    id: &str,
    label: &str,
    icon: &str,
    insert: &str,
) -> SlashContribution {
    SlashContribution {
        extension: extension.into(),
        title: title.into(),
        id: id.into(),
        label: label.into(),
        icon: icon.into(),
        insert: insert.into(),
    }
}

#[test]
fn slash_extension_items() {
    // The extensions' items of the `/` menu: after the commands and views, by their labels
    // (diacritics folded) or the extension's title, the title as the subtitle; a command
    // "ext:<extension>/<id>", the Markdown as insertText.
    let mut m = SuggestionModel::new();
    m.set_extension_items(vec![
        contribution(
            "silownia",
            "Siłownia",
            "seria",
            "Dodaj serię",
            "dumbbell",
            "",
        ),
        contribution(
            "notatki",
            "Notatki",
            "podpis",
            "Podpis z datą",
            "",
            "— Zażółć, 2026",
        ),
        contribution(
            "notatki",
            "Notatki",
            "plan",
            "Plan dnia",
            "list",
            "- Rano\n- Wieczór",
        ),
    ]);
    m.take_events();
    m.set_trigger("slash", "serie", "/");
    // "serię" folds to "serie": the item, the extension's title under it, its icon.
    assert_eq!(titles(&m), ["Dodaj serię"]);
    let it = m.get(0).unwrap();
    assert_eq!(it.subtitle, "Siłownia");
    assert_eq!(it.icon, "dumbbell");
    assert_eq!(it.kind, "command");
    assert_eq!(it.command, "ext:silownia/seria");
    assert_eq!(it.extension, "silownia");
    assert_eq!(it.item_id, "seria");
    assert_eq!(it.insert_text, "");
    // By the extension's title too, after the labels; no icon: the puzzle.
    m.set_filter("notat");
    let podpis = index_of(&titles(&m), "Podpis z datą").unwrap();
    assert_eq!(m.get(podpis as isize + 1).unwrap().title, "Plan dnia");
    assert_eq!(m.get(podpis as isize).unwrap().icon, "puzzle");
    assert_eq!(
        m.get(podpis as isize).unwrap().insert_text,
        "— Zażółć, 2026"
    );
    // Ranked among the app's commands: a label that starts with what was typed comes before every
    // command that matches less well, after the commands that match as well.
    m.set_filter("dod");
    let dodaj = index_of(&titles(&m), "Dodaj serię").unwrap();
    for (i, item) in m.items().iter().enumerate() {
        let Some(c) = slash_command(&item.command) else {
            continue;
        };
        let rank = slash_command_rank(c, "dod");
        if rank == Some(0) {
            assert!(i < dodaj, "{}", c.id);
        } else {
            assert!(i > dodaj, "{}", c.id);
        }
    }
    // A label's start before a word's start before anywhere: "da" starts the word "datą" of the
    // second item, and is only inside "Dodaj" of the first.
    m.set_filter("da");
    let all = titles(&m);
    let podpis = index_of(&all, "Podpis z datą").unwrap();
    assert!(podpis < index_of(&all, "Dodaj serię").unwrap());
    assert!(!all.contains(&"Plan dnia".to_owned()));
    m.set_filter("plan"); // "Plan dnia" at its start, "Zaplanuj…" inside a word
    let all = titles(&m);
    assert!(index_of(&all, "Plan dnia").unwrap() < index_of(&all, "Zaplanuj…").unwrap());
    // A bare "/" lists them after every command.
    m.set_filter("");
    assert_eq!(m.count(), slash_commands().len() + 3);
    assert_eq!(
        commands(&m)[m.count() - 3..],
        [
            "ext:silownia/seria",
            "ext:notatki/podpis",
            "ext:notatki/plan"
        ]
    );
    // They follow the extensions live (an item removed), and only the slash list shows them.
    m.set_extension_items(vec![contribution(
        "silownia",
        "Siłownia",
        "seria",
        "Dodaj serię",
        "",
        "",
    )]);
    assert_eq!(m.count(), slash_commands().len() + 1);
    m.set_filter("zażółć");
    assert_eq!(m.count(), 0);
    assert!(count_of(&m.take_events(), SuggestionEvent::CountChanged) >= 3);
    let host = sample();
    let mut pages = model(&host);
    pages.set_extension_items(vec![contribution(
        "silownia",
        "Siłownia",
        "seria",
        "Dodaj serię",
        "",
        "",
    )]);
    pages.set_trigger("pages", "Dodaj", "");
    assert!(!commands(&pages).contains(&"ext:silownia/seria".to_owned()));
}

#[test]
fn dates() {
    let host = sample();
    let mut m = model(&host);
    m.set_now("2026-10-15 10:00"); // Thursday
    m.set_trigger("date", "jutro o 9", "⏰");
    assert_eq!(m.count(), 1);
    assert_eq!(m.get(0).unwrap().insert_text, "2026-10-16 09:00");
    assert!(m.get(0).unwrap().subtitle.contains("jutro"));
    assert_eq!(m.get(0).unwrap().icon, "bell");
    // Polish without diacritics, weekdays, English phrases.
    m.set_filter("w srode 18:30");
    assert_eq!(m.get(0).unwrap().insert_text, "2026-10-21 18:30");
    m.set_filter("next friday 6pm");
    assert_eq!(m.get(0).unwrap().insert_text, "2026-10-23 18:00");
    // Reminders get the default time when the phrase has none.
    m.set_filter("pojutrze");
    assert_eq!(m.get(0).unwrap().insert_text, "2026-10-17 09:00");
    // Due dates stay dates.
    m.set_token("📅");
    assert_eq!(m.get(0).unwrap().insert_text, "2026-10-17");
    assert_eq!(m.get(0).unwrap().icon, "calendar");
    // Unfinished phrases: matching suggestions.
    m.set_filter("ju");
    assert_eq!(m.get(0).unwrap().hint, "jutro");
    m.set_filter("");
    assert!(m.count() >= 4);
    assert_eq!(m.get(0).unwrap().insert_text, "2026-10-15");
    m.set_filter("bez sensu");
    assert_eq!(m.count(), 0);
    // "@" offers the journal link, the date and a reminder.
    m.set_trigger("date", "jutro o 9", "@");
    assert_eq!(kinds(&m), ["journal", "date", "reminder"]);
    assert_eq!(m.get(0).unwrap().insert_text, "[[2026-10-16]]");
    assert_eq!(m.get(1).unwrap().insert_text, "📅 2026-10-16 09:00");
    assert_eq!(m.get(2).unwrap().insert_text, "⏰ 2026-10-16 09:00");
    m.set_filter("");
    assert_eq!(m.count(), 0);
}

#[test]
fn templates() {
    let host = sample();
    let mut m = model(&host);
    m.set_mode("templates");
    assert_eq!(titles(&m), ["Spotkanie", "Zakupy tygodniowe"]);
    m.set_filter("tygod");
    assert_eq!(titles(&m), ["Zakupy tygodniowe"]);
    assert_eq!(m.get(0).unwrap().path, "templates/Zakupy tygodniowe.md");
}

#[test]
fn detect_and_invalid() {
    let mut m = SuggestionModel::new();
    assert_eq!(m.detect("tekst [[Rem", 11).unwrap().mode, "pages");
    assert!(m.detect("tekst", 5).is_none());
    assert!(m.get(-1).is_none());
    assert!(m.get(99).is_none());
    m.set_mode("pages"); // no host
    assert_eq!(m.count(), 0);
    m.set_mode("nonsense");
    assert_eq!(m.count(), 0);
    // A trigger detected, then set in one go.
    let trigger = m.detect("Zażółć [[Remont ł", "Zażółć [[Remont ł".len());
    m.set_trigger_from(trigger.as_ref());
    assert_eq!(
        (m.mode(), m.filter(), m.token()),
        ("pages", "Remont ł", "[[")
    );
    m.set_trigger_from(None);
    assert_eq!(m.mode(), "");
}

#[test]
fn list_view_while_typing_rows() {
    // (The rows of listViewWhileTyping: its ListView and incubation are Qt Quick's.)
    let mut m = SuggestionModel::new();
    m.set_trigger("slash", "", "/");
    for filter in ["p", "pr", "prz", "przy", "przyp", "przypom", "", "zad"] {
        m.set_filter(filter);
        assert!(m.count() > 0, "{filter}");
    }
    assert_eq!(titles(&m)[0], "Zadanie: do zrobienia");
    m.set_filter("");
    assert_eq!(m.count(), slash_commands().len());
}

#[test]
fn refreshes_on_index_change() {
    let host = Rc::new(FakeEditorHost::new());
    host.set_file("A.md", "- x #alfa\n");
    let mut m = model(&host);
    m.set_mode("tags");
    assert_eq!(titles(&m), ["#alfa", "#A"]); // tags, then pages
    host.set_file("B.md", "- y #beta\n");
    m.handle_host_event(&HostEvent::IndexChanged);
    assert_eq!(titles(&m).len(), 4);
}

// The popup closed (clear()): no mode is left behind, so an index change — every save — ranks no
// page names and sorts no blocks.
#[test]
fn closed_popup_does_no_index_work() {
    let host = Rc::new(CountingHost {
        inner: FakeEditorHost::new(),
        page_asks: Cell::new(0),
        block_asks: Cell::new(0),
    });
    host.inner
        .set_file("Projekty.md", "- plan remontu ^plan1\n");
    host.inner
        .set_file("Zakupy.md", "- [ ] Mleko, jaja ^mleko\n");
    let mut m = SuggestionModel::new();
    m.set_host(Some(host.clone() as Rc<dyn EditorHost>));
    let asks = |h: &CountingHost| h.page_asks.get() + h.block_asks.get();
    for mode in ["pages", "blocks"] {
        m.set_trigger(mode, "pl", "");
        assert!(m.count() > 0, "{mode}");
        // Open: it follows the index.
        let before = asks(&host);
        m.handle_host_event(&HostEvent::IndexChanged);
        assert!(asks(&host) > before, "{mode}");
        m.take_events();
        m.clear();
        assert_eq!(count_of(&m.take_events(), SuggestionEvent::ModeChanged), 1);
        assert_eq!(m.mode(), "");
        assert_eq!(m.filter(), "");
        assert_eq!(m.count(), 0);
        let before = asks(&host);
        host.inner.set_file("Łódź.md", "- Piotrkowska\n");
        m.handle_host_event(&HostEvent::IndexChanged);
        m.handle_host_event(&HostEvent::IndexChanged);
        assert_eq!(asks(&host), before);
        assert_eq!(m.count(), 0);
        // Cleared again: nothing changes, nothing is told.
        m.clear();
        assert!(m.take_events().is_empty());
    }
}

#[test]
fn macros_and_long_blocks() {
    // (Not a C++ test function: `{{` lists the extensions' macros; a long block is cut at 90
    // UTF-16 units.)
    let host = Rc::new(FakeEditorHost::new());
    host.set_macro_view("silownia/rekord", Default::default());
    host.set_macro_view("notatki/data", Default::default());
    let long = "ż".repeat(60) + &"😀".repeat(20);
    host.set_file("Długi.md", &format!("- {long}\n"));
    let mut m = model(&host);
    m.set_trigger("macros", "ext:SIL", "{{");
    assert_eq!(titles(&m), ["silownia/rekord"]);
    assert_eq!(m.get(0).unwrap().insert_text, "ext:silownia/rekord");
    assert_eq!(m.get(0).unwrap().icon, "puzzle");
    assert_eq!(m.get(0).unwrap().kind, "macro");
    m.set_trigger("blocks", "żż", "((");
    let title = &m.get(0).unwrap().title;
    // 60 + 14 pairs (28 units) = 88 units, then the 89th would split a pair: it stays out.
    assert_eq!(*title, "ż".repeat(60) + &"😀".repeat(14) + "…");
}
