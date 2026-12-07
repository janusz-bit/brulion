//! Extensions written in the notebook (`tst_extensions_pages.cpp`): which pages are extensions,
//! their ids, their code from ```luau blocks with the page's line numbers kept, the permissions in
//! either language, the hash an approval covers, the new-extension page. (What needs the built-in
//! extensions — the built-in sources as pages, the assistant's chat turn — comes with `builtin`.)

#![allow(clippy::type_complexity)]

mod common;

use brulion_dates::TimeZone;
use brulion_extensions::builtin::{builtin_extension, builtin_extensions, builtin_for};
use brulion_extensions::pageextension::{
    PageExtension, builtin_source_page, code_block_at, error_line, extension_code, extension_hash,
    extension_id, extension_page_text, is_extension_page, new_extension_page, permissions_from,
    read_page_extension,
};
use brulion_extensions::{
    Extension, Status, Variant, VariantExt, VariantMap, source_bytes, source_text, vmap, vtext,
};
use brulion_markdown::{VaultConfig, find_frontmatter, parse_note};
use common::nb::{Nb, options_at};
use common::{fixture, load_ok};
use jiff::civil::date;

fn note_of(path: &str, content: &str) -> brulion_markdown::ParsedNote {
    parse_note(path, content, &VaultConfig::default(), &TimeZone::UTC)
}

fn page_of(path: &str, content: &str) -> PageExtension {
    read_page_extension(path, &note_of(path, content), content)
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(ToString::to_string).collect()
}

#[test]
fn ids() {
    let rows: [(&str, &str, &str); 7] = [
        ("Polish", "Licznik słów", "licznik-slow"),
        ("a built-in's", "Siłownia", "silownia"),
        (
            "punctuation",
            "  Ćwiczenia!!  2026 (wersja 2) ",
            "cwiczenia-2026-wersja-2",
        ),
        ("ł and ż", "Żółw/Jeż", "zolw-jez"),
        ("nothing left", "###", "extension"),
        ("empty", "", "extension"),
        ("long", &"a".repeat(100), &"a".repeat(64)),
    ];
    for (name, title, id) in rows {
        assert_eq!(extension_id(title), id, "{name}");
    }
}

#[test]
fn which_pages_are_extensions() {
    let rows: [(&str, &str, bool); 7] = [
        (
            "frontmatter list",
            "---\ntags: [rozszerzenie]\n---\ntekst",
            true,
        ),
        (
            "frontmatter English",
            "---\ntags:\n  - notatki\n  - extension\n---\n",
            true,
        ),
        (
            "Logseq property",
            "tags:: projekt, rozszerzenie\n\n- treść",
            true,
        ),
        ("hash in the property", "tags:: #Rozszerzenie\n", true),
        ("a block's tag only", "- pomysł na #rozszerzenie\n", false),
        ("another tag", "---\ntags: [rozszerzenia]\n---\n", false),
        ("no tags", "```luau\nprint(1)\n```\n", false),
    ];
    for (name, content, extension) in rows {
        assert_eq!(
            is_extension_page(&note_of("Strona.md", content)),
            extension,
            "{name}"
        );
    }
}

#[test]
fn code_keeps_the_page_lines() {
    let content = "---\n\
                   tags: [rozszerzenie]\n\
                   ---\n\
                   Opis po polsku.\n\
                   \n\
                   ```luau\n\
                   local a = 1\n\
                   ```\n\
                   Przykład, który nie jest kodem:\n\
                   ```python\n\
                   print('x')\n\
                   ```\n\
                   ````markdown\n\
                   ```luau\n\
                   nie = 'kod'\n\
                   ```\n\
                   ````\n\
                   - punkt z kodem (Logseq)\n\
                   \x20 - ```lua\n\
                   \x20   local b = 2\r\n\
                   \x20   ```\n\
                   ~~~ luau {.numberLines}\n\
                   local c = 3\n\
                   ~~~\n";
    let code = extension_code(content);
    assert_eq!(code.blocks, 3);
    assert!(!code.unclosed);
    assert_eq!(code.first_line, Some(6));
    assert_eq!(code.code, "local a = 1\n\n    local b = 2\n\nlocal c = 3");
    let lines: Vec<&str> = code.source.split('\n').collect();
    assert_eq!(lines.len(), content.split('\n').count());
    assert_eq!(lines[6], "local a = 1");
    assert_eq!(lines[19], "    local b = 2");
    assert_eq!(lines[22], "local c = 3");
    for i in [0, 1, 3, 5, 7, 10, 14, 18, 20, 21] {
        assert!(lines[i].is_empty(), "line {i}: {}", lines[i]);
    }
    // An unclosed block runs to the end; a fence in a list item with a number works too.
    let open = extension_code("1. ```luau\nx = 1\ny = 2");
    assert!(open.unclosed);
    assert_eq!(open.code, "x = 1\ny = 2");
    // Inline code is no fence; neither is a "```" line inside another fence.
    assert_eq!(extension_code("```luau``` nie\nx").blocks, 0);
    assert_eq!(extension_code("").blocks, 0);
}

