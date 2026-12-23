//! The documentation notebooks (`docs/guide/{en,pl,de}/`, embedded by `build.rs`) as the app opens
//! them: every link, heading and block id is found, every calculation, formula, query, chart and
//! diagram works, and the list of changes holds no live task, reminder, tag or property.

use brulion_app_shell::{EmbeddedGuidePage, UiLanguage, embedded_guide_pages};
use brulion_calc::{
    CYCLE_MARKER, ERROR_MARKER, Scope, evaluate_calc, evaluate_inline, evaluate_table,
    find_calc_blocks, find_tables, parse_table,
};
use brulion_chart::{LayoutOptions, page_sources, render as render_chart};
use brulion_dataview::expression::{Syntax, parse_expression};
use brulion_dates::UiLocale;
use brulion_diagram::{Kind as DiagramKind, approximate_metrics, render as render_diagram};
use brulion_index::query::{QueryOptions, parse_query};
use brulion_index::{VaultIndex, run_query};
use brulion_markdown::{
    BlockKind, Heading, LinkKind, ParsedNote, VaultConfig, find_heading, find_math_spans,
    mask_inline_code, parse_note,
};
use brulion_vault::VaultPath;
use fancy_regex::Regex;
use jiff::civil::{Date, Weekday, date};
use jiff::tz::TimeZone;

const TODAY: Date = date(2026, 10, 14);

fn parse(page: &EmbeddedGuidePage) -> ParsedNote {
    parse_note(
        &page.path,
        &page.content,
        &VaultConfig::default(),
        &TimeZone::UTC,
    )
}

/// The texts of the fenced blocks of `lang` in `content`, each with the byte its fence starts at.
fn fenced<'a>(content: &'a str, lang: &str) -> Vec<(usize, &'a str)> {
    let re = Regex::new(&format!("(?s)```{lang}\n(.*?)```")).unwrap();
    re.captures_iter(content)
        .map(|c| {
            let c = c.unwrap();
            (c.get(0).unwrap().start(), c.get(1).unwrap().as_str())
        })
        .collect()
}

