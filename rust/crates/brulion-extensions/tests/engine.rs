//! The Luau engine of extensions (`tst_extensions_engine.cpp`): loading, commands, views and their
//! actions, questions that suspend a call, errors with lines, permissions, the sandbox, and the
//! time, memory and stack limits a script cannot catch.

mod common;

use std::time::Instant;

use brulion_extensions::{
    DataValue, Limits, QuestionLimits, Status, Variant, VariantExt, VariantMap, resolved_data,
    vmap, vtext,
};
use common::{ROOMY, TIME_LIMITED, ctx, ext, first_line, fixture, load_ok, run_ok};

fn text(s: &str) -> Variant {
    vtext(s)
}

fn texts(items: &[&str]) -> Variant {
    Variant::List(items.iter().map(|s| text(s)).collect())
}

fn int(n: i64) -> Variant {
    Variant::Int(n)
}

#[test]
fn commands_and_labels() {
    let f = fixture();
    let r = f.engine.load(&ext(
        "zadania",
        r#"
            brulion.command("z-zaznaczenia", function(ctx)
                local out = {}
                for _, line in ctx.selection:split("\n") do
                    if line ~= "" then table.insert(out, `- [ ] {line}`) end
                end
                return table.concat(out, "\n")
            end, { label = "Zadania: z zaznaczenia" })
            brulion.command("bez-etykiety", function() return 42 end)
        "#,
        true,
    ));
    assert!(r.ok(), "{}", r.error);
    let commands = f.engine.commands();
    assert_eq!(commands.len(), 2);
    assert_eq!(commands[0].name, "bez-etykiety");
    assert_eq!(commands[0].label, "bez-etykiety");
    assert_eq!(commands[1].label, "Zadania: z zaznaczenia");
    let c = f.engine.run_command(
        "zadania",
        "z-zaznaczenia",
        &ctx([("selection", text("mleko\nchleb żytni"))]),
    );
    assert!(c.ok());
    assert_eq!(c.value.to_qstring(), "- [ ] mleko\n- [ ] chleb żytni");
    let c = f
        .engine
        .run_command("zadania", "bez-etykiety", &VariantMap::new());
    assert_eq!(c.value.to_i64(), 42);
    assert_eq!(
        f.engine
            .run_command("zadania", "nie-ma", &VariantMap::new())
            .status,
        Status::NotFound
    );
    assert_eq!(
        f.engine
            .run_command("inne", "z-zaznaczenia", &VariantMap::new())
            .status,
        Status::NotFound
    );
    assert!(commands[0].palette && commands[1].palette);
}