#[test]
fn what_the_page_shows_as_properties_is_never_code() {
    // Frontmatter that holds what would be code blocks anywhere else: a block of text, a list.
    let frontmatter = "---\n\
                       tags: [extension]\n\
                       opis: |\n\
                       \x20 ```luau\n\
                       \x20 ukryty()\n\
                       \x20 ```\n\
                       lista:\n\
                       \x20 - ```lua\n\
                       \x20   drugi_ukryty()\n\
                       \x20   ```\n\
                       ---\n";
    let page = format!("{frontmatter}```luau\nwidoczny()\n```\n");
    let closed_with_dots = format!(
        "{}...\n```luau\nwidoczny()\n```\n",
        &frontmatter[..frontmatter.len() - 4]
    );
    let rows: Vec<(&str, String, &str, Option<usize>)> = vec![
        ("frontmatter", page.clone(), "widoczny()", Some(12)),
        (
            "after a byte order mark",
            format!("\u{FEFF}{page}"),
            "widoczny()",
            Some(12),
        ),
        (
            "Windows line ends",
            page.replace('\n', "\r\n"),
            "widoczny()",
            Some(12),
        ),
        ("closed with dots", closed_with_dots, "widoczny()", Some(12)),
        (
            "spaces after the dashes",
            "---  \ntags: [extension]\nopis: |\n  ```luau\n  ukryty()\n  ```\n--- \t\n```luau\nwidoczny()\n```\n"
                .to_string(),
            "widoczny()",
            Some(8),
        ),
        (
            "nothing after it",
            frontmatter[..frontmatter.len() - 1].to_string(),
            "",
            None,
        ),
        // No frontmatter for the parser, none here: the reader sees these code blocks as code.
        (
            "dashes that are indented",
            "  ---\n```luau\npierwszy()\n```\n  ---\n```luau\ndrugi()\n```\n".to_string(),
            "pierwszy()\n\ndrugi()",
            Some(2),
        ),
        (
            "dashes that are never closed",
            "---\n```luau\nkod()\n```\n".to_string(),
            "kod()",
            Some(2),
        ),
        (
            "dashes after a line of text",
            "tekst\n---\n```luau\nkod()\n```\n---\n".to_string(),
            "kod()",
            Some(3),
        ),
    ];
    for (name, content, code, first_line) in rows {
        let found = extension_code(&content);
        assert_eq!(found.code, code, "{name}");
        assert_eq!(found.first_line, first_line, "{name}");
        // The same rule as the parser's: its frontmatter and the code never overlap.
        let frontmatter = find_frontmatter(&content);
        if let (Some(f), Some(line)) = (&frontmatter, found.first_line) {
            assert!(line >= f.body_start_line, "{name}");
        }
        // What the caret finds in the frontmatter is no code block either.
        if frontmatter.is_some() {
            assert_eq!(code_block_at(&content, 4), "", "{name}");
        }
    }
}