#[test]
fn every_link_and_every_example_of_the_guide_works() {
    let inline_calc = Regex::new(r"`=([^`]+)`").unwrap();
    for (language, to_create) in [
        (UiLanguage::En, "Note to create"),
        (UiLanguage::Pl, "Notatka do utworzenia"),
        (UiLanguage::De, "Noch zu erstellende Notiz"),
    ] {
        let pages = embedded_guide_pages(language);
        let mut index = VaultIndex::new(VaultConfig::default());
        for page in pages {
            index.update(&page.path, &page.content);
        }
        let missing: Vec<String> = index
            .missing_pages()
            .iter()
            .map(|m| m.name.clone())
            .collect();
        assert_eq!(missing, [to_create], "{language:?}");

        let (mut heading_links, mut queries, mut diagrams, mut charts) = (0, 0, 0, 0);
        for page in pages {
            let (path, content) = (page.path.as_str(), page.content.as_str());
            for link in &parse(page).links {
                if !matches!(link.kind, LinkKind::Wiki | LinkKind::Embed)
                    || (link.heading.is_empty() && link.block_id.is_empty())
                {
                    continue;
                }
                let target_path = if link.target.is_empty() {
                    path.to_owned()
                } else {
                    index
                        .resolve_link(&link.target, path)
                        .map(|p| p.to_string())
                        .unwrap_or_default()
                };
                let target = index
                    .note(&target_path)
                    .unwrap_or_else(|| panic!("{path}: {}", link.target));
                if !link.block_id.is_empty() {
                    assert!(
                        target.block_ids.contains_key(&link.block_id),
                        "{path}: ^{}",
                        link.block_id
                    );
                    continue;
                }
                let headings: Vec<Heading> = target
                    .blocks
                    .iter()
                    .filter(|b| b.kind == BlockKind::Heading)
                    .map(|b| Heading {
                        level: b.heading_level,
                        text: b.raw.as_str().lines().next().unwrap_or("").to_owned(),
                        line: b.line,
                    })
                    .collect();
                assert!(
                    find_heading(&headings, &link.heading).is_some(),
                    "{path}: {}#{}",
                    link.target,
                    link.heading
                );
                heading_links += 1;
            }
            for block in find_calc_blocks(content) {
                let mut scope = Scope::default();
                for r in evaluate_calc(&block.source, &mut scope, UiLocale::Polish) {
                    assert!(
                        r.input.trim().is_empty() || (r.has_value() && !r.has_error()),
                        "{path}: {}",
                        r.input
                    );
                }
            }
            for span in find_tables(content) {
                let model = parse_table(&content[span.from..span.to]).expect("a table");
                let table = evaluate_table(&model, UiLocale::Polish, &Scope::default());
                for v in table.values.iter().flatten().flatten() {
                    assert!(
                        v != ERROR_MARKER && v != CYCLE_MARKER && !v.is_empty(),
                        "{path}: a formula gives {v:?}"
                    );
                }
            }
            for c in inline_calc.captures_iter(content) {
                let c = c.unwrap();
                let source = c.get(1).unwrap().as_str();
                let r = evaluate_inline(source, &Scope::default(), UiLocale::Polish);
                assert!(
                    (r.has_value() && !r.has_error())
                        || parse_expression(source.trim(), Syntax::Dataview).is_ok(),
                    "{path}: {source}"
                );
            }
            for (_, source) in fenced(content, "mermaid") {
                let r = render_diagram(source, &approximate_metrics(14.0));
                assert!(
                    r.ok() || r.kind == DiagramKind::Unsupported,
                    "{path}: {source}"
                );
                diagrams += 1;
            }
            for (start, source) in fenced(content, "chart") {
                let line = content[..start].bytes().filter(|&b| b == b'\n').count();
                let sources = page_sources(content, line, UiLocale::Polish);
                let r = render_chart(source, &sources, &LayoutOptions::default());
                assert!(r.ok(), "{path}: {:?}", r.error);
                charts += 1;
            }
            for (_, source) in fenced(content, "query") {
                let q = parse_query(source).unwrap_or_else(|e| panic!("{path}: {e:?}"));
                let options = QueryOptions {
                    current_path: VaultPath::from(path),
                    ..QueryOptions::default()
                };
                let found = run_query(&q, &index, TODAY, Weekday::Monday, &options);
                assert!(found.total > 0, "{path}: {source}");
                queries += 1;
            }
        }
        assert!(heading_links >= 3 && queries >= 1 && diagrams >= 5 && charts >= 2);
    }
}

#[test]
fn the_list_of_changes_has_no_live_syntax() {
    let split_list = Regex::new(r"(?m)^- [^\n]*\n\n- [^\n]*").unwrap();
    for (language, path, tag) in [
        (UiLanguage::En, "Changelog.md", "documentation"),
        (UiLanguage::Pl, "Lista zmian.md", "dokumentacja"),
        (UiLanguage::De, "Änderungsprotokoll.md", "dokumentation"),
    ] {
        let page = embedded_guide_pages(language)
            .iter()
            .find(|p| p.path == path)
            .unwrap_or_else(|| panic!("no {path}"));
        assert!(
            !split_list.is_match(&page.content).unwrap(),
            "{path}: a split list"
        );
        let note = parse(page);
        assert!(note.tasks.is_empty() && note.reminders.is_empty(), "{path}");
        assert_eq!(note.tags, [tag]);
        assert!(note.block_ids.is_empty(), "{path}");
        for b in note
            .blocks
            .iter()
            .filter(|b| b.kind != BlockKind::Frontmatter)
        {
            assert!(b.properties.is_empty(), "{path}: {}", b.raw);
            let masked = mask_inline_code(b.raw.as_str());
            assert!(find_math_spans(&masked).is_empty(), "{path}: {}", b.raw);
        }
    }
}