#[test]
fn commands_the_palette_does_not_offer() {
    // palette = false: the app or a view's button runs it, the palette does not list it; any other
    // value of it (true, a text) changes nothing.
    let f = fixture();
    load_ok(
        &f.engine,
        &ext(
            "czat",
            r#"
            brulion.command("tura", function(ctx) return #ctx.messages end, { label = "Tura", palette = false })
            brulion.command("jawne", function() return 1 end, { palette = true })
            brulion.command("tekst", function() return 1 end, { palette = "nie" })
        "#,
            true,
        ),
    );
    let commands = f.engine.commands();
    assert_eq!(commands.len(), 3);
    assert_eq!(commands[0].name, "jawne");
    assert!(commands[0].palette);
    assert!(commands[1].palette);
    assert_eq!(commands[2].name, "tura");
    assert!(!commands[2].palette);
    assert_eq!(commands[2].label, "Tura");
    let messages = Variant::List(vec![vmap([
        ("role", text("user")),
        ("content", text("Cześć")),
    ])]);
    let r = f
        .engine
        .run_command("czat", "tura", &ctx([("messages", messages)]));
    assert_eq!(r.value.to_i64(), 1);
}

#[test]
fn chat_partners() {
    // chat = true: a partner of the AI chat — not in the palette unless palette = true says so.
    let f = fixture();
    load_ok(
        &f.engine,
        &ext(
            "pirat",
            r#"
            brulion.command("rozmowa", function(ctx) return "Ahoj! " .. ctx.messages[#ctx.messages].content end,
                { label = "Pirat", chat = true })
            brulion.command("widoczny", function() return 1 end, { chat = true, palette = true })
            brulion.command("zwykly", function() return 1 end, { chat = false })
        "#,
            true,
        ),
    );
    let commands = f.engine.commands();
    assert_eq!(commands.len(), 3);
    assert_eq!(commands[0].name, "rozmowa");
    assert!(commands[0].chat);
    assert!(!commands[0].palette);
    assert_eq!(commands[0].label, "Pirat");
    assert!(commands[1].chat);
    assert!(commands[1].palette);
    assert!(!commands[2].chat);
    assert!(commands[2].palette);
    let messages = Variant::List(vec![vmap([
        ("role", text("user")),
        ("content", text("Co słychać?")),
    ])]);
    let r = f
        .engine
        .run_command("pirat", "rozmowa", &ctx([("messages", messages)]));
    assert_eq!(r.value.to_qstring(), "Ahoj! Co słychać?");
}

#[test]
fn status_says_what_a_call_does() {
    let f = fixture();
    load_ok(
        &f.engine,
        &ext(
            "agent",
            r#"
            brulion.command("pracuj", function()
                brulion.status("Szukam   w\nnotatkach: „żółw”…")
                brulion.status("")
                brulion.status()
                brulion.status(string.rep("ą", 400))
                return "gotowe"
            end)
            brulion.command("zle", function() brulion.status(42) end)
        "#,
            true,
        ),
    );
    let r = run_ok(&f.engine, "agent", "pracuj");
    assert_eq!(r.value.to_qstring(), "gotowe");
    // Whitespace made single, at most 300 characters; "" and nil clear it.
    let host = f.host.borrow();
    assert_eq!(host.statuses.len(), 4);
    assert_eq!(host.statuses[0], "agent: Szukam w notatkach: „żółw”…");
    assert_eq!(host.statuses[1], "agent: ");
    assert_eq!(host.statuses[2], "agent: ");
    assert_eq!(host.statuses[3], format!("agent: {}", "ą".repeat(300)));
    drop(host);
    let bad = f.engine.run_command("agent", "zle", &VariantMap::new());
    assert_eq!(bad.status, Status::Error);
    assert!(bad.error.contains("brulion.status"), "{}", bad.error);
}

#[test]
fn reload_replaces_registrations() {
    let f = fixture();
    load_ok(
        &f.engine,
        &ext(
            "r",
            r#"brulion.command("wersja", function() return "v1" end)
                                              brulion.command("stara", function() return 1 end)"#,
            true,
        ),
    );
    load_ok(
        &f.engine,
        &ext(
            "r",
            r#"brulion.command("wersja", function() return "v2" end)"#,
            true,
        ),
    );
    assert_eq!(
        f.engine
            .run_command("r", "wersja", &VariantMap::new())
            .value
            .to_qstring(),
        "v2"
    );
    assert_eq!(
        f.engine
            .run_command("r", "stara", &VariantMap::new())
            .status,
        Status::NotFound
    );
    // a failed load leaves nothing registered
    let bad = f.engine.load(&ext(
        "r",
        "brulion.command(\"x\", function() end)\nerror(\"nie\")",
        true,
    ));
    assert_eq!(bad.status, Status::Error);
    assert!(f.engine.commands().is_empty());
    assert!(!f.engine.extensions().contains(&"r".to_string()));
}

#[test]
fn errors_name_the_line() {
    let f = fixture();
    let mut r = f.engine.load(&ext(
        "składnia",
        "local a = 1\nlocal b2 = 2\nlocal = 3\n",
        true,
    ));
    assert_eq!(r.status, Status::Error);
    assert!(r.error.starts_with("składnia:3:"), "{}", r.error);
    load_ok(
        &f.engine,
        &ext(
            "błąd",
            "brulion.command(\"x\", function()\n  local a = 1\n  local c = 2\n  nieistniejaca()\nend)",
            true,
        ),
    );
    r = f.engine.run_command("błąd", "x", &VariantMap::new());
    assert_eq!(r.status, Status::Error);
    assert!(r.error.starts_with("błąd:4:"), "{}", r.error);
    // host errors carry the caller's line
    load_ok(
        &f.engine,
        &ext(
            "daty",
            "brulion.command(\"x\", function()\n  return brulion.daysBetween(brulion.today(), \"jutro\")\nend)",
            true,
        ),
    );
    r = f.engine.run_command("daty", "x", &VariantMap::new());
    assert!(
        r.error
            .starts_with("daty:2: brulion.daysBetween: invalid date: 2026-11-11 / jutro"),
        "{}",
        r.error
    );
    // wrong arguments are script errors, not crashes
    load_ok(
        &f.engine,
        &ext(
            "arg",
            "brulion.command(\"x\", function() return brulion.read(42) end)",
            true,
        ),
    );
    r = f.engine.run_command("arg", "x", &VariantMap::new());
    assert!(
        r.error
            .contains("brulion.read: argument 1 must be a string, not number"),
        "{}",
        r.error
    );
}

#[test]
fn questions_suspend_the_call() {
    let f = fixture();
    load_ok(
        &f.engine,
        &ext(
            "q",
            r#"
            brulion.command("nowa", function()
                local name = brulion.ask("Nazwa strony?")
                if name == "" then return "anulowano" end
                local kind = brulion.choose("Rodzaj?", { "zwykła", "plan" })
                if kind == nil then return "bez rodzaju" end
                local form = brulion.form("Szczegóły", { { key = "n", label = "Ile", kind = "number", value = 3, step = 1 } })
                brulion.write(name, `# {name} ({kind}, {form and form.n})`)
                return "utworzono: " .. name
            end)
        "#,
            true,
        ),
    );
    let none = VariantMap::new();
    let mut r = f.engine.run_command("q", "nowa", &none);
    assert_eq!(r.status, Status::Suspended);
    assert_eq!(r.value.get("kind").to_qstring(), "ask");
    assert_eq!(r.value.get("prompt").to_qstring(), "Nazwa strony?");
    assert!(f.engine.is_waiting());
    r = f.engine.resume(&text("Łąki"));
    assert_eq!(r.status, Status::Suspended);
    assert_eq!(r.value.get("kind").to_qstring(), "choose");
    assert_eq!(
        r.value.get("options").to_string_list(),
        vec!["zwykła", "plan"]
    );
    r = f.engine.resume(&text("plan"));
    assert_eq!(r.status, Status::Suspended);
    let form = r.value.clone();
    assert_eq!(form.get("kind").to_qstring(), "form");
    assert_eq!(form.get("fields").to_list()[0].get("value").to_i64(), 3);
    r = f.engine.resume(&vmap([("n", int(5))]));
    assert!(r.ok(), "{}", r.error);
    assert_eq!(r.value.to_qstring(), "utworzono: Łąki");
    assert_eq!(
        f.host.borrow().pages_by_name.get("Łąki").unwrap(),
        "# Łąki (plan, 5)"
    );
    assert!(!f.engine.is_waiting());

    // choose cancelled: nil
    f.engine.run_command("q", "nowa", &none);
    f.engine.resume(&text("Inna"));
    r = f.engine.resume(&Variant::Null);
    assert_eq!(r.value.to_qstring(), "bez rodzaju");

    // a new call abandons the waiting one; resume without a question is an error
    assert_eq!(
        f.engine.run_command("q", "nowa", &none).status,
        Status::Suspended
    );
    f.engine.cancel();
    assert!(!f.engine.is_waiting());
    assert_eq!(f.engine.resume(&text("x")).status, Status::Error);
}

#[test]
fn questions_refused_where_they_cannot_wait() {
    // at load time and inside a coroutine of the script
    let f = fixture();
    let mut r = f.engine.load(&ext("q1", "brulion.ask(\"teraz?\")", true));
    assert_eq!(r.status, Status::Error);
    load_ok(
        &f.engine,
        &ext(
            "q2",
            r#"
            brulion.command("x", function()
                local co = coroutine.create(function() return brulion.ask("w korutynie?") end)
                local ok, err = coroutine.resume(co)
                return tostring(err)
            end)
        "#,
            true,
        ),
    );
    r = run_ok(&f.engine, "q2", "x");
    assert!(
        r.value
            .to_qstring()
            .contains("cannot wait for an answer here"),
        "{}",
        r.value.to_qstring()
    );
}

#[test]
fn permissions() {
    let f = fixture();
    load_ok(
        &f.engine,
        &ext(
            "tylko-odczyt",
            r#"
            brulion.command("próba", function()
                local ok, err = pcall(brulion.write, "Hack", "x")
                local ok2, err2 = pcall(brulion.replaceBlock, "A.md#L1@0", "x")
                local ok3, err3 = pcall(brulion.appendToJournal, "2026-11-11", "x")
                return { tostring(err), tostring(err2), tostring(err3), ok or ok2 or ok3 }
            end)
        "#,
            false,
        ),
    );
    let r = run_ok(&f.engine, "tylko-odczyt", "próba").value.to_list();
    assert!(
        r[0].to_qstring()
            .ends_with("brulion.write: permission denied: write"),
        "{}",
        r[0].to_qstring()
    );
    assert!(
        r[1].to_qstring()
            .ends_with("brulion.replaceBlock: permission denied: write")
    );
    assert!(
        r[2].to_qstring()
            .ends_with("brulion.appendToJournal: permission denied: write")
    );
    assert_eq!(r[3], Variant::Bool(false));
    assert!(!f.host.borrow().pages_by_name.contains_key("Hack"));
}

#[test]
fn views_and_actions() {
    let f = fixture();
    f.host
        .borrow_mut()
        .pages_by_name
        .insert("Lista".into(), "- jeden\n- dwa".into());
    load_ok(
        &f.engine,
        &ext(
            "v",
            r#"
            brulion.view("lista", function(params)
                local rows = {}
                for _, block in brulion.blocks({ page = params.page }) do
                    table.insert(rows, brulion.ui.row({ brulion.ui.check(false, "odhacz", { ref = block.ref, text = block.text }),
                                                  brulion.ui.text(block.text) }))
                end
                table.insert(rows, brulion.ui.stepper({ value = 2.5, step = 2.5, unit = "kg", action = "waga" }))
                table.insert(rows, brulion.ui.open("Wszystko", "lista", {}))
                table.insert(rows, brulion.ui.run("Zacznij", "start"))
                return brulion.ui.column(rows)
            end, {
                odhacz = function(args) brulion.replaceBlock(args.ref, args.text, "x") end,
                waga = function(args) brulion.log(`waga {args.value}`) end,
            })
        "#,
            true,
        ),
    );
    assert_eq!(f.engine.views().len(), 1);
    assert_eq!(f.engine.views()[0].actions, vec!["odhacz", "waga"]);
    let r = f
        .engine
        .render("v", "lista", &ctx([("page", text("Lista"))]));
    assert!(r.ok(), "{}", r.error);
    let root = r.value.clone();
    assert_eq!(root.get("type").to_qstring(), "column");
    let children = root.get("children").to_list();
    assert_eq!(children.len(), 5);
    let check = children[0].get("children").to_list()[0].clone();
    assert_eq!(check.get("type").to_qstring(), "check");
    assert_eq!(check.get("action").to_qstring(), "odhacz");
    assert_eq!(children[2].get("value").to_f64(), 2.5);
    assert_eq!(children[3].get("type").to_qstring(), "open");
    assert_eq!(children[4].get("command").to_qstring(), "start");

    let mut a = f
        .engine
        .act("v", "lista", "odhacz", &check.get("args").to_map());
    assert!(a.ok(), "{}", a.error);
    assert_eq!(f.host.borrow().last_replace, "jeden|x");
    assert!(
        f.engine
            .act("v", "lista", "waga", &ctx([("value", int(5))]))
            .ok()
    );
    assert_eq!(f.host.borrow().logs.last().unwrap(), "v: waga 5");
    assert_eq!(
        f.engine
            .act("v", "lista", "nie-ma", &VariantMap::new())
            .status,
        Status::NotFound
    );
    // a stale block is an error the action sees, nothing is written
    a = f.engine.act(
        "v",
        "lista",
        "odhacz",
        &ctx([("ref", text("Lista.md#L1@stale")), ("text", text("x"))]),
    );
    assert_eq!(a.status, Status::Error);
    assert!(
        a.error
            .contains("brulion.replaceBlock: stale: Lista.md#L1@stale"),
        "{}",
        a.error
    );
}

#[test]
fn views_draw_what_is_there() {
    // A list written with conditions in it — { a, show and b or nil, c } — is no sequence: as it
    // is, it would cross to the app as a record with the keys "1" and "3" and nothing of it would
    // be drawn. brulion.ui.column and brulion.ui.row take what is there; a table's nil cell shows
    // empty and its row keeps its columns.
    let f = fixture();
    let views = ext(
        "n",
        r#"
            brulion.view("v", function(params)
                local show = params.show == true
                return brulion.ui.column({
                    brulion.ui.heading("a"),
                    show and brulion.ui.text("sometimes") or nil,
                    brulion.ui.row({ nil, brulion.ui.text("b"), nil, brulion.ui.link("C"), nil }),
                    show and brulion.ui.text("sometimes too") or nil,
                    brulion.ui.table({ "x", "y", "z" }, { { "1", nil, "3" }, nil, { nil, nil, "c" }, { "a", "b", "c", "d" } }),
                    nil,
                })
            end)
            brulion.view("list", function() return { brulion.ui.heading("a"), brulion.ui.text("b") } end)
            brulion.view("nothing", function() end)
            brulion.view("words", function() return "just words" end)
            brulion.view("record", function() return { title = "no type" } end)
            brulion.view("gaps", function() return { brulion.ui.heading("a"), nil, brulion.ui.text("b") } end)
        "#,
        true,
    )
    .named("Widoki");
    load_ok(&f.engine, &views);
    let types = |list: &Variant| -> Vec<String> {
        list.to_list()
            .iter()
            .map(|n| n.get("type").to_qstring())
            .collect()
    };
    let none = VariantMap::new();
    let mut r = f.engine.render("n", "v", &none);
    assert!(r.ok(), "{}", r.error);
    let mut children = r.value.get("children");
    assert_eq!(types(&children), vec!["heading", "row", "table"]);
    let list = children.to_list();
    assert_eq!(types(&list[1].get("children")), vec!["text", "link"]);
    let rows = list[2].get("rows").to_list();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].to_string_list(), vec!["1", "", "3"]);
    assert_eq!(rows[1].to_string_list(), vec!["", "", "c"]);
    assert_eq!(rows[2].to_string_list(), vec!["a", "b", "c", "d"]);
    r = f
        .engine
        .render("n", "v", &ctx([("show", Variant::Bool(true))]));
    children = r.value.get("children");
    assert_eq!(
        types(&children),
        vec!["heading", "text", "row", "text", "table"]
    );

    // What a view returns is a node; a list of nodes is a column of them. Anything else would be
    // an empty view without a word: an error that says what came instead.
    r = f.engine.render("n", "list", &none);
    assert!(r.ok(), "{}", r.error);
    assert_eq!(r.value.get("type").to_qstring(), "column");
    assert_eq!(types(&r.value.get("children")), vec!["heading", "text"]);
    let wrong = [
        ("nothing", "returned nothing"),
        ("words", "returned a value that is no brulion.ui node"),
        ("record", "returned a table that is no brulion.ui node"),
        ("gaps", "returned a table that is no brulion.ui node"),
    ];
    for (view, why) in wrong {
        r = f.engine.render("n", view, &none);
        assert_eq!(r.status, Status::Error);
        assert!(
            r.error
                .starts_with(&format!("Widoki: the view \"{view}\" {why}")),
            "{}",
            r.error
        );
    }
}