#[test]
fn code_block_at_a_line() {
    let content = "tekst\n```luau\nx = 1\ny = 2\n```\nprzerwa\n```luau\nz = 3\n```";
    assert_eq!(code_block_at(content, 2), "\n\nx = 1\ny = 2\n\n\n\n\n");
    assert_eq!(code_block_at(content, 1), code_block_at(content, 4)); // the fence lines count
    assert_eq!(code_block_at(content, 7), "\n\n\n\n\n\n\nz = 3\n");
    assert!(code_block_at(content, 0).is_empty());
    assert!(code_block_at(content, 5).is_empty());
    assert!(code_block_at(content, 99).is_empty());
}

#[test]
fn permissions() {
    let mut unknown = Vec::new();
    assert_eq!(
        permissions_from(
            &strings(&["Zapis", "AI", "odczyt", "sieć"]),
            Some(&mut unknown)
        ),
        vec!["ai", "write"]
    );
    assert_eq!(unknown, vec!["sieć"]);
    assert_eq!(
        permissions_from(&strings(&["write", "write"]), None),
        vec!["write"]
    );

    let pl = page_of(
        "Rozszerzenia/Licznik słów.md",
        "---\ntags: [rozszerzenie]\nuprawnienia: [zapis, sieć]\nopis: Liczy słowa.\n---\n```luau\nbrulion.command(\"x\", function() end)\n```\n",
    );
    assert_eq!(pl.id, "licznik-slow");
    assert_eq!(pl.title, "Licznik słów");
    assert_eq!(pl.permissions, vec!["write"]);
    assert_eq!(pl.description, "Liczy słowa.");
    assert_eq!(pl.problems, vec!["unknown permission: sieć"]);
    assert_eq!(pl.first_line, Some(6));
    let en = page_of(
        "Word count.md",
        "tags:: extension\npermissions:: write, ai\n\n```lua\nx = 1\n```",
    );
    assert_eq!(en.permissions, vec!["ai", "write"]);
    assert!(en.problems.is_empty());
    let none = page_of("Pusta.md", "tags:: rozszerzenie\n\nbez kodu");
    assert_eq!(none.problems, vec!["no ```luau block"]);
    assert_eq!(
        page_of("P.md", "tags:: rozszerzenie\n```luau\nx = 1").problems,
        vec!["unclosed ```luau block"]
    );
}

#[test]
fn hash_covers_code_and_permissions() {
    let base = "---\ntags: [rozszerzenie]\n---\nOpis.\n\n```luau\nx = 1\n```\n";
    let hash = page_of("A.md", base).hash;
    assert_eq!(hash.len(), 64);
    // Prose, blank lines between the blocks, the title: no new approval.
    assert_eq!(
        page_of(
            "A.md",
            "---\ntags: [rozszerzenie]\n---\nInny opis,\n\ndłuższy.\n\n```luau\nx = 1\n```\nKoniec.\n"
        )
        .hash,
        hash
    );
    assert_eq!(page_of("Inna nazwa.md", base).hash, hash);
    // The code or the permissions: a new approval.
    assert_ne!(page_of("A.md", &base.replace("x = 1", "x = 2")).hash, hash);
    assert_ne!(
        page_of(
            "A.md",
            &base.replace("---\nOpis", "uprawnienia: zapis\n---\nOpis")
        )
        .hash,
        hash
    );
    assert_eq!(
        extension_hash(&strings(&["write", "ai"]), "x"),
        extension_hash(&strings(&["ai", "write"]), "x")
    );
}

#[test]
fn errors_name_the_page_lines() {
    let f = fixture();
    let e = page_of(
        "Licznik słów.md",
        "---\ntags: [rozszerzenie]\n---\nOpis.\n\n```luau\nbrulion.command(\"policz\", function()\n    local t = nil\n    return t.pole\nend)\n```\n",
    );
    load_ok(&f.engine, &e.extension());
    let r = f.engine.run_command(&e.id, "policz", &VariantMap::new());
    assert!(
        r.error.starts_with("Licznik słów:9: attempt to index nil"),
        "{}",
        r.error
    );
    let broken = page_of("Zepsute.md", "tags:: rozszerzenie\n\n```luau\nx = = 1\n```");
    let bad = f.engine.load(&broken.extension());
    assert_eq!(bad.status, Status::Error);
    assert!(bad.error.starts_with("Zepsute:4:"), "{}", bad.error);
}

