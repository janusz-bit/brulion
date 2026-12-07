//! Clip templates (`tst_clipper`: templates, templateValuesAreData, emptyValuesLeaveNoLines,
//! builtinTemplatesFill, frontmatterAsProperties, published).

use brulion_clipper::{
    ClipValues, TemplateFill, as_quote, builtin_template, builtin_templates, default_template_for,
    fill_clip_template, frontmatter_as_block_properties, parse_published,
};
use brulion_dates::UiLocale;
use jiff::civil::date;
use proptest::prelude::*;

fn fill_at(locale: UiLocale) -> TemplateFill {
    TemplateFill {
        now: date(2026, 11, 20).at(18, 30, 0, 0),
        locale,
    }
}

fn polish() -> TemplateFill {
    fill_at(UiLocale::Polish)
}

fn sample_values() -> ClipValues {
    ClipValues {
        title: "Żółw stepowy w ogrodzie".into(),
        url: "https://przyroda.example/artykuly/zolw.html?a=1#x".into(),
        domain: "przyroda.example".into(),
        site: "Przyroda Dziś".into(),
        author: "Zofia Łęcka".into(),
        published: "2026-11-19T08:15:00+01:00".into(),
        description: "Jak zimuje żółw: poradnik".into(),
        content: "Żółw stepowy to **gad**.\n\n- liście\n- kwiaty".into(),
        content_text: "Żółw stepowy to gad.".into(),
        selection: "gad, który **źle znosi** chłód".into(),
        selection_text: "gad, który źle znosi chłód".into(),
        tags: vec!["gady".into(), "ogród zimą".into()],
        ..ClipValues::default()
    }
}

#[test]
fn templates() {
    let rows: Vec<(&str, &str, &str)> = vec![
        (
            "text",
            "# {{title}}\n\nŹródło: {{url}} ({{site}})",
            "# Żółw stepowy w ogrodzie\n\nŹródło: https://przyroda.example/artykuly/zolw.html?a=1#x (Przyroda Dziś)\n",
        ),
        (
            "dates of every template",
            "{{date}} {{time}} {{weekday}} {{date:d MMMM yyyy}} {{week}}",
            "2026-11-20 18:30 piątek 20 listopada 2026 47\n",
        ),
        (
            "published",
            "{{published}} / {{published:dd.MM.yyyy HH:mm}}",
            "2026-11-19 / 19.11.2026 08:15\n",
        ),
        (
            "tags in text",
            "Tagi: {{tags}}",
            "Tagi: #gady #[[ogród zimą]]\n",
        ),
        (
            "content and quote",
            "{{selection:quote}}\n\n{{content}}",
            "> gad, który **źle znosi** chłód\n\nŻółw stepowy to **gad**.\n\n- liście\n- kwiaty\n",
        ),
        (
            "text forms",
            "{{content:text}} | {{selection:text}}",
            "Żółw stepowy to gad. | gad, który źle znosi chłód\n",
        ),
        (
            "multi-line value indented",
            "- Wycinek\n  {{content}}",
            "- Wycinek\n  Żółw stepowy to **gad**.\n\n  - liście\n  - kwiaty\n",
        ),
        (
            "unknown stays",
            "{{project}} {{title:x}}",
            "{{project}} Żółw stepowy w ogrodzie\n",
        ),
        (
            "cursor removed",
            "{{title}}{{cursor}}",
            "Żółw stepowy w ogrodzie\n",
        ),
        (
            "link of the page",
            "[{{title}}]({{url}})",
            "[Żółw stepowy w ogrodzie](https://przyroda.example/artykuly/zolw.html?a=1#x)\n",
        ),
        (
            "yaml frontmatter",
            "---\ntitle: {{title}}\nsource: {{url}}\nauthor: \"{{author}}\"\ntags: {{tags}}\nclipped: {{date}} {{time}}\n---\n{{content}}",
            "---\ntitle: Żółw stepowy w ogrodzie\nsource: https://przyroda.example/artykuly/zolw.html?a=1#x\nauthor: \"Zofia Łęcka\"\ntags: [gady, ogród zimą]\nclipped: 2026-11-20 18:30\n---\nŻółw stepowy to **gad**.\n\n- liście\n- kwiaty\n",
        ),
        (
            "yaml list of tags",
            "---\ntags:\n  - clippings\n  - \"{{tags}}\"\n---\nx",
            "---\ntags:\n  - clippings\n  - \"gady\"\n  - \"ogród zimą\"\n---\nx\n",
        ),
        (
            "key:: properties",
            "source:: {{url}}\ntags:: {{tags}}\nautor:: {{author}}\n\n{{selection}}",
            "source:: https://przyroda.example/artykuly/zolw.html?a=1#x\ntags:: #gady, #[[ogród zimą]]\nautor:: Zofia Łęcka\n\ngad, który **źle znosi** chłód\n",
        ),
    ];
    for (name, tpl, expected) in rows {
        assert_eq!(
            fill_clip_template(tpl, &sample_values(), &polish()),
            expected,
            "{name}"
        );
    }
}

