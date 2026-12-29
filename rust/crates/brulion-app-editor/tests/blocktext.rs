//! Pure helpers of the block editor (`blocktext`): block shapes and the inline edit mapping,
//! fences, token edits, completion triggers, slash commands, query / frontmatter data — the rows
//! of `tests/app/editor/tst_editor_blocktext.cpp`, function by function. Positions the C++ rows
//! give in UTF-16 units are converted to bytes (`brulion-text-offsets`); for ASCII rows they are
//! the same.
//!
//! Not here: `linkPartMaps`, `malformedLinkPartMaps` and `linkPartRoutes` test `editorhost.h`,
//! and `textDeltas`' check of `EditorInput::changedRange` tests `editorinput.h` — neither is
//! `blocktext`.

use brulion_app_editor::blocktext::*;
use brulion_dates::{UiLocale, parse_date_spec};
use brulion_markdown::{
    BlockDocument, BlockEntry, BlockKind, TokenKind, Value, VaultConfig as MdConfig, parse_note,
};
use brulion_text_offsets::utf8_offset;
use jiff::civil::Time;
use jiff::tz::TimeZone;
use std::collections::BTreeMap;

fn entry_of(content: &str, index: usize) -> BlockEntry {
    BlockDocument::new(content).at(index).clone()
}

fn entry(content: &str) -> BlockEntry {
    entry_of(content, 0)
}

/// The blocks of a document as a reload sees them: kind, depth, block id and body of each.
fn blocks_of(doc: &BlockDocument) -> Vec<String> {
    (0..doc.count())
        .map(|i| {
            let e = doc.at(i);
            format!(
                "{}/{}/{}/{}",
                kind_name(e.kind),
                e.depth,
                e.block_id,
                e.body
            )
        })
        .collect()
}

/// What the index takes from a note: tasks, block ids, links, tags and reminders.
fn indexed_of(content: &str) -> String {
    let n = parse_note(
        "Notatki/Strona.md",
        content,
        &MdConfig::default(),
        &TimeZone::UTC,
    );
    let tasks: Vec<&str> = n.tasks.iter().map(|t| t.text.as_str()).collect();
    let ids: Vec<&str> = n.block_ids.keys().map(String::as_str).collect();
    let links: Vec<&str> = n.links.iter().map(|l| l.target.as_str()).collect();
    format!(
        "tasks={} ids={} links={} tags={} reminders={}",
        tasks.join("|"),
        ids.join(","),
        links.join(","),
        n.tags.join(","),
        n.reminders.len()
    )
}

fn strings(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| (*s).to_owned()).collect()
}

// ---------------------------------------------------------------------------------------------

#[test]
fn pasted_web_pictures() {
    let kot = "https://example.com/kot.jpg";
    let pies = "https://example.com/pies.webp";
    type Row<'a> = (&'a str, String, Vec<&'a str>, Vec<&'a str>, Vec<&'a str>);
    let rows: Vec<Row<'_>> = vec![
        (
            "a link alone",
            "https://www.amazon.pl/dp/B0DBM1CTLM".into(),
            vec![],
            vec![kot],
            vec![],
        ),
        (
            "a picture pasted",
            format!("Kot ![Mój kot]({kot})"),
            vec![],
            vec![kot],
            vec![kot],
        ),
        (
            "already on the page",
            format!("![]({kot})"),
            vec![kot],
            vec![kot],
            vec![],
        ),
        (
            "in code: not shown",
            format!("`![]({kot})`"),
            vec![],
            vec![],
            vec![],
        ),
        (
            "a linked thumbnail",
            format!("[![]({kot})](https://www.amazon.pl/dp/B0DBM1CTLM)"),
            vec![],
            vec![kot],
            vec![],
        ),
        (
            "twice, two lines",
            format!("![]({kot})\n- ![]({pies}) ![]({kot})"),
            vec![],
            vec![pies, kot],
            vec![kot, pies],
        ),
        (
            "not a web picture",
            "![](assets/kot.jpg)".into(),
            vec![],
            vec![],
            vec![],
        ),
    ];
    for (name, pasted, before, after, offered) in rows {
        assert_eq!(
            brulion_app_editor::blocktext::pasted_web_pictures(&pasted, &before, &after),
            strings(&offered),
            "{name}"
        );
    }
}

#[test]
fn x_post_embeds_are_not_web_pictures() {
    let x_url = "https://x.com/mhelcig/status/2134274180698808668";
    let tw_url = "https://twitter.com/janusz/status/1234567890123456789";
    let fx_url = "https://fxtwitter.com/lukasz_zolc/status/777888999/video/1";
    let vx_url = "https://vxtwitter.com/lukasz_zolc/status/777888998";
    let fixup_url = "https://fixupx.com/lukasz_zolc/status/777888997";
    assert!(embeds_of(&format!("![Praca RCO]({x_url})")).is_empty());
    assert!(embeds_of(&format!("![[{tw_url}|opis ąćęłńóśźż]]")).is_empty());
    assert!(embeds_of(&format!("![Wpis żółć|400]({fx_url} \"Tytuł\")")).is_empty());
    assert!(embeds_of(&format!("![]({vx_url})")).is_empty());
    assert!(embeds_of(&format!("![[{fixup_url}|500]]")).is_empty());
    let empty: &[&str] = &[];
    assert_eq!(
        brulion_app_editor::blocktext::pasted_web_pictures(
            &format!(
                "![]({x_url})\n![[{tw_url}]]\n![żółć|400]({fx_url})\n![]({vx_url})\n![[{fixup_url}]]"
            ),
            empty,
            empty,
        ),
        Vec::<String>::new()
    );
}

#[test]
fn youtube_embeds_are_not_web_pictures() {
    let yt_watch = "https://www.youtube.com/watch?v=dQw4w9WgXcQ";
    let yt_short = "https://youtu.be/9bZkp7q19f0?t=1m23s";
    let yt_shorts = "https://www.youtube.com/shorts/AbCdEf_12-9";
    let yt_nocookie = "https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ";
    assert!(embeds_of(&format!("![Wykład]({yt_watch})")).is_empty());
    assert!(embeds_of(&format!("![[{yt_short}|opis żółć]]")).is_empty());
    assert!(embeds_of(&format!("![]({yt_shorts})")).is_empty());
    assert!(embeds_of(&format!("![[{yt_nocookie}|640]]")).is_empty());
    let empty: &[&str] = &[];
    assert_eq!(
        brulion_app_editor::blocktext::pasted_web_pictures(
            &format!("![]({yt_watch})\n![[{yt_short}]]\n![]({yt_shorts})\n![[{yt_nocookie}]]"),
            empty,
            empty,
        ),
        Vec::<String>::new()
    );
}

#[test]
fn vimeo_spotify_soundcloud_loom_embeds_are_not_web_pictures() {
    let urls = [
        "https://vimeo.com/123456789",
        "https://player.vimeo.com/video/123456789?dnt=1",
        "https://open.spotify.com/track/4cOdK2wGLETKBW3PvgPWqT",
        "https://open.spotify.com/intl-pl/episode/4cOdK2wGLETKBW3PvgPWqT",
        "https://soundcloud.com/jan-kowalski/moj-utwor",
        "https://soundcloud.com/jan-kowalski/sets/album-zolw",
        "https://w.soundcloud.com/player/?url=https%3A%2F%2Fsoundcloud.com%2Fjan-kowalski%2Fmoj-utwor",
        "https://www.loom.com/share/e5b8c04bca094dd8a5507925ab887002",
        "https://www.loom.com/embed/e5b8c04bca094dd8a5507925ab887002",
    ];
    let mut pasted = String::new();
    for url in urls {
        assert!(embeds_of(&format!("![Opis]({url})")).is_empty(), "md {url}");
        assert!(
            embeds_of(&format!("![[{url}|opis ąćęłńóśźż]]")).is_empty(),
            "wiki {url}"
        );
        pasted.push_str(&format!("![]({url})\n![[{url}|opis ąćęłńóśźż]]\n"));
    }
    let empty: &[&str] = &[];
    assert_eq!(
        brulion_app_editor::blocktext::pasted_web_pictures(&pasted, empty, empty),
        Vec::<String>::new()
    );

    let real_pic = "https://example.com/okladka.png";
    let with_real = format!("{pasted}![Okładka]({real_pic})\n");
    let found = embeds_of(&with_real);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].target, real_pic);
    assert!(found[0].web);
    assert_eq!(
        brulion_app_editor::blocktext::pasted_web_pictures(&with_real, empty, &[real_pic]),
        vec![real_pic.to_owned()]
    );
}

#[test]
fn bluesky_reddit_codepen_figma_embeds_are_not_web_pictures() {
    let urls = [
        "https://bsky.app/profile/jay.bsky.team/post/3l6oveex3ii2l",
        "https://bsky.app/profile/did:plc:z72i7hdynmk6r22z27h6tvur/post/3l6oveex3ii2l",
        "https://embed.bsky.app/embed/did:plc:z72i7hdynmk6r22z27h6tvur/app.bsky.feed.post/3l6oveex3ii2l",
        "https://www.reddit.com/r/rust/comments/1abc2de/rust_2024_edition/",
        "https://old.reddit.com/r/polska/comments/1abc2de/za%C5%BC%C3%B3%C5%82%C4%87/",
        "https://reddit.com/r/rust/comments/1abc2de/comment/k123456/",
        "https://embed.reddit.com/r/rust/comments/1abc2de/rust_2024_edition/",
        "https://codepen.io/jan_kowalski/pen/PoZgQWE",
        "https://codepen.io/jan_kowalski/embed/PoZgQWE?default-tab=result",
        "https://www.figma.com/design/LKQ4FJ4bTnCSjedbRpk931/Nocny-2?node-id=1-2",
        "https://figma.com/file/LKQ4FJ4bTnCSjedbRpk931/Projekt",
        "https://www.figma.com/board/LKQ4FJ4bTnCSjedbRpk931/Tablica",
        "https://www.figma.com/proto/LKQ4FJ4bTnCSjedbRpk931/Prototyp",
        "https://embed.figma.com/design/LKQ4FJ4bTnCSjedbRpk931?embed-host=share",
        "https://www.figma.com/embed?embed_host=share&url=https%3A%2F%2Fwww.figma.com%2Fdesign%2FLKQ4FJ4bTnCSjedbRpk931%2FNocny-2",
    ];
    let mut pasted = String::new();
    for url in urls {
        assert!(embeds_of(&format!("![Opis]({url})")).is_empty(), "md {url}");
        assert!(
            embeds_of(&format!("![[{url}|opis ąćęłńóśźż]]")).is_empty(),
            "wiki {url}"
        );
        pasted.push_str(&format!("![]({url})\n![[{url}|opis ąćęłńóśźż]]\n"));
    }
    let empty: &[&str] = &[];
    assert_eq!(
        brulion_app_editor::blocktext::pasted_web_pictures(&pasted, empty, empty),
        Vec::<String>::new()
    );

    let real_pic = "https://example.com/okladka.png";
    let with_real = format!("{pasted}![Okładka]({real_pic})\n");
    let found = embeds_of(&with_real);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].target, real_pic);
    assert!(found[0].web);
    assert_eq!(
        brulion_app_editor::blocktext::pasted_web_pictures(&with_real, empty, &[real_pic]),
        vec![real_pic.to_owned()]
    );
}

/// (name, body, is fence, lang, inner, closed)
const FENCES: &[(&str, &str, bool, &str, &str, bool)] = &[
    (
        "calc",
        "```calc\nx = 1\ny = 2\n```",
        true,
        "calc",
        "x = 1\ny = 2",
        true,
    ),
    (
        "tilde query",
        "~~~Query\ntype:tasks\n~~~",
        true,
        "query",
        "type:tasks",
        true,
    ),
    ("unclosed", "```js\nlet a", true, "js", "let a", false),
    ("empty closed", "```\n```", true, "", "", true),
    ("empty inner line", "```calc\n\n```", true, "calc", "", true),
    ("longer closing", "```\nx\n`````", true, "", "x", true),
    (
        "tab-indented fence",
        "\t```js\n\tx\n\t```",
        true,
        "js",
        "\tx",
        true,
    ),
    (
        "shorter closing is content",
        "````\nx\n```",
        true,
        "",
        "x\n```",
        false,
    ),
    ("two backticks", "``\nx\n``", false, "", "", false),
    ("backtick in info", "``` a`b\nx\n```", false, "", "", false),
    ("paragraph", "zwykły tekst", false, "", "", false),
    (
        "id after closing",
        "```js\nlet a\n```\n^kod123",
        true,
        "js",
        "let a",
        true,
    ),
    (
        "first of two closings",
        "```\na\n```\nb\n```",
        true,
        "",
        "a",
        true,
    ),
    (
        "nbsp after closing",
        "```js\nx\n```\u{a0}",
        true,
        "js",
        "x\n```\u{a0}",
        false,
    ),
    (
        "nbsp before closing",
        "```js\nx\n\u{a0}```",
        true,
        "js",
        "x\n\u{a0}```",
        false,
    ),
    (
        "spaces and tabs around closing",
        "```js\nx\n \t```\t ",
        true,
        "js",
        "x",
        true,
    ),
];