#[test]
fn a_new_extension_page_runs() {
    // (language, command, view)
    let rows = [
        ("pl", "powitanie", "projekty"),
        ("en", "hello", "projects"),
        ("de", "hallo", "projekte"),
        ("fr", "hello", "projects"), // another language: English
    ];
    for (language, command, view) in rows {
        let content = new_extension_page(language);
        let note = note_of("Moje.md", &content);
        assert!(is_extension_page(&note), "{language}");
        let e = read_page_extension("Moje.md", &note, &content);
        assert!(
            e.problems.is_empty(),
            "{language}: {}",
            e.problems.join(", ")
        );
        assert!(!e.description.is_empty());
        assert!(e.permissions.is_empty()); // the example only reads
        let f = fixture();
        load_ok(&f.engine, &e.extension());
        assert_eq!(f.engine.commands().len(), 1, "{language}");
        assert_eq!(f.engine.commands()[0].name, command);
        let hello = f.engine.run_command(&e.id, command, &VariantMap::new());
        assert!(
            hello.value.to_qstring().ends_with("2026-11-11"),
            "{}",
            hello.value.to_qstring()
        );
        assert_eq!(f.engine.views().len(), 1);
        assert_eq!(f.engine.views()[0].name, view);
        assert!(!f.engine.views()[0].label.is_empty());
        let rendered = f.engine.render(&e.id, view, &VariantMap::new());
        assert!(rendered.ok(), "{}", rendered.error);
        assert_eq!(rendered.value.get("type").to_qstring(), "empty"); // no pages tagged
        let hooks = f.engine.hooks("save");
        assert_eq!(hooks.len(), 1);
        let mut event = VariantMap::new();
        event.insert("page".into(), "Żółw".into());
        assert!(f.engine.run_hook(hooks[0].id, &event).ok());
        assert!(
            f.host.borrow().logs.last().unwrap().ends_with(": Żółw"),
            "{}",
            f.host.borrow().logs.last().unwrap()
        );
    }
}

#[test]
fn page_from_code() {
    let hello = "brulion.command(\"hej\", function() return \"Cześć\" end)";
    // (name, language, description, permissions, code, expected ("" = only read back))
    let rows: Vec<(&str, &str, &str, Vec<String>, String, String)> = vec![
        (
            "pl",
            "pl",
            "Liczy słowa",
            strings(&["zapis", "ai"]),
            hello.to_string(),
            format!(
                "---\ntags:\n  - rozszerzenie\nopis: Liczy słowa\nuprawnienia:\n  - ai\n  - zapis\n---\n```luau\n{hello}\n```\n"
            ),
        ),
        (
            "en, only reads",
            "en",
            "",
            Vec::new(),
            format!("{hello}\r\n\r\n"),
            format!("---\ntags:\n  - extension\n---\n```luau\n{hello}\n```\n"),
        ),
        // A colon, a hash and quotes in the description survive as YAML; a fence in the code (a
        // Markdown string) gets a longer fence around it.
        (
            "tricky",
            "en",
            "Sums: #tags \"quoted\"",
            strings(&["write"]),
            "local md = [[\n```\ncode\n```\n]]\nbrulion.command(\"x\", function() return md end)"
                .to_string(),
            String::new(),
        ),
    ];
    for (name, language, description, permissions, code, expected) in rows {
        let content = extension_page_text(language, description, &permissions, &code);
        if !expected.is_empty() {
            assert_eq!(content, expected, "{name}");
        }
        let note = note_of("Licznik słów.md", &content);
        assert!(is_extension_page(&note), "{name}");
        let e = read_page_extension("Licznik słów.md", &note, &content);
        assert!(e.problems.is_empty(), "{name}: {}", e.problems.join(", "));
        assert_eq!(e.description, description, "{name}");
        assert_eq!(
            e.permissions,
            permissions_from(&permissions, None),
            "{name}"
        );
        assert_eq!(e.code, code.replace("\r\n", "\n").trim(), "{name}");
        assert_eq!(e.blocks, 1, "{name}");
        let f = fixture();
        load_ok(&f.engine, &e.extension());
        assert_eq!(f.engine.commands().len(), 1, "{name}");
    }
}