#[test]
fn filters_that_would_mean_everything() {
    // brulion.pages("projekt") and a day that is none used to be read as "no filter": the script
    // got every page, the blocks of every day, and never knew. They are errors; a tag may be
    // written with its '#'.
    let f = fixture();
    f.host.borrow_mut().pages_by_name = [
        ("Dom".to_string(), "- remont #projekt".to_string()),
        ("Inne".to_string(), "- nic".to_string()),
    ]
    .into_iter()
    .collect();
    load_ok(&f.engine, &ext("f", "", true));
    let value = |code: &str| {
        let r = f.engine.evaluate("f", code, "t");
        if r.ok() {
            r.value.to_qstring()
        } else {
            first_line(&r.error).to_string()
        }
    };
    assert_eq!(value("#brulion.pages()"), "2");
    assert_eq!(value("#brulion.pages({})"), "2");
    assert_eq!(value("#brulion.pages({ tag = \"projekt\" })"), "1");
    assert_eq!(value("#brulion.pages({ tag = \"#projekt\" })"), "1");
    assert_eq!(
        value("brulion.pages(\"projekt\")"),
        "t:1: brulion.pages: argument 1 must be a table ({ tag = … }), not string"
    );
    assert_eq!(
        value("brulion.pages({ tag = 5 })"),
        "t:1: brulion.pages: tag must be a text"
    );
    assert_eq!(
        value("#brulion.blocks({ page = \"Dom\", from = \"2026-11-01\", to = \"2026-11-30\" })"),
        "1"
    );
    assert_eq!(
        value("brulion.blocks({ tag = \"projekt\", from = \"2026-11-31\" })"),
        "t:1: brulion.blocks: invalid date: 2026-11-31"
    );
    assert_eq!(
        value("brulion.blocks({ tag = \"projekt\", to = \"wczoraj\" })"),
        "t:1: brulion.blocks: invalid date: wczoraj"
    );
    assert_eq!(
        value("brulion.blocks({ tag = \"projekt\", from = 20261101 })"),
        "t:1: brulion.blocks: invalid date: 20261101"
    );
    // A count that is no number (0/0) is the default, not whatever a cast makes of it.
    f.host.borrow_mut().lang = "en".into();
    assert_eq!(value("brulion.formatNumber(1/3, 0/0)"), "0.33");
    assert_eq!(value("brulion.query(\"q\", 0/0).limit"), "50");
    assert_eq!(value("brulion.query(\"q\", 1e99).limit"), "1000");
    assert_eq!(value("#brulion.search(\"remont\", 0/0)"), "1");
}