#[test]
fn fences() {
    for &(name, body, is_fence, lang, inner, closed) in FENCES {
        let f = parse_fence(body);
        assert_eq!(f.is_some(), is_fence, "{name}");
        let Some(f) = f else { continue };
        assert_eq!(f.lang, lang, "{name}");
        assert_eq!(f.inner, inner, "{name}");
        assert_eq!(f.closed, closed, "{name}");
    }
}

#[test]
fn fence_lines_after_closing() {
    let rows: &[(&str, &str, &str, &str, bool)] = &[
        ("nothing", "```js\nx\n```", "```", "", true),
        ("block id", "```js\nx\n```\n^kod123", "```", "^kod123", true),
        (
            "blank line and id",
            "```js\nx\n```\n\n^kod123",
            "```",
            "\n^kod123",
            true,
        ),
        (
            "logseq properties",
            "~~~\nx\n~~~~\nid:: 650f1c2a-0000-4000-8000-000000000001\ncollapsed:: true",
            "~~~~",
            "id:: 650f1c2a-0000-4000-8000-000000000001\ncollapsed:: true",
            true,
        ),
        (
            "text",
            "```js\nx\n```\nopis [[Inna]] #tag",
            "```",
            "opis [[Inna]] #tag",
            false,
        ),
        (
            "second fence",
            "```js\nx\n```\n```py\ny\n```",
            "```",
            "```py\ny\n```",
            false,
        ),
        (
            "id after text",
            "```js\nx\n```\nżółw\n^kod123",
            "```",
            "żółw\n^kod123",
            false,
        ),
        (
            "nbsp before id",
            "```js\nx\n```\n\u{a0}^kod123",
            "```",
            "\u{a0}^kod123",
            false,
        ),
        (
            "indented property",
            "```js\nx\n```\n \tid:: 650f1c2a-0000-4000-8000-000000000001",
            "```",
            " \tid:: 650f1c2a-0000-4000-8000-000000000001",
            true,
        ),
    ];
    for &(name, body, close_line, after, only_metadata) in rows {
        let f = parse_fence(body).expect(name);
        assert!(f.closed, "{name}");
        assert_eq!(f.inner, "x", "{name}");
        assert_eq!(f.close_line, close_line, "{name}");
        assert_eq!(f.after, after, "{name}");
        assert_eq!(f.only_metadata_after, only_metadata, "{name}");
    }
}

#[test]
fn missing_closing_fences() {
    let rows: &[(&str, &str, &str)] = &[
        ("no fence", "Zażółć gęślą jaźń\n`kod`", ""),
        ("closed", "Akapit\n```js\nkod\n```", ""),
        ("opened in a paragraph", "Akapit\n```js\nkod", "```"),
        ("lone opening line", "```js", "```"),
        ("longer tilde fence", "tekst\n  ~~~~~ py\ny\n~~~", "~~~~~"),
        ("second fence open", "```\na\n```\n````\nb", "````"),
        ("nbsp closing is code", "```\na\n```\u{a0}", "```"),
        ("quoted fence", "> ```js\n> kod", ""),
        ("backtick in info", "``` a`b\nx", ""),
        ("task text", "[ ] ```js", ""),
        ("in a display formula", "$$\na\n~~~\nb\n$$", ""),
        ("in an item's formula", "Wzór:\n$$\n```\n$$\ndalej", ""),
        ("after a display formula", "$$\na\n$$\n```js\nkod", "```"),
        ("formula not closed", "$$\n```\nb", "```"),
        ("blank line ends the formula", "$$\n\n```\n$$", "```"),
        ("$$ in code", "```\n$$\n```\n$$\n```", "```"),
    ];
    for &(name, body, closing) in rows {
        assert_eq!(missing_closing_fence(body), closing, "{name}");
    }
}

#[test]
fn fence_markers_and_lengths() {
    let backtick = parse_fence("````js\nx\n````").unwrap();
    assert_eq!(backtick.marker, '`');
    assert_eq!(backtick.length, 4);
    assert_eq!(backtick.lang, "js");
    let tilde = parse_fence("~~~~\nx\n~~~").unwrap();
    assert!(!tilde.closed);
    assert_eq!(tilde.marker, '~');
    assert_eq!(tilde.length, 4);
}

#[test]
fn code_fence_widening() {
    let plain = entry("```\na\n```\n");
    // A closing fence typed between the hidden fences is code: the fences grow around it.
    assert_eq!(
        body_with_edit_text(&plain, "a\n```\nb"),
        "````\na\n```\nb\n````"
    );
    assert_eq!(
        body_with_edit_text(&plain, "```\n``````\n```"),
        "```````\n```\n``````\n```\n```````"
    );
    // The info string and the indentation of the opening fence are kept.
    let js = entry("```js\na\n```\n");
    assert_eq!(body_with_edit_text(&js, "a\n```"), "````js\na\n```\n````");
    // Backticks and tildes are independent fence characters.
    let tilde = entry("~~~\na\n~~~\n");
    assert_eq!(body_with_edit_text(&tilde, "a\n~~~"), "~~~~\na\n~~~\n~~~~");
    assert_eq!(body_with_edit_text(&tilde, "a\n```"), "~~~\na\n```\n~~~");
    // A fence that is not closed yet is closed by a typed closing line: it is not widened.
    let open = entry("```js\na\n");
    assert_eq!(body_with_edit_text(&open, "a\n```"), "```js\na\n```");
    // A block id or properties after the closing fence stay after it.
    let with_id = entry("```js\na\n```\n^kod123\n\nPo\n");
    assert_eq!(
        body_with_edit_text(&with_id, "b\n```"),
        "````js\nb\n```\n````\n^kod123"
    );
    let with_property = entry("- ```js\n  a\n  ```\n  id:: 650f1c2a-0000-4000-8000-000000000001\n");
    assert_eq!(
        body_with_edit_text(&with_property, "a\n```"),
        "````js\na\n```\n````\nid:: 650f1c2a-0000-4000-8000-000000000001"
    );
    // A closing fence long enough already stays as it is.
    let long_close = entry("```\na\n``````\n");
    assert_eq!(
        body_with_edit_text(&long_close, "a\n```"),
        "````\na\n```\n``````"
    );
    // Text after the closing fence (in a list item) is edited with the fence: nothing widens.
    let mixed = entry("- ```js\n  a\n  ```\n  opis #tag\n");
    assert_eq!(shape_of(&mixed).edit_text, "a\n```\nopis #tag");
    assert_eq!(
        body_with_edit_text(&mixed, "b\n```\nopis #tag"),
        "```js\nb\n```\nopis #tag"
    );
    // A fence stays wide when the line that needed it is removed.
    let wide = entry("````\na\n```\nb\n````\n");
    assert_eq!(body_with_edit_text(&wide, "a\nb"), "````\na\nb\n````");
    // Two backticks do not close a three-backtick fence.
    assert_eq!(body_with_edit_text(&plain, "a\n``"), "```\na\n``\n```");
    // The same works for a code block inside a list item.
    let item = entry("- ```\n  a\n  ```\n");
    assert_eq!(item.kind, BlockKind::ListItem);
    assert_eq!(body_with_edit_text(&item, "a\n```"), "````\na\n```\n````");
    // A tab-indented closing fence stays a fence when it is widened.
    let tab_close = entry("```\na\n\t```\n");
    assert_eq!(
        body_with_edit_text(&tab_close, "a\n```"),
        "````\na\n```\n\t````"
    );
}

const EDIT_MAPPING: &[(&str, &str)] = &[
    (
        "code with id, task after",
        "```js\nlet a = 1;\n```\n^kod123\n\n- [ ] Zadzwonić do mamy #praca ⏰ 2026-10-22 09:00\n- Spotkanie [[Inna]]\n",
    ),
    (
        "id after a blank line",
        "```js\nx\n```\n\n^kod123\n\nPo #tag\n",
    ),
    (
        "logseq id:: and a child",
        "- ```js\n  let a = 1;\n  ```\n  id:: 650f1c2a-0000-4000-8000-000000000001\n  - [ ] dziecko #ważne ⏰ 2026-10-22 09:00\n- dalej [[Inna]]\n",
    ),
    (
        "item with id and a child",
        "- ```js\n  let a = 1;\n  ```\n  ^kod123\n  - [ ] dziecko\n- dalej\n",
    ),
    (
        "item properties",
        "- ```py\n  x = 1\n  ```\n  collapsed:: true\n  tags:: [[Projekt]], #kod\n  - dziecko\n",
    ),
    (
        "item text after code",
        "- ```js\n  let a = 1;\n  ```\n  opis [[Inna]] #tag\n  - [ ] dziecko ⏰ 2026-10-22 09:00\n- dalej\n",
    ),
    (
        "item with two fences",
        "- ```js\n  x\n  ```\n  #tag\n  ```py\n  y\n  ```\n- Po\n",
    ),
    (
        "crlf",
        "```js\r\nx\r\n```\r\n^kod123\r\n\r\n- [ ] zadanie\r\n- [[Inna]]\r\n",
    ),
    (
        "crlf item",
        "- ```js\r\n  a\r\n  ```\r\n  id:: 650f1c2a-0000-4000-8000-000000000001\r\n  - dziecko\r\n- b\r\n",
    ),
    (
        "tabs",
        "- rodzic\n\t- ```js\n\t  a\n\t  ```\n\t  ^tab1\n\t\t- [ ] wnuk #praca\n\t- dalej\n",
    ),
    (
        "tildes with info",
        "~~~python {.numberLines}\nprint('żółw')\n~~~\n^t1\n\nPo\n",
    ),
    ("backticks inside tildes", "~~~\n```\nx\n```\n~~~\n\nPo\n"),
    (
        "four backticks around three",
        "````md\n```js\nx\n```\n````\n^md1\n\nPo\n",
    ),
    ("longer closing", "```\nx\n`````\n^id1\n\nPo\n"),
    ("spaces around closing", "```\nx\n  ```  \n\nPo\n"),
    ("nbsp after closing", "```js\nx\n```\u{a0}\n\nPo #tag\n"),
    ("unclosed at the end", "Akapit\n\n```js\nkod\n"),
    (
        "unclosed mid page",
        "Akapit\n\n```js\nkod\n\n- [ ] zadanie\n",
    ),
    ("item unclosed until dedent", "- ```\n  code\n- next\n"),
    (
        "calc with id",
        "```calc\nx = 2\n```\n^calc1\n\n- [ ] zadanie\n",
    ),
    ("math item with id", "- ```math\n  x^2\n  ```\n  ^wzor1\n"),
    ("query", "```query\ntag:praca\n```\n"),
    (
        "nested item",
        "- a\n  - ```js\n    b\n    ```\n    ^zag1\n  - c\n",
    ),
    ("quoted code", "> ```js\n> x\n> ```\n\nPo\n"),
    ("text", "Akapit ąę\n\n- [ ] zadanie\n\t- dziecko\n"),
    ("frontmatter", "---\ntitle: Żółw\n---\n\n- a\n"),
    ("empty code", "```\n```\n\nPo\n"),
];

