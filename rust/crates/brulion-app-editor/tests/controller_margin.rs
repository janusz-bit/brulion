//! `tst_editor_margin.cpp` over a `PageController`: the model's `marginTicks` role — which block
//! states give a tick, their labels and descriptions in the page's language, the links a click on
//! them opens (the same as their chips'), and the role told when the text or the day changes.

use std::rc::Rc;

use brulion_app_editor::blockmargin::{MarginTickKind, margin_tick_kind_name};
use brulion_app_editor::controller::PageController;
use brulion_app_editor::controller::links::LinkAction;
use brulion_app_editor::fake_host::FakeEditorHost;
use brulion_app_editor::host::EditorHost;
use brulion_app_editor::model::{ModelEvent, Role};

const PAGE: &str = "Projekty/Remont mieszkania.md";
/// Wednesday, 14 October 2026 (the sample notebook's day).
const NOW: &str = "2026-10-14 10:00";

struct Fixture {
    _host: Rc<FakeEditorHost>,
    page: PageController,
}

impl Fixture {
    fn new(content: &str, locale: &str) -> Self {
        let host = Rc::new(FakeEditorHost::new());
        host.set_file(PAGE, content);
        let mut page = PageController::new();
        page.set_save_delay(0);
        page.set_now(NOW);
        page.set_locale(locale);
        page.set_host(Some(host.clone() as Rc<dyn EditorHost>));
        page.set_path(PAGE);
        Fixture { _host: host, page }
    }

    fn field(&self, row: usize, key: &str) -> Vec<String> {
        let ticks = self.page.blocks().row(row).unwrap().margin_ticks;
        ticks
            .iter()
            .map(|t| match key {
                "kind" => margin_tick_kind_name(t.kind).to_owned(),
                "label" => t.label.clone(),
                "description" => t.description.clone(),
                "link" => t.link.clone(),
                _ => unreachable!(),
            })
            .collect()
    }

    /// Whether a `Changed` since the last call told `role` for `row`.
    fn told(&mut self, row: usize, role: Role) -> bool {
        self.page.take_model_events().iter().any(|e| match e {
            ModelEvent::Changed { first, last, roles } => {
                *first <= row && row <= *last && roles.contains(role)
            }
            _ => false,
        })
    }
}

