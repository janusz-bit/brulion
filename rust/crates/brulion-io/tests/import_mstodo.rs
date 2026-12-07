//! The Microsoft To Do importer (`tst_io_import_mstodo.cpp`): Graph's todoTask fields as task
//! lines (status, importance, dates in the vault's zone, recurrence, reminders, categories), notes,
//! steps, links and attachments, the input shapes (Brulion's download bundle, Graph Explorer's
//! lists?$expand=tasks, one list's tasks, several files, a ZIP), paging that left tasks out, lists
//! and malformed input. The fixtures are synthetic, built from Microsoft Graph's todoTask /
//! todoTaskList documentation. (The C++ test runs in a system zone with DST; these importers never
//! read it.)

mod imp;

use brulion_io::InputFile;
use brulion_io::importer::{ImportOptions, ImportResult, run_import};
use brulion_io::importers::builtin_registry;
use imp::*;
use jiff::tz::TimeZone;
use serde_json::{Value as J, json};

const FRONTMATTER: &str = "---\nsource: Microsoft To Do\n---\n";

fn parse(text: &str) -> J {
    serde_json::from_str(text).expect("a fixture")
}

fn list(name: &str, tasks: J) -> J {
    list_of(name, tasks, "none")
}

fn list_of(name: &str, tasks: J, wellknown: &str) -> J {
    json!({
        "id": format!("AAMkAG{name}"),
        "displayName": name,
        "isOwner": true,
        "isShared": false,
        "wellknownListName": wellknown,
        "tasks": tasks,
    })
}

/// Brulion's download bundle (the mstodo module writes it).
fn bundle(lists: J) -> Vec<u8> {
    json!({
        "brulion": "mstodo-export",
        "version": 1,
        "exported": "2026-10-27T10:00:00Z",
        "lists": lists,
    })
    .to_string()
    .into_bytes()
}

/// Graph Explorer's `GET /me/todo/lists?$expand=tasks`.
fn explorer(lists: J, next_link: &str) -> Vec<u8> {
    let mut o = json!({
        "@odata.context": "https://graph.microsoft.com/v1.0/$metadata#users('x')/todo/lists(tasks())",
        "value": lists,
    });
    if !next_link.is_empty() {
        o["@odata.nextLink"] = json!(next_link);
    }
    o.to_string().into_bytes()
}

fn options_in(zone: &str) -> ImportOptions {
    ImportOptions {
        time_zone: TimeZone::get(zone).expect("a zone"),
        ..options("")
    }
}

fn import_tasks(tasks: J, zone: &str) -> ImportResult {
    let registry = builtin_registry();
    run_import(
        registry.by_id("mstodo").unwrap(),
        &[bytes(
            "Microsoft To Do.json",
            &bundle(json!([list("Zadania", tasks)])),
        )],
        &options_in(zone),
    )
}

fn import_warsaw(tasks: J) -> ImportResult {
    import_tasks(tasks, "Europe/Warsaw")
}

/// The page body without the frontmatter, without the final line break.
fn body_at(r: &ImportResult, path: &str) -> String {
    let mut text = text_at(r, path);
    if let Some(rest) = text.strip_prefix(FRONTMATTER) {
        text = rest.to_owned();
    }
    if text.ends_with('\n') {
        text.pop();
    }
    text
}

fn body(r: &ImportResult) -> String {
    body_at(r, "Zadania.md")
}

fn has_warning(r: &ImportResult, part: &str) -> bool {
    r.warnings.iter().any(|w| w.contains(part))
}

fn detected_id(files: &[InputFile]) -> Option<String> {
    builtin_registry()
        .detect_importer(files, false)
        .map(|i| i.id().to_owned())
}

fn import_mstodo(files: &[InputFile], options: &ImportOptions) -> ImportResult {
    let registry = builtin_registry();
    run_import(registry.by_id("mstodo").unwrap(), files, options)
}