// The edit mapping of every block agrees with the core parser: the hidden prefix + edit text +
// hidden suffix is the body, the same edit text gives the same body, and typing in a block keeps
// the blocks a reload sees.
#[test]
fn edit_mapping_keeps_blocks() {
    for &(name, content) in EDIT_MAPPING {
        let doc = BlockDocument::new(content);
        assert_eq!(doc.to_string(), content, "{name}");
        for i in 0..doc.count() {
            let e = doc.at(i);
            let s = shape_of(e);
            let head = &e.body[..s.edit_offset];
            let tail = &e.body[e.body.len() - s.edit_suffix..];
            assert_eq!(format!("{head}{}{tail}", s.edit_text), e.body, "{name}");
            assert_eq!(body_with_edit_text(e, &s.edit_text), e.body, "{name}");
            let fenced = matches!(
                s.view,
                BlockView::Code
                    | BlockView::Calc
                    | BlockView::Query
                    | BlockView::Math
                    | BlockView::Mermaid
            );
            let fence = parse_fence(&e.body);
            let closed_fence = fenced
                && fence
                    .as_ref()
                    .is_some_and(|f| f.closed && f.only_metadata_after);
            let mixed = fenced
                && fence
                    .as_ref()
                    .is_some_and(|f| f.closed && !f.only_metadata_after);
            if fence
                .as_ref()
                .is_some_and(|f| f.closed && f.only_metadata_after)
                && e.body.contains('\n')
            {
                assert!(fenced, "{name}: {}", e.body); // a closed code block shows as code
            }
            let mut edits = Vec::new();
            if fenced {
                edits.push(format!("ą{}", s.edit_text));
            }
            if !mixed {
                edits.push(format!("{}ż", s.edit_text));
            }
            let widening = format!("{}\n```\n~~~~~\n````\n```", s.edit_text);
            if closed_fence {
                edits.push(widening.clone());
            }
            for edit in &edits {
                let body = body_with_edit_text(e, edit);
                if *edit != widening {
                    assert!(body.starts_with(head), "{name}: {body}");
                    assert!(body.ends_with(tail), "{name}: {body}");
                }
                let mut edited = BlockDocument::new(content);
                edited.set_body(i, &body);
                assert_eq!(edited.at(i).body, body, "{name}");
                assert_eq!(shape_of(edited.at(i)).edit_text, *edit, "{name}");
                assert_eq!(edited.at(i).block_id, e.block_id, "{name}");
                // A reload sees the blocks the editor has; nothing of the page became code.
                let saved = edited.to_string();
                assert_eq!(
                    blocks_of(&BlockDocument::new(&saved)),
                    blocks_of(&edited),
                    "{name}"
                );
                assert_eq!(BlockDocument::new(&saved).count(), doc.count(), "{name}");
                if fenced {
                    assert_eq!(indexed_of(&saved), indexed_of(content), "{name}");
                }
            }
        }
    }
}

// A fence opened by an edit of a text block is closed at the end of the block.
#[test]
fn fence_opened_in_text_is_closed() {
    let rows: &[(&str, &str, &str, &str)] = &[
        (
            "fence line in a paragraph",
            "Akapit\n\n- [ ] zadanie\n",
            "Akapit\n```",
            "Akapit\n```\n```",
        ),
        (
            "code in a paragraph",
            "Akapit\n",
            "Akapit\n```js\nkod",
            "Akapit\n```js\nkod\n```",
        ),
        (
            "whole paragraph",
            "Akapit\n",
            "```js\nkod",
            "```js\nkod\n```",
        ),
        (
            "list item",
            "- a\n  - dziecko\n",
            "a\n~~~~",
            "a\n~~~~\n~~~~",
        ),
        (
            "task",
            "- [ ] zadanie\n",
            "zadanie\n```",
            "[ ] zadanie\n```\n```",
        ),
        ("heading", "# Tytuł\n", "# Tytuł\n```", "# Tytuł\n```\n```"),
        (
            "quote",
            "> cytat\n",
            "> cytat\n```py",
            "> cytat\n```py\n```",
        ),
        (
            "longer tilde fence",
            "tekst\n",
            "tekst\n~~~~~ py\ny\n~~~",
            "tekst\n~~~~~ py\ny\n~~~\n~~~~~",
        ),
        (
            "nbsp closing is code",
            "tekst\n",
            "tekst\n```\ny\n```\u{a0}",
            "tekst\n```\ny\n```\u{a0}\n```",
        ),
        (
            "closing deleted",
            "- a\n  ```\n  b\n  ```\n",
            "a\n```\nbc",
            "a\n```\nbc\n```",
        ),
        (
            "fence typed after a closed one",
            "- a\n  ```\n  b\n  ```\n",
            "a\n```\nb\n```\n```",
            "a\n```\nb\n```\n```\n```",
        ),
        (
            "opening fence lengthened",
            "- Akapit\n  ```\n  ```\n",
            "Akapit\n````\n```",
            "Akapit\n````\n````",
        ),
        (
            "backspace over the opening fence",
            "- Akapit\n  ```\n  ```\n",
            "Akapit\n``\n```",
            "Akapit\n``",
        ),
        (
            "opening line deleted",
            "- a\n  ```js\n  kod\n  ```\n",
            "a\nkod\n```",
            "a\nkod",
        ),
        (
            "opening fence broken",
            "- a\n  ```\n  b\n  ```\n",
            "a\nx```\nb\n```",
            "a\nx```\nb",
        ),
        (
            "closing fence shortened",
            "- a\n  ````\n  b\n  ````\n",
            "a\n````\nb\n```",
            "a\n````\nb\n```\n````",
        ),
        (
            "new line after a lone fence",
            "```js\n",
            "```js\n",
            "```js\n\n```",
        ),
        (
            "lone fence item",
            "- ```js\n",
            "```js\nkod",
            "```js\nkod\n```",
        ),
        ("lone fence line", "Akapit\n", "```js", "```js"),
        (
            "quoted fence",
            "> cytat\n",
            "> cytat\n> ```",
            "> cytat\n> ```",
        ),
        (
            "closed",
            "Akapit\n",
            "Akapit\n```js\nkod\n```",
            "Akapit\n```js\nkod\n```",
        ),
        ("task text", "- [ ] a\n", "```js\nb", "[ ] ```js\nb"),
        (
            "unclosed in the file",
            "- a\n  ```\n  b\n",
            "a\n```\nbc",
            "a\n```\nbc",
        ),
        (
            "unclosed code block",
            "```js\nkod\n",
            "kod\nwięcej",
            "```js\nkod\nwięcej",
        ),
    ];
    for &(name, content, edit_text, body) in rows {
        assert_eq!(
            body_with_edit_text(&entry(content), edit_text),
            body,
            "{name}"
        );
    }
}

/// (name, content, index, view, edit text, offset (UTF-16 = bytes: the hidden parts are ASCII),
/// task)
const SHAPES: &[(&str, &str, usize, &str, &str, usize, &str)] = &[
    (
        "bullet",
        "- Zażółć gęślą jaźń\n",
        0,
        "text",
        "Zażółć gęślą jaźń",
        0,
        "",
    ),
    (
        "checkbox",
        "- [ ] Kupić mleko 📅 2026-10-16\n",
        0,
        "text",
        "Kupić mleko 📅 2026-10-16",
        4,
        "todo",
    ),
    ("done", "- [x] Zrobione\n", 0, "text", "Zrobione", 4, "done"),
    ("doing", "- [/] W toku\n", 0, "text", "W toku", 4, "doing"),
    (
        "logseq keyword",
        "- TODO Zadzwonić\n",
        0,
        "text",
        "Zadzwonić",
        5,
        "todo",
    ),
    ("empty task", "- [ ] \n", 0, "text", "", 4, "todo"),
    (
        "paragraph",
        "Akapit\ndruga linia\n",
        0,
        "text",
        "Akapit\ndruga linia",
        0,
        "",
    ),
    (
        "paragraph TODO",
        "TODO zadzwonić do Łucji\n",
        0,
        "text",
        "TODO zadzwonić do Łucji",
        0,
        "",
    ),
    (
        "paragraph checkbox",
        "[ ] to nie zadanie\n",
        0,
        "text",
        "[ ] to nie zadanie",
        0,
        "",
    ),
    (
        "paragraph after list",
        "- [ ] zadanie\n\n[x] tekst\n",
        1,
        "text",
        "[x] tekst",
        0,
        "",
    ),
    ("heading", "## Koszty\n", 0, "heading", "## Koszty", 0, ""),
    (
        "list heading",
        "- ## Sekcja\n",
        0,
        "heading",
        "## Sekcja",
        0,
        "",
    ),
    (
        "code",
        "```js\nlet a = 1\n```\n",
        0,
        "code",
        "let a = 1",
        6,
        "",
    ),
    ("calc", "```calc\nx = 2\n```\n", 0, "calc", "x = 2", 8, ""),
    (
        "query",
        "```query\ntag:dom\n```\n",
        0,
        "query",
        "tag:dom",
        9,
        "",
    ),
    (
        "math",
        "```math\n\\frac{1}{2}\n```\n",
        0,
        "math",
        "\\frac{1}{2}",
        8,
        "",
    ),
    (
        "latex fence",
        "```latex\nE = mc^2\n```\n",
        0,
        "math",
        "E = mc^2",
        9,
        "",
    ),
    ("tex fence", "```tex\nx^2\n```\n", 0, "math", "x^2", 7, ""),
    (
        "mermaid",
        "```mermaid\ngraph TD\nA-->B\n```\n",
        0,
        "mermaid",
        "graph TD\nA-->B",
        11,
        "",
    ),
    (
        "list mermaid",
        "- ```mermaid\n  pie\n  \"Psy\" : 3\n  ```\n",
        0,
        "mermaid",
        "pie\n\"Psy\" : 3",
        11,
        "",
    ),
    (
        "Mermaid case",
        "```Mermaid\ngraph TD\n```\n",
        0,
        "mermaid",
        "graph TD",
        11,
        "",
    ),
    (
        "view",
        "```view\nsilownia/today\nexercise: Przysiad\n```\n",
        0,
        "view",
        "silownia/today\nexercise: Przysiad",
        8,
        "",
    ),
    (
        "list view",
        "- ```view\n  nawyki/month\n  ```\n",
        0,
        "view",
        "nawyki/month",
        8,
        "",
    ),
    (
        "list math",
        "- ```math\n  a^2 + b^2 = c^2\n  ```\n",
        0,
        "math",
        "a^2 + b^2 = c^2",
        8,
        "",
    ),
    (
        "code with id",
        "```js\nlet a = 1\n```\n^kod123\n",
        0,
        "code",
        "let a = 1",
        6,
        "",
    ),
    (
        "calc with id",
        "```calc\nx = 2\n```\n\n^calc1\n",
        0,
        "calc",
        "x = 2",
        8,
        "",
    ),
    (
        "list code with id::",
        "- ```js\n  a\n  ```\n  id:: 650f1c2a-0000-4000-8000-000000000001\n",
        0,
        "code",
        "a",
        6,
        "",
    ),
    (
        "list code with text",
        "- ```js\n  a\n  ```\n  opis #tag\n",
        0,
        "code",
        "a\n```\nopis #tag",
        6,
        "",
    ),
    ("lone fence", "```calc\n", 0, "text", "```calc", 0, ""),
    ("lone fence item", "- ```js\n", 0, "text", "```js", 0, ""),
    (
        "list calc",
        "- ```calc\n  a = 1\n  ```\n",
        0,
        "calc",
        "a = 1",
        8,
        "",
    ),
    (
        "table",
        "| a | b |\n|---|---|\n| 1 | 2 |\n",
        0,
        "table",
        "| a | b |\n|---|---|\n| 1 | 2 |",
        0,
        "",
    ),
    (
        "list table",
        "- | a | b |\n  |---|---|\n  | 1 | 2 |\n",
        0,
        "table",
        "| a | b |\n|---|---|\n| 1 | 2 |",
        0,
        "",
    ),
    (
        "quote",
        "> Cytat\n> dalej\n",
        0,
        "quote",
        "> Cytat\n> dalej",
        0,
        "",
    ),
    (
        "callout",
        "> [!tip] Wskazówka\n> Treść\n",
        0,
        "callout",
        "> [!tip] Wskazówka\n> Treść",
        0,
        "",
    ),
    (
        "list quote",
        "- > cytat w liście\n",
        0,
        "quote",
        "> cytat w liście",
        0,
        "",
    ),
    ("rule", "a\n\n---\n\nb\n", 1, "rule", "---", 0, ""),
    (
        "frontmatter",
        "---\ntitle: x\ntags: [a]\n---\n\n- a\n",
        0,
        "frontmatter",
        "title: x\ntags: [a]",
        4,
        "",
    ),
    (
        "page properties",
        "typ:: plan\n\n- a\n",
        0,
        "frontmatter",
        "typ:: plan",
        0,
        "",
    ),
];