#[test]
fn ticks() {
    let none: &[&str] = &[];
    let rows: &[(&str, &str, &[&str], &[&str])] = &[
        // Overdue: an open task whose due date is before today.
        (
            "overdue by a day",
            "- [ ] Zamówić płytki do łazienki 📅 2026-10-13\n",
            &["overdue"],
            &["−1 d"],
        ),
        (
            "overdue by two weeks",
            "- [ ] Zapłacić ratę za robociznę 📅 2026-09-30\n",
            &["overdue"],
            &["−14 d"],
        ),
        (
            "doing is open",
            "- [/] Malować przedpokój 📅 2026-10-12\n",
            &["overdue"],
            &["−2 d"],
        ),
        (
            "Logseq TODO with a DEADLINE",
            "- TODO Oddać raport\n  DEADLINE: <2026-10-12 Mon>\n",
            &["overdue"],
            &["−2 d"],
        ),
        (
            "due today is not overdue",
            "- [ ] Kupić klej do płytek 📅 2026-10-14\n",
            none,
            none,
        ),
        (
            "due later",
            "- [ ] Zerwać stare panele 📅 2026-10-17\n",
            none,
            none,
        ),
        (
            "done task",
            "- [x] Wybrać kolor ścian 📅 2026-10-07 ✅ 2026-10-07\n",
            none,
            none,
        ),
        (
            "cancelled task",
            "- [-] Kupić żyrandol 📅 2026-10-01\n",
            none,
            none,
        ),
        (
            "deferred task",
            "- [>] Zadzwonić do sąsiada 📅 2026-10-10\n",
            none,
            none,
        ),
        (
            "a due date without a task",
            "- Termin minął 📅 2026-10-10\n",
            none,
            none,
        ),
        (
            "scheduled in the past",
            "- [ ] Zacząć malowanie ⏳ 2026-10-10\n",
            none,
            none,
        ),
        // Reminders and alarms that are not done.
        (
            "reminder today",
            "- Spotkanie z ekipą remontową ⏰ 2026-10-14 17:30\n",
            &["reminder"],
            &["17:30"],
        ),
        (
            "reminder tomorrow",
            "- Zadzwonić do mamy ⏰ 2026-10-15 17:30\n",
            &["reminder"],
            &["jutro 17:30"],
        ),
        (
            "alarm within the week",
            "- [ ] Odebrać listwy z marketu ⏰! 2026-10-19 16:00\n",
            &["reminder"],
            &["pn 16:00"],
        ),
        (
            "reminder in three weeks",
            "- Przegląd auta ⏰ 2026-11-03 09:00\n",
            &["reminder"],
            &["wt 3 lis 09:00"],
        ),
        (
            "reminder next year",
            "- Ubezpieczenie ⏰ 2027-01-05 09:00\n",
            &["reminder"],
            &["5 sty 2027 09:00"],
        ),
        (
            "reminder in the past",
            "- Odebrać paczkę ⏰ 2026-10-13 09:00\n",
            &["reminder"],
            &["wczoraj 09:00"],
        ),
        (
            "reminder without a time",
            "- Śmieci ⏰ 2026-10-16\n",
            &["reminder"],
            &["pt"],
        ),
        (
            "obsidian-reminder",
            "- Wymiana opon (@2026-10-15 08:00)\n",
            &["reminder"],
            &["jutro 08:00"],
        ),
        (
            "recurring: its next time",
            "- Podlać kwiaty ⏰ 2026-10-01 18:00 🔁 every week\n",
            &["reminder"],
            &["jutro 18:00"],
        ),
        (
            "recurring in Polish",
            "- Podlać kwiaty ⏰ 2026-10-07 08:00 🔁 co tydzień\n",
            &["reminder"],
            &["08:00"],
        ),
        (
            "two reminders: the next one",
            "- Dwa razy ⏰ 2026-10-13 09:00 ⏰ 2026-10-16 09:00\n",
            &["reminder"],
            &["pt 09:00"],
        ),
        (
            "reminder of an open task",
            "- [ ] Kupić klej do płytek ⏰ 2026-10-15 09:00\n",
            &["reminder"],
            &["jutro 09:00"],
        ),
        (
            "reminder of a done task",
            "- [x] Kupić taśmę malarską ⏰ 2026-10-15 09:00\n",
            none,
            none,
        ),
        (
            "alarm of a cancelled task",
            "- [-] Odwołane ⏰! 2026-10-15 09:00\n",
            none,
            none,
        ),
        // Both: the most urgent first.
        (
            "overdue with a reminder",
            "- [ ] Zamówić płytki do łazienki 📅 2026-10-13 ⏰ 2026-10-16 09:00\n",
            &["overdue", "reminder"],
            &["−1 d", "pt 09:00"],
        ),
        // Where no tick is.
        (
            "in inline code",
            "- `⏰ 2026-10-15 09:00` w kodzie\n",
            none,
            none,
        ),
        (
            "in a code block",
            "```\n- [ ] x 📅 2026-10-01 ⏰ 2026-10-15 09:00\n```\n",
            none,
            none,
        ),
        (
            "a malformed date",
            "- Zły dzień ⏰ 2026-13-45 09:00\n",
            none,
            none,
        ),
        ("an empty item", "- \n", none, none),
        // Other blocks rendered as text.
        (
            "a paragraph",
            "Spotkanie ⏰ 2026-10-15 17:30\n",
            &["reminder"],
            &["jutro 17:30"],
        ),
        (
            "a heading",
            "## Odbiór mieszkania ⏰ 2026-10-15 12:00\n",
            &["reminder"],
            &["jutro 12:00"],
        ),
        (
            "a heading in a list item",
            "- ## Odbiór ⏰ 2026-10-15 12:00\n",
            &["reminder"],
            &["jutro 12:00"],
        ),
        (
            "a quote",
            "> Pamiętaj ⏰ 2026-10-15 07:00\n",
            &["reminder"],
            &["jutro 07:00"],
        ),
    ];
    for (name, content, kinds, labels) in rows {
        let f = Fixture::new(content, "pl");
        assert!(f.page.blocks().count() >= 1, "{name}");
        assert_eq!(f.field(0, "kind"), *kinds, "{name}");
        assert_eq!(f.field(0, "label"), *labels, "{name}");
        // Every tick says what it is.
        for d in f.field(0, "description") {
            assert!(!d.is_empty(), "{name}");
        }
    }
}

#[test]
fn descriptions() {
    let f = Fixture::new(
        "- [ ] Zamówić płytki 📅 2026-10-11 ⏰! 2026-10-15 07:30\n",
        "pl",
    );
    // (No translator here: the English source with the dates in the page's language.)
    assert_eq!(
        f.field(0, "description"),
        ["Overdue by 3 day(s), due nd 11 paź", "Alarm jutro 07:30"]
    );
    let ticks = f.page.blocks().row(0).unwrap().margin_ticks;
    assert!(!ticks[0].alarm);
    assert!(ticks[1].alarm);
}