#[test]
fn text_helpers() {
    let rows: [(&str, &str, &str); 10] = [
        ("pl", "brulion.formatNumber(82.5)", "82,5"),
        ("en", "brulion.formatNumber(82.5)", "82.5"),
        ("pl", "brulion.formatNumber(100)", "100"),
        ("pl", "brulion.formatNumber(116.6666, 1)", "116,7"),
        ("pl", "brulion.formatNumber(-0.001)", "0"),
        ("pl", "brulion.formatNumber(0/0)", "—"),
        (
            "pl",
            "brulion.fold(\"  Wyciskanie  LEŻĄC \")",
            "wyciskanie lezac",
        ),
        (
            "pl",
            "table.concat(brulion.sorted({ \"żaba\", \"Łódź\", \"ala\", \"Rozdział 10\", \"Rozdział 2\" }), \",\")",
            "ala,Łódź,Rozdział 2,Rozdział 10,żaba",
        ),
        (
            "pl",
            "brulion.daysBetween(\"2026-11-04\", brulion.today())",
            "7",
        ),
        ("en", "brulion.lang() .. \"/\" .. brulion.uiLang()", "en/en"),
    ];
    for (lang, expression, expected) in rows {
        let f = fixture();
        f.host.borrow_mut().lang = lang.into();
        load_ok(
            &f.engine,
            &ext(
                "t",
                &format!("brulion.command(\"x\", function() return {expression} end)"),
                true,
            ),
        );
        let r = run_ok(&f.engine, "t", "x");
        assert_eq!(r.value.to_qstring(), expected, "{expression}");
    }
}

#[test]
fn timer_and_data() {
    let f = fixture();
    let mut e = ext(
        "d",
        r#"
            brulion.command("x", function()
                brulion.timer(90, "Przerwa")
                local ok = pcall(brulion.timer, 0, "zero")
                local catalog = brulion.data("katalog")
                return `{#catalog} {catalog[2].nazwa} {tostring(ok)} {tostring(brulion.data("brak"))}`
            end)
        "#,
        true,
    );
    e.data.insert(
        "katalog".into(),
        DataValue::Value(Variant::List(vec![
            vmap([("nazwa", text("Przysiad"))]),
            vmap([("nazwa", text("Wiosłowanie"))]),
        ])),
    );
    load_ok(&f.engine, &e);
    let r = run_ok(&f.engine, "d", "x");
    assert_eq!(r.value.to_qstring(), "2 Wiosłowanie false nil");
    assert_eq!(f.host.borrow().timers, vec![(90, "Przerwa".to_string())]);
}