#[test]
fn shapes() {
    for &(name, content, index, view, edit_text, offset, task) in SHAPES {
        let e = entry_of(content, index);
        let s = shape_of(&e);
        assert_eq!(view_name(s.view), view, "{name}");
        assert_eq!(s.edit_text, edit_text, "{name}");
        assert_eq!(s.edit_offset, offset, "{name}");
        assert_eq!(task_status_name(s.task), task, "{name}");
        // The mapping is consistent: hidden prefix + edit text + hidden suffix == body.
        assert_eq!(
            format!(
                "{}{}{}",
                &e.body[..s.edit_offset],
                s.edit_text,
                &e.body[e.body.len() - s.edit_suffix..]
            ),
            e.body,
            "{name}"
        );
        // Writing the same edit text back gives the same body.
        assert_eq!(body_with_edit_text(&e, &s.edit_text), e.body, "{name}");
    }
}

#[test]
fn heading_levels() {
    assert_eq!(shape_of(&entry("# Tytuł\n")).heading_level, 1);
    assert_eq!(shape_of(&entry("- ### Trzeci\n")).heading_level, 3);
    assert_eq!(
        shape_of(&entry("- #tag nie nagłówek\n")).view,
        BlockView::Text
    );
    assert_eq!(
        shape_of(&entry("- [ ] # Zadanie-nagłówek\n")).view,
        BlockView::Heading
    );
}

#[test]
fn callout_types() {
    let s = shape_of(&entry("> [!WARNING]- Uwaga\n> treść\n"));
    assert_eq!(s.callout_type, "warning");
    assert!(s.callout_folded);
}

#[test]
fn body_from_edit_text() {
    // Task marker kept.
    let task = entry("- [ ] stare\n");
    assert_eq!(
        body_with_edit_text(&task, "nowe zadanie"),
        "[ ] nowe zadanie"
    );
    // A marker without trailing space gets one when text follows.
    let bare = entry("- [ ]\n");
    assert_eq!(shape_of(&bare).edit_text, "");
    assert_eq!(body_with_edit_text(&bare, "tekst"), "[ ] tekst");
    // Fences kept on their own lines.
    let code = entry("```calc\na = 1\n```\n");
    assert_eq!(
        body_with_edit_text(&code, "a = 2\nb = a * 3"),
        "```calc\na = 2\nb = a * 3\n```"
    );
    assert_eq!(body_with_edit_text(&code, ""), "```calc\n\n```");
    let math = entry("```math\nx = 1\n```\n");
    assert_eq!(
        body_with_edit_text(&math, "x = 2\\\\y = 3"),
        "```math\nx = 2\\\\y = 3\n```"
    );
    assert_eq!(body_with_edit_text(&math, ""), "```math\n\n```");
    let open_fence = entry("```js\nlet a\n");
    assert_eq!(body_with_edit_text(&open_fence, "x"), "```js\nx");
    let lone_fence = entry("```js\n"); // text until Enter
    assert_eq!(body_with_edit_text(&lone_fence, "```js2"), "```js2");
    let fm = entry("---\na: 1\n---\n");
    assert_eq!(
        body_with_edit_text(&fm, "a: 2\nb: ąę"),
        "---\na: 2\nb: ąę\n---"
    );
    // Plain bodies are replaced as they are.
    assert_eq!(body_with_edit_text(&entry("Akapit\n"), "Inny"), "Inny");
}

#[test]
fn without_marker() {
    assert_eq!(
        without_task_marker(&entry("- [x] Zrobione ✅ 2026-10-14\n")),
        "Zrobione ✅ 2026-10-14"
    );
    assert_eq!(without_task_marker(&entry("- DONE x\n")), "x");
    assert_eq!(without_task_marker(&entry("- zwykły\n")), "zwykły");
}

#[test]
fn plain_text() {
    assert_eq!(
        plain_text_of(
            &entry("- [ ] Kupić **płytki** w [[Castorama|Castoramie]] 📅 2026-10-16 ^abc\n"),
            80
        ),
        "Kupić płytki w Castoramie"
    );
    assert_eq!(
        plain_text_of(&entry("## Koszty remontu\n"), 80),
        "Koszty remontu"
    );
    assert_eq!(
        plain_text_of(
            &entry("- bardzo długi tekst bloku który się nie zmieści\n"),
            20
        ),
        "bardzo długi tekst…"
    );
    assert_eq!(
        plain_text_of(&entry("> [!tip] Wskazówka\n> treść\n"), 80),
        "Wskazówka treść"
    );
}

#[test]
fn query_data() {
    let q = query_info(
        "type:tasks status:open,doing -tag:praca \"żółty kot\" pilne",
        |_| unreachable!("no view: asked"),
    );
    assert_eq!(q.filters.len(), 3);
    assert_eq!(q.filters[0].key, "type");
    assert_eq!(q.filters[1].value, "open,doing");
    assert!(q.filters[2].negated);
    assert_eq!(q.terms, strings(&["żółty kot", "pilne"]));
    assert_eq!(q.view, "");
}

#[test]
fn frontmatter_data() {
    let yaml = frontmatter_properties("---\ntytuł: Remont łazienki\ntags: [projekt, dom]\n---");
    assert_eq!(yaml.len(), 2);
    assert_eq!(yaml[0].key, "tytuł");
    assert_eq!(yaml[0].value, "Remont łazienki");
    assert_eq!(yaml[1].value, "projekt, dom");
    // Typed: the panel's fields.
    assert_eq!(yaml[0].kind, "text");
    assert_eq!(yaml[1].kind, "tags");
    assert_eq!(yaml[1].items, strings(&["projekt", "dom"]));
    assert_eq!(yaml[1].source, "yaml");
    assert!(yaml[1].editable);
    let logseq = frontmatter_properties("typ:: plan\nautor:: [[Lem]]");
    assert_eq!(logseq.len(), 2);
    assert_eq!(logseq[1].value, "[[Lem]]");
    assert_eq!(logseq[1].kind, "list");
    assert_eq!(logseq[1].source, "logseq");
    assert_eq!(
        frontmatter_properties_info("typ:: plan").unwrap().source,
        "logseq"
    );
    assert_eq!(
        frontmatter_properties_info("---\nżółw\n---")
            .unwrap()
            .problem,
        "notMapping"
    );
    assert!(frontmatter_properties_info("zwykły akapit").is_none());
    // The note mode key is the page header's toggle, not a property (YAML only).
    let mode = frontmatter_properties("---\nbrulion: document\nautor: Łucja\n---");
    assert_eq!(mode.len(), 1);
    assert_eq!(mode[0].key, "autor");
    assert_eq!(frontmatter_properties("brulion:: document").len(), 1);
}

#[test]
fn only_note_mode_key() {
    let rows: &[(&str, &str, bool)] = &[
        ("document", "---\nbrulion: document\n---", true),
        ("outline, crlf", "---\r\nbrulion: outline\r\n---", true),
        (
            "invalid value is still the key",
            "---\nbrulion: kanban\n---",
            true,
        ),
        (
            "with other keys",
            "---\nbrulion: document\ntags: [a]\n---",
            false,
        ),
        ("empty yaml", "---\n---", false),
        ("other key only", "---\nautor: Łucja\n---", false),
        ("logseq property", "brulion:: document", false),
        (
            "comment and key",
            "---\n# tryb notatki\nbrulion: document\n---",
            false,
        ),
        (
            "text and key",
            "---\nWstęp do notatki: zażółć\n\nbrulion: document\n---",
            false,
        ),
        (
            "text that is no key",
            "---\nżółw\nbrulion: document\n---",
            false,
        ),
        (
            "blank lines around the key",
            "---\n\nbrulion: outline\n\n---",
            true,
        ),
        (
            "comment after the value",
            "---\nbrulion: outline # ręcznie\n---",
            true,
        ),
        (
            "nested value",
            "---\nbrulion:\n  tryb: document\n---",
            false,
        ),
        ("indented key", "---\n  brulion: document\n---", false),
    ];
    for &(name, body, only) in rows {
        assert_eq!(
            brulion_app_editor::blocktext::only_note_mode_key(body),
            only,
            "{name}"
        );
    }
}

#[test]
fn embeds() {
    let e = embeds_of(
        "Szkic ![[łazienka.png]] i ![opis](assets/plan.JPG) oraz ![[Strona]] ![[doc.pdf]]",
    );
    assert_eq!(e.len(), 3);
    assert_eq!(e[0].target, "łazienka.png");
    assert!(e[0].image);
    assert_eq!(e[1].target, "assets/plan.JPG");
    assert!(e[1].image);
    assert_eq!(e[2].target, "doc.pdf");
    assert!(!e[2].image);
    assert_eq!(e[2].fragment, "");
    // Obsidian's PDF fragments are kept (the parser splits them off the target).
    let pages = embeds_of(
        "![[wykład.pdf#page=3]] ![s](assets/w%C5%82.pdf#page=2) ![[a.png#x]] ![w](https://example.com/a.png#f)",
    );
    assert_eq!(pages.len(), 4);
    assert_eq!(pages[0].target, "wykład.pdf");
    assert_eq!(pages[0].fragment, "page=3");
    assert_eq!(pages[1].target, "assets/wł.pdf");
    assert_eq!(pages[1].fragment, "page=2");
    assert_eq!(pages[2].fragment, "x");
    assert!(pages[3].web);
    assert_eq!(pages[3].fragment, "");
    assert!(only_embeds("![[a.png]]", false));
    assert!(only_embeds("  ![[a.png]] ![[b.png]] ", false));
    assert!(!only_embeds("tekst ![[a.png]]", false));
    assert!(!only_embeds("zwykły tekst", false));
    assert!(!only_embeds("![[Strona]]", false));
    // With transclusions: pages, sections and blocks count as embeds too.
    assert!(only_embeds("![[Strona]]", true));
    assert!(only_embeds(
        " ![[Budżet#Październik]] !((abc123)) ![[a.png]]",
        true
    ));
    assert!(!only_embeds("Zobacz ![[Budżet#Październik]]", true));
    assert!(!only_embeds("[[Strona]]", true));
    assert!(!only_embeds("((abc123))", true));
}

#[test]
fn drawing_embeds() {
    // (name, body, the attachment embed's target, the page embed's target, is_drawing_target)
    let rows: &[(&str, &str, &str, &str, bool)] = &[
        (
            ".excalidraw",
            "![[Szkic ćwiczeń.excalidraw]]",
            "Szkic ćwiczeń.excalidraw",
            "",
            true,
        ),
        (
            ".excalidraw.md",
            "![[Szkic ćwiczeń.excalidraw.md]]",
            "Szkic ćwiczeń.excalidraw.md",
            "",
            true,
        ),
        (
            "upper case, alias",
            "![[Szkic.EXCALIDRAW.MD|Szkic]]",
            "Szkic.EXCALIDRAW.MD",
            "",
            true,
        ),
        (
            "in a folder",
            "Rysunek: ![[Excalidraw/Plan łąki.excalidraw.md]]",
            "Excalidraw/Plan łąki.excalidraw.md",
            "",
            true,
        ),
        (
            "an svg",
            "![[Rysunek 2026-10-27.svg]]",
            "Rysunek 2026-10-27.svg",
            "",
            true,
        ),
        ("a page", "![[Szkic]]", "", "Szkic", false),
        ("a note .md", "![[Notatka.md]]", "", "Notatka.md", false),
        (
            "a page named excalidraw",
            "![[O Excalidraw]]",
            "",
            "O Excalidraw",
            false,
        ),
        ("a picture", "![[plan.png]]", "plan.png", "", false),
    ];
    for &(name, body, embed, transclude, drawing) in rows {
        let e = embeds_of(body);
        assert_eq!(e.len(), usize::from(!embed.is_empty()), "{name}");
        if !embed.is_empty() {
            assert_eq!(e[0].target, embed, "{name}");
            assert_eq!(is_drawing_target(&e[0].target), drawing, "{name}");
            assert_eq!(
                e[0].image,
                embed.ends_with(".png") || embed.ends_with(".svg"),
                "{name}"
            );
        }
        let t = transclusions_of(body);
        assert_eq!(t.len(), usize::from(!transclude.is_empty()), "{name}");
        if !transclude.is_empty() {
            assert_eq!(t[0].target, transclude, "{name}");
        }
        assert!(
            only_embeds(body, true) || !body.starts_with("![["),
            "{name}"
        );
        assert_eq!(
            only_embeds(body, false),
            !embed.is_empty() && body.starts_with("![["),
            "{name}"
        );
    }
}