#[test]
fn error_line_of_a_message() {
    let rows: [(&str, &str, &str, Option<usize>); 7] = [
        (
            "page line",
            "Licznik słów",
            "Licznik słów:14: attempt to index nil\nstack",
            Some(13),
        ),
        ("another page", "Licznik", "Licznik słów:14: x", None),
        ("no line", "Żółw", "Żółw: x", None),
        ("no colon after", "Żółw", "Żółw:12 x", None),
        ("line 0", "Żółw", "Żółw:0: x", None),
        ("title with a colon", "A: b", "A: b:3: x", Some(2)),
        ("empty", "Żółw", "", None),
    ];
    for (name, title, error, line) in rows {
        assert_eq!(error_line(title, error), line, "{name}");
    }
}

#[test]
fn builtins_keep_no_source_until_loaded() {
    // The built-ins hold no copy of their source's text — only the program's own, read when one
    // is loaded (and for its page).
    for b in builtin_extensions() {
        let id = &b.extension.id;
        assert!(b.extension.source.is_empty(), "{id}");
        assert!(b.extension.embedded_source.is_some(), "{id}");
        let text = source_text(&b.extension);
        assert!(
            text.contains("brulion.command") || text.contains("brulion.view"),
            "{id}"
        );
        assert_eq!(source_bytes(&b.extension), text.into_bytes(), "{id}");
        let f = fixture();
        let loaded = f.engine.load(&b.extension);
        assert_eq!(loaded.status, Status::Ok, "{id}: {}", loaded.error);
    }
    // An extension of its own text: that text.
    let own = Extension::new("own", "return {}");
    assert_eq!(source_bytes(&own), b"return {}");
    assert_eq!(source_text(&own), "return {}");
}

#[test]
fn assistants_source_keeps_its_permissions() {
    // The assistant changes the app too (its tools over brulion.app): its source as a page asks
    // for `app` as well, in the page's language, and reads back as the built-in's.
    let rows = [
        ("pl", "uprawnienia: [ai, aplikacja, zapis]\n"),
        ("en", "permissions: [ai, app, write]\n"),
        ("de", "permissions: [ai, app, write]\n"), // English keys
    ];
    for (language, line) in rows {
        let assistant = builtin_extension("asystent");
        assert_eq!(assistant.permissions, vec!["ai", "app", "write"]);
        let content = builtin_source_page(&assistant, language);
        assert!(
            content.contains(line),
            "{language}: {}",
            &content[..300.min(content.len())]
        );
        let title = if language == "en" {
            "AI assistant"
        } else {
            "Asystent AI"
        };
        let path = format!("{title}.md");
        let page = page_of(&path, &content);
        assert!(
            page.problems.is_empty(),
            "{language}: {}",
            page.problems.join(", ")
        );
        assert_eq!(page.permissions, assistant.permissions, "{language}");
    }
}

