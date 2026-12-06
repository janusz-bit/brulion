//! Ten extensions (and the page of code they share) as people write them (`tests/core/extensions/samples/extensions`, read in place:
//! pages of a notebook, Polish and English, each with its prose and several ```luau blocks) at
//! work on a notebook of their own (`samples/notebook`), as the app runs them: one engine with all
//! ten loaded over the `NotebookHost`. This is the smoke part of `tst_extensions_samples.cpp`
//! (every page is an extension page without problems, loads, registers something, and its views
//! draw a node or wait for a question); the scenarios that play the user and the model through
//! each sample are still to port.

mod common;

use std::path::{Path, PathBuf};

use brulion_extensions::pageextension::{is_extension_page, read_page_extension};
use brulion_extensions::{Status, VariantExt, VariantMap};
use brulion_markdown::{VaultConfig, parse_note};
use common::nb::{Nb, options_at};
use jiff::civil::date;
use jiff::tz::TimeZone;

fn samples() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../tests/core/extensions/samples")
}

/// The files under `dir`, relative to it, with their text.
fn files_under(dir: &Path) -> Vec<(String, String)> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, String)>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.filter_map(Result::ok) {
            let path = entry.path();
            if path.is_dir() {
                walk(root, &path, out);
            } else if let Ok(text) = std::fs::read_to_string(&path) {
                let relative = path
                    .strip_prefix(root)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .replace('\\', "/");
                out.push((relative, text));
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out);
    out.sort();
    out
}

#[test]
fn the_ten_samples_load_and_draw() {
    let notebook = files_under(&samples().join("notebook"));
    let pages = files_under(&samples().join("extensions"));
    assert!(notebook.len() >= 10, "{}", notebook.len());
    assert_eq!(
        pages.len(),
        11,
        "{:?}",
        pages.iter().map(|p| &p.0).collect::<Vec<_>>()
    );
    // The extension pages are in a folder of the test's notebook, as in the C++ test.
    let mut files: Vec<(String, String)> = notebook;
    for (name, text) in &pages {
        files.push((format!("Rozszerzenia/{name}"), text.clone()));
    }
    let files: Vec<(&str, &str)> = files
        .iter()
        .map(|(p, c)| (p.as_str(), c.as_str()))
        .collect();
    let nb = Nb::open(
        &files,
        brulion_extensions::notebookhost::Options {
            update_index: true,
            ui_language: "pl".into(),
            ..options_at(date(2026, 11, 14).at(9, 0, 0, 0), false)
        },
    );
    let mut failures: Vec<String> = Vec::new();
    for (name, text) in &pages {
        let path = format!("Rozszerzenia/{name}");
        let note = parse_note(&path, text, &VaultConfig::default(), &TimeZone::UTC);
        if !is_extension_page(&note) {
            failures.push(format!("{name}: no extension page"));
            continue;
        }
        let page = read_page_extension(&path, &note, text);
        if !page.problems.is_empty() {
            failures.push(format!("{name}: {}", page.problems.join(", ")));
            continue;
        }
        let loaded = nb.engine.load(&page.extension());
        if !loaded.ok() {
            failures.push(format!("{name}: {}", loaded.error));
            continue;
        }
        let commands = nb
            .engine
            .commands()
            .into_iter()
            .filter(|c| c.extension == page.id)
            .count();
        let views: Vec<_> = nb
            .engine
            .views()
            .into_iter()
            .filter(|v| v.extension == page.id)
            .collect();
        // (the shared code registers nothing: the others require it)
        if commands + views.len() == 0 && !name.starts_with("Wspólne") {
            failures.push(format!("{name}: registers no command and no view"));
        }
        for v in views {
            let r = nb.engine.render(&page.id, &v.name, &VariantMap::new());
            let waits = r.status == Status::Suspended;
            if !(r.ok() || waits) {
                failures.push(format!("{name}: view {}: {}", v.name, r.error));
            } else if r.ok() && r.value.get("type").to_qstring().is_empty() {
                failures.push(format!("{name}: view {} draws no node", v.name));
            }
            if waits {
                nb.engine.cancel_call(r.call);
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