#[test]
fn web_picture_embeds() {
    let e = embeds_of(concat!(
        "Kot ![mój kot](https://example.com/kot.jpg) ![](HTTP://cdn.example.pl/img?id=3) ",
        "![ftp](ftp://example.com/a.png) ![d](data:image/png;base64,AAAA) [link](https://example.com/b.png) ",
        "`![kod](https://example.com/c.png)`"
    ));
    assert_eq!(e.len(), 2);
    assert_eq!(e[0].target, "https://example.com/kot.jpg");
    assert_eq!(e[0].alt, "mój kot");
    assert!(e[0].image);
    assert!(e[0].web);
    assert_eq!(e[1].target, "HTTP://cdn.example.pl/img?id=3");
    assert!(e[1].image); // no extension: `![…](…)` says it is a picture
    assert!(e[1].web);
    assert!(!embeds_of("![[łazienka.png]]")[0].web);
    // A wiki embed of a web address: a picture from the internet too, no transclusion.
    let wiki = embeds_of("![[https://example.com/obraz]]");
    assert_eq!(wiki.len(), 1);
    assert!(wiki[0].web);
    assert!(only_embeds("![[https://example.com/obraz]]", false));
    assert!(only_embeds("![[https://example.com/obraz]]", true));
    assert!(transclusions_of("![[https://example.com/obraz]]").is_empty());
    assert!(only_embeds("![](https://example.com/a.png)", false));
    assert!(only_embeds(
        " ![a](https://example.com/a.png) ![[b.png]]",
        false
    ));
    assert!(!only_embeds(
        "Zdjęcie: ![a](https://example.com/a.png)",
        false
    ));
    // Another scheme is no embed — so the block keeps its text.
    assert!(!only_embeds("![a](ftp://example.com/a.png)", false));
    assert!(!only_embeds("![a](data:image/png;base64,AAAA)", false));
    // A destination with backslash escapes is named as parsed.
    assert_eq!(
        embeds_of("![](https://example.com/a\\_b\\(1\\).png)")[0].target,
        "https://example.com/a_b(1).png"
    );
}

#[test]
fn views_showing_embeds() {
    for v in [
        BlockView::Text,
        BlockView::Heading,
        BlockView::Quote,
        BlockView::Callout,
    ] {
        assert!(shows_embeds(v), "{v:?}");
    }
    for v in [
        BlockView::Code,
        BlockView::Calc,
        BlockView::Query,
        BlockView::Math,
        BlockView::Mermaid,
        BlockView::Table,
        BlockView::Rule,
        BlockView::Frontmatter,
        BlockView::Html,
    ] {
        assert!(!shows_embeds(v), "{v:?}");
    }
}

#[test]
fn retarget_web_pictures() {
    let u = "https://example.com/kot.jpg";
    let rows: &[(&str, &str, &str, &str, &str)] = &[
        (
            "plain",
            "![kot](https://example.com/kot.jpg)",
            u,
            "assets/kot.jpg",
            "![kot](assets/kot.jpg)",
        ),
        (
            "spaces polish",
            "Zobacz ![Mój kot](https://example.com/kot.jpg) tutaj",
            u,
            "assets/Mój kot (2).jpg",
            "Zobacz ![Mój kot](assets/Mój%20kot%20%282%29.jpg) tutaj",
        ),
        (
            "title kept",
            "![k](https://example.com/kot.jpg \"Tytuł\")",
            u,
            "assets/k.jpg",
            "![k](assets/k.jpg \"Tytuł\")",
        ),
        (
            "angle kept",
            "![k](<https://example.com/kot.jpg>)",
            u,
            "assets/a b.jpg",
            "![k](<assets/a%20b.jpg>)",
        ),
        (
            "alt naming the url",
            "![https://example.com/kot.jpg](https://example.com/kot.jpg)",
            u,
            "assets/kot.jpg",
            "![https://example.com/kot.jpg](assets/kot.jpg)",
        ),
        (
            "twice",
            "![a](https://example.com/kot.jpg)\r\n![b](https://example.com/kot.jpg)",
            u,
            "assets/kot.jpg",
            "![a](assets/kot.jpg)\r\n![b](assets/kot.jpg)",
        ),
        (
            "other url stays",
            "![a](https://example.com/pies.jpg)",
            u,
            "assets/kot.jpg",
            "![a](https://example.com/pies.jpg)",
        ),
        (
            "link stays",
            "[a](https://example.com/kot.jpg) https://example.com/kot.jpg",
            u,
            "assets/kot.jpg",
            "[a](https://example.com/kot.jpg) https://example.com/kot.jpg",
        ),
        (
            "code stays",
            "`![a](https://example.com/kot.jpg)`",
            u,
            "assets/kot.jpg",
            "`![a](https://example.com/kot.jpg)`",
        ),
        (
            "hash and percent",
            "![a](https://example.com/kot.jpg)",
            u,
            "assets/100% #1.jpg",
            "![a](assets/100%25%20%231.jpg)",
        ),
        (
            "wiki embed",
            "![[https://example.com/kot.jpg|Mój kot]] ![[https://example.com/kot.jpg]]",
            u,
            "assets/Mój kot.jpg",
            "![[assets/Mój kot.jpg|Mój kot]] ![[assets/Mój kot.jpg]]",
        ),
        (
            "empty path",
            "![a](https://example.com/kot.jpg)",
            u,
            "",
            "![a](https://example.com/kot.jpg)",
        ),
        (
            "title naming the url",
            "![k](https://example.com/kot.jpg \"źródło: https://example.com/kot.jpg\")",
            u,
            "assets/kot.jpg",
            "![k](assets/kot.jpg \"źródło: https://example.com/kot.jpg\")",
        ),
        (
            "title with brackets",
            "![k](https://example.com/kot.jpg \"a](b\")",
            u,
            "assets/kot.jpg",
            "![k](assets/kot.jpg \"a](b\")",
        ),
        (
            "title only",
            "![k](https://example.com/pies.jpg \"https://example.com/kot.jpg\")",
            u,
            "assets/kot.jpg",
            "![k](https://example.com/pies.jpg \"https://example.com/kot.jpg\")",
        ),
        (
            "code span in alt",
            "![wykres `a]b`](https://example.com/kot.jpg) ż",
            u,
            "assets/kot.jpg",
            "![wykres `a]b`](assets/kot.jpg) ż",
        ),
        (
            "code span in title",
            "![k](https://example.com/kot.jpg \"a `\"` b\")",
            u,
            "assets/kot.jpg",
            "![k](assets/kot.jpg \"a `\"` b\")",
        ),
        (
            "escaped",
            "Zdjęcie ![żółw](https://example.com/Foo_\\(1\\)\\_b.jpg) i tekst",
            "https://example.com/Foo_(1)_b.jpg",
            "assets/Foo_(1)_b.jpg",
            "Zdjęcie ![żółw](assets/Foo_%281%29_b.jpg) i tekst",
        ),
        (
            "escaped spelling stays",
            "![a](https://example.com/a\\_b.png)",
            "https://example.com/a\\_b.png",
            "assets/a_b.png",
            "![a](https://example.com/a\\_b.png)",
        ),
    ];
    for &(name, body, url, path, expected) in rows {
        assert_eq!(retarget_web_picture(body, url, path), expected, "{name}");
    }
}

#[test]
fn transclusions() {
    let rows: &[(&str, &str, &[&str])] = &[
        ("page", "![[Budżet domowy]]", &["page|Budżet domowy||||0"]),
        (
            "section",
            "Zobacz ![[Budżet domowy#Październik]] tutaj",
            &["heading|Budżet domowy|Październik|||0"],
        ),
        (
            "block in page",
            "![[Kontakty#^hydr]]",
            &["block|Kontakty||hydr||0"],
        ),
        (
            "same page",
            "![[#Koszty]] ![[#^przyg]]",
            &["heading||Koszty|||0", "block|||przyg||0"],
        ),
        (
            "block ref embed",
            "!((hydr)) i ((tylko-odwołanie))",
            &["block|||hydr||1"],
        ),
        (
            "alias",
            "![[Zażółć gęślą|jaźń]]",
            &["page|Zażółć gęślą|||jaźń|0"],
        ),
        (
            "attachments are not transclusions",
            "![[plan.png]] ![[umowa.pdf]]",
            &[],
        ),
        ("links are not", "[[Strona]] ((abc)) [x](Strona.md)", &[]),
        ("in code", "`![[Strona]]` i `!((abc))`", &[]),
        ("empty", "![[]] ![[#]]", &[]),
    ];
    for &(name, body, expected) in rows {
        let got: Vec<String> = transclusions_of(body)
            .iter()
            .map(|t| {
                let kind = match t.kind {
                    TransclusionKind::Page => "page",
                    TransclusionKind::Heading => "heading",
                    TransclusionKind::Block => "block",
                };
                [
                    kind,
                    &t.target,
                    &t.heading,
                    &t.block_id,
                    &t.display,
                    if t.block_ref { "1" } else { "0" },
                ]
                .join("|")
            })
            .collect();
        assert_eq!(got, strings(expected), "{name}");
    }
}

// --- tokens ----------------------------------------------------------------------------------

#[test]
fn set_tokens() {
    let rows: &[(&str, &str, TokenKind, &str, bool, &str)] = &[
        (
            "append due",
            "[ ] Kupić płytki",
            TokenKind::Due,
            "📅 2026-10-16",
            false,
            "[ ] Kupić płytki 📅 2026-10-16",
        ),
        (
            "replace due",
            "[ ] Kupić 📅 2026-10-16 #zakupy",
            TokenKind::Due,
            "📅 2026-10-20",
            false,
            "[ ] Kupić 📅 2026-10-20 #zakupy",
        ),
        (
            "remove due",
            "[ ] Kupić 📅 2026-10-16 #zakupy",
            TokenKind::Due,
            "",
            false,
            "[ ] Kupić #zakupy",
        ),
        (
            "before block id",
            "Zadzwonić ^abc1",
            TokenKind::Reminder,
            "⏰ 2026-10-15 18:00",
            true,
            "Zadzwonić ⏰ 2026-10-15 18:00 ^abc1",
        ),
        (
            "second reminder",
            "x ⏰ 2026-10-15 09:00",
            TokenKind::Reminder,
            "⏰! 2026-10-16 07:00",
            true,
            "x ⏰ 2026-10-15 09:00 ⏰! 2026-10-16 07:00",
        ),
        (
            "first line only",
            "pierwsza\ndruga linia",
            TokenKind::Recurrence,
            "🔁 every week",
            false,
            "pierwsza 🔁 every week\ndruga linia",
        ),
        (
            "empty body",
            "",
            TokenKind::Due,
            "📅 2026-10-16",
            false,
            "📅 2026-10-16",
        ),
        (
            "trailing spaces",
            "tekst   ",
            TokenKind::Due,
            "📅 2026-10-16",
            false,
            "tekst 📅 2026-10-16   ",
        ),
        (
            "not inside code",
            "`📅 2026-10-16` x",
            TokenKind::Due,
            "📅 2026-10-17",
            false,
            "`📅 2026-10-16` x 📅 2026-10-17",
        ),
        (
            "replace recurrence",
            "x 🔁 every day 📅 2026-10-16",
            TokenKind::Recurrence,
            "🔁 every week on Monday",
            false,
            "x 🔁 every week on Monday 📅 2026-10-16",
        ),
    ];
    for &(name, body, kind, token, append, expected) in rows {
        assert_eq!(
            set_first_line_token(body, kind, token, append),
            expected,
            "{name}"
        );
    }
}