#[test]
fn builtin_source_as_a_page() {
    // The gym's source as a page of the notebook runs like the built-in: the same commands and
    // views, under the same id (the page overrides it), with the built-in's data.
    for language in ["pl", "en", "de"] {
        let gym = builtin_extension("silownia");
        assert!(!source_text(&gym).is_empty());
        let content = builtin_source_page(&gym, language);
        // Its words in the page's language, the keys English but in Polish.
        let words: &[&str] = match language {
            "pl" => &[
                "zastępuje: silownia\n",
                "**kod wbudowanego rozszerzenia**",
                "\n## Początek\n",
            ],
            "en" => &[
                "overrides: silownia\n",
                "**source of a built-in extension**",
                "\n## Start\n",
            ],
            _ => &[
                "overrides: silownia\n",
                "**Code einer eingebauten Erweiterung**",
                "\n## Anfang\n",
            ],
        };
        for word in words {
            assert!(content.contains(word), "{language}: {word}");
        }
        assert!(content.contains("\n## Parsing\n"));
        assert!(content.contains("\n## Views\n"));
        let title = if language == "en" { "Gym" } else { "Siłownia" };
        let path = format!("{title}.md");
        let note = note_of(&path, &content);
        assert!(is_extension_page(&note));
        let page = read_page_extension(&path, &note, &content);
        assert!(
            page.problems.is_empty(),
            "{language}: {}",
            page.problems.join(", ")
        );
        assert_eq!(page.permissions, gym.permissions);
        assert_eq!(page.overrides, gym.id);
        assert!(page.blocks > 5);

        let f = fixture();
        assert!(f.engine.load(&gym).ok());
        let commands = f.engine.commands();
        let views = f.engine.views();
        f.engine.unload(&gym.id);
        let mut from_page = page.extension();
        from_page.id = gym.id.clone(); // what the app does for a page named like a built-in
        from_page.data = gym.data.clone();
        let loaded = f.engine.load(&from_page);
        assert!(loaded.ok(), "{}", loaded.error);
        assert_eq!(f.engine.commands().len(), commands.len());
        for (a, b) in f.engine.commands().iter().zip(&commands) {
            assert_eq!(a.name, b.name);
        }
        assert_eq!(f.engine.views().len(), views.len());
        assert_eq!(builtin_for(&page.id), gym.id); // "Siłownia" and "Gym" both name it too
        assert!(builtin_for("licznik-slow").is_empty());
    }
}

#[test]
fn assistant_answers_a_chat_turn() {
    // The built-in AI assistant: a turn of a conversation goes to brulion.ai with the text of the
    // page it is about and the agent's tools (tst_extensions_assistant: the tools on a notebook);
    // the answer is the command's value, as the model wrote it (the app writes it into the
    // conversation), and nothing is written by the command itself.
    let nb = Nb::open(
        &[(
            "Trening A.md",
            "tags:: plan-treningowy\n\n- [[Przysiad]] 3×5\n",
        )],
        options_at(date(2026, 11, 11).at(9, 0, 0, 0), false),
    );
    let assistant = builtin_extension("asystent");
    assert!(assistant.permissions.contains(&"ai".to_string()));
    load_ok(&nb.engine, &assistant);
    assert_eq!(nb.engine.commands().len(), 1);
    let messages = Variant::List(vec![vmap([
        ("role", vtext("user")),
        ("content", vtext("O czym to jest?")),
    ])]);
    let mut ctx = VariantMap::new();
    ctx.insert("page".into(), vtext("Trening A"));
    ctx.insert("messages".into(), messages.clone());
    let mut r = nb.engine.run_command("asystent", "chat", &ctx);
    assert_eq!(r.status, Status::Suspended);
    let request = r.value.get("request");
    assert_eq!(r.value.get("kind").to_qstring(), "ai");
    let first = request.get("messages").to_list()[0]
        .get("content")
        .to_qstring();
    assert!(first.contains("[[Przysiad]] 3×5"), "{first}");
    assert!(first.ends_with("O czym to jest?"));
    assert!(!request.get("system").to_qstring().is_empty());
    assert!(!request.get("tools").to_list().is_empty());
    let answer = "Plan siłowy.\n\n## Ćwiczenia\n- Przysiad\n1. Martwy ciąg\n```\nkod\n```";
    r = nb.engine.resume_call(
        r.call,
        &vmap([("text", vtext(answer)), ("raw", vtext("[]"))]),
    );
    assert!(r.ok(), "{}", r.error);
    assert_eq!(r.value.to_qstring(), answer);
    assert_eq!(nb.on_disk("journals/2026-11-11.md"), "<missing>");
    // An error of the model is the command's error.
    let mut ctx = VariantMap::new();
    ctx.insert("page".into(), vtext(""));
    ctx.insert("messages".into(), messages);
    r = nb.engine.run_command("asystent", "chat", &ctx);
    assert_eq!(r.status, Status::Suspended);
    r = nb.engine.resume_call(
        r.call,
        &vmap([("error", vtext("the API key was refused (HTTP 401)"))]),
    );
    assert_eq!(r.status, Status::Error);
    assert!(
        r.error.contains("brulion.ai: the API key was refused"),
        "{}",
        r.error
    );
    assert_eq!(nb.on_disk("journals/2026-11-11.md"), "<missing>");
}
