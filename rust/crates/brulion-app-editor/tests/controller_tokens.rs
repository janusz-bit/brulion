//! `tst_editor_controller.cpp`'s token, completion, slash command and task tests over the fake
//! host. Positions the C++ rows give in UTF-16 units are converted to bytes ([`common::u8at`]);
//! the links of the rendered text keep their UTF-16 ranges.

mod common;

use brulion_app_editor::blocktext::{self, completion_trigger_at};
use brulion_app_editor::controller::PageController;
use brulion_app_editor::controller::completion::CompletionItem;
use brulion_app_editor::controller::links::LinkAction;
use brulion_app_editor::host::{EmbeddableView, map_str};
use brulion_markdown::{
    InlineRenderer, MacroPiece, MacroPieceKind, MacroView, MacroViewState, Value,
};
use common::{Fixture, NOW, PAGE, u8at};
use regex::Regex;

fn s(text: &str) -> Value {
    Value::String(text.to_owned())
}

fn n(v: i64) -> Value {
    Value::Int(v)
}

const NONE: Value = Value::Null;

/// The links of a scheme in row `row`'s rendered text, in order (`linksOf`).
fn links_of(f: &Fixture, row: usize, scheme: &str) -> Vec<String> {
    let re = Regex::new(&format!("href=\"({scheme}:[^\"]*)\"")).unwrap();
    re.captures_iter(&f.html(row))
        .map(|c| c[1].to_owned())
        .collect()
}

fn links_matching(f: &Fixture, row: usize, pattern: &str) -> Vec<String> {
    let re = Regex::new(pattern).unwrap();
    re.captures_iter(&f.html(row))
        .map(|c| c[1].to_owned())
        .collect()
}

#[test]
fn token_commands() {
    let mut f = Fixture::new("- [ ] Zadzwonić do mamy ^m1\n");
    f.page.start_editing(0, 4);
    f.page
        .set_reminder(0, "2026-10-16 18:00", false, "", -1, -1);
    assert_eq!(
        f.text(),
        "- [ ] Zadzwonić do mamy ⏰ 2026-10-16 18:00 ^m1\n"
    );
    assert_eq!(f.page.cursor_position(), 4);
    // Edit the reminder through its chip range (body coordinates).
    let body = f.body(0);
    let from = body.find('⏰').unwrap() as isize;
    let to = from + "⏰ 2026-10-16 18:00".len() as isize;
    let reminder = f.page.reminder_at(0, from, to).unwrap();
    assert_eq!(reminder.at, "2026-10-16 18:00");
    assert!(!reminder.alarm);
    assert_eq!(reminder.context, "Zadzwonić do mamy");
    f.page
        .set_reminder(0, "2026-10-17 07:30", true, "co tydzień w sobotę", from, to);
    assert_eq!(
        f.text(),
        "- [ ] Zadzwonić do mamy ⏰! 2026-10-17 07:30 🔁 every week on Saturday ^m1\n"
    );
    assert_eq!(f.page.block_dates(0).recurrence, "every week on Saturday");
    // Removing the recurrence while editing the reminder.
    let body2 = f.body(0);
    let from2 = body2.find('⏰').unwrap() as isize;
    f.page.set_reminder(
        0,
        "2026-10-17 07:30",
        true,
        "",
        from2,
        from2 + "⏰! 2026-10-17 07:30".len() as isize,
    );
    assert_eq!(
        f.text(),
        "- [ ] Zadzwonić do mamy ⏰! 2026-10-17 07:30 ^m1\n"
    );
    f.page.set_date_token(0, "due", "2026-10-20");
    f.page.set_date_token(0, "scheduled", "2026-10-18 09:00");
    assert_eq!(
        f.text(),
        "- [ ] Zadzwonić do mamy ⏰! 2026-10-17 07:30 📅 2026-10-20 ⏳ 2026-10-18 09:00 ^m1\n"
    );
    assert_eq!(f.page.block_dates(0).due, "2026-10-20");
    f.page.set_date_token(0, "due", "");
    f.page.set_recurrence(0, "codziennie");
    assert_eq!(
        f.text(),
        "- [ ] Zadzwonić do mamy ⏰! 2026-10-17 07:30 ⏳ 2026-10-18 09:00 🔁 every day ^m1\n"
    );
    f.page.set_date_token(0, "nonsense", "2026-10-20");
    f.page.set_date_token(0, "due", "jutro"); // not a canonical spec: ignored
    f.page.set_reminder(0, "zła data", false, "", -1, -1);
    assert_eq!(
        f.text(),
        "- [ ] Zadzwonić do mamy ⏰! 2026-10-17 07:30 ⏳ 2026-10-18 09:00 🔁 every day ^m1\n"
    );
    let body3 = f.body(0);
    let from3 = body3.find('⏳').unwrap() as isize;
    f.page
        .remove_token(0, from3, from3 + "⏳ 2026-10-18 09:00".len() as isize);
    assert_eq!(
        f.text(),
        "- [ ] Zadzwonić do mamy ⏰! 2026-10-17 07:30 🔁 every day ^m1\n"
    );
    // The date dialog switched to "Reminder" / "Alarm": the due date becomes the reminder (the
    // rule stays), one undo step; without a date the reminder is added next to the one there.
    let mut d = Fixture::new("- [ ] Zapłacić czynsz 📅 2026-10-20 🔁 co miesiąc ^cz1\n");
    d.page.set_reminder_for(0, "due", "2026-10-19 18:00", true);
    assert_eq!(
        d.text(),
        "- [ ] Zapłacić czynsz ⏰! 2026-10-19 18:00 🔁 co miesiąc ^cz1\n"
    );
    d.page.undo();
    assert_eq!(
        d.text(),
        "- [ ] Zapłacić czynsz 📅 2026-10-20 🔁 co miesiąc ^cz1\n"
    );
    d.page
        .set_reminder_for(0, "scheduled", "2026-10-19 18:00", false);
    assert_eq!(
        d.text(),
        "- [ ] Zapłacić czynsz 📅 2026-10-20 🔁 co miesiąc ⏰ 2026-10-19 18:00 ^cz1\n"
    );
    d.page.undo();
    d.page.set_reminder_for(0, "due", "zła data", false);
    d.page
        .set_reminder_for(0, "reminder", "2026-10-19 18:00", false);
    assert_eq!(
        d.text(),
        "- [ ] Zapłacić czynsz 📅 2026-10-20 🔁 co miesiąc ^cz1\n"
    );
    // insertToken / replaceRange in edit-text coordinates (the C++'s 5 and 8 are UTF-16 units).
    let mut g = Fixture::new("- [ ] Kupić\n");
    let at = u8at(&g.edit(0), 5) as isize;
    let after = g.page.insert_token(0, at, "⏫");
    assert_eq!(after as usize, u8at(&g.edit(0), 8));
    assert_eq!(g.text(), "- [ ] Kupić ⏫ \n");
    let to = u8at(&g.edit(0), 5) as isize;
    let after = g.page.replace_range(0, 0, to, "Sprzedać");
    assert_eq!(after as usize, u8at(&g.edit(0), 8));
    assert_eq!(g.text(), "- [ ] Sprzedać ⏫ \n");
}