#[test]
fn replace_ranges() {
    let body = "a ⏰ 2026-10-15 09:00 b";
    let (from, to) = (utf8_offset(body, 2), utf8_offset(body, 20));
    assert_eq!(
        replace_token_range(body, from, to, "⏰! 2026-10-16 07:30"),
        "a ⏰! 2026-10-16 07:30 b"
    );
    assert_eq!(replace_token_range(body, from, to, ""), "a b");
    assert_eq!(replace_token_range(body, 5, 2, "x"), body);
    assert_eq!(replace_token_range(body, from, 999, "x"), body);
}

#[test]
fn token_dates() {
    let rows: &[(&str, &str, &str, &str, &str)] = &[
        (
            "due",
            "- [ ] Zapłacić 📅 2026-10-20 ^z1",
            "📅 2026-10-20",
            "2026-10-27",
            "- [ ] Zapłacić 📅 2026-10-27 ^z1",
        ),
        (
            "due gets a time",
            "x 📅 2026-10-20 y",
            "📅 2026-10-20",
            "2026-10-21 14:30",
            "x 📅 2026-10-21 14:30 y",
        ),
        (
            "scheduled loses its time",
            "⏳ 2026-10-18 09:00 żółw",
            "⏳ 2026-10-18 09:00",
            "2026-10-19",
            "⏳ 2026-10-19 żółw",
        ),
        (
            "variant emoji kept",
            "a 📆 2026-10-20",
            "📆 2026-10-20",
            "2026-11-01",
            "a 📆 2026-11-01",
        ),
        (
            "T separator",
            "🛫 2026-10-20T08:00 ą",
            "🛫 2026-10-20T08:00",
            "2026-10-21 08:00",
            "🛫 2026-10-21 08:00 ą",
        ),
        (
            "done",
            "[x] ✅ 2026-10-15",
            "✅ 2026-10-15",
            "2026-10-14",
            "[x] ✅ 2026-10-14",
        ),
        (
            "alarm",
            "a ⏰! 2026-10-15 07:30 b",
            "⏰! 2026-10-15 07:30",
            "2026-10-16 08:00",
            "a ⏰! 2026-10-16 08:00 b",
        ),
        (
            "compat reminder",
            "x (@2026-10-15 09:00) y",
            "(@2026-10-15 09:00)",
            "2026-10-16 10:15",
            "x (@2026-10-16 10:15) y",
        ),
        (
            "the second of two",
            "📅 2026-10-20 i 📅 2026-10-22",
            "📅 2026-10-22",
            "2026-10-23",
            "📅 2026-10-20 i 📅 2026-10-23",
        ),
        (
            "CRLF and next line kept",
            "a ⏳ 2026-10-18\r\n  dalej",
            "⏳ 2026-10-18",
            "2026-10-19",
            "a ⏳ 2026-10-19\r\n  dalej",
        ),
        ("no token there", "📅 jutro", "", "2026-10-23", "📅 jutro"),
        (
            "recurrence is no date",
            "🔁 every day",
            "",
            "2026-10-23",
            "🔁 every day",
        ),
        (
            "planning is not rewritten",
            "SCHEDULED: <2026-10-15 Thu>",
            "",
            "2026-10-23",
            "SCHEDULED: <2026-10-15 Thu>",
        ),
    ];
    for &(name, body, token, spec, expected) in rows {
        let from = if token.is_empty() {
            0
        } else {
            body.find(token).expect(name)
        };
        let to = if token.is_empty() {
            body.len()
        } else {
            from + token.len()
        };
        assert_eq!(
            date_token_at(body, from, to).is_some(),
            !token.is_empty(),
            "{name}"
        );
        let parsed = parse_date_spec(spec).expect(name);
        assert_eq!(set_token_date(body, from, to, &parsed), expected, "{name}");
    }
}

#[test]
fn token_dates_out_of_range() {
    let body = "a 📅 2026-10-20";
    // (The C++'s -1 cannot be a byte offset.)
    assert!(date_token_at(body, 2, 999).is_none());
    assert!(date_token_at(body, 5, 2).is_none());
    // (The C++'s invalid DateSpec{} that changes nothing cannot be built: a DateSpec is always
    // valid in Rust.)
    assert_eq!(
        set_token_date(body, 5, 2, &parse_date_spec("2026-10-21").unwrap()),
        body
    );
}

#[test]
fn reminder_alarms() {
    let at = |s: &str, from16: usize, to16: usize| (utf8_offset(s, from16), utf8_offset(s, to16));
    let s = "a ⏰ 2026-10-15 09:00 b";
    let (f, t) = at(s, 2, 20);
    assert_eq!(
        set_reminder_alarm(s, f, t, true),
        "a ⏰! 2026-10-15 09:00 b"
    );
    let s = "a ⏰! 2026-10-15 09:00 b";
    let (f, t) = at(s, 2, 21);
    assert_eq!(
        set_reminder_alarm(s, f, t, false),
        "a ⏰ 2026-10-15 09:00 b"
    );
    let s = "a ⏰ 2026-10-15 09:00 b";
    let (f, t) = at(s, 2, 20);
    assert_eq!(
        set_reminder_alarm(s, f, t, false),
        "a ⏰ 2026-10-15 09:00 b"
    );
    let s = "x (@2026-10-15 09:00) y";
    assert_eq!(
        set_reminder_alarm(s, 2, 21, false),
        "x ⏰ 2026-10-15 09:00 y"
    );
    let s = "x (@2026-10-15) y";
    assert_eq!(set_reminder_alarm(s, 2, 16, true), "x ⏰! 2026-10-15 y");
    let s = "a 📅 2026-10-15 b";
    let (f, t) = at(s, 2, 15);
    assert_eq!(set_reminder_alarm(s, f, t, true), "a 📅 2026-10-15 b"); // no reminder
}

#[test]
fn shifted_specs() {
    let rows: &[(&str, &str, i32, i32, &str)] = &[
        ("a day", "2026-10-20", 1, 0, "2026-10-21"),
        (
            "a week over the month",
            "2026-10-28 09:00",
            7,
            0,
            "2026-11-04 09:00",
        ),
        ("an hour", "2026-10-20 09:00", 0, 60, "2026-10-20 10:00"),
        (
            "an hour over midnight",
            "2026-10-20 23:30",
            0,
            60,
            "2026-10-21 00:30",
        ),
        (
            "back over midnight",
            "2026-10-20 00:15",
            0,
            -30,
            "2026-10-19 23:45",
        ),
        (
            "over the year",
            "2026-12-31 23:00",
            0,
            120,
            "2027-01-01 01:00",
        ),
        (
            "no time: the default",
            "2026-10-20",
            0,
            60,
            "2026-10-20 10:00",
        ),
        ("DST night", "2026-10-25 01:30", 0, 60, "2026-10-25 02:30"),
        ("leap day", "2028-02-28", 1, 0, "2028-02-29"),
    ];
    for &(name, spec, days, minutes, expected) in rows {
        let parsed = parse_date_spec(spec).expect(name);
        let shifted = shifted_spec(&parsed, days, minutes, Time::constant(9, 0, 0, 0)).expect(name);
        assert_eq!(shifted.to_string(), expected, "{name}");
    }
}

#[test]
fn insert_tokens() {
    let (text, cursor) = insert_token_at("Kupić mleko", "Kupić mleko".len(), "📅 2026-10-16");
    assert_eq!(text, "Kupić mleko 📅 2026-10-16 ");
    assert_eq!(cursor, utf8_offset(&text, 26));
    let (text, cursor) = insert_token_at("Kupić  mleko", utf8_offset("Kupić  mleko", 6), "⏫");
    assert_eq!(text, "Kupić ⏫ mleko");
    assert_eq!(cursor, utf8_offset(&text, 7));
    assert_eq!(insert_token_at("", 0, "⏰ 2026-10-15").0, "⏰ 2026-10-15 ");
    assert_eq!(insert_token_at("x", 99, "y").0, "x y ");
}

// --- completion triggers -----------------------------------------------------------------------

/// (name, text, cursor, mode, filter, from, to, token, closing) — positions in UTF-16 units.
type TriggerRow = (
    &'static str,
    &'static str,
    usize,
    &'static str,
    &'static str,
    i64,
    i64,
    &'static str,
    &'static str,
);

const TRIGGERS: &[TriggerRow] = &[
    ("none", "zwykły tekst", 5, "", "", -1, -1, "", ""),
    ("pages", "zobacz [[Rem", 12, "pages", "Rem", 9, 12, "[[", ""),
    ("pages polish", "[[Łaz", 5, "pages", "Łaz", 2, 5, "[[", ""),
    ("pages empty", "[[", 2, "pages", "", 2, 2, "[[", ""),
    (
        "pages closed",
        "[[Rem]] dalej",
        4,
        "pages",
        "Re",
        2,
        5,
        "[[",
        "]]",
    ),
    ("pages alias", "[[Do|m]]", 3, "pages", "D", 2, 4, "[[", "|"),
    ("embed", "![[szk", 6, "pages", "szk", 3, 6, "![[", ""),
    ("link done", "[[Strona]] x", 12, "", "", -1, -1, "", ""),
    (
        "blocks",
        "zobacz ((płyt",
        13,
        "blocks",
        "płyt",
        9,
        13,
        "((",
        "",
    ),
    ("blocks after word", "f((", 3, "", "", -1, -1, "", ""),
    (
        "blocks closed",
        "((ab))",
        3,
        "blocks",
        "a",
        2,
        4,
        "((",
        "))",
    ),
    ("tags", "Kupić #zak", 10, "tags", "zak", 7, 10, "#", ""),
    ("tags polish", "x #żółw", 7, "tags", "żółw", 3, 7, "#", ""),
    ("tags middle", "x #zakupy y", 5, "tags", "za", 3, 9, "#", ""),
    ("tags bare at start", "#", 1, "", "", -1, -1, "", ""),
    ("tags at start typed", "#pr", 3, "tags", "pr", 1, 3, "#", ""),
    ("hash in word", "C#x", 3, "", "", -1, -1, "", ""),
    ("heading", "# Ty", 4, "", "", -1, -1, "", ""),
    ("slash", "/prz", 4, "slash", "prz", 0, 4, "/", ""),
    (
        "slash after text",
        "tekst /tab",
        10,
        "slash",
        "tab",
        6,
        10,
        "/",
        "",
    ),
    ("slash in url", "http://x", 8, "", "", -1, -1, "", ""),
    ("slash path", "a/b", 3, "", "", -1, -1, "", ""),
    (
        "date reminder",
        "Zadzwonić ⏰ jutro o 9",
        21,
        "date",
        "jutro o 9",
        12,
        21,
        "⏰",
        "",
    ),
    ("date alarm", "x ⏰! pt", 7, "date", "pt", 5, 7, "⏰!", ""),
    ("date due empty", "x 📅 ", 5, "date", "", 5, 5, "📅", ""),
    (
        "date canonical",
        "x 📅 2026-10-15",
        15,
        "",
        "",
        -1,
        -1,
        "",
        "",
    ),
    (
        "tag after a date",
        "x 📅 2026-10-15 #zak",
        20,
        "tags",
        "zak",
        17,
        20,
        "#",
        "",
    ),
    (
        "slash after a date",
        "x ⏳ 2026-10-15 /prz",
        19,
        "slash",
        "prz",
        15,
        19,
        "/",
        "",
    ),
    (
        "slash after a reminder",
        "x ⏰ 2026-10-15 09:00 /prz",
        25,
        "slash",
        "prz",
        21,
        25,
        "/",
        "",
    ),
    (
        "slash after an alarm",
        "⏰! 2026-10-15 /",
        15,
        "slash",
        "",
        14,
        15,
        "/",
        "",
    ),
    (
        "slash after an obsidian reminder",
        "x (@2026-10-15 09:00) /prz",
        26,
        "slash",
        "prz",
        22,
        26,
        "/",
        "",
    ),
    (
        "tag after an obsidian reminder",
        "(@2026-10-15) #zak",
        18,
        "tags",
        "zak",
        15,
        18,
        "#",
        "",
    ),
    (
        "slash after a reminder, no space",
        "⏰ 2026-10-15 09:00/",
        19,
        "",
        "",
        -1,
        -1,
        "",
        "",
    ),
    (
        "at date in parentheses",
        "spotkanie (@jutro",
        17,
        "date",
        "jutro",
        11,
        17,
        "@",
        "",
    ),
    (
        "at date, parenthesis not closed",
        "(@2026-10-15 09:00",
        18,
        "date",
        "2026-10-15 09:00",
        1,
        18,
        "@",
        "",
    ),
    (
        "date after a date",
        "x 📅 2026-10-15 text",
        20,
        "",
        "",
        -1,
        -1,
        "",
        "",
    ),
    (
        "at date",
        "spotkanie @jutro",
        16,
        "date",
        "jutro",
        10,
        16,
        "@",
        "",
    ),
    ("email", "jan@example.com", 15, "", "", -1, -1, "", ""),
    ("inside code", "`[[x`", 4, "", "", -1, -1, "", ""),
    (
        "second line",
        "pierwsza\n[[dru",
        14,
        "pages",
        "dru",
        11,
        14,
        "[[",
        "",
    ),
    ("bad cursor", "[[x", 99, "", "", -1, -1, "", ""),
    (
        "macros",
        "Rekord {{ext:sil",
        16,
        "macros",
        "sil",
        9,
        16,
        "{{",
        "",
    ),
    ("macros bare", "{{", 2, "macros", "", 2, 2, "{{", ""),
    (
        "macros without ext",
        "x {{ nawyk",
        10,
        "macros",
        "nawyk",
        5,
        10,
        "{{",
        "",
    ),
    (
        "macros polish",
        "{{ext:nawyki/ś",
        14,
        "macros",
        "nawyki/ś",
        2,
        14,
        "{{",
        "",
    ),
    (
        "macros closed",
        "{{ext:si}} dalej",
        8,
        "macros",
        "si",
        2,
        8,
        "{{",
        "}}",
    ),
    (
        "macros with arguments",
        "{{ext:a/b Przysiad",
        18,
        "",
        "",
        -1,
        -1,
        "",
        "",
    ),
    ("macros escaped", "\\{{ext:a", 8, "", "", -1, -1, "", ""),
    ("macros in code", "`{{ext:a", 8, "", "", -1, -1, "", ""),
];