#[test]
fn task_line() {
    let warsaw = "Europe/Warsaw";
    let new_york = "America/New_York";
    let rows: Vec<(&str, &str, &str, &str)> = vec![
        (
            "not started",
            r#"{"title": "Kupić mleko", "status": "notStarted", "importance": "normal"}"#,
            warsaw,
            "- [ ] Kupić mleko",
        ),
        (
            "in progress",
            r#"{"title": "Raport", "status": "inProgress"}"#,
            warsaw,
            "- [/] Raport",
        ),
        (
            "waiting on others",
            r#"{"title": "Odpowiedź Józefa", "status": "waitingOnOthers"}"#,
            warsaw,
            "- [>] Odpowiedź Józefa",
        ),
        (
            "deferred",
            r#"{"title": "Malowanie", "status": "deferred"}"#,
            warsaw,
            "- [>] Malowanie",
        ),
        (
            "unknown status",
            r#"{"title": "Coś", "status": "somethingNew"}"#,
            warsaw,
            "- [ ] Coś",
        ),
        // Completion is an instant: 22:30 UTC on 20 October is 00:30 on the 21st in Warsaw.
        (
            "completed",
            r#"{"title": "Zapłacić czynsz", "status": "completed", "completedDateTime": {"dateTime": "2026-10-20T22:30:00.0000000", "timeZone": "UTC"}}"#,
            warsaw,
            "- [x] Zapłacić czynsz ✅ 2026-10-21",
        ),
        // To Do keeps the day of the completion as midnight UTC: that day, also west of Greenwich
        // (and never before the due day).
        (
            "completed midnight UTC in New York",
            r#"{"title": "Bilety", "status": "completed", "dueDateTime": {"dateTime": "2026-10-27T00:00:00.0000000", "timeZone": "UTC"}, "completedDateTime": {"dateTime": "2026-10-27T00:00:00.0000000", "timeZone": "UTC"}}"#,
            new_york,
            "- [x] Bilety 📅 2026-10-27 ✅ 2026-10-27",
        ),
        (
            "completed midnight in Warsaw sent as UTC",
            r#"{"title": "Żurek", "status": "completed", "completedDateTime": {"dateTime": "2026-10-26T23:00:00.0000000", "timeZone": "UTC"}}"#,
            warsaw,
            "- [x] Żurek ✅ 2026-10-27",
        ),
        (
            "completed in the evening in New York",
            r#"{"title": "Raport", "status": "completed", "completedDateTime": {"dateTime": "2026-10-27T01:30:00.0000000", "timeZone": "UTC"}}"#,
            new_york,
            "- [x] Raport ✅ 2026-10-26",
        ),
        (
            "high",
            r#"{"title": "Pilne", "status": "notStarted", "importance": "high"}"#,
            warsaw,
            "- [ ] Pilne ⏫",
        ),
        (
            "low",
            r#"{"title": "Kiedyś", "status": "notStarted", "importance": "low"}"#,
            warsaw,
            "- [ ] Kiedyś 🔽",
        ),
        // A due day set in Warsaw comes back as midnight there, in UTC (the day before).
        (
            "due 22:00 UTC in Warsaw",
            r#"{"title": "Oddać książkę", "status": "notStarted", "dueDateTime": {"dateTime": "2026-10-19T22:00:00.0000000", "timeZone": "UTC"}}"#,
            warsaw,
            "- [ ] Oddać książkę 📅 2026-10-20",
        ),
        (
            "due 23:00 UTC in Warsaw after DST",
            r#"{"title": "Ząb", "dueDateTime": {"dateTime": "2026-10-26T23:00:00.0000000", "timeZone": "UTC"}}"#,
            warsaw,
            "- [ ] Ząb 📅 2026-10-27",
        ),
        (
            "due midnight in New York",
            r#"{"title": "Oddać książkę", "dueDateTime": {"dateTime": "2026-10-27T04:00:00.0000000", "timeZone": "UTC"}}"#,
            new_york,
            "- [ ] Oddać książkę 📅 2026-10-27",
        ),
        // A day saved as midnight UTC stays that day, also west of Greenwich.
        (
            "due midnight UTC in New York",
            r#"{"title": "Oddać książkę", "dueDateTime": {"dateTime": "2026-10-27T00:00:00.0000000", "timeZone": "UTC"}}"#,
            new_york,
            "- [ ] Oddać książkę 📅 2026-10-27",
        ),
        (
            "due in a Windows zone",
            r#"{"title": "Spotkanie", "dueDateTime": {"dateTime": "2026-10-27T00:00:00.0000000", "timeZone": "Central European Standard Time"}}"#,
            warsaw,
            "- [ ] Spotkanie 📅 2026-10-27",
        ),
        (
            "due in an IANA zone",
            r#"{"title": "Spotkanie", "dueDateTime": {"dateTime": "2026-10-27T00:00:00", "timeZone": "Europe/Warsaw"}}"#,
            warsaw,
            "- [ ] Spotkanie 📅 2026-10-27",
        ),
        (
            "start and created",
            r#"{"title": "Przeprowadzka", "createdDateTime": "2026-10-14T22:15:00.1234567Z", "startDateTime": {"dateTime": "2026-10-24T22:00:00.0000000", "timeZone": "UTC"}, "dueDateTime": {"dateTime": "2026-10-30T23:00:00.0000000", "timeZone": "UTC"}}"#,
            warsaw,
            "- [ ] Przeprowadzka ➕ 2026-10-15 🛫 2026-10-25 📅 2026-10-31",
        ),
        (
            "reminder",
            r#"{"title": "Zadzwonić do mamy", "status": "notStarted", "isReminderOn": true, "reminderDateTime": {"dateTime": "2026-10-20T07:00:00.0000000", "timeZone": "UTC"}}"#,
            warsaw,
            "- [ ] Zadzwonić do mamy ⏰ 2026-10-20 09:00",
        ),
        (
            "reminder in New York",
            r#"{"title": "Lot", "isReminderOn": true, "reminderDateTime": {"dateTime": "2026-10-27T00:00:00.0000000", "timeZone": "UTC"}}"#,
            new_york,
            "- [ ] Lot ⏰ 2026-10-26 20:00",
        ),
        (
            "reminder off",
            r#"{"title": "Bez przypomnienia", "isReminderOn": false, "reminderDateTime": {"dateTime": "2026-10-20T07:00:00.0000000", "timeZone": "UTC"}}"#,
            warsaw,
            "- [ ] Bez przypomnienia",
        ),
        (
            "reminder of a completed task",
            r#"{"title": "Już po", "status": "completed", "isReminderOn": true, "reminderDateTime": {"dateTime": "2026-10-20T07:00:00.0000000", "timeZone": "UTC"}, "completedDateTime": {"dateTime": "2026-10-19T10:00:00.0000000", "timeZone": "UTC"}}"#,
            warsaw,
            "- [x] Już po ✅ 2026-10-19",
        ),
        (
            "categories",
            r##"{"title": "Pranie", "categories": ["Praca domowa", "Zakupy/Spożywcze", "#źródła", "2026", ""]}"##,
            warsaw,
            "- [ ] Pranie #Praca-domowa #Zakupy/Spożywcze #źródła",
        ),
        (
            "empty title",
            r#"{"title": "  ", "status": "notStarted"}"#,
            warsaw,
            "- [ ] (no title)",
        ),
        (
            "title not a string",
            r#"{"title": 42, "status": "notStarted"}"#,
            warsaw,
            "- [ ] (no title)",
        ),
        (
            "multi-line title",
            r#"{"title": "Pierwsza\nDruga", "status": "notStarted"}"#,
            warsaw,
            "- [ ] Pierwsza Druga",
        ),
        (
            "everything",
            r#"{"title": "Wizyta u lekarza", "status": "notStarted", "importance": "high", "categories": ["Zdrowie"], "createdDateTime": "2026-10-14T08:00:00Z", "isReminderOn": true, "reminderDateTime": {"dateTime": "2026-10-21T06:30:00.0000000", "timeZone": "UTC"}, "dueDateTime": {"dateTime": "2026-10-20T22:00:00.0000000", "timeZone": "UTC"}}"#,
            warsaw,
            "- [ ] Wizyta u lekarza #Zdrowie ⏫ ➕ 2026-10-14 📅 2026-10-21 ⏰ 2026-10-21 08:30",
        ),
    ];
    for (name, task, zone, expected) in rows {
        let r = import_tasks(json!([parse(task)]), zone);
        assert_eq!(body(&r), expected, "{name}");
        assert!(r.warnings.is_empty(), "{name}: {}", r.warnings.join(" | "));
    }
}