#[test]
fn template_values_are_data() {
    // (name, template, title, expected)
    let rows: Vec<(&str, &str, &str, &str)> = vec![
        (
            "variables in a value",
            "{{title}} {{date}}",
            "{{date}} {{content}}",
            "{{date}} {{content}} 2026-11-20\n",
        ),
        (
            "markdown in a title",
            "# {{title}}",
            "*Nowość* [x](javascript:alert(1)) <b>",
            "# \\*Nowość\\* \\[x\\](javascript:alert(1)) \\<b>\n",
        ),
        (
            "title at a line's start",
            "{{title}}",
            "# nie nagłówek",
            "\\# nie nagłówek\n",
        ),
        (
            "quotes in yaml",
            "---\ntitle: \"{{title}}\"\n---\n",
            "Ala \"ma\" \\ kota",
            "---\ntitle: \"Ala \\\"ma\\\" \\\\ kota\"\n---\n",
        ),
        (
            "single quotes in yaml",
            "---\ntitle: '{{title}}'\n---\n",
            "It's",
            "---\ntitle: 'It''s'\n---\n",
        ),
        (
            "bare yaml quoted when needed",
            "---\ntitle: {{title}}\n---\n",
            "Cel: zysk #1",
            "---\ntitle: \"Cel: zysk #1\"\n---\n",
        ),
        (
            "yaml keyword",
            "---\ntitle: {{title}}\n---\n",
            "yes",
            "---\ntitle: \"yes\"\n---\n",
        ),
        (
            "yaml number",
            "---\ntitle: {{title}}\n---\n",
            "1984",
            "---\ntitle: \"1984\"\n---\n",
        ),
        (
            "yaml sexagesimal",
            "---\ntitle: {{title}}\n---\n",
            "18:30",
            "---\ntitle: \"18:30\"\n---\n",
        ),
        (
            "yaml line break",
            "---\ntitle: {{title}}\n---\n",
            "a\nb: c",
            "---\ntitle: \"a b: c\"\n---\n",
        ),
        (
            "yaml delimiter in a value",
            "---\ntitle: {{title}}\n---\n",
            "---",
            "---\ntitle: \"---\"\n---\n",
        ),
    ];
    for (name, tpl, title, expected) in rows {
        let mut v = sample_values();
        v.title = title.into();
        assert_eq!(fill_clip_template(tpl, &v, &polish()), expected, "{name}");
    }
}

#[test]
fn empty_values_leave_no_lines() {
    let v = ClipValues {
        title: "Bez autora".into(),
        url: "https://a.example/".into(),
        ..ClipValues::default()
    };
    let obsidian = builtin_template("obsidian").expect("obsidian").text;
    assert_eq!(
        fill_clip_template(obsidian, &v, &polish()),
        "---\ntitle: \"Bez autora\"\nsource: \"https://a.example/\"\ncreated: 2026-11-20\ntags:\n  - \"clippings\"\n---\n"
    );
    assert_eq!(
        fill_clip_template(builtin_template("link").expect("link").text, &v, &polish()),
        "[Bez autora](https://a.example/)\n"
    );
    assert_eq!(
        fill_clip_template("Przed\n\n{{selection}}\n\nPo", &v, &polish()),
        "Przed\n\nPo\n"
    );
    assert_eq!(
        fill_clip_template("{{selection}}\n\nTekst", &v, &polish()),
        "Tekst\n"
    );
    assert_eq!(
        fill_clip_template("source:: {{url}}\nautor:: {{author}}\n\nx", &v, &polish()),
        "source:: https://a.example/\n\nx\n"
    );
    // Text of its own on the line keeps it.
    assert_eq!(
        fill_clip_template("Autor: {{author}}", &v, &polish()),
        "Autor:\n"
    );
}

#[test]
fn builtin_templates_fill() {
    let v = sample_values();
    let fill = |id: &str| {
        fill_clip_template(
            builtin_template(id).unwrap_or_else(|| panic!("{id}")).text,
            &v,
            &polish(),
        )
    };
    assert_eq!(builtin_templates().len(), 4);
    assert_eq!(builtin_templates()[0].id, "brulion");
    assert_eq!(default_template_for(true), "brulion");
    assert_eq!(default_template_for(false), "link");
    assert!(builtin_template("JOPLIN").is_some());
    assert!(builtin_template("evernote").is_none());
    assert_eq!(
        fill("brulion"),
        "---\nsource: https://przyroda.example/artykuly/zolw.html?a=1#x\nauthor: Zofia Łęcka\npublished: 2026-11-19\nclipped: 2026-11-20 18:30\ntags: [gady, ogród zimą]\n---\n\nŻółw stepowy to **gad**.\n\n- liście\n- kwiaty\n"
    );
    assert_eq!(
        fill("obsidian"),
        "---\ntitle: \"Żółw stepowy w ogrodzie\"\nsource: \"https://przyroda.example/artykuly/zolw.html?a=1#x\"\nauthor:\n  - \"[[Zofia Łęcka]]\"\npublished: 2026-11-19\ncreated: 2026-11-20\ndescription: \"Jak zimuje żółw: poradnik\"\ntags:\n  - \"clippings\"\n  - \"gady\"\n  - \"ogród zimą\"\n---\nŻółw stepowy to **gad**.\n\n- liście\n- kwiaty\n"
    );
    assert_eq!(
        fill("joplin"),
        "---\ntitle: Żółw stepowy w ogrodzie\nsource: https://przyroda.example/artykuly/zolw.html?a=1#x\nauthor: Zofia Łęcka\ncreated: 2026-11-20 18:30\ntags: [gady, ogród zimą]\n---\n\nŻółw stepowy to **gad**.\n\n- liście\n- kwiaty\n"
    );
    assert_eq!(
        fill("link"),
        "[Żółw stepowy w ogrodzie](https://przyroda.example/artykuly/zolw.html?a=1#x) #gady #[[ogród zimą]]\n> gad, który **źle znosi** chłód\n"
    );
    // English names of days and months.
    assert_eq!(
        fill_clip_template(
            "{{weekday}} {{published:d MMMM}}",
            &v,
            &fill_at(UiLocale::English)
        ),
        "Friday 19 November\n"
    );
}