/// A UTF-16 position of `text` in bytes; past the end stays past it.
fn bytes_at(text: &str, units: usize) -> usize {
    if units > text.encode_utf16().count() {
        return text.len() + units;
    }
    utf8_offset(text, units)
}

#[test]
fn triggers() {
    for &(name, text, cursor, mode, filter, from, to, token, closing) in TRIGGERS {
        let t = completion_trigger_at(text, bytes_at(text, cursor));
        assert_eq!(t.as_ref().map_or("", |t| t.mode.as_str()), mode, "{name}");
        let Some(t) = t else { continue };
        assert_eq!(t.filter, filter, "{name}");
        assert_eq!(t.from, utf8_offset(text, from as usize), "{name}");
        assert_eq!(t.to, utf8_offset(text, to as usize), "{name}");
        assert_eq!(t.token, token, "{name}");
        assert_eq!(t.closing, closing, "{name}");
    }
}

// --- slash commands ----------------------------------------------------------------------------

const SLASH: &[(&str, &str)] = &[
    ("", "task"),
    ("przyp", "reminder"),
    ("naglowek", "h1"),
    ("Nagłówek 2", "h2"),
    ("remind", "reminder"),
    ("tab", "table"),
    ("tabe", "table"),
    ("oblicz", "calc"),
    ("wzor", "math"),
    ("równanie", "math"),
    ("latex", "math"),
    ("formula", "math"),
    ("diagr", "mermaid"),
    ("mermaid", "mermaid"),
    ("schemat", "mermaid"),
    ("flowchart", "mermaid"),
    ("powt", "recurrence"),
    ("termin", "due"),
    ("zapl", "scheduled"),
    ("alarm", "alarm"),
    ("budzik", "alarm"),
    ("szabl", "template"),
    ("osadz", "embed"),
    ("obraz", "image"),
    ("zdjecie", "photo"),
    ("aparat", "photo"),
    ("photo", "photo"),
    ("skan", "scan"),
    ("paragon", "scan"),
    ("scan", "scan"),
    ("image", "image"),
    ("plik", "fileLink"),
    ("file", "fileLink"),
    ("zalacznik", "fileLink"),
    ("attach", "fileLink"),
    ("dokument", "scan"),
    ("rys", "drawing"),
    ("zadanie", "task"),
    ("todo", "task"),
    ("zrobienia", "task"),
    ("task", "task"),
    ("toku", "taskDoing"),
    ("doing", "taskDoing"),
    ("progress", "taskDoing"),
    ("zrobione", "taskDone"),
    ("done", "taskDone"),
    ("gotowe", "taskDone"),
    ("czeka", "taskWaiting"),
    ("odlozone", "taskWaiting"),
    ("oczekujące", "taskWaiting"),
    ("waiting", "taskWaiting"),
    ("anul", "taskCancelled"),
    ("cancel", "taskCancelled"),
    ("bez", "taskNone"),
    ("none", "taskNone"),
    ("teraz", "time"),
    ("now", "time"),
    ("aufgabe", "task"),
    ("überschrift", "h1"),
    ("uberschrift 2", "h2"),
    ("erinn", "reminder"),
    ("fällig", "due"),
    ("geplant", "scheduled"),
    ("wiederh", "recurrence"),
    ("datei", "fileLink"),
    ("bild", "image"),
    ("tabelle", "table"),
    ("zeichn", "drawing"),
    ("sprachn", "voiceNote"),
    ("vorlage", "template"),
    ("berechn", "calc"),
    ("abfrage", "query"),
    ("verschl", "encrypt"),
    ("einbett", "embed"),
    ("blockv", "blockRef"),
    ("arbeit", "taskDoing"),
    ("erledigt", "taskDone"),
    ("wartend", "taskWaiting"),
    ("abgebr", "taskCancelled"),
    ("ohne", "taskNone"),
    ("aktuelle", "time"),
    ("trennl", "rule"),
    ("kamera", "photo"),
    ("beleg", "scan"),
    ("skizze", "drawing"),
    ("zeichnen", "drawing"),
    ("diktieren", "voiceNote"),
    ("aufnahme", "voiceNote"),
    ("folie", "drawingOn"),
    ("vorlesung", "drawingOn"),
    ("fertig", "taskDone"),
    ("zuruckgestellt", "taskWaiting"),
    ("abgesagt", "taskCancelled"),
    ("verschlusseln", "encrypt"),
];

const NONE: &[&str] = &[];

#[test]
fn slash_task_statuses() {
    let statuses = strings(&[
        "task",
        "taskDoing",
        "taskDone",
        "taskWaiting",
        "taskCancelled",
        "taskNone",
    ]);
    let ids: Vec<String> = filter_slash_commands("zad", NONE)
        .iter()
        .map(|c| c.id.to_owned())
        .collect();
    assert_eq!(ids[..6], statuses[..]);
    assert_eq!(
        slash_command("task").unwrap().name_pl,
        "Zadanie: do zrobienia"
    );
    assert_eq!(
        slash_command("taskNone").unwrap().name_en,
        "Task: no status"
    );
    assert_eq!(
        slash_command("taskDone").unwrap().syntax_pl,
        "- [x] zadanie ✅ data"
    );
    // In German "/aufg" too.
    let ids: Vec<String> = filter_slash_commands("aufg", NONE)
        .iter()
        .map(|c| c.id.to_owned())
        .collect();
    assert_eq!(ids[..6], statuses[..]);
    assert_eq!(
        slash_command("task").unwrap().name(UiLocale::German),
        "Aufgabe: offen"
    );
    assert_eq!(
        slash_command("taskDone").unwrap().syntax(UiLocale::German),
        "- [x] Aufgabe ✅ Datum"
    );
    assert_eq!(
        slash_command("task").unwrap().name(UiLocale::Polish),
        "Zadanie: do zrobienia"
    );
    assert_eq!(
        slash_command("task").unwrap().syntax(UiLocale::English),
        "- [ ] task"
    );
}

#[test]
fn slash() {
    for &(filter, first) in SLASH {
        let found = filter_slash_commands(filter, NONE);
        assert!(!found.is_empty(), "{filter}");
        assert_eq!(found[0].id, first, "{filter}");
    }
}

#[test]
fn slash_no_match() {
    assert!(filter_slash_commands("xyzzy", NONE).is_empty());
    assert_eq!(
        filter_slash_commands("", NONE).len(),
        slash_commands().len()
    );
    assert!(slash_command("calc").is_some());
    assert!(slash_command("nope").is_none());
    for c in slash_commands() {
        assert!(!c.name_pl.is_empty());
        assert!(!c.name_en.is_empty());
        assert!(!c.icon.is_empty());
    }
    // (Rust only) the commands this build cannot run are left out.
    assert!(
        filter_slash_commands("", &["voiceNote"])
            .iter()
            .all(|c| c.id != "voiceNote")
    );
    assert_eq!(filter_slash_commands("sprachn", &["voiceNote"]).len(), 0);
}

#[test]
fn slash_templates() {
    assert_eq!(
        slash_template("calc", UiLocale::Polish),
        Some(("```calc\n\n```".to_owned(), 8))
    );
    assert_eq!(
        slash_template("math", UiLocale::Polish),
        Some(("```math\n\n```".to_owned(), 8))
    );
    assert_eq!(slash_command("math").unwrap().name_pl, "Wzór matematyczny");
    let (diagram, cursor) = slash_template("mermaid", UiLocale::Polish).unwrap();
    assert_eq!(
        diagram,
        "```mermaid\nflowchart TD\n    A[Początek] --> B[Koniec]\n```"
    );
    assert_eq!(cursor, diagram.find("]\n```").unwrap() + 1);
    assert!(
        slash_template("mermaid", UiLocale::English)
            .unwrap()
            .0
            .contains("A[Start] --> B[End]")
    );
    assert_eq!(slash_command("mermaid").unwrap().name_pl, "Diagram");
    assert!(
        slash_template("table", UiLocale::Polish)
            .unwrap()
            .0
            .contains("Kolumna 1")
    );
    assert!(
        slash_template("table", UiLocale::English)
            .unwrap()
            .0
            .contains("Column 1")
    );
    assert_eq!(slash_template("reminder", UiLocale::Polish), None);
}

#[test]
fn vault_config() {
    let map = |pairs: &[(&str, Value)]| -> BTreeMap<String, Value> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), v.clone()))
            .collect()
    };
    let c = vault_config_from_map(&map(&[
        ("journalFileFormat", Value::String("dd.MM.yyyy".into())),
        ("defaultReminderTime", Value::String("08:30".into())),
        ("weekStartsOn", Value::Int(7)),
    ]));
    assert_eq!(c.journal_file_format, "dd.MM.yyyy");
    assert_eq!(c.default_reminder_time, Time::constant(8, 30, 0, 0));
    assert_eq!(c.week_starts_on, 7);
    assert_eq!(
        vault_config_from_map(&BTreeMap::new()).journals_folder,
        "journals"
    );
    // Note modes: names as in config.json; anything else keeps the defaults.
    let modes = vault_config_from_map(&map(&[
        ("journalMode", Value::String("Document".into())),
        ("pageMode", Value::String(" outline ".into())),
    ]));
    assert_eq!(modes.journal_mode, brulion_markdown::NoteMode::Document);
    assert_eq!(modes.page_mode, brulion_markdown::NoteMode::Outline);
    let defaults = vault_config_from_map(&map(&[
        ("journalMode", Value::String("kanban".into())),
        ("pageMode", Value::Int(3)),
    ]));
    assert_eq!(defaults.journal_mode, brulion_markdown::NoteMode::Outline);
    assert_eq!(defaults.page_mode, brulion_markdown::NoteMode::Document);
    // (Rust only) QVariant's conversions: "7" is 7, 6.6 rounds to 7, "8:30" is no QTime.
    let qt = vault_config_from_map(&map(&[
        ("weekStartsOn", Value::String(" 7 ".into())),
        ("defaultReminderTime", Value::String("8:30".into())),
    ]));
    assert_eq!(qt.week_starts_on, 7);
    assert_eq!(qt.default_reminder_time, Time::constant(9, 0, 0, 0));
    assert_eq!(
        vault_config_from_map(&map(&[("weekStartsOn", Value::Double(6.6))])).week_starts_on,
        7
    );
    // The folders of weekly and monthly notes follow the journals folder.
    let folders = vault_config_from_map(&map(&[(
        "journalsFolder",
        Value::String("Dziennik".into()),
    )]));
    assert_eq!(folders.weekly_folder, "Dziennik");
    assert_eq!(folders.monthly_folder, "Dziennik");
    let md = markdown_vault_config(&c);
    assert_eq!(md.week_starts_on, jiff::civil::Weekday::Sunday);
    assert_eq!(md.journal_file_format, "dd.MM.yyyy");
}