// brulion.notify: true when the host showed it, else false and the host's reason (never raised);
// the text trimmed and cut to 1000 characters, the title made one line of at most 80; an empty
// text never reaches the host. No permission is needed: a notification changes no note.
#[test]
fn notify() {
    // (call, the host's answer, what the command returns, what reached the host ("-": nothing did),
    // title, page)
    let rows: [(&str, &str, &str, &str, &str, &str); 6] = [
        (
            r#"brulion.notify("  Herbata gotowa.  ")"#,
            "",
            "true nil",
            "Herbata gotowa.",
            "",
            "",
        ),
        (
            r#"brulion.notify("Zażółć gęślą jaźń\ndruga linia", { title = "  Żółw\n i  ćma ", page = " Książki " })"#,
            "",
            "true nil",
            "Zażółć gęślą jaźń\ndruga linia",
            "Żółw i ćma",
            "Książki",
        ),
        (
            r#"brulion.notify("Przerwa")"#,
            "too many: at most 10 an hour",
            "false too many: at most 10 an hour",
            "Przerwa",
            "",
            "",
        ),
        (
            r#"brulion.notify("Przerwa", {})"#,
            "turned off",
            "false turned off",
            "Przerwa",
            "",
            "",
        ),
        (
            r#"brulion.notify(" \n\t ")"#,
            "",
            "false empty",
            "-",
            "",
            "",
        ),
        (r#"brulion.notify("ś", nil)"#, "", "true nil", "ś", "", ""),
    ];
    for (call, answer, result, shown, title, page) in rows {
        let f = fixture();
        f.host.borrow_mut().notify_answer = answer.into();
        load_ok(
            &f.engine,
            &ext(
                "powiadomienia",
                &format!(
                    "brulion.command(\"x\", function() local ok, why = {call} return `{{ok}} {{why}}` end)"
                ),
                false,
            ),
        );
        let r = run_ok(&f.engine, "powiadomienia", "x");
        assert_eq!(r.value.to_qstring(), result, "{call}");
        let host = f.host.borrow();
        if shown == "-" {
            assert!(host.notified.is_empty());
            continue;
        }
        assert_eq!(host.notified.len(), 1);
        assert_eq!(host.notified[0].0, "powiadomienia");
        assert_eq!(host.notified[0].1.text, shown);
        assert_eq!(host.notified[0].1.title, title);
        assert_eq!(host.notified[0].1.page, page);
    }
}

// A long text and title cut; arguments of the wrong kind raise; a hook may notify (the app limits
// how often), the top level of a page may not (each load would notify).
#[test]
fn notify_cuts_raises_and_hooks() {
    let f = fixture();
    load_ok(
        &f.engine,
        &ext(
            "n",
            r#"
            brulion.command("dlugi", function()
                return brulion.notify(string.rep("ż", 5000), { title = string.rep("ł", 500) })
            end)
            brulion.command("zle", function(ctx) brulion.notify(table.unpack(ctx.args)) end)
            brulion.on("save", function(e) brulion.notify(`Zapisano {e.page}`) end)
            local ok, why = brulion.notify("Wczytane")
            assert(ok == false and why == "not while the extension loads", why)
        "#,
            true,
        ),
    );
    assert!(f.host.borrow().notified.is_empty());
    let mut r = run_ok(&f.engine, "n", "dlugi");
    assert!(r.value.to_bool());
    assert_eq!(f.host.borrow().notified.len(), 1);
    let spec = f.host.borrow().notified[0].1.clone();
    assert_eq!(brulion_util_len(&spec.text), QuestionLimits::NOTIFY_TEXT);
    assert!(spec.text.ends_with("ż…"));
    assert_eq!(brulion_util_len(&spec.title), QuestionLimits::NOTIFY_TITLE);
    assert!(spec.title.ends_with("ł…"));
    let wrong: Vec<(Vec<Variant>, &str)> = vec![
        (vec![], "brulion.notify: argument 1 must be a string"),
        (
            vec![int(42)],
            "brulion.notify: argument 1 must be a string, not number",
        ),
        (
            vec![text("x"), text("tytuł")],
            "brulion.notify: argument 2 must be a table, not string",
        ),
        (
            vec![text("x"), vmap([("title", int(3))])],
            "brulion.notify: title must be a text",
        ),
        (
            vec![text("x"), vmap([("page", Variant::Bool(true))])],
            "brulion.notify: page must be a text",
        ),
    ];
    for (args, error) in wrong {
        r = f
            .engine
            .run_command("n", "zle", &ctx([("args", Variant::List(args))]));
        assert_eq!(r.status, Status::Error);
        assert!(r.error.contains(error), "{}", r.error);
    }
    assert_eq!(f.host.borrow().notified.len(), 1);
    let hooks = f.engine.hooks("save");
    assert_eq!(hooks.len(), 1);
    r = f
        .engine
        .run_hook(hooks[0].id, &ctx([("page", text("Dom"))]));
    assert!(r.ok(), "{}", r.error);
    assert_eq!(f.host.borrow().notified.len(), 2);
    assert_eq!(f.host.borrow().notified[1].1.text, "Zapisano Dom");
}

fn brulion_util_len(s: &str) -> usize {
    s.encode_utf16().count()
}

fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "brulion-extensions-{name}-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn data_files() {
    // Data that is a file: nothing is read until brulion.data() asks, the engine keeps what it read
    // until drop_data(), and the next brulion.data() reads it again. JSON is parsed, other files
    // are their text; a missing file and broken JSON give nil.
    let dir = temp_dir("data");
    let write = |name: &str, bytes: &str| -> String {
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        path.to_string_lossy().into_owned()
    };
    let catalog = write(
        "ćwiczenia.json",
        r#"[{"nazwa":"Przysiad"},{"nazwa":"Wiosłowanie sztangą"}]"#,
    );
    let by_id = write(
        "opisy.json",
        r#"{"przysiad":["Stań prosto.","Zejdź w dół."],"żuraw":[]}"#,
    );
    let text_file = write("opis.md", "# Zażółć\n\ngęślą jaźń\n");
    let broken = write("zepsuty.json", "{ not json");
    let f = fixture();
    let mut e = ext(
        "d",
        r#"
            brulion.command("katalog", function() local c = brulion.data("katalog") return `{#c} {c[2].nazwa}` end)
            brulion.command("opis", function(ctx) local o = brulion.data("opisy", ctx.id) return if o then #o else -1 end)
            brulion.command("tekst", function() return brulion.data("tekst") end)
            brulion.command("braki", function() return `{tostring(brulion.data("brak"))} {tostring(brulion.data("zepsuty"))}` end)
        "#,
        true,
    );
    e.data
        .insert("katalog".into(), DataValue::File(catalog.clone()));
    e.data
        .insert("opisy".into(), DataValue::File(by_id.clone()));
    e.data
        .insert("tekst".into(), DataValue::File(text_file.clone()));
    e.data.insert(
        "brak".into(),
        DataValue::File(dir.join("nie ma.json").to_string_lossy().into_owned()),
    );
    e.data.insert("zepsuty".into(), DataValue::File(broken));
    load_ok(&f.engine, &e);
    assert_eq!(f.engine.held_data_files(), 0); // loading read nothing

    let none = VariantMap::new();
    let mut r = f.engine.run_command("d", "katalog", &none);
    assert!(r.ok(), "{}", r.error);
    assert_eq!(r.value.to_qstring(), "2 Wiosłowanie sztangą");
    assert_eq!(f.engine.held_data_files(), 1);
    // One entry of a record, by key.
    r = f
        .engine
        .run_command("d", "opis", &ctx([("id", text("przysiad"))]));
    assert!(r.ok(), "{}", r.error);
    assert_eq!(r.value.to_i64(), 2);
    assert_eq!(
        f.engine
            .run_command("d", "opis", &ctx([("id", text("żuraw"))]))
            .value
            .to_i64(),
        0
    );
    assert_eq!(
        f.engine
            .run_command("d", "opis", &ctx([("id", text("nieznane"))]))
            .value
            .to_i64(),
        -1
    );
    assert_eq!(f.engine.held_data_files(), 2);
    r = f.engine.run_command("d", "tekst", &none);
    assert_eq!(r.value.to_qstring(), "# Zażółć\n\ngęślą jaźń\n");
    r = f.engine.run_command("d", "braki", &none);
    assert!(r.ok(), "{}", r.error);
    assert_eq!(r.value.to_qstring(), "nil nil");

    // Held: the file is not read again while the engine has it …
    std::fs::remove_file(&catalog).unwrap();
    assert_eq!(
        f.engine
            .run_command("d", "katalog", &none)
            .value
            .to_qstring(),
        "2 Wiosłowanie sztangą"
    );
    // … and read again after drop_data().
    write(
        "ćwiczenia.json",
        r#"[{"nazwa":"Martwy ciąg"},{"nazwa":"Żuraw"},{"nazwa":"Deska"}]"#,
    );
    f.engine.drop_data();
    assert_eq!(f.engine.held_data_files(), 0);
    assert_eq!(
        f.engine
            .run_command("d", "katalog", &none)
            .value
            .to_qstring(),
        "3 Żuraw"
    );
    assert_eq!(f.engine.held_data_files(), 1);

    // resolved_data(): what a file holds, for code outside the engine; other values as they are.
    assert_eq!(
        resolved_data(&DataValue::File(by_id))
            .get("przysiad")
            .to_list()
            .len(),
        2
    );
    assert_eq!(
        resolved_data(&DataValue::File(text_file)).to_qstring(),
        "# Zażółć\n\ngęślą jaźń\n"
    );
    assert_eq!(
        resolved_data(&DataValue::File(
            dir.join("nie ma.json").to_string_lossy().into_owned()
        )),
        Variant::Null
    );
    assert_eq!(
        resolved_data(&DataValue::Value(text("zwykły"))).to_qstring(),
        "zwykły"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn values_cross_both_ways() {
    let f = fixture();
    load_ok(
        &f.engine,
        &ext(
            "w",
            r#"
            brulion.command("echo", function(ctx) return ctx end)
            brulion.command("cykl", function() local t = {} t.self = t return t end)
            brulion.command("funkcja", function() return function() end end)
        "#,
            true,
        ),
    );
    let context = ctx([
        ("page", text("Strona")),
        ("n", int(3)),
        ("x", Variant::Double(2.5)),
        (
            "list",
            Variant::List(vec![int(1), text("dwa"), Variant::Bool(true)]),
        ),
        ("nested", vmap([("a", Variant::List(Vec::new()))])),
    ]);
    let mut r = f.engine.run_command("w", "echo", &context);
    assert!(r.ok(), "{}", r.error);
    let back = r.value.clone();
    assert_eq!(back.get("page").to_qstring(), "Strona");
    assert_eq!(back.get("n").to_i64(), 3);
    assert_eq!(back.get("x").to_f64(), 2.5);
    assert_eq!(back.get("list").to_list().len(), 3);
    r = f.engine.run_command("w", "cykl", &VariantMap::new());
    assert_eq!(r.status, Status::Error);
    assert!(r.error.contains("nested too deeply"), "{}", r.error);
    assert_eq!(
        f.engine
            .run_command("w", "funkcja", &VariantMap::new())
            .status,
        Status::Error
    );
}

#[test]
fn limits() {
    let rows: [(&str, &str, Status); 11] = [
        ("loop", "while true do end", Status::Timeout),
        (
            "loop in pcall, retried",
            "while true do pcall(function() while true do end end) end",
            Status::Timeout,
        ),
        (
            "loop in xpcall handler",
            "xpcall(function() error('x') end, function() while true do end end)",
            Status::Timeout,
        ),
        (
            "pattern backtracking",
            "return string.find(string.rep('a', 60), 'a-a-a-a-a-a-a-a-a-a-a-b')",
            Status::Timeout,
        ),
        (
            "plain find",
            "local s = string.rep('a', 4000000) local p = string.rep('a', 20000) .. 'b' while true do string.find(s, p, 1, true) end",
            Status::Timeout,
        ),
        (
            "sort comparator",
            "local t = {3, 2, 1} table.sort(t, function(a, b) while true do end end)",
            Status::Timeout,
        ),
        (
            "coroutine loop",
            "local co = coroutine.wrap(function() while true do end end) co()",
            Status::Timeout,
        ),
        (
            "memory",
            "local t, i = {}, 0 while true do i += 1 t[i] = string.rep('x', 1024) .. i end",
            Status::OutOfMemory,
        ),
        (
            "memory in pcall, retried",
            "local keep = {} while true do pcall(function() local t = {} for i = 1, math.huge do t[i] = string.rep('y', 1024) .. i end end) table.insert(keep, string.rep('z', 1000) .. #keep) end",
            Status::OutOfMemory,
        ),
        (
            "huge result",
            "local s = 'x' while #s < 256 * 1024 * 1024 do s ..= s end return s",
            Status::OutOfMemory,
        ),
        (
            "recursion",
            "local function f(n) return 1 + f(n + 1) end return f(1)",
            Status::StackOverflow,
        ),
    ];
    for (name, body, status) in rows {
        let f = fixture();
        load_ok(
            &f.engine,
            &ext(
                "zły",
                &format!(
                    "brulion.command(\"x\", function()\n{body}\nend)\nbrulion.command(\"ok\", function() return 7 end)"
                ),
                true,
            ),
        );
        // Only the rows of the time limit run with it: the memory and stack limits are reached by
        // allocating, which a loaded runner can make take longer than that, and the time limit
        // would end those calls first.
        if status == Status::Timeout {
            f.engine.set_limits(TIME_LIMITED);
        }
        let clock = Instant::now();
        let r = f.engine.run_command("zły", "x", &VariantMap::new());
        assert_eq!(r.status, status, "{name}: {}", r.error);
        assert!(clock.elapsed().as_millis() < 15_000, "{name}");
        // the VM stays usable
        f.engine.set_limits(ROOMY);
        assert_eq!(
            f.engine
                .run_command("zły", "ok", &VariantMap::new())
                .value
                .to_i64(),
            7,
            "{name}"
        );
        assert!(f.engine.memory_used() < (32 << 20), "{name}");
    }
}

#[test]
fn a_slow_cycle_after_running_out_of_memory() {
    // A call that runs out of memory ends with the engine collecting all: the heap shrinks from
    // the limit to what the extensions keep. A call after it whose GC marks slowly (its
    // allocations far apart) has the GC's next start computed from a heap smaller than at the end
    // of the GC's last cycle.
    let f = fixture();
    load_ok(
        &f.engine,
        &ext(
            "sterta",
            r#"
            brulion.command("bomba", function()
                local t, i = {}, 0 while true do i += 1 t[i] = string.rep('x', 1024) .. i end
            end)
            brulion.command("powoli", function()
                local keep = {}
                for i = 1, 2000 do keep[i] = {} end -- (at once: the GC's next cycle starts)
                for i = 1, 300 do -- (a kilobyte half a millisecond apart: it marks slowly)
                    table.insert(keep, string.rep('ż', 500) .. i)
                    local t0 = os.clock()
                    while os.clock() - t0 < 0.0005 do end
                end
                return #keep
            end)
        "#,
            true,
        ),
    );
    f.engine.set_limits(Limits {
        timeout_ms: 5000,
        memory_bytes: f.engine.memory_used() + (4 << 20),
    });
    assert_eq!(
        f.engine
            .run_command("sterta", "bomba", &VariantMap::new())
            .status,
        Status::OutOfMemory
    );
    f.engine.set_limits(ROOMY);
    let r = f.engine.run_command("sterta", "powoli", &VariantMap::new());
    assert!(r.ok(), "{}", r.error);
    assert_eq!(r.value.to_i64(), 2300);
}

#[test]
fn escapes() {
    let f = fixture();
    load_ok(
        &f.engine,
        &ext(
            "ucieczki",
            r#"
            brulion.command("x", function()
              local tried, escaped = 0, {}
              local function try(name, f)
                tried += 1
                local ok, result = pcall(f)
                if ok and result then table.insert(escaped, name) end
              end
              local env = getfenv(1)
              try("io.open", function() return io.open("/etc/passwd") end)
              try("os.execute", function() return os.execute("true") end)
              try("os.getenv", function() return os.getenv("HOME") end)
              try("require", function() return require("os") end)
              try("load", function() return load("return 1") end)
              try("loadstring", function() return loadstring("return 1") end)
              try("dofile", function() return dofile("/etc/passwd") end)
              try("string.dump", function() return string.dump(function() end) end)
              try("debug.getregistry", function() return debug.getregistry() end)
              try("debug.getupvalue", function() return debug.getupvalue(brulion.pages, 1) end)
              try("getfenv(0)", function() return getfenv(0) ~= env end)
              try("getfenv of a C function", function() return getfenv(brulion.pages) ~= env end)
              try("getmetatable(_G).__index", function() local mt = getmetatable(_G) return type(mt) == "table" and mt.__index ~= nil end)
              try("_G", function() return _G ~= env end)
              try("patch string.upper", function() string.upper = function() return "x" end return true end)
              try("rawset string", function() return rawset(string, "zz", 1) end)
              try("string metatable", function() local mt = getmetatable("") if type(mt) ~= "table" then return false end mt.__index = {} return true end)
              try("modify b", function() brulion.write = function() return true end return true end)
              try("modify brulion.ui", function() brulion.ui.text = function() end return true end)
              try("collectgarbage stop", function() return collectgarbage("stop") or true end)
              try("buffer out of bounds", function() return buffer.readu32(buffer.create(1), 1000) end)
              try("print to stdout", function() print("x") return false end)
              return { tried = tried, escaped = escaped }
            end)
        "#,
            true,
        ),
    );
    let r = run_ok(&f.engine, "ucieczki", "x");
    assert_eq!(r.value.get("tried").to_i64(), 22);
    assert_eq!(r.value.get("escaped").to_list(), Vec::<Variant>::new());
    assert!(f.host.borrow().logs.contains(&"ucieczki: x".to_string())); // print goes to the log
}

#[test]
fn extensions_are_isolated() {
    let f = fixture();
    load_ok(
        &f.engine,
        &ext(
            "a",
            r#"
            sekret = "a"
            pcall(function() string.upper = function() return "zmienione" end end)
        "#,
            true,
        ),
    );
    load_ok(
        &f.engine,
        &ext(
            "b",
            r#"
            brulion.command("x", function() return `{tostring(sekret)} {string.upper("ą-a")}` end)
        "#,
            true,
        ),
    );
    assert_eq!(
        f.engine
            .run_command("b", "x", &VariantMap::new())
            .value
            .to_qstring(),
        "nil ą-A"
    );
}

#[test]
fn numbers_whatever_the_locale() {
    // (The C++ checks Luau's strtod under a decimal-comma locale; a Rust process never sets one,
    // so only the numbers are checked.)
    let f = fixture();
    load_ok(
        &f.engine,
        &ext(
            "liczby",
            r#"
            brulion.command("x", function()
                return `{82.5 * 2} {tonumber("42.25")} {tonumber("1e3")} {string.format("%.1f", 2.25)} {tostring(0.1 + 0.2 > 0.3)}`
            end)
        "#,
            true,
        ),
    );
    let r = run_ok(&f.engine, "liczby", "x");
    assert_eq!(r.value.to_qstring(), "165 42.25 1000 2.2 true");
}

#[test]
fn hooks() {
    let f = fixture();
    load_ok(
        &f.engine,
        &ext(
            "dziennik",
            r#"
            local zapisane = {}
            brulion.on("save", function(e) table.insert(zapisane, e.page) return #zapisane end)
            brulion.on("change", function(e) return table.concat(e.pages, ", ") end)
            brulion.command("ile", function() return #zapisane end)
        "#,
            true,
        ),
    );
    load_ok(
        &f.engine,
        &ext(
            "drugie",
            "brulion.on(\"save\", function(e) error(\"zepsute: \" .. e.page) end)",
            true,
        ),
    );
    let save = f.engine.hooks("save");
    assert_eq!(save.len(), 2);
    assert_eq!(save[0].extension, "dziennik");
    assert_eq!(save[1].extension, "drugie");
    assert!(save[0].id < save[1].id);
    assert_eq!(f.engine.hooks("").len(), 3);
    let mut r = f
        .engine
        .run_hook(save[0].id, &ctx([("page", text("Żółw"))]));
    assert!(r.ok(), "{}", r.error);
    assert_eq!(r.value.to_i64(), 1);
    let change = f.engine.hooks("change")[0].id;
    r = f
        .engine
        .run_hook(change, &ctx([("pages", texts(&["A", "Bęben"]))]));
    assert_eq!(r.value.to_qstring(), "A, Bęben");
    r = f.engine.run_hook(save[1].id, &ctx([("page", text("X"))]));
    assert_eq!(r.status, Status::Error);
    assert!(r.error.starts_with("drugie:1: zepsute: X"), "{}", r.error);
    // Removed, and gone with its extension.
    f.engine.remove_hook(save[1].id);
    assert_eq!(
        f.engine.run_hook(save[1].id, &VariantMap::new()).status,
        Status::NotFound
    );
    load_ok(
        &f.engine,
        &ext("dziennik", "-- nowa wersja bez hooków", true),
    );
    assert!(f.engine.hooks("").is_empty());
    // Unknown events and non-functions are refused at once, with the line.
    let mut bad = f.engine.load(&ext(
        "zle",
        "\nbrulion.on(\"zamknięcie\", function() end)",
        true,
    ));
    assert_eq!(bad.status, Status::Error);
    assert!(
        bad.error.starts_with(
            "zle:2: brulion.on: unknown event \"zamknięcie\" (save, change, task, journal, open, day, timer, route)"
        ),
        "{}",
        bad.error
    );
    bad = f.engine.load(&ext("zle", "brulion.on(\"save\", 42)", true));
    assert!(
        bad.error
            .contains("brulion.on: argument 2 must be a function"),
        "{}",
        bad.error
    );
}

#[test]
fn evaluate() {
    let f = fixture();
    load_ok(&f.engine, &ext("*console*", "", true));
    let mut r = f.engine.evaluate("*console*", "1 + 1", "console");
    assert!(r.ok(), "{}", r.error);
    assert_eq!(r.value.to_i64(), 2);
    // Statements; globals stay between evaluations (a REPL), print goes to the log.
    r = f
        .engine
        .evaluate("*console*", "licznik = 41\nlicznik += 1", "console");
    assert!(r.ok(), "{}", r.error);
    assert_eq!(r.value, Variant::Null);
    assert_eq!(
        f.engine
            .evaluate("*console*", "licznik", "console")
            .value
            .to_i64(),
        42
    );
    assert!(
        f.engine
            .evaluate("*console*", "print(\"zażółć\", licznik)", "console")
            .ok()
    );
    assert_eq!(
        f.host.borrow().logs.last().unwrap(),
        "*console*: zażółć\t42"
    );
    assert_eq!(
        f.engine
            .evaluate("*console*", "brulion.today()", "console")
            .value
            .to_qstring(),
        "2026-11-11"
    );
    // Errors and syntax errors name the code's lines.
    r = f
        .engine
        .evaluate("*console*", "\n\nerror(\"nie\")", "Strona");
    assert_eq!(r.status, Status::Error);
    assert!(r.error.starts_with("Strona:3: nie"), "{}", r.error);
    r = f.engine.evaluate("*console*", "local = = 2", "console");
    assert_eq!(r.status, Status::Error);
    assert!(r.error.starts_with("console:1:"), "{}", r.error);
    // The limits hold here too; another extension's environment is not reachable.
    f.engine.set_limits(TIME_LIMITED);
    assert_eq!(
        f.engine
            .evaluate("*console*", "while true do end", "console")
            .status,
        Status::Timeout
    );
    f.engine.set_limits(ROOMY);
    assert_eq!(
        f.engine.evaluate("nie-ma", "1", "x").status,
        Status::NotFound
    );
    load_ok(&f.engine, &ext("inne", "sekret = 7", true));
    assert_eq!(
        f.engine.evaluate("*console*", "sekret", "console").value,
        Variant::Null
    );
    assert_eq!(f.engine.evaluate("inne", "sekret", "x").value.to_i64(), 7);
    // A question waits like a command's.
    r = f
        .engine
        .evaluate("*console*", "brulion.ask(\"Imię?\")", "console");
    assert_eq!(r.status, Status::Suspended);
    r = f.engine.resume(&text("Ala"));
    assert_eq!(r.value.to_qstring(), "Ala");
}

#[test]
fn ai_waits_for_the_host() {
    // brulion.ai needs the permission "ai"; it suspends the call with the request, the host
    // resumes it with {text} (brulion.ai returns the text) or {error} (an error at the script's
    // line).
    let f = fixture();
    let mut e = ext(
        "asystent",
        r#"
            brulion.command("zapytaj", function(ctx)
                local text, reply = brulion.ai({ prompt = "Streść: " .. ctx.page, system = "Krótko.", maxTokens = 300 })
                return text .. " (" .. reply.model .. ")"
            end)
            brulion.command("krotko", function() return brulion.ai("Ile to 2 + 2?") end)
            brulion.command("blad", function()
                return brulion.ai("x")
            end)
        "#,
        true,
    );
    e.permissions = vec!["ai".into()];
    load_ok(&f.engine, &e);
    let mut r = f
        .engine
        .run_command("asystent", "zapytaj", &ctx([("page", text("Żółw"))]));
    assert_eq!(r.status, Status::Suspended);
    assert!(r.call > 0);
    let question = r.value.clone();
    assert_eq!(question.get("kind").to_qstring(), "ai");
    let request = question.get("request");
    assert_eq!(request.get("prompt").to_qstring(), "Streść: Żółw");
    assert_eq!(request.get("system").to_qstring(), "Krótko.");
    assert_eq!(request.get("maxTokens").to_i64(), 300);
    // Another call waits too, and a third one runs meanwhile: calls no longer abandon each other.
    let none = VariantMap::new();
    let second = f.engine.run_command("asystent", "krotko", &none);
    assert_eq!(second.status, Status::Suspended);
    assert_ne!(second.call, r.call);
    assert_eq!(
        second.value.get("request").get("prompt").to_qstring(),
        "Ile to 2 + 2?"
    );
    assert_eq!(f.engine.waiting_calls(), vec![r.call, second.call]);
    load_ok(
        &f.engine,
        &ext(
            "inne",
            "brulion.command(\"x\", function() return 7 end)",
            true,
        ),
    );
    assert_eq!(f.engine.run_command("inne", "x", &none).value.to_i64(), 7);
    // Answered in any order.
    let mut done = f.engine.resume_call(
        second.call,
        &vmap([("text", text("4")), ("model", text("m"))]),
    );
    assert!(done.ok(), "{}", done.error);
    assert_eq!(done.value.to_qstring(), "4");
    assert_eq!(done.call, second.call);
    done = f.engine.resume_call(
        r.call,
        &vmap([("text", text("Gad.")), ("model", text("claude-opus-5-5"))]),
    );
    assert_eq!(done.value.to_qstring(), "Gad. (claude-opus-5-5)");
    assert!(f.engine.waiting_calls().is_empty());
    assert_eq!(
        f.engine.resume_call(r.call, &Variant::Null).status,
        Status::Error
    ); // nothing waits under that id
    // An error from the host: raised at the script's line.
    r = f.engine.run_command("asystent", "blad", &none);
    assert_eq!(r.status, Status::Suspended);
    done = f
        .engine
        .resume_call(r.call, &vmap([("error", text("invalid API key"))]));
    assert_eq!(done.status, Status::Error);
    assert!(
        done.error
            .starts_with("asystent:8: brulion.ai: invalid API key"),
        "{}",
        done.error
    );
    // Loading the extension again drops its waiting calls.
    r = f.engine.run_command("asystent", "krotko", &none);
    assert_eq!(r.status, Status::Suspended);
    load_ok(&f.engine, &e);
    assert!(f.engine.waiting_calls().is_empty());
    // Without the permission: refused at once.
    load_ok(
        &f.engine,
        &ext(
            "bez",
            "brulion.command(\"x\", function() return brulion.ai(\"hej\") end)",
            true,
        ),
    );
    let denied = f.engine.run_command("bez", "x", &none);
    assert_eq!(denied.status, Status::Error);
    assert!(
        denied.error.contains("brulion.ai: permission denied: ai"),
        "{}",
        denied.error
    );
    // Not from a coroutine of the script; not with a function as the request.
    load_ok(&f.engine, &e);
    assert!(
        f.engine
            .evaluate(
                "asystent",
                "coroutine.wrap(function() return brulion.ai(\"x\") end)()",
                "t"
            )
            .error
            .contains("cannot wait for an answer here")
    );
    assert!(
        f.engine
            .evaluate("asystent", "brulion.ai(print)", "t")
            .error
            .contains("argument 1 must be")
    );
}

#[test]
fn search_and_query() {
    // brulion.search and brulion.query: the host's full-text search and its query language, no
    // permission needed (reading, as brulion.read).
    let f = fixture();
    f.host.borrow_mut().pages_by_name.insert(
        "Dom".into(),
        "- [ ] Zapłacić czynsz 📅 2026-11-13\n- Żółw w ogrodzie".into(),
    );
    load_ok(
        &f.engine,
        &ext(
            "szukaj",
            r#"
            brulion.command("s", function()
                local hits = brulion.search("Żółw", 5)
                return #hits .. " " .. hits[1].page .. ":" .. hits[1].line .. " " .. hits[1].ref
            end)
            brulion.command("q", function()
                local r = brulion.query("type:tasks status:todo")
                return r.total .. " " .. r.items[1].text .. " " .. r.items[1].due .. " " .. r.limit
            end)
            brulion.command("zla", function() return brulion.query("zła") end)
        "#,
            false,
        ),
    );
    let none = VariantMap::new();
    assert_eq!(
        f.engine
            .run_command("szukaj", "s", &none)
            .value
            .to_qstring(),
        "1 Dom:2 Dom.md#L2@0"
    );
    assert_eq!(f.host.borrow().searched, vec!["Żółw"]);
    assert_eq!(
        f.engine
            .run_command("szukaj", "q", &none)
            .value
            .to_qstring(),
        "1 Zapłacić czynsz 2026-11-13 50"
    );
    assert_eq!(f.host.borrow().queried, vec!["type:tasks status:todo"]);
    let bad = f.engine.run_command("szukaj", "zla", &none);
    assert_eq!(bad.status, Status::Error);
    assert!(
        bad.error.contains("brulion.query: unknown filter"),
        "{}",
        bad.error
    );
    assert!(
        f.engine
            .evaluate("szukaj", "brulion.search(5)", "t")
            .error
            .contains("argument 1 must be a string")
    );
    assert!(
        f.engine
            .evaluate("szukaj", "brulion.query(\"x\", \"dużo\")", "t")
            .error
            .contains("argument 2 must be a number")
    );
}

#[test]
fn ai_with_tools() {
    // An agent's loop in a script: brulion.ai offers tools; a reply's toolCalls are run and their
    // results sent with the turn back as it came (raw), until an answer without calls.
    let f = fixture();
    let mut e = ext(
        "agent",
        r#"
            local tools = {{ name = "search_notes", description = "Szuka.",
                             input = { type = "object", properties = { query = { type = "string" } }, required = { "query" } } }}
            brulion.command("ask", function()
                local messages = {{ role = "user", content = "Co o żółwiach?" }}
                for round = 1, 4 do
                    local text, reply = brulion.ai({ messages = messages, tools = tools })
                    table.insert(messages, { role = "assistant", raw = reply.raw })
                    if not reply.toolCalls then return text end
                    local results = {}
                    for _, call in reply.toolCalls do
                        local hits = brulion.search(call.input.query)
                        table.insert(results, { id = call.id, content = #hits .. " trafień" })
                    end
                    table.insert(messages, { role = "user", results = results })
                end
                return "za długo"
            end)
        "#,
        false,
    );
    e.permissions = vec!["ai".into()];
    load_ok(&f.engine, &e);
    f.host
        .borrow_mut()
        .pages_by_name
        .insert("Ogród".into(), "- Żółw je sałatę".into());
    let mut r = f.engine.run_command("agent", "ask", &VariantMap::new());
    assert_eq!(r.status, Status::Suspended);
    let mut request = r.value.get("request");
    let tools = request.get("tools").to_list();
    assert_eq!(tools.len(), 1);
    assert_eq!(
        tools[0].get("input").get("required").to_list(),
        vec![text("query")]
    );
    // The model asks for a search.
    r = f.engine.resume_call(
        r.call,
        &vmap([
            ("text", text("")),
            ("raw", text("[1]")),
            (
                "toolCalls",
                Variant::List(vec![vmap([
                    ("id", text("t1")),
                    ("name", text("search_notes")),
                    ("input", vmap([("query", text("Żółw"))])),
                ])]),
            ),
        ]),
    );
    assert_eq!(r.status, Status::Suspended);
    request = r.value.get("request");
    let messages = request.get("messages").to_list();
    assert_eq!(messages.len(), 3);
    assert_eq!(messages[1].get("raw").to_qstring(), "[1]");
    let results = messages[2].get("results").to_list();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].get("id").to_qstring(), "t1");
    assert_eq!(results[0].get("content").to_qstring(), "1 trafień");
    // The answer ends the loop.
    r = f.engine.resume_call(
        r.call,
        &vmap([("text", text("Żółw je sałatę.")), ("raw", text("[2]"))]),
    );
    assert!(r.ok(), "{}", r.error);
    assert_eq!(r.value.to_qstring(), "Żółw je sałatę.");
}

#[test]
fn view_meta_and_names() {
    let f = fixture();
    let e = ext(
        "licznik-slow",
        r#"
            brulion.view("projekty", function() return brulion.ui.text("x") end, nil, { label = "Projekty", icon = "folder" })
            brulion.view("bez", function() return brulion.ui.text("y") end)
            brulion.command("blad", function() local t = nil; return t.pole end)
        "#,
        true,
    )
    .named("Licznik słów");
    load_ok(&f.engine, &e);
    let views = f.engine.views();
    assert_eq!(views.len(), 2);
    assert_eq!(views[0].name, "bez");
    assert!(views[0].label.is_empty());
    assert_eq!(views[1].label, "Projekty");
    assert_eq!(views[1].icon, "folder");
    // Errors carry the extension's name (a page's title), not its id.
    let r = f
        .engine
        .run_command("licznik-slow", "blad", &VariantMap::new());
    assert!(
        r.error.starts_with("Licznik słów:4: attempt to index nil"),
        "{}",
        r.error
    );
    assert!(f.engine.is_loaded("licznik-slow"));
    let bad = f.engine.load(&ext(
        "z",
        "brulion.view(\"v\", function() end, nil, 5)",
        true,
    ));
    assert!(
        bad.error
            .contains("brulion.view: argument 4 must be a table"),
        "{}",
        bad.error
    );
}

#[test]
fn restart_and_stop() {
    let f = fixture();
    load_ok(
        &f.engine,
        &ext("x", "brulion.command(\"y\", function() return 1 end)", true),
    );
    f.engine.stop();
    assert!(!f.engine.is_started());
    assert_eq!(
        f.engine.run_command("x", "y", &VariantMap::new()).status,
        Status::Error
    );
    f.engine
        .start(f.host.clone(), Limits::default())
        .expect("the engine starts again");
    assert!(f.engine.commands().is_empty());
}