#[test]
fn title_escaping() {
    let rows: [(&str, &str, &str); 5] = [
        (
            "dollars",
            "Bilet $10 i parking 5$",
            "Bilet $10 i parking 5$",
        ),
        ("tag sign", "Zadanie #1 na liście", "Zadanie #1 na liście"),
        (
            "wiki link",
            "Przeczytać [[nie link]]",
            "Przeczytać [[nie link]]",
        ),
        ("list marker", "- nie podpunkt", "- nie podpunkt"),
        ("emphasis", "*ważne* i **bardzo**", "*ważne* i **bardzo**"),
    ];
    for (name, title, shown) in rows {
        let r = import_warsaw(json!([{"title": title, "status": "notStarted"}]));
        let page = text_at(&r, "Zadania.md");
        // The editor shows the title as typed: nothing became a link, a tag, a formula or a list.
        assert!(!page.contains("[[nie link]]"), "{name}: {page}");
        assert_eq!(shown_text(&page, false), format!("☐ {shown}"), "{name}"); // the checkbox, then the title
        let b = body(&r);
        let lines: Vec<&str> = b.split('\n').collect();
        assert_eq!(lines.len(), 1, "{name}");
        assert!(lines[0].starts_with("- [ ] "), "{name}");
    }
}

#[test]
fn recurrence() {
    let range = r#""range": {"type": "noEnd", "startDate": "2026-10-20"}"#;
    let rows: Vec<(&str, String, &str, &str)> = vec![
        (
            "daily 2",
            format!(r#"{{"pattern": {{"type": "daily", "interval": 2}}, {range}}}"#),
            " 🔁 every 2 days",
            "",
        ),
        (
            "weekly mon fri",
            format!(
                r#"{{"pattern": {{"type": "weekly", "interval": 1, "daysOfWeek": ["friday", "monday"], "firstDayOfWeek": "sunday"}}, {range}}}"#
            ),
            " 🔁 every week on Monday, Friday",
            "",
        ),
        (
            "weekdays",
            format!(
                r#"{{"pattern": {{"type": "weekly", "interval": 1, "daysOfWeek": ["monday", "tuesday", "wednesday", "thursday", "friday"]}}, {range}}}"#
            ),
            " 🔁 every weekday",
            "",
        ),
        (
            "every 2 weeks on weekdays",
            format!(
                r#"{{"pattern": {{"type": "weekly", "interval": 2, "daysOfWeek": ["monday", "tuesday", "wednesday", "thursday", "friday"]}}, {range}}}"#
            ),
            " 🔁 every 2 weeks on Monday, Tuesday, Wednesday, Thursday, Friday",
            "",
        ),
        (
            "monthly 15",
            format!(
                r#"{{"pattern": {{"type": "absoluteMonthly", "interval": 1, "dayOfMonth": 15}}, {range}}}"#
            ),
            " 🔁 every month on the 15th",
            "",
        ),
        (
            "yearly",
            format!(
                r#"{{"pattern": {{"type": "absoluteYearly", "interval": 1, "dayOfMonth": 20, "month": 10}}, {range}}}"#
            ),
            " 🔁 every year",
            "",
        ),
        (
            "relative monthly",
            format!(
                r#"{{"pattern": {{"type": "relativeMonthly", "interval": 1, "daysOfWeek": ["tuesday"], "index": "second"}}, {range}}}"#
            ),
            "",
            "only the first occurrence",
        ),
        (
            "relative yearly",
            format!(
                r#"{{"pattern": {{"type": "relativeYearly", "interval": 1, "daysOfWeek": ["monday"], "index": "last", "month": 5}}, {range}}}"#
            ),
            "",
            "only the first occurrence",
        ),
        (
            "numbered",
            r#"{"pattern": {"type": "daily", "interval": 1}, "range": {"type": "numbered", "startDate": "2026-10-20", "numberOfOccurrences": 5}}"#.to_owned(),
            " 🔁 every day",
            "simplified",
        ),
        (
            "end date",
            r#"{"pattern": {"type": "weekly", "interval": 3, "daysOfWeek": ["sunday"]}, "range": {"type": "endDate", "startDate": "2026-10-20", "endDate": "2026-12-31"}}"#.to_owned(),
            " 🔁 every 3 weeks on Sunday",
            "simplified",
        ),
        ("no type", r#"{"pattern": {}}"#.to_owned(), "", ""),
    ];
    for (name, recurrence, expected, warning) in rows {
        let task = json!({
            "title": "Podlać kwiaty",
            "status": "notStarted",
            "dueDateTime": {"dateTime": "2026-10-19T22:00:00.0000000", "timeZone": "UTC"},
            "recurrence": parse(&recurrence),
        });
        let r = import_warsaw(json!([task]));
        assert_eq!(
            body(&r),
            format!("- [ ] Podlać kwiaty 📅 2026-10-20{expected}"),
            "{name}"
        );
        if warning.is_empty() {
            assert!(r.warnings.is_empty(), "{name}: {}", r.warnings.join(" | "));
        } else {
            assert!(
                has_warning(&r, warning),
                "{name}: {}",
                r.warnings.join(" | ")
            );
        }
    }
}

#[test]
fn recurrence_without_due_date() {
    // A series needs a date to repeat from: the range's start day.
    let r = import_warsaw(json!([parse(
        r#"{"title": "Śmieci", "recurrence": {"pattern": {"type": "weekly", "interval": 1, "daysOfWeek": ["wednesday"]}, "range": {"type": "noEnd", "startDate": "2026-10-21"}}}"#
    )]));
    assert_eq!(
        body(&r),
        "- [ ] Śmieci 📅 2026-10-21 🔁 every week on Wednesday"
    );
}

#[test]
fn notes() {
    let r = import_warsaw(json!([
        parse(
            r#"{"title": "Telefon", "body": {"contentType": "text", "content": "Zadzwonić do pani Józefy — źródło: ąćęłńóśźż\r\n\r\n# nie nagłówek\r\n- nie punkt\r\nBilet $10\r\nparking 5$\r\n"}}"#
        ),
        parse(r#"{"title": "Pusta notatka", "body": {"contentType": "text", "content": "\r\n"}}"#),
    ]));
    let text = body(&r);
    assert!(
        text.starts_with(
            "- [ ] Telefon\n  Zadzwonić do pani Józefy — źródło: ąćęłńóśźż\n\n  \\# nie nagłówek\n  \\- nie punkt\n"
        ),
        "{text}"
    );
    assert!(text.ends_with("\n- [ ] Pusta notatka"), "{text}");
    // The dollars of two lines do not pair into a formula.
    assert!(text.contains("\\$10"), "{text}");
    assert!(shown_text(&text_at(&r, "Zadania.md"), false).contains("Bilet $10"));
}

#[test]
fn html_notes() {
    let r = import_warsaw(json!([parse(
        r#"{"title": "Z Outlooka", "body": {"contentType": "html", "content": "<html><body><p>Proszę <b>pilnie</b> przejrzeć</p><ul><li>umowę</li><li>fakturę</li></ul><script>alert(1)</script></body></html>"}}"#
    )]));
    let text = body(&r);
    assert!(
        text.starts_with("- [ ] Z Outlooka\n  Proszę **pilnie** przejrzeć\n"),
        "{text}"
    );
    assert!(text.contains("  - umowę\n  - fakturę"), "{text}");
    assert!(!text.contains("alert"));
    assert!(!text.contains('<'));
}

#[test]
fn steps() {
    let r = import_warsaw(json!([parse(
        r#"{"title": "Wyjazd", "checklistItems": [{"displayName": "Spakować śpiwór", "isChecked": true, "checkedDateTime": "2026-10-18T10:00:00Z"},{"displayName": "Kupić bilety [[PKP]]", "isChecked": false},{"displayName": "", "isChecked": false}, 5]}"#
    )]));
    assert_eq!(
        body(&r),
        "- [ ] Wyjazd\n  - [x] Spakować śpiwór\n  - [ ] Kupić bilety \\[\\[PKP\\]\\]"
    );
}

#[test]
fn steps_of_a_completed_task() {
    // To Do completes a task with steps still unchecked: they are closed (cancelled), not left as
    // open tasks under a done one.
    let r = import_warsaw(json!([parse(
        r#"{"title": "Wyjazd", "status": "completed", "checklistItems": [{"displayName": "Spakować śpiwór", "isChecked": true},{"displayName": "Kupić bilety", "isChecked": false}]}"#
    )]));
    assert_eq!(
        body(&r),
        "- [x] Wyjazd\n  - [x] Spakować śpiwór\n  - [-] Kupić bilety"
    );
}

#[test]
fn links() {
    let r = import_warsaw(json!([parse(
        r#"{"title": "Przeczytać", "linkedResources": [{"webUrl": "https://example.com/artykuł o pogodzie", "displayName": "Artykuł [pogoda]", "applicationName": "Edge"},{"webUrl": "https://outlook.live.com/mail/0/inbox/id/AAQk%3D", "applicationName": "Outlook"},{"webUrl": "javascript:alert(1)", "displayName": "Zły link"},{"displayName": "Bez adresu"}, {}]}"#
    )]));
    assert_eq!(
        body(&r),
        "- [ ] Przeczytać\n  - [Artykuł \\[pogoda\\]](https://example.com/artykuł%20o%20pogodzie)\n  - <https://outlook.live.com/mail/0/inbox/id/AAQk%3D>\n  - Zły link\n  - Bez adresu"
    );
}

#[test]
fn attachments() {
    let pdf = "%PDF-1.4 źródło".as_bytes();
    let png = b"\x89PNG\r\n\x1a\n";
    let task = format!(
        r##"{{"title": "Faktura", "hasAttachments": true, "attachments": [{{"@odata.type": "#microsoft.graph.taskFileAttachment", "name": "Faktura październik.pdf", "contentType": "application/pdf", "size": 20, "contentBytes": "{}"}},{{"name": "", "contentType": "image/png", "contentBytes": "{}"}},{{"name": "zepsuty.txt", "contentBytes": "to nie jest base64!"}}]}}"##,
        brulion_qt::base64::encode(pdf),
        brulion_qt::base64::encode(png)
    );
    let r = import_warsaw(json!([parse(&task)]));
    assert_eq!(
        body(&r),
        "- [ ] Faktura\n  - ![[assets/Microsoft To Do/Faktura październik.pdf]]\n  - ![[assets/Microsoft To Do/attachment.png]]"
    );
    assert_eq!(
        file_at(&r, "assets/Microsoft To Do/Faktura październik.pdf")
            .unwrap()
            .data,
        pdf
    );
    assert_eq!(
        file_at(&r, "assets/Microsoft To Do/attachment.png")
            .unwrap()
            .data,
        png
    );
    assert!(
        has_warning(&r, "could not be read"),
        "{}",
        r.warnings.join(" | ")
    );
}

#[test]
fn attachment_too_large() {
    let r = import_warsaw(json!([parse(
        r#"{"title": "Film", "hasAttachments": true, "attachments": [{"name": "film.mp4", "size": 40000000, "contentBytes": "AAAA"}]}"#
    )]));
    assert_eq!(body(&r), "- [ ] Film");
    assert_eq!(paths_of(&r), ["Zadania.md"]);
    assert!(has_warning(&r, "25 MB"), "{}", r.warnings.join(" | "));
}

#[test]
fn attachments_not_in_file() {
    // Graph Explorer's $expand=tasks has no attachments, only hasAttachments.
    let tasks = json!([
        parse(r#"{"title": "Skan", "hasAttachments": true}"#),
        parse(r#"{"title": "Drugi skan", "hasAttachments": true}"#),
    ]);
    let r = import_mstodo(
        &[bytes(
            "response.json",
            &explorer(json!([list("Zadania", tasks.clone())]), ""),
        )],
        &options(""),
    );
    assert_eq!(body(&r), "- [ ] Skan\n- [ ] Drugi skan");
    assert_eq!(r.warnings.len(), 1);
    assert!(r.warnings[0].contains("attachments that are not in this file"));

    // In the download's bundle the download itself said what it could not get: no advice to sign
    // in, which the user just did.
    let own = import_warsaw(tasks);
    assert_eq!(body(&own), "- [ ] Skan\n- [ ] Drugi skan");
    assert!(own.warnings.is_empty(), "{}", own.warnings.join(" | "));
}

#[test]
fn shapes() {
    let zakupy = json!([parse(
        r#"{"title": "Chleb", "status": "notStarted", "importance": "normal"}"#
    )]);
    let praca = json!([parse(
        r#"{"title": "Raport", "status": "inProgress", "importance": "high"}"#
    )]);
    let lists = json!([list("Zakupy", zakupy.clone()), list("Praca", praca.clone())]);
    let one_list = json!({
        "@odata.context": "https://graph.microsoft.com/v1.0/$metadata#users('x')/todo/lists('AAMk')/tasks",
        "value": zakupy,
    })
    .to_string()
    .into_bytes();
    let bare = json!({"value": praca.clone()}).to_string().into_bytes();
    let rows: Vec<(&str, Vec<InputFile>, Vec<&str>)> = vec![
        (
            "bundle",
            vec![bytes("Microsoft To Do.json", &bundle(lists.clone()))],
            vec!["Praca.md", "Zakupy.md"],
        ),
        (
            "graph explorer",
            vec![bytes("response.json", &explorer(lists, ""))],
            vec!["Praca.md", "Zakupy.md"],
        ),
        (
            "one list's tasks",
            vec![bytes("Domowe sprawy.json", &one_list)],
            vec!["Domowe sprawy.md"],
        ),
        (
            "tasks without context",
            vec![bytes("Praca.json", &bare)],
            vec!["Praca.md"],
        ),
        (
            "several files",
            vec![
                bytes("Zakupy.json", &one_list),
                bytes(
                    "inne.json",
                    &explorer(json!([list("Praca", praca.clone())]), ""),
                ),
            ],
            vec!["Praca.md", "Zakupy.md"],
        ),
        (
            "zip",
            vec![zip(
                "To Do.zip",
                &[
                    entry("eksport/Zakupy.json", &one_list),
                    entry(
                        "eksport/listy.json",
                        &explorer(json!([list("Praca", praca)]), ""),
                    ),
                    entry("eksport/logo.png", b"\x89PNG"),
                ],
            )],
            vec!["Praca.md", "Zakupy.md"],
        ),
    ];
    for (name, files, pages) in rows {
        assert_eq!(detected_id(&files).as_deref(), Some("mstodo"), "{name}");
        let r = import_mstodo(&files, &options(""));
        assert_eq!(paths_of(&r), pages, "{name}");
        assert!(r.warnings.is_empty(), "{name}: {}", r.warnings.join(" | "));
        for page in &pages {
            let text = text_at(&r, page);
            assert!(
                text.starts_with(&format!("{FRONTMATTER}- [")),
                "{name}: {text}"
            );
        }
    }
}

#[test]
fn next_link() {
    let tasks = json!([parse(r#"{"title": "Pierwsze", "status": "notStarted"}"#)]);
    let mut paged = list("Duża lista", tasks.clone());
    paged["tasks@odata.nextLink"] =
        json!("https://graph.microsoft.com/v1.0/me/todo/lists/x/tasks?$skip=10");
    for data in [
        explorer(json!([paged]), ""),
        explorer(
            json!([list("Duża lista", tasks)]),
            "https://graph.microsoft.com/v1.0/me/todo/lists?$skiptoken=x",
        ),
    ] {
        let r = import_mstodo(&[bytes("lists.json", &data)], &options(""));
        assert_eq!(paths_of(&r), ["Duża lista.md"]);
        assert_eq!(r.warnings.len(), 1);
        assert!(r.warnings[0].contains("export is incomplete"));
        assert!(r.warnings[0].contains("Sign in to Microsoft"));
    }
}

#[test]
fn next_link_by_shape() {
    let tasks = json!([parse(r#"{"title": "Pierwsze", "status": "notStarted"}"#)]);
    let mut cut = list("Duża lista", tasks.clone());
    cut["tasks@odata.nextLink"] = json!("(not downloaded)");
    // The download stopped at its task limit: the lists after it have no task at all.
    let mut after = list("Następna", json!([]));
    after["tasks@odata.nextLink"] = json!("(not downloaded)");
    let one_list = json!({
        "@odata.context": "https://graph.microsoft.com/v1.0/$metadata#users('x')/todo/lists('AAMk')/tasks",
        "@odata.nextLink": "https://graph.microsoft.com/v1.0/me/todo/lists/AAMk/tasks?$skip=10",
        "value": tasks,
    })
    .to_string()
    .into_bytes();
    let rows: Vec<(&str, Vec<u8>, &str, &str)> = vec![
        (
            "download",
            bundle(json!([cut, after])),
            "download is incomplete",
            "Sign in",
        ),
        (
            "one list's tasks",
            one_list,
            "only the first tasks of the list",
            "export each list separately",
        ),
    ];
    for (name, data, warning, not_in_warning) in rows {
        let r = import_mstodo(&[bytes("Duża lista.json", &data)], &options(""));
        assert_eq!(paths_of(&r), ["Duża lista.md"], "{name}");
        // No "empty list" for a list that was cut off.
        assert_eq!(r.warnings.len(), 1, "{name}");
        assert!(r.warnings[0].contains(warning), "{name}: {}", r.warnings[0]);
        assert!(
            !r.warnings[0].contains(not_in_warning),
            "{name}: {}",
            r.warnings[0]
        );
    }
}

#[test]
fn lists() {
    let one = json!([parse(r#"{"title": "A"}"#)]);
    let order = json!([
        parse(
            r#"{"title": "Zrobione dawno", "status": "completed", "completedDateTime": {"dateTime": "2026-10-01T10:00:00.0000000", "timeZone": "UTC"}}"#
        ),
        parse(r#"{"title": "Pierwsze otwarte", "status": "notStarted"}"#),
        parse(
            r#"{"title": "Zrobione wczoraj", "status": "completed", "completedDateTime": {"dateTime": "2026-10-26T10:00:00.0000000", "timeZone": "UTC"}}"#
        ),
        parse(r#"{"title": "Zrobione bez daty", "status": "completed"}"#),
        parse(r#"{"title": "Drugie otwarte", "status": "inProgress"}"#),
    ]);
    let o = with_existing(
        options("Import/Microsoft To Do"),
        &["Import/Microsoft To Do/Zakupy.md"],
    );
    let r = import_mstodo(
        &[bytes(
            "Microsoft To Do.json",
            &bundle(json!([
                list_of("Zadania", order, "defaultList"),
                list("Zadania", one.clone()),
                list("Dom/Ogród: plan", one.clone()),
                list("Pusta", json!([])),
                list("Druga pusta", json!([])),
                list("Zakupy", one.clone()),
                list_of("Oflagowana poczta e-mail", one.clone(), "flaggedEmails"),
                list("", one),
            ])),
        )],
        &o,
    );
    assert_eq!(
        paths_of(&r),
        [
            "Import/Microsoft To Do/Dom Ogród plan.md",
            "Import/Microsoft To Do/Microsoft To Do.md",
            "Import/Microsoft To Do/Oflagowana poczta e-mail.md",
            "Import/Microsoft To Do/Zadania 2.md",
            "Import/Microsoft To Do/Zadania.md",
            "Import/Microsoft To Do/Zakupy 2.md"
        ]
    );
    assert_eq!(
        body_at(&r, "Import/Microsoft To Do/Zadania.md"),
        "- [ ] Pierwsze otwarte\n- [/] Drugie otwarte\n- [x] Zrobione wczoraj ✅ 2026-10-26\n- [x] Zrobione dawno ✅ 2026-10-01\n- [x] Zrobione bez daty"
    );
    // A name a file cannot hold keeps its title as an alias.
    assert!(
        text_at(&r, "Import/Microsoft To Do/Dom Ogród plan.md").contains("Dom/Ogród: plan"),
        "{}",
        text_at(&r, "Import/Microsoft To Do/Dom Ogród plan.md")
    );
    assert!(
        has_warning(&r, "2 empty list"),
        "{}",
        r.warnings.join(" | ")
    );
}

#[test]
fn malformed() {
    let daty = |task: &str| bundle(json!([list("Daty", json!([parse(task)]))]));
    let rows: Vec<(&str, Vec<u8>, Vec<&str>, &str)> = vec![
        ("not json", b"{\"value\": [".to_vec(), vec![], "not valid JSON"),
        (
            "json array",
            b"[{\"title\": \"x\", \"status\": \"notStarted\"}]".to_vec(),
            vec![],
            "not a Microsoft To Do export",
        ),
        (
            "value not an array",
            "{\"@odata.context\": \"…/todo/lists\", \"value\": 5}".as_bytes().to_vec(),
            vec![],
            "",
        ),
        (
            "tasks of wrong types",
            b"{\"brulion\": \"mstodo-export\", \"lists\": [{\"displayName\": \"Lista\", \"tasks\": [5, \"x\", null, {\"title\": [1], \"status\": 7, \"importance\": {}, \"categories\": \"a\", \"checklistItems\": {}, \"linkedResources\": 3, \"body\": \"tekst\", \"recurrence\": 1, \"dueDateTime\": 5}]}, 7, \"x\"]}".to_vec(),
            vec!["Lista.md"],
            "could not be read",
        ),
        (
            "garbage date",
            daty(r#"{"title": "A", "dueDateTime": {"dateTime": "jutro", "timeZone": "UTC"}}"#),
            vec!["Daty.md"],
            "could not be read",
        ),
        (
            "year one is no date",
            daty(r#"{"title": "A", "dueDateTime": {"dateTime": "0001-01-01T00:00:00", "timeZone": "UTC"}}"#),
            vec!["Daty.md"],
            "",
        ),
        (
            "unknown zone",
            daty(r#"{"title": "A", "dueDateTime": {"dateTime": "2026-10-27T00:00:00", "timeZone": "Mars Standard Time"}}"#),
            vec!["Daty.md"],
            "time zones",
        ),
    ];
    for (name, data, pages, warning) in rows {
        let r = import_mstodo(&[bytes("dane.json", &data)], &options(""));
        assert_eq!(paths_of(&r), pages, "{name}");
        if !warning.is_empty() {
            assert!(
                has_warning(&r, warning),
                "{name}: {}",
                r.warnings.join(" | ")
            );
        }
    }
}

#[test]
fn unknown_zone_keeps_the_date() {
    let r = import_warsaw(json!([parse(
        r#"{"title": "Marsjańskie", "dueDateTime": {"dateTime": "2026-10-27T00:00:00", "timeZone": "Mars Standard Time"}}"#
    )]));
    assert_eq!(body(&r), "- [ ] Marsjańskie 📅 2026-10-27");
}