#[test]
fn date_chip_menu() {
    let mut f = Fixture::new(
        "- [ ] Zapłacić za prąd 📅 2026-10-20 ⏰ 2026-10-16 18:00 ✅ 2026-10-14 ^p1\n",
    );
    let urls = links_matching(&f, 0, r#"href="((?:date|reminder):\d+-\d+)""#);
    assert_eq!(urls.len(), 3);
    let chip = |f: &Fixture, i: usize| f.page.date_chip(0, &urls[i]).unwrap().chip;
    assert_eq!(chip(&f, 0).kind, "due");
    assert_eq!(chip(&f, 0).at.as_deref(), Some("2026-10-20"));
    assert_eq!(chip(&f, 0).time.as_deref(), Some(""));
    assert_eq!(chip(&f, 1).kind, "reminder");
    assert_eq!(chip(&f, 1).time.as_deref(), Some("18:00"));
    assert!(!chip(&f, 1).alarm);
    assert_eq!(chip(&f, 2).kind, "done");
    assert!(f.page.date_chip(0, "page:x").is_none());
    assert!(f.page.date_chip(0, "date:0-3").is_none()); // no date token there
    assert!(f.page.date_chip(5, &urls[0]).is_none());

    // A click on a date: link does nothing (the text is edited instead).
    assert_eq!(f.page.activate_link(0, &urls[0], false), LinkAction::None);

    let range = |f: &Fixture, i: usize| {
        let c = chip(f, i);
        (c.from as isize, c.to as isize)
    };
    let (from, to) = range(&f, 0);
    f.page.set_date_token_at(0, from, to, "2026-10-27");
    assert_eq!(
        f.text(),
        "- [ ] Zapłacić za prąd 📅 2026-10-27 ⏰ 2026-10-16 18:00 ✅ 2026-10-14 ^p1\n"
    );
    f.page.set_date_token_at(0, from, to, "pojutrze"); // not a canonical spec: ignored
    f.page.set_date_token_at(0, 0, 3, "2026-10-28"); // no token there: ignored
    assert_eq!(
        f.text(),
        "- [ ] Zapłacić za prąd 📅 2026-10-27 ⏰ 2026-10-16 18:00 ✅ 2026-10-14 ^p1\n"
    );
    f.page.shift_date_token_at(0, from, to, 7, 0);
    assert_eq!(
        f.text(),
        "- [ ] Zapłacić za prąd 📅 2026-11-03 ⏰ 2026-10-16 18:00 ✅ 2026-10-14 ^p1\n"
    );
    f.page.move_date_token_to(0, from, to, 1); // tomorrow (Now: 2026-10-15)
    assert_eq!(
        f.text(),
        "- [ ] Zapłacić za prąd 📅 2026-10-16 ⏰ 2026-10-16 18:00 ✅ 2026-10-14 ^p1\n"
    );
    f.page.undo();
    assert_eq!(
        f.text(),
        "- [ ] Zapłacić za prąd 📅 2026-11-03 ⏰ 2026-10-16 18:00 ✅ 2026-10-14 ^p1\n"
    );

    let (from, to) = range(&f, 1);
    f.page.shift_date_token_at(0, from, to, 0, 60);
    assert_eq!(
        f.text(),
        "- [ ] Zapłacić za prąd 📅 2026-11-03 ⏰ 2026-10-16 19:00 ✅ 2026-10-14 ^p1\n"
    );
    f.page.move_date_token_to(0, from, to, 1); // tomorrow at this time
    assert_eq!(
        f.text(),
        "- [ ] Zapłacić za prąd 📅 2026-11-03 ⏰ 2026-10-16 19:00 ✅ 2026-10-14 ^p1\n"
    );
    f.page.move_date_token_to(0, from, to, 0);
    assert_eq!(
        f.text(),
        "- [ ] Zapłacić za prąd 📅 2026-11-03 ⏰ 2026-10-15 19:00 ✅ 2026-10-14 ^p1\n"
    );
    f.page.set_reminder_alarm_at(0, from, to, true);
    assert_eq!(
        f.text(),
        "- [ ] Zapłacić za prąd 📅 2026-11-03 ⏰! 2026-10-15 19:00 ✅ 2026-10-14 ^p1\n"
    );
    assert!(chip(&f, 1).alarm);
    let (from, to) = range(&f, 1);
    f.page.set_reminder_alarm_at(0, from, to, false);
    assert_eq!(
        f.text(),
        "- [ ] Zapłacić za prąd 📅 2026-11-03 ⏰ 2026-10-15 19:00 ✅ 2026-10-14 ^p1\n"
    );

    let (from, to) = range(&f, 2);
    f.page.set_date_token_at(0, from, to, ""); // removed with its space
    assert_eq!(
        f.text(),
        "- [ ] Zapłacić za prąd 📅 2026-11-03 ⏰ 2026-10-15 19:00 ^p1\n"
    );
    f.page.undo();
    assert_eq!(
        f.text(),
        "- [ ] Zapłacić za prąd 📅 2026-11-03 ⏰ 2026-10-15 19:00 ✅ 2026-10-14 ^p1\n"
    );
}

#[test]
fn recurrence_chip_menu() {
    let mut f = Fixture::new(
        "- [ ] Podlać kwiaty 🔁 co tydzień w poniedziałek 📅 2026-10-19\r\n- inne\r\n",
    );
    let urls = links_of(&f, 0, "recur");
    assert_eq!(urls.len(), 1);
    let c = f.page.date_chip(0, &urls[0]).unwrap().chip;
    assert_eq!(c.kind, "recurrence");
    assert_eq!(c.rule, "every week on Monday");
    assert!(c.is_task);
    assert_eq!(f.page.activate_link(0, &urls[0], false), LinkAction::None); // a click edits the text
    assert!(f.page.apply_token_action(
        0,
        c.from as isize,
        c.to as isize,
        "recurrence",
        &s("co miesiąc"),
        &NONE
    ));
    assert_eq!(
        f.text(),
        "- [ ] Podlać kwiaty 🔁 every month 📅 2026-10-19\r\n- inne\r\n"
    );
    let c = f
        .page
        .date_chip(0, &links_of(&f, 0, "recur")[0])
        .unwrap()
        .chip;
    assert!(f.page.apply_token_action(
        0,
        c.from as isize,
        c.to as isize,
        "recurrence",
        &s("every month when done"),
        &NONE
    ));
    assert_eq!(
        f.text(),
        "- [ ] Podlać kwiaty 🔁 every month when done 📅 2026-10-19\r\n- inne\r\n"
    );
    let c = f
        .page
        .date_chip(0, &links_of(&f, 0, "recur")[0])
        .unwrap()
        .chip;
    assert!(
        f.page
            .apply_token_action(0, c.from as isize, c.to as isize, "remove", &NONE, &NONE)
    );
    assert_eq!(f.text(), "- [ ] Podlać kwiaty 📅 2026-10-19\r\n- inne\r\n");
    f.page.undo();
    assert_eq!(
        f.text(),
        "- [ ] Podlać kwiaty 🔁 every month when done 📅 2026-10-19\r\n- inne\r\n"
    );
    f.page.undo();
    f.page.undo();
    assert_eq!(
        f.text(),
        "- [ ] Podlać kwiaty 🔁 co tydzień w poniedziałek 📅 2026-10-19\r\n- inne\r\n"
    );
    f.page.redo();
    assert_eq!(
        f.text(),
        "- [ ] Podlać kwiaty 🔁 every month 📅 2026-10-19\r\n- inne\r\n"
    );
    assert!(
        !f.page
            .apply_token_action(0, 0, 3, "recurrence", &s("every day"), &NONE)
    ); // no rule there
}

#[test]
fn priority_chip_menu() {
    let rows = [
        (
            "emoji",
            "- [ ] Zażółć gęślą jaźń ⏫ #praca\n",
            "lowest",
            "high",
            false,
            "- [ ] Zażółć gęślą jaźń ⏬ #praca\n",
        ),
        (
            "logseq",
            "- TODO [#B] Zażółć gęślą jaźń\n",
            "high",
            "medium",
            true,
            "- TODO [#A] Zażółć gęślą jaźń\n",
        ),
        (
            "none",
            "- [ ] Zażółć 🔽 gęślą\n",
            "",
            "low",
            false,
            "- [ ] Zażółć gęślą\n",
        ),
    ];
    for (name, content, choice, current, logseq, expected) in rows {
        let mut f = Fixture::new(content);
        let urls = links_of(&f, 0, "prio");
        assert_eq!(urls.len(), 1, "{name}");
        let c = f.page.date_chip(0, &urls[0]).unwrap().chip;
        assert_eq!(c.kind, "priority", "{name}");
        assert_eq!(c.priority, current, "{name}");
        assert_eq!(c.logseq, logseq, "{name}");
        assert!(
            f.page.apply_token_action(
                0,
                c.from as isize,
                c.to as isize,
                "priority",
                &s(choice),
                &NONE
            ),
            "{name}"
        );
        assert_eq!(f.text(), expected, "{name}");
        f.page.undo();
        assert_eq!(f.text(), content, "{name}");
    }
}

#[test]
fn reminder_menu_repeat_and_priority() {
    let mut f = Fixture::new("- [ ] Zadzwonić do hydraulika ⏰ 2026-10-16 18:00 #telefon\n");
    let urls = links_of(&f, 0, "reminder");
    assert_eq!(urls.len(), 1);
    let c = f.page.date_chip(0, &urls[0]).unwrap().chip;
    assert_eq!(c.kind, "reminder");
    assert_eq!(c.rule, "");
    assert_eq!(c.priority, "");
    assert!(c.is_task);
    let (from, to) = (c.from as isize, c.to as isize);
    assert!(
        f.page
            .apply_token_action(0, from, to, "blockRecurrence", &s("every weekday"), &NONE)
    );
    assert_eq!(
        f.text(),
        "- [ ] Zadzwonić do hydraulika ⏰ 2026-10-16 18:00 #telefon 🔁 every weekday\n"
    );
    assert!(
        f.page
            .apply_token_action(0, from, to, "blockPriority", &s("high"), &NONE)
    );
    assert_eq!(
        f.text(),
        "- [ ] Zadzwonić do hydraulika ⏰ 2026-10-16 18:00 #telefon 🔁 every weekday ⏫\n"
    );
    let c = f
        .page
        .date_chip(0, &links_of(&f, 0, "reminder")[0])
        .unwrap()
        .chip;
    assert_eq!(c.rule, "every weekday");
    assert_eq!(c.priority, "high");
    assert!(
        f.page
            .apply_token_action(0, from, to, "blockRecurrence", &s(""), &NONE)
    );
    assert_eq!(
        f.text(),
        "- [ ] Zadzwonić do hydraulika ⏰ 2026-10-16 18:00 #telefon ⏫\n"
    );
    f.page.undo();
    f.page.undo();
    f.page.undo();
    assert_eq!(
        f.text(),
        "- [ ] Zadzwonić do hydraulika ⏰ 2026-10-16 18:00 #telefon\n"
    );
}

#[test]
fn journal_link_menu() {
    let mut f = Fixture::new("- Spotkanie [[2026-10-20]] w sali\r\n");
    let urls = links_of(&f, 0, "day");
    assert_eq!(urls.len(), 1);
    let c = f.page.date_chip(0, &urls[0]).unwrap();
    assert_eq!(c.chip.kind, "day");
    assert_eq!(c.chip.date.as_deref(), Some("2026-10-20"));
    assert_eq!(c.url.as_deref(), Some("page:2026-10-20"));
    assert_eq!(c.copy_text.as_deref(), Some("[[2026-10-20]]"));
    // A click opens the day; in the side panel too.
    f.page.activate_link(0, &urls[0], false);
    assert_eq!(
        map_str(&f.host.last_route().unwrap().0, "target"),
        "2026-10-20"
    );
    let before = f.host.navigation_count();
    f.page.activate_link(0, &urls[0], true);
    assert_eq!(f.host.navigation_count(), before + 1);
    assert!(f.host.last_route().unwrap().1);
    let (from, to) = (c.chip.from as isize, c.chip.to as isize);
    assert!(
        f.page
            .apply_token_action(0, from, to, "shift", &n(7), &NONE)
    );
    assert_eq!(f.text(), "- Spotkanie [[2026-10-27]] w sali\r\n");
    assert!(f.page.apply_token_action(0, from, to, "move", &n(1), &NONE)); // tomorrow (Now: 2026-10-15)
    assert_eq!(f.text(), "- Spotkanie [[2026-10-16]] w sali\r\n");
    assert!(
        f.page
            .apply_token_action(0, from, to, "set", &s("2026-12-24"), &NONE)
    );
    assert_eq!(f.text(), "- Spotkanie [[2026-12-24]] w sali\r\n");
    f.page.undo();
    f.page.undo();
    f.page.undo();
    assert_eq!(f.text(), "- Spotkanie [[2026-10-20]] w sali\r\n");
}

#[test]
fn token_menus_of_other_files() {
    let mut f = Fixture::new("- strona z zapytaniem\n");
    let other =
        "# Plan\r\n\r\n- [ ] Zapłacić za żłobek 📅 2026-10-20 ⏫\r\n- [ ] inne 📅 2026-10-20\r\n";
    f.host.set_file("Plan.md", other);
    // The item as a query result has it (its block's Markdown) and a link of its rendered text.
    let raw = "- [ ] Zapłacić za żłobek 📅 2026-10-20 ⏫";
    let html = {
        let ctx = f.page.blocks().render_context_for("Plan.md", other, 2);
        InlineRenderer::new(ctx).render("[ ] Zapłacić za żłobek 📅 2026-10-20 ⏫")
    };
    let url = Regex::new(r#"href="(date:\d+-\d+)""#)
        .unwrap()
        .captures(&html)
        .map(|c| c[1].to_owned())
        .unwrap();
    let chip = f.page.token_chip_in(raw, &url).unwrap();
    assert_eq!(chip.chip.kind, "due");
    let token_ref = chip.chip.token_ref.clone().unwrap();
    assert!(f.page.token_chip_in(raw, "day:1-3").is_none());

    let r = f
        .page
        .edit_token_in("Plan.md", 2, raw, Some(&token_ref), "shift", &n(1), &n(0));
    assert!(r.ok);
    let undo = r.undo;
    assert!(undo > 0);
    let after =
        "# Plan\r\n\r\n- [ ] Zapłacić za żłobek 📅 2026-10-21 ⏫\r\n- [ ] inne 📅 2026-10-20\r\n";
    assert_eq!(f.host.file("Plan.md"), after);
    // The token moved on: the same ref finds nothing to change (the date is another now).
    let r = f
        .page
        .edit_token_in("Plan.md", 2, raw, Some(&token_ref), "shift", &n(1), &n(0));
    assert_eq!(r.reason, "gone");
    assert!(f.page.undo_token_edit(undo));
    assert_eq!(f.host.file("Plan.md"), other);
    assert!(!f.page.undo_token_edit(undo)); // once

    // Undo is refused once the file changed again.
    let r = f
        .page
        .edit_token_in("Plan.md", 2, raw, Some(&token_ref), "remove", &NONE, &NONE);
    assert!(r.ok);
    f.host
        .set_file("Plan.md", &(f.host.file("Plan.md") + "- dopisane\r\n"));
    assert!(!f.page.undo_token_edit(r.undo));
    assert!(f.host.file("Plan.md").ends_with("- dopisane\r\n"));

    // Undo after the page was renamed or deleted meanwhile: the old name never comes back.
    f.host.set_file("Plan.md", other);
    let r = f
        .page
        .edit_token_in("Plan.md", 2, raw, Some(&token_ref), "shift", &n(1), &n(0));
    assert!(r.ok);
    f.host.set_file("Archiwum/Plan.md", &f.host.file("Plan.md"));
    f.host.remove_file("Plan.md");
    assert!(!f.page.undo_token_edit(r.undo));
    assert!(!f.host.has_file("Plan.md"));
    assert_eq!(f.host.file("Archiwum/Plan.md"), after);

    // A block the file does not have any more (its text changed): nothing written.
    f.host.set_file("Plan.md", other);
    let r = f.page.edit_token_in(
        "Plan.md",
        2,
        "- [ ] Zapłacić za żłobek i przedszkole 📅 2026-10-20 ⏫",
        Some(&token_ref),
        "shift",
        &n(1),
        &n(0),
    );
    assert!(!r.ok);
    assert_eq!(r.reason, "gone");
    assert_eq!(f.host.file("Plan.md"), other);
    assert!(
        !f.page
            .edit_token_in("Plan.md", 2, raw, None, "shift", &n(1), &n(0))
            .ok
    );

    // The copy's line is a moment behind and now holds another block with an equal token: the
    // copy's own block is edited.
    let twins = "- [ ] Kupić chleb 📅 2026-10-20\n- [ ] Zapłacić rachunek 📅 2026-10-20\n";
    f.host.set_file("Dom.md", &format!("- nowa linia\n{twins}"));
    let bill = "- [ ] Zapłacić rachunek 📅 2026-10-20";
    let bill_body = "[ ] Zapłacić rachunek 📅 2026-10-20";
    let bill_ref =
        brulion_markdown::token_ref_at(bill_body, u8at(bill_body, 22), u8at(bill_body, 35))
            .expect("a token there");
    let r = f
        .page
        .edit_token_in("Dom.md", 1, bill, Some(&bill_ref), "shift", &n(1), &n(0));
    assert!(r.ok);
    assert_eq!(
        f.host.file("Dom.md"),
        "- nowa linia\n- [ ] Kupić chleb 📅 2026-10-20\n- [ ] Zapłacić rachunek 📅 2026-10-21\n"
    );
}

#[test]
fn token_menus_of_this_page() {
    // An item of this very page (a query result, an embed): an undo step of the editor.
    let mut f = Fixture::new("- [ ] pierwsze 📅 2026-10-20\n- [ ] drugie ⏰ 2026-10-16 09:00\n");
    let raw = "- [ ] drugie ⏰ 2026-10-16 09:00";
    let body = "[ ] drugie ⏰ 2026-10-16 09:00";
    let token_ref = brulion_markdown::token_ref_at(body, u8at(body, 11), u8at(body, 29)).unwrap();
    let r = f.page.edit_token_in(
        PAGE,
        1,
        raw,
        Some(&token_ref),
        "alarm",
        &Value::Bool(true),
        &NONE,
    );
    assert!(r.ok);
    assert_eq!(r.undo, 0);
    assert_eq!(
        f.text(),
        "- [ ] pierwsze 📅 2026-10-20\n- [ ] drugie ⏰! 2026-10-16 09:00\n"
    );
    f.page.undo();
    assert_eq!(
        f.text(),
        "- [ ] pierwsze 📅 2026-10-20\n- [ ] drugie ⏰ 2026-10-16 09:00\n"
    );
    assert_eq!(
        f.page
            .token_chip_in(raw, "reminder:11-29")
            .unwrap()
            .chip
            .kind,
        "reminder"
    );

    // A block typed above the item: the item's line names the block before it now, which has an
    // equal date — the item's own block is still the one edited.
    let mut twins = Fixture::new("- [ ] A 📅 2026-10-27\n- [ ] B 📅 2026-10-27\n");
    twins.page.insert_block_after(-1, "nowy");
    assert_eq!(
        twins.text(),
        "- nowy\n- [ ] A 📅 2026-10-27\n- [ ] B 📅 2026-10-27\n"
    );
    let b_body = "[ ] B 📅 2026-10-27";
    let b_ref = brulion_markdown::token_ref_at(b_body, u8at(b_body, 6), u8at(b_body, 19)).unwrap();
    let moved = twins.page.edit_token_in(
        PAGE,
        1,
        "- [ ] B 📅 2026-10-27",
        Some(&b_ref),
        "shift",
        &n(1),
        &n(0),
    );
    assert!(moved.ok);
    assert_eq!(
        twins.text(),
        "- nowy\n- [ ] A 📅 2026-10-27\n- [ ] B 📅 2026-10-28\n"
    );
    // A block whose text changed meanwhile: nothing is edited.
    let gone = twins.page.edit_token_in(
        PAGE,
        2,
        "- [ ] B 📅 2026-10-27",
        Some(&b_ref),
        "shift",
        &n(1),
        &n(0),
    );
    assert_eq!(gone.reason, "gone");
    assert_eq!(
        twins.text(),
        "- nowy\n- [ ] A 📅 2026-10-27\n- [ ] B 📅 2026-10-28\n"
    );
}

#[test]
fn text_tokens() {
    let f = Fixture::new("- a\n");
    let line = "- [ ] Zadzwonić do hydraulika ⏰ 2026-10-15 18:00 #telefon";
    let from = line.find('⏰').unwrap() as isize;
    let to = from + "⏰ 2026-10-15 18:00".len() as isize;
    let chip = f.page.text_chip(line, from, to).unwrap();
    assert_eq!(chip.chip.kind, "reminder");
    assert_eq!(chip.chip.from as isize, from);
    assert_eq!(chip.chip.to as isize, to);
    assert!(chip.context.unwrap().contains("Zadzwonić do hydraulika"));
    // (A line of the source is not read as a task: its menu has no Priority submenu.)
    assert!(!chip.chip.is_task);
    assert!(f.page.text_chip(line, 0, 3).is_none()); // no token there
    assert_eq!(
        f.page.text_token_action(
            line,
            from,
            to,
            "reminder",
            &s("2026-10-15 20:30"),
            &Value::Map(Default::default())
        ),
        "- [ ] Zadzwonić do hydraulika ⏰ 2026-10-15 20:30 #telefon"
    );
    assert_eq!(
        f.page
            .text_token_action(line, from, to, "remove", &NONE, &NONE),
        "- [ ] Zadzwonić do hydraulika #telefon"
    );
    assert_eq!(
        f.page.text_token_action(line, 0, 3, "remove", &NONE, &NONE),
        line
    ); // nothing to change
    assert_eq!(f.text(), "- a\n"); // (the page itself untouched)
}

#[test]
fn chips_on_lines_after_a_heading_in_a_list_item() {
    // "- # A …" with a second line: that line's chips name ranges of the body too.
    let mut f = Fixture::new("- # A 📅 2026-10-20\n  B c 📅 2026-10-21 🔁 every day\n");
    let urls = links_matching(&f, 0, r#"href="((?:date|recur):\d+-\d+)""#);
    assert_eq!(urls.len(), 3);
    let second = f.page.date_chip(0, &urls[1]).unwrap().chip;
    assert_eq!(second.at.as_deref(), Some("2026-10-21"));
    assert_eq!(
        f.page.date_chip(0, &urls[0]).unwrap().chip.at.as_deref(),
        Some("2026-10-20")
    );
    assert_eq!(
        f.page.date_chip(0, &urls[2]).unwrap().chip.rule,
        "every day"
    );
    assert!(f.page.apply_token_action(
        0,
        second.from as isize,
        second.to as isize,
        "shift",
        &n(1),
        &n(0)
    ));
    assert_eq!(
        f.text(),
        "- # A 📅 2026-10-20\n  B c 📅 2026-10-22 🔁 every day\n"
    );
    // The same block as a copy (a query result, an embed).
    let copy = f
        .page
        .token_chip_in("- # A 📅 2026-10-20\n  B c 📅 2026-10-21", &urls[1])
        .unwrap();
    assert_eq!(copy.chip.at.as_deref(), Some("2026-10-21"));
}

#[test]
fn recurrence_dialog_keeps_the_words_after_the_rule() {
    let mut f = Fixture::new("- Zadzwonić ⏰ 2026-10-20 09:00 🔁 co tydzień do mamy\n");
    assert_eq!(f.page.block_dates(0).recurrence, "every week");
    f.page.set_recurrence(0, "every week");
    assert_eq!(
        f.text(),
        "- Zadzwonić ⏰ 2026-10-20 09:00 🔁 co tydzień do mamy\n"
    );
    f.page.set_recurrence(0, "codziennie");
    assert_eq!(
        f.text(),
        "- Zadzwonić ⏰ 2026-10-20 09:00 🔁 every day do mamy\n"
    );
    f.page.undo();
    // The reminder dialog with only the time changed keeps the rule as written.
    let body = f.body(0);
    let from = body.find('⏰').unwrap() as isize;
    let to = from + "⏰ 2026-10-20 09:00".len() as isize;
    f.page
        .set_reminder(0, "2026-10-20 10:00", false, "every week", from, to);
    assert_eq!(
        f.text(),
        "- Zadzwonić ⏰ 2026-10-20 10:00 🔁 co tydzień do mamy\n"
    );
    f.page
        .set_reminder(0, "2026-10-20 10:00", false, "", from, to);
    assert_eq!(f.text(), "- Zadzwonić ⏰ 2026-10-20 10:00 do mamy\n");
    f.page.set_recurrence(0, "");
    assert_eq!(f.text(), "- Zadzwonić ⏰ 2026-10-20 10:00 do mamy\n");
}

#[test]
fn date_chips_in_headings_and_reminder_without_time() {
    // The chip's range is the body's, after the "## " the renderer strips.
    let mut f = Fixture::new("## Wyjazd ⏳ 2026-10-18\n\n- przypomnij ⏰ 2026-10-16\n");
    let first_link = |f: &Fixture, row: usize| {
        links_matching(f, row, r#"href="((?:date|reminder):\d+-\d+)""#).remove(0)
    };
    let c = f.page.date_chip(0, &first_link(&f, 0)).unwrap().chip;
    assert_eq!(c.kind, "scheduled");
    f.page
        .shift_date_token_at(0, c.from as isize, c.to as isize, 1, 0);
    assert_eq!(
        f.text(),
        "## Wyjazd ⏳ 2026-10-19\n\n- przypomnij ⏰ 2026-10-16\n"
    );
    let row = f.count() - 1;
    let c = f
        .page
        .date_chip(row as isize, &first_link(&f, row))
        .unwrap()
        .chip;
    assert_eq!(c.kind, "reminder");
    // An hour later than the default reminder time (09:00).
    f.page
        .shift_date_token_at(row as isize, c.from as isize, c.to as isize, 0, 60);
    assert_eq!(
        f.text(),
        "## Wyjazd ⏳ 2026-10-19\n\n- przypomnij ⏰ 2026-10-16 10:00\n"
    );
}

#[test]
fn reminder_without_time_uses_default() {
    let f = Fixture::new("- x ⏰ 2026-10-16\n");
    let body = f.body(0);
    assert_eq!(
        f.page.reminder_at(0, 2, body.len() as isize).unwrap().at,
        "2026-10-16 09:00"
    );
    assert!(f.page.reminder_at(0, 0, 1).is_none());
}

/// The chips' hrefs carry UTF-16 ranges of the rendered text; the controller reads them back as
/// bytes of the body (an emoji and Polish letters before the token).
#[test]
fn chip_ranges_are_utf16_in_links_and_bytes_in_bodies() {
    let mut f = Fixture::new("- [ ] 🎉 Zażółć gęślą ⏰ 2026-10-16 18:00 jaźń 📅 2026-10-20\n");
    let reminder = links_of(&f, 0, "reminder").remove(0);
    let (a, b) = reminder["reminder:".len()..].split_once('-').unwrap();
    let rendered_from: usize = a.parse().unwrap();
    // The href's number is UTF-16 (🎉 counts two, ż one): not the byte offset.
    let body = f.body(0);
    let byte_from = body.find('⏰').unwrap();
    assert_ne!(
        rendered_from,
        byte_from - f.page.blocks().render_offset_at(0)
    );
    assert_eq!(
        b.parse::<usize>().unwrap() - rendered_from,
        "⏰ 2026-10-16 18:00".encode_utf16().count()
    );
    let chip = f.page.date_chip(0, &reminder).unwrap().chip;
    assert_eq!(&body[chip.from..chip.to], "⏰ 2026-10-16 18:00");
    match f.page.activate_link(0, &reminder, false) {
        LinkAction::Reminder { from, to } => assert_eq!(&body[from..to], "⏰ 2026-10-16 18:00"),
        other => panic!("{other:?}"),
    }
    let due = links_of(&f, 0, "date").remove(0);
    let chip = f.page.date_chip(0, &due).unwrap().chip;
    assert_eq!(&body[chip.from..chip.to], "📅 2026-10-20");
    assert!(f.page.apply_token_action(
        0,
        chip.from as isize,
        chip.to as isize,
        "shift",
        &n(1),
        &n(0)
    ));
    assert_eq!(
        f.text(),
        "- [ ] 🎉 Zażółć gęślą ⏰ 2026-10-16 18:00 jaźń 📅 2026-10-21\n"
    );
    // The edited block's chip (edit-text bytes) and a line's chip (bytes of the line).
    let edit = f.edit(0);
    let from = edit.find('⏰').unwrap() as isize;
    let to = from + "⏰ 2026-10-16 18:00".len() as isize;
    let offset = f.page.edit_offset_at(0);
    let chip = f.page.edit_text_chip(0, from, to).unwrap().chip;
    assert_eq!(
        (chip.from, chip.to),
        (from as usize + offset, to as usize + offset)
    );
    assert!(f.page.edit_text_chip(0, from + 1, to).is_none()); // inside ⏰
    let line = "🎉 żółw ⏰ 2026-10-16";
    let at = line.find('⏰').unwrap() as isize;
    let chip = f.page.text_chip(line, at, line.len() as isize).unwrap();
    assert_eq!(&line[chip.chip.from..chip.chip.to], "⏰ 2026-10-16");
    assert_eq!(chip.dialog_at.as_deref(), Some("2026-10-16 09:00"));
    // A copy's chip: the URL's UTF-16 range read in the copy's body.
    let raw = "- [ ] 🎉 Zażółć ⏰ 2026-10-16 18:00";
    let copy_body = "[ ] 🎉 Zażółć ⏰ 2026-10-16 18:00";
    let u_from = copy_body[..copy_body.find('⏰').unwrap()]
        .encode_utf16()
        .count();
    let u_to = copy_body.encode_utf16().count();
    let copy = f
        .page
        .token_chip_in(raw, &format!("reminder:{u_from}-{u_to}"))
        .unwrap();
    assert_eq!(copy.chip.kind, "reminder");
    assert_eq!(copy.dialog_at.as_deref(), Some("2026-10-16 18:00"));
    assert_eq!(copy.context.as_deref(), Some("🎉 Zażółć"));
}

/// A reminder chip of the edited block: its menu's edits keep the caret after the token where it
/// was in the words, one undo step each.
#[test]
fn edit_text_chip_menu() {
    let mut f = Fixture::new("- [ ] Zadzwonić ⏰ 2026-10-15 18:00 do żłobka\n");
    let edit = f.edit(0);
    let from = edit.find('⏰').unwrap() as isize;
    let to = from + "⏰ 2026-10-15 18:00".len() as isize;
    let chip = f.page.edit_text_chip(0, from, to).unwrap().chip;
    assert_eq!(chip.kind, "reminder");
    assert_eq!(chip.at.as_deref(), Some("2026-10-15 18:00"));
    assert!(chip.is_task);
    let offset = f.page.edit_offset_at(0) as isize;
    assert!(offset > 0);
    assert_eq!(chip.from as isize, from + offset);
    assert_eq!(chip.to as isize, to + offset);
    assert!(f.page.edit_text_chip(0, 0, 5).is_none()); // words, no reminder
    assert!(f.page.edit_text_chip(0, -1, 3).is_none());
    assert!(f.page.edit_text_chip(7, from, to).is_none());

    // Edited, the caret after the chip ("do |żłobka"): "An hour later" keeps it there.
    let caret = edit.find("żłobka").unwrap() as isize;
    f.page.start_editing(0, caret);
    assert!(
        f.page
            .apply_token_action(0, from + offset, to + offset, "shift", &n(0), &n(60))
    );
    assert_eq!(f.text(), "- [ ] Zadzwonić ⏰ 2026-10-15 19:00 do żłobka\n");
    assert_eq!(f.page.cursor_position(), caret);
    // Removed: the caret stays before "żłobka", with the space before the token gone too.
    assert!(
        f.page
            .apply_token_action(0, from + offset, to + offset, "remove", &NONE, &NONE)
    );
    assert_eq!(f.text(), "- [ ] Zadzwonić do żłobka\n");
    assert_eq!(
        f.page.cursor_position(),
        f.edit(0).find("żłobka").unwrap() as isize
    );
    assert_eq!(f.page.editing_row(), 0);
    f.page.undo();
    assert_eq!(f.text(), "- [ ] Zadzwonić ⏰ 2026-10-15 19:00 do żłobka\n");

    // A caret before the chip stays; one right before it stays before the text after it.
    let mut g = Fixture::new("- Pilne ⏰ 2026-10-15 18:00 jutro\n");
    let g_from = g.edit(0).find('⏰').unwrap() as isize;
    let g_to = g_from + "⏰ 2026-10-15 18:00".len() as isize;
    let g_offset = g.page.edit_offset_at(0) as isize;
    g.page.start_editing(0, 2);
    assert!(g.page.apply_token_action(
        0,
        g_from + g_offset,
        g_to + g_offset,
        "remove",
        &NONE,
        &NONE
    ));
    assert_eq!(g.text(), "- Pilne jutro\n");
    assert_eq!(g.page.cursor_position(), 2);
    g.page.undo();
    g.page.start_editing(0, g_from);
    assert!(g.page.apply_token_action(
        0,
        g_from + g_offset,
        g_to + g_offset,
        "remove",
        &NONE,
        &NONE
    ));
    assert_eq!(g.page.cursor_position(), "Pilne".len() as isize);
    // A token at the line's start goes with the space after it: the caret at the start.
    let mut h = Fixture::new("- ⏰ 2026-10-15 18:00 rano\n");
    let len = "⏰ 2026-10-15 18:00".len() as isize;
    h.page.start_editing(0, len);
    let off = h.page.edit_offset_at(0) as isize;
    assert!(
        h.page
            .apply_token_action(0, off, off + len, "remove", &NONE, &NONE)
    );
    assert_eq!(h.text(), "- rano\n");
    assert_eq!(h.page.cursor_position(), 0);
}

// --- macros of extensions, view blocks, template variables ------------------------------------------

#[test]
#[allow(clippy::field_reassign_with_default)]
fn macros() {
    let mut f = Fixture::new(
        "- Rekord: {{ext:silownia/rekord Przysiad}}\n- zwykły tekst\n- `{{ext:silownia/rekord Przysiad}}`\n- {{ext:nowe/x}}\n",
    );
    // Without a host that computes macros: as written.
    assert!(
        f.html(0).contains("{{ext:silownia/rekord Przysiad}}"),
        "{}",
        f.html(0)
    );
    let mut record = MacroView::default();
    record.pieces = vec![MacroPiece {
        kind: MacroPieceKind::Text,
        text: "120 kg <b>".into(),
        bold: true,
        ..MacroPiece::default()
    }];
    f.host
        .set_macro_view("silownia/rekord Przysiad", record.clone());
    let locked = MacroView {
        state: MacroViewState::Unapproved,
        ..MacroView::default()
    };
    f.host.set_macro_view("nowe/x", locked);
    f.page.blocks_mut().invalidate_rendering(); // (the host was told only now that it computes them)
    f.pump();
    assert!(
        f.html(0).contains("<b>120 kg &lt;b&gt;</b>"),
        "{}",
        f.html(0)
    );
    assert!(f.html(2).contains("<code") && f.html(2).contains("{{ext:silownia/rekord Przysiad}}")); // code is code
    assert!(f.html(3).contains("href=\"macro:0-14\""), "{}", f.html(3));
    // The placeholder's link: the macro it stands for.
    assert_eq!(
        f.page.activate_link(3, "macro:0-14", false),
        LinkAction::Macro {
            extension: "nowe".into(),
            name: "x".into(),
            arguments: String::new()
        }
    );
    assert_eq!(
        f.page.activate_link(3, "macro:5-99", false),
        LinkAction::None
    );
    assert_eq!(f.page.activate_link(3, "macro:x", false), LinkAction::None);
    // A new value: the row showing it renders again.
    record.pieces = vec![MacroPiece {
        kind: MacroPieceKind::Text,
        text: "125 kg".into(),
        ..MacroPiece::default()
    }];
    f.host.set_macro_view("silownia/rekord Przysiad", record);
    f.pump();
    assert!(f.html(0).contains("125 kg"), "{}", f.html(0));
}

#[test]
fn macro_completion() {
    let mut f = Fixture::new("- Rekord {{ext:sil\n");
    f.host
        .set_macro_view("silownia/rekord Przysiad", MacroView::default());
    f.page.start_editing(0, 16);
    let trigger = completion_trigger_at(&f.edit(0), 16).unwrap();
    assert_eq!(trigger.mode, "macros");
    let item = CompletionItem {
        insert_text: "ext:silownia/rekord Przysiad".into(),
        kind: "macro".into(),
        ..CompletionItem::default()
    };
    let r = f.page.apply_completion(0, &trigger, &item);
    assert_eq!(f.text(), "- Rekord {{ext:silownia/rekord Przysiad}}\n");
    assert_eq!(r.cursor, 37); // before the closing braces
    // Braces already there are kept.
    let mut closed = Fixture::new("- {{ext:si}} x\n");
    let trigger = completion_trigger_at(&closed.edit(0), 8).unwrap();
    let item = CompletionItem {
        insert_text: "ext:silownia/sesje".into(),
        ..CompletionItem::default()
    };
    closed.page.apply_completion(0, &trigger, &item);
    assert_eq!(closed.text(), "- {{ext:silownia/sesje}} x\n");
}

#[test]
fn view_blocks_and_template_variables() {
    // The slash menu's "View: …": a ```view block of that view, edited at its first line.
    let mut f = Fixture::new("- \n");
    f.host.set_embeddable_views(vec![EmbeddableView {
        source: "nawyki/dzien".into(),
        title: "Nawyki dnia".into(),
        icon: "flame".into(),
    }]);
    f.page.start_editing(0, 0);
    f.page.apply_slash_command(0, 0, 0, "view:nawyki/dzien");
    assert_eq!(f.text(), "- ```view\n  nawyki/dzien\n  ```\n");
    assert_eq!(f.view(0), "view");
    // A template's variables of extensions, filled for the page's day; a macro stays.
    let mut t = Fixture::new("- \n");
    t.host.set_file(
        "templates/Trening.md",
        "- Plan: {{silownia/plan Nogi}}\n- {{ext:silownia/rekord Przysiad}}\n- {{nieznane/x}}\n",
    );
    t.host
        .set_template_variable("silownia/plan", "{args} na {date}");
    t.page.insert_template(0, "templates/Trening.md");
    assert!(t.text().contains("- Plan: Nogi na 2026-"), "{}", t.text());
    assert!(t.text().contains("- {{ext:silownia/rekord Przysiad}}\n"));
    assert!(t.text().contains("- {{nieznane/x}}\n"));
}

fn contribution(id: &str, insert: &str) -> CompletionItem {
    CompletionItem {
        kind: "command".into(),
        command: format!("ext:notatki/{id}"),
        extension: "notatki".into(),
        item_id: id.into(),
        insert_text: insert.into(),
        ..CompletionItem::default()
    }
}

#[test]
fn slash_contributions() {
    // One line of Markdown in place of the typed "/…" at the caret, in one undo step.
    let mut f = Fixture::new("- Spotkanie /podp jutro\n");
    f.page.start_editing(0, 15);
    let trigger = completion_trigger_at(&f.edit(0), 15).unwrap();
    assert_eq!(trigger.mode, "slash");
    let r = f
        .page
        .apply_completion(0, &trigger, &contribution("podpis", "— Zażółć gęślą jaźń"));
    assert_eq!(f.text(), "- Spotkanie — Zażółć gęślą jaźń jutro\n");
    assert_eq!(r.action, "");
    assert_eq!(r.cursor as usize, u8at(&f.edit(0), 29)); // after the inserted text
    f.page.undo();
    assert_eq!(f.text(), "- Spotkanie /podp jutro\n");

    // Blocks: in place of a block holding nothing else…
    let mut blocks = Fixture::new("- Dzień\n- /plan\n");
    blocks.page.start_editing(1, 5);
    let trigger = completion_trigger_at(&blocks.edit(1), 5).unwrap();
    let r = blocks.page.apply_completion(
        1,
        &trigger,
        &contribution("plan", "- Rano\n- Wieczór\n  - kolacja"),
    );
    assert_eq!(blocks.text(), "- Dzień\n- Rano\n- Wieczór\n  - kolacja\n");
    // The caret at the end of the last one: typing goes on there.
    assert_eq!(r.row, 3);
    assert_eq!(r.cursor as usize, u8at(&blocks.edit(3), 7));
    assert_eq!(blocks.page.editing_row(), 3);
    blocks.page.undo();
    assert_eq!(blocks.text(), "- Dzień\n- /plan\n");
    // … after it when it has text of its own, at its depth.
    let mut after = Fixture::new("- Dzień\n  - Plan /plan\n- Koniec\n");
    after.page.start_editing(1, 10);
    let trigger = completion_trigger_at(&after.edit(1), 10).unwrap();
    after
        .page
        .apply_completion(1, &trigger, &contribution("plan", "- Rano\n- Wieczór"));
    assert_eq!(
        after.text(),
        "- Dzień\n  - Plan \n  - Rano\n  - Wieczór\n- Koniec\n"
    );

    // No Markdown: the typed text goes and the editor runs the item.
    let mut command = Fixture::new("- Przysiad /seria\n");
    command.page.start_editing(0, 15);
    let trigger = completion_trigger_at(&command.edit(0), 15).unwrap();
    let item = CompletionItem {
        kind: "command".into(),
        command: "ext:silownia/seria".into(),
        extension: "silownia".into(),
        item_id: "seria".into(),
        ..CompletionItem::default()
    };
    let r = command.page.apply_completion(0, &trigger, &item);
    assert_eq!(command.text(), "- Przysiad \n");
    assert_eq!(r.action, "extension");
    assert_eq!(r.extension, "silownia");
    assert_eq!(r.item_id, "seria");

    // Reading mode refuses it.
    let mut reading = Fixture::new("- /podp\n");
    reading.page.start_editing(0, 5);
    let trigger = completion_trigger_at(&reading.edit(0), 5).unwrap();
    reading.page.set_read_only(true);
    let r = reading
        .page
        .apply_completion(0, &trigger, &contribution("podpis", "x"));
    assert_eq!(reading.text(), "- /podp\n");
    assert_eq!(r.reason, "readingMode");
    assert!(!r.ok());
}

// --- completions and slash commands ------------------------------------------------------------------

fn insert(text: &str) -> CompletionItem {
    CompletionItem {
        insert_text: text.into(),
        ..CompletionItem::default()
    }
}

#[test]
fn completions() {
    let mut f = Fixture::new("- zobacz [[Inn\n");
    f.page.start_editing(0, 12);
    let trigger = completion_trigger_at(&f.edit(0), 12).unwrap();
    let r = f.page.apply_completion(
        0,
        &trigger,
        &CompletionItem {
            kind: "page".into(),
            ..insert("Inna")
        },
    );
    assert_eq!(f.text(), "- zobacz [[Inna]]\n");
    assert_eq!(r.cursor, 15);
    // Existing closing brackets are reused.
    let mut closed = Fixture::new("- [[In]] x\n");
    let trigger = completion_trigger_at(&closed.edit(0), 4).unwrap();
    let r = closed.page.apply_completion(0, &trigger, &insert("Inna"));
    assert_eq!(closed.text(), "- [[Inna]] x\n");
    assert_eq!(r.cursor, 8);
    // Tags with spaces become #[[…]].
    let mut tag = Fixture::new("- #zak\n");
    let trigger = completion_trigger_at(&tag.edit(0), 4).unwrap();
    tag.page
        .apply_completion(0, &trigger, &insert("zakupy domowe"));
    assert_eq!(tag.text(), "- #[[zakupy domowe]] \n");
    // So do page names that are no simple tag; a simple one stays simple, Polish letters too; no
    // second space before an existing one.
    let complete_tag = |name: &str| {
        let mut t = Fixture::new("- #c x\n");
        let trigger = completion_trigger_at(&t.edit(0), 2).unwrap();
        t.page.apply_completion(
            0,
            &trigger,
            &CompletionItem {
                kind: "tag".into(),
                ..insert(name)
            },
        );
        t.text()
    };
    assert_eq!(complete_tag("C++"), "- #[[C++]] x\n");
    assert_eq!(complete_tag("2026"), "- #[[2026]] x\n");
    assert_eq!(complete_tag("Dr. Nowak"), "- #[[Dr. Nowak]] x\n");
    assert_eq!(complete_tag("Jan Kowalski"), "- #[[Jan Kowalski]] x\n");
    assert_eq!(complete_tag("Żółw"), "- #Żółw x\n");
    assert_eq!(complete_tag("Projekty/Dom"), "- #Projekty/Dom x\n");
    // Block refs: a block of this page gets an id; another page's through the host.
    let mut refs = Fixture::new("- cel\n- ((ce\n");
    refs.page.start_editing(1, 4);
    let trigger = completion_trigger_at(&refs.edit(1), 4).unwrap();
    refs.page.apply_completion(
        1,
        &trigger,
        &CompletionItem {
            path: PAGE.into(),
            line: 0,
            ..CompletionItem::default()
        },
    );
    let id = refs.page.blocks().document().at(0).block_id.clone();
    assert_eq!(id.len(), 6);
    assert_eq!(refs.text(), format!("- cel ^{id}\n- (({id}))\n"));
    refs.page.set_edit_text(1, "((", 2);
    let trigger = completion_trigger_at("((", 2).unwrap();
    refs.page.apply_completion(
        1,
        &trigger,
        &CompletionItem {
            path: "Inna.md".into(),
            line: 1,
            ..CompletionItem::default()
        },
    );
    let other = refs.host.file("Inna.md");
    assert!(other.contains("- Drugi blok ^"));
    assert!(refs.edit(1).starts_with("((") && refs.edit(1).ends_with("))"));
    // Dates.
    let mut date = Fixture::new("- Zadzwonić ⏰ jutro o 9\n");
    let end = date.edit(0).len();
    let trigger = completion_trigger_at(&date.edit(0), end).unwrap();
    date.page.apply_completion(
        0,
        &trigger,
        &CompletionItem {
            kind: "date".into(),
            ..insert("2026-10-16 09:00")
        },
    );
    assert_eq!(date.text(), "- Zadzwonić ⏰ 2026-10-16 09:00 \n");
    let mut at = Fixture::new("- spotkanie @jutro\n");
    let end = at.edit(0).len();
    let trigger = completion_trigger_at(&at.edit(0), end).unwrap();
    at.page.apply_completion(
        0,
        &trigger,
        &CompletionItem {
            kind: "journal".into(),
            ..insert("[[2026-10-16]]")
        },
    );
    assert_eq!(at.text(), "- spotkanie [[2026-10-16]] \n");
}

// A reminder added from the "/" menu leaves the caret after a space: "/" typed next opens the menu
// again and its command keeps the token whole.
#[test]
fn slash_after_reminder() {
    let mut f = Fixture::new("- /przyp\n");
    f.page.start_editing(0, 6);
    let r = f.page.apply_slash_command(0, 0, 6, "reminder");
    assert_eq!(r.action, "reminder");
    assert_eq!(f.page.cursor_position(), 0);
    f.page
        .set_reminder(0, "2026-10-16 18:00", false, "", -1, -1);
    assert_eq!(f.text(), "- ⏰ 2026-10-16 18:00 \n");
    assert_eq!(f.page.cursor_position(), f.edit(0).len() as isize);
    let typed = f.edit(0) + "/jut";
    f.page.set_edit_text(0, &typed, typed.len() as isize);
    let t = completion_trigger_at(&typed, typed.len()).unwrap();
    assert_eq!(t.mode, "slash");
    assert_eq!(t.filter, "jut");
    f.page
        .apply_slash_command(0, t.from as isize, t.to as isize, "tomorrow");
    assert_eq!(f.text(), "- ⏰ 2026-10-16 18:00 [[2026-10-16]]\n");
    let body = f.body(0);
    let from = body.find('⏰').unwrap() as isize;
    assert_eq!(
        f.page
            .reminder_at(0, from, from + "⏰ 2026-10-16 18:00".len() as isize)
            .unwrap()
            .at,
        "2026-10-16 18:00"
    );

    // An alarm on a task; then another reminder from "/" right after it.
    let mut task = Fixture::new("- [ ] Wstać /alarm\n");
    let edit = task.edit(0);
    task.page.start_editing(0, u8at(&edit, 12) as isize);
    task.page.apply_slash_command(
        0,
        u8at(&edit, 6) as isize,
        u8at(&edit, 12) as isize,
        "alarm",
    );
    task.page
        .set_reminder(0, "2026-10-16 06:30", true, "", -1, -1);
    assert_eq!(task.text(), "- [ ] Wstać ⏰! 2026-10-16 06:30 \n");
    let typed = task.edit(0) + "/";
    task.page.set_edit_text(0, &typed, typed.len() as isize);
    assert_eq!(
        completion_trigger_at(&typed, typed.len()).unwrap().mode,
        "slash"
    );
    task.page.apply_slash_command(
        0,
        typed.len() as isize - 1,
        typed.len() as isize,
        "reminder",
    );
    task.page
        .set_reminder(0, "2026-10-16 06:40", false, "", -1, -1);
    assert_eq!(
        task.text(),
        "- [ ] Wstać ⏰! 2026-10-16 06:30 ⏰ 2026-10-16 06:40 \n"
    );

    // A space already there is not doubled.
    let mut spaced = Fixture::new("- Zadzwonić /przyp\n");
    let edit = spaced.edit(0);
    spaced.page.start_editing(0, u8at(&edit, 16) as isize);
    spaced.page.apply_slash_command(
        0,
        u8at(&edit, 10) as isize,
        u8at(&edit, 16) as isize,
        "reminder",
    );
    spaced
        .page
        .set_reminder(0, "2026-10-16 18:00", false, "", -1, -1);
    assert_eq!(spaced.text(), "- Zadzwonić ⏰ 2026-10-16 18:00 \n");
    assert_eq!(spaced.page.cursor_position(), spaced.edit(0).len() as isize);

    // The caret elsewhere, or no block being edited: no space is added.
    let mut middle = Fixture::new("- Zadzwonić\n");
    middle.page.start_editing(0, 4);
    middle
        .page
        .set_reminder(0, "2026-10-16 18:00", false, "", -1, -1);
    assert_eq!(middle.text(), "- Zadzwonić ⏰ 2026-10-16 18:00\n");
    assert_eq!(middle.page.cursor_position(), 4);
    let mut idle = Fixture::new("- Zadzwonić\n");
    idle.page
        .set_reminder(0, "2026-10-16 18:00", false, "", -1, -1);
    assert_eq!(idle.text(), "- Zadzwonić ⏰ 2026-10-16 18:00\n");
    // A second line: the caret at its end is not next to the token on the first line.
    let mut lines = Fixture::new("- Zadzwonić\n  do mamy\n");
    let end = lines.edit(0).len() as isize;
    lines.page.start_editing(0, end);
    lines
        .page
        .set_reminder(0, "2026-10-16 18:00", false, "", -1, -1);
    assert_eq!(lines.text(), "- Zadzwonić ⏰ 2026-10-16 18:00\n  do mamy\n");
}

#[test]
fn slash_commands() {
    let mut f = Fixture::new("- Zrobić /zad\n");
    let edit = f.edit(0);
    f.page.start_editing(0, u8at(&edit, 11) as isize);
    let r =
        f.page
            .apply_slash_command(0, u8at(&edit, 7) as isize, u8at(&edit, 11) as isize, "task");
    assert_eq!(f.text(), "- [ ] Zrobić \n");
    assert_eq!(r.action, "");
    f.page.undo();
    assert_eq!(f.text(), "- Zrobić /zad\n"); // one undo step
    // Headings.
    let mut h = Fixture::new("- Sekcja /h2\n");
    h.page.apply_slash_command(0, 7, 10, "h2");
    assert_eq!(h.text(), "- ## Sekcja \n");
    assert_eq!(h.view(0), "heading");
    let mut hp = Fixture::new("Akapit /h1\n");
    hp.page.apply_slash_command(0, 7, 10, "h1");
    assert_eq!(hp.text(), "# Akapit \n");
    // Blocks from templates replace an empty block.
    let mut calc = Fixture::new("- /obl\n");
    calc.page.start_editing(0, 4);
    calc.page.apply_slash_command(0, 0, 4, "calc");
    assert_eq!(calc.text(), "- ```calc\n\n  ```\n");
    assert_eq!(calc.view(0), "calc");
    assert_eq!(calc.page.editing_row(), 0);
    assert_eq!(calc.page.cursor_position(), 0);
    let mut table = Fixture::new("Tekst /tab\n");
    let r = table.page.apply_slash_command(0, 6, 10, "table");
    assert_eq!(r.action, "table");
    assert_eq!(table.count(), 2);
    assert_eq!(table.view(1), "table");
    assert_eq!(table.edit(0), "Tekst ");
    // Dialog commands just remove the trigger and report the action.
    let mut rem = Fixture::new("- Zadzwonić /przyp\n");
    let edit = rem.edit(0);
    let r = rem.page.apply_slash_command(
        0,
        u8at(&edit, 10) as isize,
        u8at(&edit, 16) as isize,
        "reminder",
    );
    assert_eq!(r.action, "reminder");
    assert_eq!(rem.text(), "- Zadzwonić \n");
    // Journal links and embeds.
    let mut today = Fixture::new("- spotkanie /dzi\n");
    today.page.apply_slash_command(0, 10, 14, "tomorrow");
    assert_eq!(today.text(), "- spotkanie [[2026-10-16]]\n");
    let mut embed = Fixture::new("- /osa\n");
    let r = embed.page.apply_slash_command(0, 0, 4, "embed");
    assert_eq!(embed.text(), "- ![[\n");
    assert_eq!(r.action, "complete");
    assert_eq!(r.cursor, 3);
    // Divider replaces the empty block with a top-level rule.
    let mut rule = Fixture::new("- a\n- /lin\n");
    rule.page.apply_slash_command(1, 0, 4, "rule");
    assert_eq!(rule.text(), "- a\n---\n");
    assert_eq!(rule.view(1), "rule");
    rule.page.undo();
    assert_eq!(rule.text(), "- a\n- /lin\n");
}

#[test]
fn task_status_slash_commands() {
    // The block, the row being edited, the typed "/command", the command; the page and the caret
    // (edit text position, UTF-16 in the C++ rows) after it.
    let rows: &[(&str, &str, usize, &str, &str, &str, usize)] = &[
        (
            "list item becomes a task",
            "- Kupić mleko /zad\n",
            0,
            "/zad",
            "task",
            "- [ ] Kupić mleko \n",
            12,
        ),
        (
            "paragraph becomes a done task",
            "Kupić mleko /zrob\n",
            0,
            "/zrob",
            "taskDone",
            "- [x] Kupić mleko ✅ 2026-10-15\n",
            12,
        ),
        (
            "command between words",
            "- Kupić /toku mleko\n",
            0,
            "/toku",
            "taskDoing",
            "- [/] Kupić  mleko\n",
            6,
        ),
        (
            "done task back to do",
            "- [x] Zapłacić ✅ 2026-10-14 /do\n",
            0,
            "/do",
            "task",
            "- [ ] Zapłacić \n",
            9,
        ),
        (
            "waiting",
            "- [ ] Odpisać Żanecie /czeka\n",
            0,
            "/czeka",
            "taskWaiting",
            "- [>] Odpisać Żanecie \n",
            16,
        ),
        (
            "cancelled",
            "- [/] Wizyta /anul u dentysty\n",
            0,
            "/anul",
            "taskCancelled",
            "- [-] Wizyta  u dentysty ❌ 2026-10-15\n",
            7,
        ),
        (
            "no status on a task",
            "- [/] Pisać raport /bez\n",
            0,
            "/bez",
            "taskNone",
            "- Pisać raport \n",
            13,
        ),
        (
            "no status on a done task",
            "- [x] Pranie ✅ 2026-10-01 /bez\n",
            0,
            "/bez",
            "taskNone",
            "- Pranie \n",
            7,
        ),
        (
            "no status on a plain item",
            "- Pisać /bez\n",
            0,
            "/bez",
            "taskNone",
            "- Pisać \n",
            6,
        ),
        (
            "no status on a paragraph",
            "Akapit /bez\n",
            0,
            "/bez",
            "taskNone",
            "Akapit \n",
            7,
        ),
        (
            "same status",
            "- [/] W toku /toku\n",
            0,
            "/toku",
            "taskDoing",
            "- [/] W toku \n",
            7,
        ),
        (
            "nested item",
            "- rodzic\n\t- dziecko /zad\n",
            1,
            "/zad",
            "task",
            "- rodzic\n\t- [ ] dziecko \n",
            8,
        ),
        (
            "numbered item",
            "1. pierwszy /zrob\n",
            0,
            "/zrob",
            "taskDone",
            "1. [x] pierwszy ✅ 2026-10-15\n",
            9,
        ),
        (
            "first line of a multi-line item",
            "- pierwsza /zrob\n  druga\n",
            0,
            "/zrob",
            "taskDone",
            "- [x] pierwsza ✅ 2026-10-15\n  druga\n",
            9,
        ),
        (
            "second line of a multi-line item",
            "- pierwsza\n  druga /zad\n",
            0,
            "/zad",
            "task",
            "- [ ] pierwsza\n  druga \n",
            15,
        ),
        (
            "Logseq todo to doing",
            "- TODO Zadzwonić /toku\n",
            0,
            "/toku",
            "taskDoing",
            "- DOING Zadzwonić \n",
            10,
        ),
        (
            "Logseq later to now",
            "- LATER Zadzwonić /toku\n",
            0,
            "/toku",
            "taskDoing",
            "- NOW Zadzwonić \n",
            10,
        ),
        (
            "Logseq waiting",
            "- TODO Paczka /czeka\n",
            0,
            "/czeka",
            "taskWaiting",
            "- WAITING Paczka \n",
            7,
        ),
        (
            "Logseq no status",
            "- DONE Paczka ✅ 2026-10-01 /bez\n",
            0,
            "/bez",
            "taskNone",
            "- Paczka \n",
            7,
        ),
        (
            "crlf kept",
            "- a\r\n- b /zad\r\n- c\r\n",
            1,
            "/zad",
            "task",
            "- a\r\n- [ ] b \r\n- c\r\n",
            2,
        ),
        ("empty block", "- /zad\n", 0, "/zad", "task", "- [ ] \n", 0),
    ];
    for &(name, content, row, typed, command, expected, cursor) in rows {
        let mut f = Fixture::new(content);
        let from = f.edit(row).find(typed).unwrap() as isize;
        let to = from + typed.len() as isize;
        f.page.start_editing(row as isize, to);
        let r = f.page.apply_slash_command(row as isize, from, to, command);
        assert_eq!(f.text(), expected, "{name}");
        assert_eq!(r.action, "", "{name}");
        // Still editing that block, the caret where the command was.
        assert_eq!(r.row, row as isize, "{name}");
        assert_eq!(f.page.editing_row(), row as isize, "{name}");
        let cursor = u8at(&f.edit(row), cursor) as isize;
        assert_eq!(f.page.cursor_position(), cursor, "{name}");
        assert_eq!(r.cursor, cursor, "{name}");
        // One undo step, the command's text back.
        f.page.undo();
        assert_eq!(f.text(), content, "{name}");
        f.page.redo();
        assert_eq!(f.text(), expected, "{name}");
    }
}

#[test]
fn task_status_slash_command_names() {
    assert_eq!(PageController::slash_task_status("task"), Some("todo"));
    assert_eq!(
        PageController::slash_task_status("taskDoing"),
        Some("doing")
    );
    assert_eq!(PageController::slash_task_status("taskDone"), Some("done"));
    assert_eq!(
        PageController::slash_task_status("taskWaiting"),
        Some("deferred")
    );
    assert_eq!(
        PageController::slash_task_status("taskCancelled"),
        Some("cancelled")
    );
    assert_eq!(PageController::slash_task_status("taskNone"), Some(""));
    assert_eq!(PageController::slash_task_status("reminder"), None);
    assert_eq!(PageController::slash_task_status(""), None);
    // Each of them is a command of the "/" menu.
    for id in [
        "task",
        "taskDoing",
        "taskDone",
        "taskWaiting",
        "taskCancelled",
        "taskNone",
    ] {
        assert!(blocktext::slash_command(id).is_some(), "{id}");
    }
}

#[test]
fn task_status_keeps_the_caret() {
    // The status menu / Ctrl+Enter while editing: the caret stays in its words when a date before
    // it goes or one after it comes.
    let mut f = Fixture::new("- [x] Kupić ✅ 2026-10-01 mleko\n");
    let at = u8at(&f.edit(0), 20);
    f.page.start_editing(0, at as isize); // after "mleko"'s "m"
    assert_eq!(&f.edit(0)[at..], "leko");
    f.page.set_task_status(0, "doing");
    assert_eq!(f.text(), "- [/] Kupić mleko\n");
    let caret = |f: &Fixture| f.edit(0)[f.page.cursor_position() as usize..].to_owned();
    assert_eq!(caret(&f), "leko");
    f.page.set_task_status(0, "done");
    assert_eq!(f.text(), "- [x] Kupić mleko ✅ 2026-10-15\n");
    assert_eq!(caret(&f), "leko ✅ 2026-10-15");
    f.page.set_task_status(0, "");
    assert_eq!(f.text(), "- Kupić mleko\n");
    assert_eq!(caret(&f), "leko");
    assert_eq!(f.page.editing_row(), 0);
    f.page.set_task_status(0, "bogus"); // nothing happens
    assert_eq!(f.text(), "- Kupić mleko\n");
}

// The task timer, dependencies and the status history in the editor: one undo step each, the
// subtask counter and the ⛔ chips in the rendered text.
#[test]
fn task_clock_and_dependencies() {
    let content = "- [ ] Rodzic\n  - [x] jeden\n  - [ ] dwa\n- [ ] Czeka\n";
    let mut f = Fixture::new(content);
    f.host.set_task_index(true); // (the C++ fake always has its index)
    assert!(
        f.html(0).replace("&nbsp;", " ").contains(" 1/2 "),
        "{}",
        f.html(0)
    );
    assert_eq!(f.page.task_info(0).progress_total, 2);
    assert!(!f.page.toggle_task_clock(1 + 99)); // no such row

    assert!(f.page.toggle_task_clock(3));
    assert_eq!(
        f.text(),
        format!("{content}  :LOGBOOK:\n  CLOCK: [2026-10-15 Thu 10:00:00]\n  :END:\n")
    );
    assert!(f.page.task_info(3).clock_running);
    assert!(
        f.html(3).replace("&nbsp;", " ").contains("⏱ od 10:00"),
        "{}",
        f.html(3)
    );
    // Another task's timer: the first one stops in the same step.
    f.page.set_now("2026-10-15 10:30");
    assert!(f.page.toggle_task_clock(0));
    assert!(
        f.text()
            .contains("CLOCK: [2026-10-15 Thu 10:00:00]--[2026-10-15 Thu 10:30:00] =>  00:30:00")
    );
    assert!(
        f.text().starts_with(
            "- [ ] Rodzic\n  :LOGBOOK:\n  CLOCK: [2026-10-15 Thu 10:30:00]\n  :END:\n"
        )
    );
    f.page.undo();
    assert_eq!(
        f.text(),
        format!("{content}  :LOGBOOK:\n  CLOCK: [2026-10-15 Thu 10:00:00]\n  :END:\n")
    );
    f.page.undo();
    assert_eq!(f.text(), content);

    // A dependency on a task of this page: an id for it, ⛔ for this one — one step.
    assert!(f.page.add_task_dependency(3, PAGE, 0));
    let text = f.text();
    let id: String = text[text.find("🆔 ").unwrap() + "🆔 ".len()..]
        .chars()
        .take(6)
        .collect();
    assert_eq!(id.len(), 6);
    assert!(f.text().contains(&format!("- [ ] Czeka ⛔ {id}\n")));
    assert!(!f.page.add_task_dependency(3, PAGE, 3)); // not on itself
    assert!(f.page.remove_task_dependency(3, &id));
    assert!(f.text().contains("- [ ] Czeka\n"));
    f.page.undo();
    f.page.undo();
    assert_eq!(f.text(), content);

    // On a task of another page; the chip shows it (once the index knows), a click opens it.
    f.host.set_file("Plan.md", "- [/] Zrobić plan 🆔 plan01\n");
    assert!(f.page.add_task_dependency(3, "Plan.md", 0));
    assert!(f.text().contains("- [ ] Czeka ⛔ plan01\n"));
    f.pump();
    assert!(
        f.html(3).replace("&nbsp;", " ").contains("⛔ Zrobić plan"),
        "{}",
        f.html(3)
    );
    assert_eq!(
        f.page.task_info(3).relations.get("blocked"),
        Some(&Value::Bool(true))
    );
    f.page.activate_link(3, "taskdep:plan01", false);
    assert_eq!(map_str(&f.host.last_route().unwrap().0, "path"), "Plan.md");
    assert_eq!(
        f.page.activate_link(3, "taskdep:nikt", false),
        LinkAction::NotFound {
            kind: "task",
            name: "nikt".into()
        }
    );
    let candidates = f.page.dependency_candidates(3, "plan", 30);
    assert_eq!(candidates.len(), 0); // already waited for
}

#[test]
fn task_status_history() {
    let mut f = Fixture::new("- TODO pisać raport\n");
    f.host.set_task_status_history(true);
    f.page.set_task_status(0, "doing");
    assert_eq!(
        f.text(),
        "- DOING pisać raport\n  :LOGBOOK:\n  CLOCK: [2026-10-15 Thu 10:00:00]\n  State \"DOING\"      from \"TODO\"       [2026-10-15 Thu 10:00]\n  :END:\n"
    );
    f.page.set_now("2026-10-15 10:45");
    f.page.toggle_task(0); // done, through the history
    assert!(f.text().starts_with("- DONE pisać raport"), "{}", f.text());
    assert!(
        f.text()
            .contains("--[2026-10-15 Thu 10:45:00] =>  00:45:00")
    );
    assert!(
        f.text()
            .contains("State \"DONE\"       from \"DOING\"      [2026-10-15 Thu 10:45]")
    );
    f.page.undo();
    assert!(f.text().starts_with("- DOING pisać raport\n"));
    // Off: as before.
    let mut g = Fixture::new("- [ ] a\n");
    g.page.set_task_status(0, "doing");
    assert_eq!(g.text(), "- [/] a\n");
}

#[test]
fn task_status_on_recurring_task() {
    // Done from a "/" command: the next occurrence goes above, in the same undo step as the status
    // and the command's removal; editing stays on the completed task.
    let recurring = "- [ ] Podlać kwiaty 📅 2026-10-15 🔁 every week /zrob\n";
    let completed = "- [ ] Podlać kwiaty 📅 2026-10-22 🔁 every week\n- [x] Podlać kwiaty 📅 2026-10-15 🔁 every week ✅ 2026-10-15\n";
    let mut f = Fixture::new(recurring);
    let from = f.edit(0).find("/zrob").unwrap() as isize;
    f.page.start_editing(0, from + 5);
    let r = f.page.apply_slash_command(0, from, from + 5, "taskDone");
    assert_eq!(f.text(), completed);
    assert_eq!(r.row, 1);
    assert_eq!(f.page.editing_row(), 1);
    assert_eq!(
        &f.edit(1)[f.page.cursor_position() as usize..],
        "✅ 2026-10-15"
    );
    f.page.undo();
    assert_eq!(f.text(), recurring);
    f.page.redo();
    assert_eq!(f.text(), completed);

    // The status menu: the same, one undo step; cancelled and no status make no new occurrence.
    let open = "- [/] Podlać kwiaty 📅 2026-10-15 🔁 every week\n";
    let mut m = Fixture::new(open);
    m.page.set_task_status(0, "done");
    assert_eq!(m.text(), completed);
    m.page.undo();
    assert_eq!(m.text(), open);
    m.page.set_task_status(0, "cancelled");
    assert_eq!(
        m.text(),
        "- [-] Podlać kwiaty 📅 2026-10-15 🔁 every week ❌ 2026-10-15\n"
    );
    m.page.set_task_status(0, "");
    assert_eq!(m.text(), "- Podlać kwiaty 📅 2026-10-15 🔁 every week\n");
    m.page.undo();
    assert_eq!(
        m.text(),
        "- [-] Podlać kwiaty 📅 2026-10-15 🔁 every week ❌ 2026-10-15\n"
    );
    // In another file (Tasks, the calendar, query results): the same text.
    m.host.set_now(NOW);
    m.host.set_file("Inna.md", open);
    assert!(m.page.set_task_status_at("Inna.md", 0, "done"));
    assert_eq!(m.host.file("Inna.md"), completed);
}

#[test]
fn no_status_here_and_elsewhere() {
    let rows: &[(&str, &str, isize, &str)] = &[
        ("todo", "- [ ] Kupić mleko\n", 0, "- Kupić mleko\n"),
        (
            "done date",
            "- [x] Zapłacić czynsz 📅 2026-10-10 ✅ 2026-10-09\n",
            0,
            "- Zapłacić czynsz 📅 2026-10-10\n",
        ),
        (
            "cancelled date inside",
            "- [-] Wizyta ❌ 2026-10-02 u dentysty\n",
            0,
            "- Wizyta u dentysty\n",
        ),
        (
            "date first",
            "- [x] ✅ 2026-10-14 Pranie\n",
            0,
            "- Pranie\n",
        ),
        (
            "logseq done",
            "- DONE Paczka ✅ 2026-10-01\n",
            0,
            "- Paczka\n",
        ),
        (
            "logseq planning",
            "- LATER Żurek\n  SCHEDULED: <2026-10-15 Thu>\n",
            0,
            "- Żurek\n  SCHEDULED: <2026-10-15 Thu>\n",
        ),
        (
            "block id, crlf",
            "- [/] a ^id1\r\n- b\r\n",
            0,
            "- a ^id1\r\n- b\r\n",
        ),
        (
            "nested",
            "- rodzic\n\t- [>] dziecko #ąę\n",
            1,
            "- rodzic\n\t- dziecko #ąę\n",
        ),
        (
            "numbered",
            "1. [ ] pierwszy\n2. drugi\n",
            0,
            "1. pierwszy\n2. drugi\n",
        ),
        (
            "date in code",
            "- [x] użyj `✅ 2026-01-01` ✅ 2026-10-01\n",
            0,
            "- użyj `✅ 2026-01-01`\n",
        ),
        (
            "continuation",
            "- [ ] a\n  szczegóły\n",
            0,
            "- a\n  szczegóły\n",
        ),
    ];
    for &(name, content, line, expected) in rows {
        // "No status" on this page (an editing command) and in another file writes the same text.
        let mut f = Fixture::new(content);
        f.host.set_file("Inna.md", content);
        assert!(f.page.set_task_status_at(PAGE, line, ""), "{name}");
        assert!(f.page.set_task_status_at("Inna.md", line, ""), "{name}");
        assert_eq!(f.text(), expected, "{name}");
        assert_eq!(f.host.file("Inna.md"), expected, "{name}");
        f.page.undo();
        assert_eq!(f.text(), content, "{name}");
    }
}

#[test]
fn tasks_elsewhere() {
    let mut f = Fixture::new("- [ ] Tutaj 📅 2026-10-20\n- zwykły\n");
    f.host.set_now(NOW);
    f.host.set_file("Zakupy.md", "- [ ] Mleko\n");
    // (The C++ checks queriesAvailable(): the Rust fake runs no queries, but sets tasks of other
    // files.)
    // This page: an editing command.
    assert!(f.page.toggle_task_at(PAGE, 0, "todo"));
    assert_eq!(
        f.text(),
        "- [x] Tutaj 📅 2026-10-20 ✅ 2026-10-15\n- zwykły\n"
    );
    assert!(!f.page.set_task_status_at(PAGE, 0, "done")); // already
    assert!(!f.page.set_task_status_at(PAGE, 1, "done")); // no task
    assert!(!f.page.set_task_status_at(PAGE, 0, "nonsense"));
    f.page.undo();
    assert!(f.text().starts_with("- [ ] Tutaj"));
    // Another file: through the host.
    assert!(f.page.toggle_task_at("Zakupy.md", 0, "todo"));
    assert_eq!(f.host.file("Zakupy.md"), "- [x] Mleko ✅ 2026-10-15\n");
    assert!(!f.page.toggle_task_at("Nie ma.md", 0, "todo"));
    // The status menu: any status, "" = no status (the marker goes), here and elsewhere.
    assert!(f.page.set_task_status_at("Zakupy.md", 0, "deferred"));
    assert_eq!(f.host.file("Zakupy.md"), "- [>] Mleko\n");
    assert!(f.page.set_task_status_at("Zakupy.md", 0, ""));
    assert_eq!(f.host.file("Zakupy.md"), "- Mleko\n");
    assert!(!f.page.set_task_status_at("Zakupy.md", 0, "")); // nothing left to remove
    assert!(f.page.set_task_status_at(PAGE, 0, ""));
    assert_eq!(f.text(), "- Tutaj 📅 2026-10-20\n- zwykły\n");
    assert!(!f.page.set_task_status_at(PAGE, 0, ""));
    f.page.undo();
    assert_eq!(f.text(), "- [ ] Tutaj 📅 2026-10-20\n- zwykły\n");
    assert_eq!(PageController::toggled_status("doing"), "done");
    assert_eq!(PageController::toggled_status("cancelled"), "todo");
    assert_eq!(PageController::toggled_status(""), "");
    // Locations: this page scrolls, others navigate.
    assert_eq!(
        f.page.open_location(PAGE, 1, false),
        LinkAction::ScrollTo { row: 1 }
    );
    assert_eq!(
        f.page.open_location("Zakupy.md", 0, false),
        LinkAction::None
    );
    let route = f.host.last_route().unwrap().0;
    assert_eq!(map_str(&route, "path"), "Zakupy.md");
    assert_eq!(route.get("line"), Some(&Value::Int(0)));
}