#[test]
fn languages() {
    for (locale, labels) in [
        ("en", ["−1 d", "tomorrow 17:30", "Mon 16:00"]),
        ("de", ["−1 d", "morgen 17:30", "Mo. 16:00"]),
    ] {
        let f = Fixture::new(
            "- [ ] Płytki 📅 2026-10-13\n- Mama ⏰ 2026-10-15 17:30\n- Listwy ⏰ 2026-10-19 16:00\n",
            locale,
        );
        let got: Vec<String> = (0..3).map(|r| f.field(r, "label")[0].clone()).collect();
        assert_eq!(got, labels, "{locale}");
    }
}

#[test]
fn links_open_the_chips() {
    // A tick's link is its chip's: the reminder's dialog, the due date's menu.
    let mut f = Fixture::new(
        "- [ ] Zamówić płytki do łazienki 📅 2026-10-13 ⏰ 2026-10-16 09:00\n- ## Odbiór ⏰ 2026-10-15 12:00\n",
        "pl",
    );
    let links = f.field(0, "link");
    assert_eq!(links.len(), 2);
    assert!(links[0].starts_with("date:"), "{}", links[0]);
    assert!(links[1].starts_with("reminder:"), "{}", links[1]);
    let html = f.page.blocks().html_at(0);
    assert!(html.contains(&format!("\"{}\"", links[1])), "{html}");
    assert_eq!(f.page.date_chip(0, &links[0]).unwrap().chip.kind, "due");
    // (The range the dialog edits: the ⏰ token in the body.)
    let body = f.page.blocks().document().at(0).body.clone();
    match f.page.activate_link(0, &links[1], false) {
        LinkAction::Reminder { from, to } => assert_eq!(&body[from..to], "⏰ 2026-10-16 09:00"),
        other => panic!("{other:?}"),
    }
    // A heading inside a list item: its link names its own text, as its chip's.
    let heading = f.field(1, "link")[0].clone();
    let heading_html = f.page.blocks().html_at(1);
    assert!(
        heading_html.contains(&format!("\"{heading}\"")),
        "{heading} in {heading_html}"
    );
    let heading_body = f.page.blocks().document().at(1).body.clone();
    match f.page.activate_link(1, &heading, false) {
        LinkAction::Reminder { from, to } => {
            assert_eq!(&heading_body[from..to], "⏰ 2026-10-15 12:00")
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn follows_the_text_and_the_day() {
    let mut f = Fixture::new(
        "- [ ] Zamówić płytki 📅 2026-10-14\n- Spotkanie ⏰ 2026-10-14 17:30\n",
        "pl",
    );
    assert!(f.field(0, "kind").is_empty());
    assert_eq!(f.field(1, "label"), ["17:30"]);
    // The next day: the task is overdue, the reminder was yesterday.
    f.page.take_model_events();
    f.page.set_now("2026-10-15 08:00");
    assert_eq!(f.field(0, "label"), ["−1 d"]);
    assert_eq!(f.field(1, "label"), ["wczoraj 17:30"]);
    let events = f.page.take_model_events();
    for row in [0, 1] {
        assert!(
            events
                .iter()
                .any(|e| matches!(e, ModelEvent::Changed { first, last, roles }
                if *first <= row && row <= *last && roles.contains(Role::MarginTicks))),
            "{row}"
        );
    }
    // The task done (its text typed): no tick, and the row tells it.
    f.page.toggle_task(0);
    assert!(f.page.blocks().document().at(0).body.starts_with("[x]"));
    assert!(f.field(0, "kind").is_empty());
    assert!(f.told(0, Role::MarginTicks));
    // A reminder typed into a block.
    f.page.start_editing(1, 0);
    f.page.set_edit_text(1, "Spotkanie ⏰ 2026-10-16 09:00", 9);
    assert_eq!(f.field(1, "label"), ["jutro 09:00"]);
    assert!(f.told(1, Role::MarginTicks));
}

#[test]
fn kind_names() {
    assert_eq!(margin_tick_kind_name(MarginTickKind::Overdue), "overdue");
    assert_eq!(margin_tick_kind_name(MarginTickKind::Reminder), "reminder");
    // Kinds the views draw that nothing gives yet.
    assert_eq!(margin_tick_kind_name(MarginTickKind::Agent), "agent");
    assert_eq!(margin_tick_kind_name(MarginTickKind::Conflict), "conflict");
}