#[test]
fn frontmatter_as_properties() {
    let rows: Vec<(&str, &str, &str)> = vec![
        (
            "brulion",
            "---\nsource: https://a.example/\ntags: [gady, ogród zimą]\n---\n\nPierwszy akapit.\n\nDrugi.\n",
            "Pierwszy akapit.\nsource:: https://a.example/\ntags:: #gady, #[[ogród zimą]]\n\nDrugi.\n",
        ),
        (
            "obsidian lists",
            "---\ntitle: \"Żółw\"\nauthor:\n  - \"[[Zofia Łęcka]]\"\ntags:\n  - \"clippings\"\n---\nTreść",
            "Treść\ntitle:: Żółw\nauthor:: [[Zofia Łęcka]]\ntags:: #clippings",
        ),
        (
            "no body",
            "---\nsource: https://a.example/\n---\n",
            "source:: https://a.example/\n",
        ),
        (
            "no frontmatter",
            "[Tytuł](https://a.example/)\n> cytat\n",
            "[Tytuł](https://a.example/)\n> cytat\n",
        ),
        ("unclosed", "---\nsource: x\n", "---\nsource: x\n"),
        (
            "keys that are no property",
            "---\n\"źródło\": x\nźródło: y\nok: z\n---\nT",
            "T\nok:: z",
        ),
    ];
    for (name, markdown, expected) in rows {
        assert_eq!(
            frontmatter_as_block_properties(markdown),
            expected,
            "{name}"
        );
    }
}

#[test]
fn published() {
    let rows: Vec<(&str, &str, &str)> = vec![
        (
            "ISO with offset",
            "2026-11-19T08:15:00+01:00",
            "2026-11-19 08:15",
        ),
        ("ISO UTC late", "2026-11-19T23:30:00Z", "2026-11-19 23:30"),
        (
            "milliseconds",
            "2026-11-19T08:15:00.123+0100",
            "2026-11-19 08:15",
        ),
        ("date", "2026-11-19", "2026-11-19 00:00"),
        ("space", "2026-11-19 08:15", "2026-11-19 08:15"),
        (
            "RFC 2822",
            "Thu, 19 Nov 2026 08:15:00 +0100",
            "2026-11-19 08:15",
        ),
        ("Polish words", "19 listopada 2026", ""),
        ("invalid date", "2026-13-45", ""),
        ("empty", "", ""),
    ];
    for (name, text, expected) in rows {
        let shown = parse_published(text)
            .map(|dt| dt.strftime("%Y-%m-%d %H:%M").to_string())
            .unwrap_or_default();
        assert_eq!(shown, expected, "{name}");
    }
}

#[test]
fn quotes_keep_blank_lines() {
    assert_eq!(as_quote(""), "");
    assert_eq!(as_quote("a\n\nb\n\n\n"), "> a\n>\n> b");
    assert_eq!(as_quote("Żółw\ngad"), "> Żółw\n> gad");
}

proptest! {
    /// A value is data: whatever a clip's title holds, a template with no placeholder of its own
    /// to fill comes out the same, and one with {{title}} never panics.
    #[test]
    fn values_never_break_templates(title in ".{0,120}", author in ".{0,60}") {
        let mut v = sample_values();
        v.title = title.clone();
        v.author = author;
        for t in builtin_templates() {
            let out = fill_clip_template(t.text, &v, &polish());
            prop_assert!(out.is_empty() || out.ends_with('\n'));
        }
        let plain = fill_clip_template("nic do wypełnienia\n", &v, &polish());
        prop_assert_eq!(plain, "nic do wypełnienia\n");
        let _ = frontmatter_as_block_properties(&fill_clip_template(builtin_templates()[1].text, &v, &polish()));
    }

    #[test]
    fn templates_of_any_text_never_panic(tpl in "[\\{\\}a-z:\\- \\n\\t\"'\\[\\]#.]{0,200}") {
        let out = fill_clip_template(&tpl, &sample_values(), &polish());
        prop_assert!(out.is_empty() || out.ends_with('\n'));
        let _ = frontmatter_as_block_properties(&tpl);
    }
}