// --- text coming back from a text editor ------------------------------------------------------

#[test]
fn restore_line_endings() {
    let rows: &[(&str, &str, &str, &str, &str)] = &[
        (
            "unchanged crlf",
            "- a\r\n- b\r\n",
            "- a\n- b\n",
            "\r\n",
            "- a\r\n- b\r\n",
        ),
        (
            "typed in a line",
            "- a\r\n- b\r\n\r\nKoniec\r\n",
            "- aąę\n- b\n\nKoniec\n",
            "\r\n",
            "- aąę\r\n- b\r\n\r\nKoniec\r\n",
        ),
        (
            "new line",
            "- a\r\n- b\r\n",
            "- a\n- nowy\n- b\n",
            "\r\n",
            "- a\r\n- nowy\r\n- b\r\n",
        ),
        (
            "removed line",
            "- a\r\n- b\r\n- c\r\n",
            "- a\n- c\n",
            "\r\n",
            "- a\r\n- c\r\n",
        ),
        (
            "mixed endings kept",
            "a\r\nb\nc\rd",
            "a\nbX\nc\nd",
            "\n",
            "a\r\nbX\nc\rd",
        ),
        ("join lines", "ab\r\ncd\r\n", "abcd\n", "\r\n", "abcd\r\n"),
        ("lf only", "- źdźbło\n", "- źdźbło!\n", "\n", "- źdźbło!\n"),
        (
            "bom and emoji",
            "\u{feff}- 📅 jutro\r\n",
            "\u{feff}- 📅 jutro 🔁\n",
            "\r\n",
            "\u{feff}- 📅 jutro 🔁\r\n",
        ),
        ("all replaced", "x\r\n", "y\nz", "\r\n", "y\r\nz"),
        ("empty", "", "a\nb", "\r\n", "a\r\nb"),
    ];
    for &(name, original, edited, eol, expected) in rows {
        assert_eq!(
            brulion_app_editor::blocktext::restore_line_endings(original, edited, eol),
            expected,
            "{name}"
        );
    }
}

/// QString::replace(from, removed, inserted) in bytes.
fn replaced(text: &str, from: usize, removed: usize, inserted: &str) -> String {
    format!("{}{inserted}{}", &text[..from], &text[from + removed..])
}

#[test]
fn source_edits() {
    // (name, original, from, removed — UTF-16 units of the shown text —, inserted, eol, expected)
    let rows: &[(&str, &str, usize, usize, &str, &str, &str)] = &[
        ("lf typed", "- źdźbło\n", 8, 0, "!", "\n", "- źdźbło!\n"),
        (
            "crlf typed after a line",
            "- a\r\n- b\r\n",
            7,
            0,
            "ąę",
            "\r\n",
            "- a\r\n- bąę\r\n",
        ),
        (
            "crlf new line",
            "- a\r\n- b\r\n",
            3,
            0,
            "\n- nowy",
            "\r\n",
            "- a\r\n- nowy\r\n- b\r\n",
        ),
        (
            "crlf joined lines",
            "ab\r\ncd\r\n",
            2,
            1,
            "",
            "\r\n",
            "abcd\r\n",
        ),
        (
            "crlf line removed",
            "- a\r\n- b\r\n- c\r\n",
            4,
            4,
            "",
            "\r\n",
            "- a\r\n- c\r\n",
        ),
        (
            "mixed endings kept",
            "a\r\nb\nc\rd",
            3,
            0,
            "X",
            "\n",
            "a\r\nbX\nc\rd",
        ),
        (
            "pasted crlf kept",
            "a\nb",
            1,
            0,
            "\r\nx\r\n",
            "\r\n",
            "a\r\nx\r\n\nb",
        ),
        ("all replaced", "x\r\n", 0, 2, "y\nz", "\r\n", "y\r\nz"),
        ("into empty", "", 0, 0, "a\nb", "\r\n", "a\r\nb"),
        (
            "at the very end",
            "a\r\nb",
            3,
            0,
            "\n📅",
            "\r\n",
            "a\r\nb\r\n📅",
        ),
        (
            "bom kept",
            "\u{feff}- 📅 jutro\r\n",
            11,
            0,
            " 🔁",
            "\r\n",
            "\u{feff}- 📅 jutro 🔁\r\n",
        ),
        ("lone cr file", "a\rb\r", 3, 0, "\nc", "\r", "a\rb\rc\r"),
        (
            "line break after a lone cr",
            "a\nb\rc",
            4,
            0,
            "\n",
            "\n",
            "a\nb\r\n\nc",
        ),
        (
            "deleted up to a lone cr",
            "a\rX\nb",
            2,
            1,
            "",
            "\n",
            "a\r\n\nb",
        ),
        (
            "inserted cr before a lf",
            "a\nb",
            1,
            0,
            "\n",
            "\r",
            "a\r\n\nb",
        ),
        (
            "formats only, mixed endings",
            "a\r\nb\nc\rd",
            0,
            7,
            "a\nb\nc\nd",
            "\n",
            "a\r\nb\nc\rd",
        ),
        (
            "wide range, one change",
            "a\r\nb\r\nc",
            0,
            5,
            "a\nbX\nc",
            "\n",
            "a\r\nbX\r\nc",
        ),
    ];
    for &(name, original, from, removed, inserted, eol, expected) in rows {
        let shown = shown_text(original);
        let from_b = utf8_offset(&shown, from);
        let removed_b = utf8_offset(&shown, from + removed) - from_b;
        let edit = brulion_app_editor::blocktext::source_edit_of(
            original, from_b, removed_b, inserted, eol,
        )
        .expect(name);
        let result = replaced(original, edit.from, edit.removed, &edit.inserted);
        assert_eq!(result, expected, "{name}");
        // What the editor shows after the edit.
        let shown_after = replaced(&shown, from_b, removed_b, inserted);
        assert_eq!(shown_text(&result), shown_text(&shown_after), "{name}");
    }
}

#[test]
fn source_edit_outside_the_text() {
    assert!(source_edit_of("ab\r\ncd", 6, 0, "x", "\r\n").is_none()); // the text shows 5 bytes
    assert!(source_edit_of("ab\r\ncd", 4, 2, "", "\r\n").is_none());
    // (The C++'s negative positions cannot be byte offsets; a position inside a character is
    // none in Rust.)
    assert!(source_edit_of("żółw", 1, 0, "x", "\n").is_none());
    assert!(source_edit_of("żółw", 0, 1, "x", "\n").is_none());
    assert!(source_edit_of("ab\r\ncd", 5, 0, "x", "\r\n").is_some()); // the end itself
}

/// A small deterministic generator (the C++ uses QRandomGenerator(20261116)).
struct Rng(u64);

impl Rng {
    fn bounded(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

#[test]
fn source_edits_match_the_shown_text() {
    // Random edits of random files with every kind of line ending: the edited file always shows
    // what the editor shows, and the text before and after the edit keeps its bytes.
    let mut rng = Rng(20261116);
    let breaks = ["\n", "\r\n", "\r"];
    let pieces = ["ż", "\n", "zażółć\ngęślą", "😀", "\n\n", " ", ""];
    for round in 0..3000 {
        let mut original = String::new();
        let lines = rng.bounded(6);
        for l in 0..lines {
            original += &format!("wiersz {l}{}", breaks[rng.bounded(3)]);
        }
        if rng.bounded(2) == 1 {
            original += "koniec";
        }
        let eol = breaks[rng.bounded(3)];
        let shown = shown_text(&original);
        // Positions on characters (the C++'s UTF-16 positions are all ASCII here).
        let chars: Vec<usize> = shown
            .char_indices()
            .map(|(i, _)| i)
            .chain([shown.len()])
            .collect();
        let from_c = rng.bounded(chars.len());
        let to_c = from_c + rng.bounded(chars.len() - from_c);
        let (from, removed) = (chars[from_c], chars[to_c] - chars[from_c]);
        let inserted = pieces[rng.bounded(pieces.len())];
        let edit = source_edit_of(&original, from, removed, inserted, eol).expect("an edit");
        let result = replaced(&original, edit.from, edit.removed, &edit.inserted);
        let expected = replaced(&shown, from, removed, inserted);
        assert_eq!(
            shown_text(&result),
            expected,
            "round {round}: {original:?} → {result:?}"
        );
        // The file's bytes outside the reported range are untouched (but for a lone "\r" right
        // before it, which may become "\r\n"); the edit may be narrower than the range.
        let index_of = |position: usize| {
            let b = original.as_bytes();
            let mut i = 0;
            let mut shown_i = 0;
            while shown_i < position {
                i += if b[i] == b'\r' && b.get(i + 1) == Some(&b'\n') {
                    2
                } else {
                    1
                };
                shown_i += 1;
            }
            i
        };
        let start = index_of(from);
        assert!(
            edit.from + edit.removed <= index_of(from + removed),
            "round {round}"
        );
        assert!(
            edit.from >= start
                || (edit.from + 1 == start && original.as_bytes()[start - 1] == b'\r'),
            "round {round}"
        );
    }
}

#[test]
fn text_deltas() {
    let rows: &[(&str, &str, &str)] = &[
        ("insert", "- a\n- b\n", "- aąę\n- b\n"),
        ("remove", "- a\n- b\n- c\n", "- a\n- c\n"),
        ("replace", "zażółć gęślą jaźń", "zażółć 😀 jaźń"),
        ("same", "x", "x"),
        ("from empty", "", "- nowa\n"),
        ("to empty", "- stara\n", ""),
        ("repeated chars", "aaaa", "aaaaaa"),
        ("line break typed", "pół zdania", "pół\n zdania"),
        ("pasted lines", "ab", "a- x\n- y\nb"),
        // (Rust only) two characters sharing their first bytes: the delta is never inside one.
        ("shared lead bytes", "ą", "ć"),
        ("shared high surrogate", "a😀b", "a😁b"),
    ];
    for &(name, before, after) in rows {
        let d = TextDelta::between(before, after);
        // The replaced range turns either version into the other.
        assert!(d.from + d.removed.len() <= before.len(), "{name}");
        assert_eq!(
            &before[d.from..d.from + d.removed.len()],
            d.removed,
            "{name}"
        );
        assert_eq!(
            replaced(before, d.from, d.removed.len(), &d.inserted),
            after,
            "{name}"
        );
        assert_eq!(
            replaced(after, d.from, d.inserted.len(), &d.removed),
            before,
            "{name}"
        );
        // Only the changed part (in characters, as the C++ in UTF-16 units).
        let len = |s: &str| s.chars().count();
        assert!(
            len(&d.removed) + len(&d.inserted) <= len(before).abs_diff(len(after)) + 4,
            "{name}"
        );
        if before == after {
            assert!(d.removed.is_empty() && d.inserted.is_empty(), "{name}");
        }
    }
    assert_eq!(
        TextDelta::between("a😀b", "a😁b"),
        TextDelta {
            from: 1,
            removed: "😀".into(),
            inserted: "😁".into()
        }
    );
}

#[test]
fn filing_dates() {
    let rows: &[(&str, &str, bool)] = &[
        ("none", "[ ] Kupić żółty ser", false),
        ("due", "[ ] Kupić żółty ser 📅 2026-11-11", true),
        ("scheduled", "[ ] Zadzwonić ⏳ 2026-11-12 09:30", true),
        ("start only", "[ ] Remont 🛫 2026-11-12", false),
        ("reminder only", "[ ] Leki ⏰ 2026-11-11 08:00", false),
        (
            "on a later line",
            "[ ] Zażółcić gęślą jaźń\n📅 2026-11-11",
            true,
        ),
        (
            "Logseq deadline",
            "TODO Napisać raport\nDEADLINE: <2026-11-20 Fri>",
            true,
        ),
        (
            "in inline code",
            "[ ] Opisać `📅 2026-11-11` w dokumentacji",
            false,
        ),
        ("malformed date", "[ ] Coś 📅 2026-13-45", false),
        ("empty", "", false),
    ];
    for &(name, body, dated) in rows {
        assert_eq!(has_filing_date(body), dated, "{name}");
    }
}
