//! Tidying a notebook: the notes and attachments nothing refers to (`cleanup.h`, docs/UI.md
//! "Cleaning up").

use std::collections::{HashMap, HashSet};

use brulion_drawing::excalidrawmd::looks_like_excalidraw_markdown;
use brulion_index::query::{QueryFilterKind, find_query_names};
use brulion_index::{SharedPath, VaultIndex};
use brulion_markdown::{TaskStatus, is_encrypted_note_path};
use brulion_periodic::{Period, periodic_note_from_path, template_path};
use brulion_qt::{ends_with_ignoring_case, to_percent_encoding};
use brulion_util::paths;
use brulion_util::unicode::{is_letter_or_number, to_lower};
use brulion_vault::VaultPath;
use brulion_vault::config::VaultConfig;

/// A note or attachment nothing refers to, with what deleting it would take away.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UnreferencedFile {
    pub path: VaultPath,
    pub attachment: bool,
    /// Tasks still to do (to do, in progress, deferred).
    pub open_tasks: usize,
    /// Reminders, without those on closed tasks.
    pub reminders: usize,
}

/// Every file some note refers to, by links, `((id))` references, tags and ```query filters; a
/// note's references to itself do not count.
fn referenced_files(index: &VaultIndex) -> HashSet<String> {
    let mut referenced: HashSet<String> = HashSet::new();
    for from in index.paths().iter() {
        for link in index.outgoing_links(from) {
            if let Some(target) = &link.target
                && !target.is_empty()
                && **target != **from
            {
                referenced.insert(target.to_string());
            }
        }
    }
    for tag in index.tags().iter() {
        if let Some(named) = index.resolve_tag(&tag.tag)
            && tag.paths.iter().any(|p| **p != *named)
        {
            referenced.insert(named.to_string());
        }
    }
    for from in index.notes_with_queries().iter() {
        let content = index.content(from).unwrap_or_default();
        for name in find_query_names(&content, index.note(from)) {
            let named: Option<SharedPath> = match name.kind {
                QueryFilterKind::Tag => index.resolve_tag(&name.value),
                QueryFilterKind::Ref | QueryFilterKind::Page => {
                    index.resolve_link(&name.value, from)
                }
                _ => None,
            };
            if let Some(named) = named.filter(|n| **n != **from) {
                referenced.insert(named.to_string());
            }
        }
    }
    referenced
}

/// `QChar::isLetterOrNumber` of one UTF-16 unit: a character above U+FFFF is two units, neither
/// of them a letter.
fn unit_is_letter_or_number(c: char) -> bool {
    c.len_utf16() == 1 && is_letter_or_number(c)
}

/// The attachments of `candidates` whose file name stands in the text of a note: one pass over
/// each text, looking up what ends at each ".extension" (a notebook may hold thousands of
/// attachments). A name inside a longer word ("plan.png" in "myplan.png") does not count.
fn attachments_named_in_text(index: &VaultIndex, candidates: &[String]) -> HashSet<String> {
    // lower-case name, also percent-encoded → files
    let mut by_name: HashMap<String, Vec<&str>> = HashMap::new();
    // lower-case extension → the names' lengths (bytes)
    let mut lengths_by_ext: HashMap<String, Vec<usize>> = HashMap::new();
    for path in candidates {
        let name = to_lower(paths::basename(path));
        let encoded = to_lower(&to_percent_encoding(name.as_bytes(), b"!$&'()*+,;=@~", b""));
        for n in [Some(&name), (encoded != name).then_some(&encoded)]
            .into_iter()
            .flatten()
        {
            // Nothing to tell the name from an ordinary word without an extension.
            let Some(dot) = n.rfind('.').filter(|&d| d > 0 && d + 1 < n.len()) else {
                continue;
            };
            by_name.entry(n.clone()).or_default().push(path);
            let lengths = lengths_by_ext.entry(n[dot + 1..].to_owned()).or_default();
            if !lengths.contains(&n.len()) {
                lengths.push(n.len());
            }
        }
    }

    let mut named: HashSet<String> = HashSet::new();
    if by_name.is_empty() {
        return named; // no name to look for: no text to read
    }
    index.for_each_note(|from, _| {
        let text = to_lower(&index.content(from).unwrap_or_default());
        for (dot, _) in text.match_indices('.') {
            let mut end = dot + 1;
            // A name's extension may end with what percent-encoding leaves: letters, digits.
            for c in text[end..].chars() {
                if !unit_is_letter_or_number(c) {
                    break;
                }
                end += c.len_utf8();
            }
            let Some(lengths) = lengths_by_ext.get(&text[dot + 1..end]) else {
                continue;
            };
            for &length in lengths {
                let Some(start) = end
                    .checked_sub(length)
                    .filter(|&s| text.is_char_boundary(s))
                else {
                    continue;
                };
                if text[..start]
                    .chars()
                    .next_back()
                    .is_some_and(unit_is_letter_or_number)
                {
                    continue;
                }
                if let Some(files) = by_name.get(&text[start..end]) {
                    named.extend(files.iter().map(|f| (*f).to_owned()));
                }
            }
        }
    });
    named
}

/// A hidden file, or one in a hidden folder: a segment of its path starts with '.'.
pub(crate) fn is_hidden(path: &str) -> bool {
    path.starts_with('.') || path.contains("/.")
}

/// A file inside a top-level plugin folder (`Plugins/`, `Wtyczki/`, `Erweiterungen/`,
/// case-insensitive). Mirrors `brulion_wasm_plugins::is_wasm_plugin_folder`, which
/// `brulion-notebook` does not depend on.
fn is_plugin_folder(path: &str) -> bool {
    let norm = paths::normalize(path);
    let Some((first, rest)) = norm.split_once('/') else {
        return false;
    };
    if rest.is_empty() {
        return false;
    }
    let folded = brulion_text::fold_key(first);
    matches!(folded.as_str(), "plugins" | "wtyczki" | "erweiterungen")
}

/// A note inside the notebook's templates folder or a folder "templates", in any letter case.
pub fn is_in_templates_folder(path: &str, config: &VaultConfig) -> bool {
    let configured = paths::normalize(&config.templates_folder);
    (!configured.is_empty() && is_under_folder_ci(path, &configured))
        || is_under_folder_ci(path, "templates")
}

fn is_under_folder_ci(path: &str, folder: &str) -> bool {
    let folder_segs: Vec<&str> = folder.split('/').filter(|s| !s.is_empty()).collect();
    if folder_segs.is_empty() {
        return false;
    }
    let path_segs: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    if path_segs.len() <= folder_segs.len() {
        return false;
    }
    folder_segs
        .iter()
        .zip(path_segs.iter())
        .all(|(a, b)| to_lower(a) == to_lower(b))
}

/// Still to do: to do, in progress or deferred.
fn is_open(status: TaskStatus) -> bool {
    status != TaskStatus::Done && status != TaskStatus::Cancelled
}

/// The notes and attachments no other note refers to, notes first, each sorted by path. A file is
/// referred to by a link, an embed or a `((id))` reference of another note (also a daily note or
/// a template), and a note also by a tag that names it (carried by another note, or in a
/// ```query filter) or a ```query `ref:` / `page:` filter. An attachment is also referred to when
/// its file name (as written or percent-encoded, in any letter case) stands in the text of any
/// note: the index does not read `<img src="…">` or plugins' own syntax, and a file wrongly left
/// out costs less than one wrongly offered. Never listed, as nobody links to them on purpose:
/// daily notes, the templates folder and the journal template, plugin folders (`Plugins/`,
/// `Wtyczki/`, `Erweiterungen/`, any letter case), hidden files and folders (a sync client's
/// `.sync_….db`, `.gitignore`).
pub fn unreferenced_files(index: &VaultIndex, config: &VaultConfig) -> Vec<UnreferencedFile> {
    let referenced = referenced_files(index);
    let journals: HashSet<String> = index
        .journals()
        .iter()
        .map(|j| j.path.to_string())
        .collect();
    let templates = paths::normalize(&config.templates_folder);
    let in_templates = if templates.is_empty() {
        String::new()
    } else {
        format!("{templates}/")
    };
    let settings = config.periodic();
    let journal_template = paths::normalize(&config.journal_template);
    let weekly_template = template_path(Period::Week, &settings);
    let monthly_template = template_path(Period::Month, &settings);
    let left = |path: &str| {
        !referenced.contains(path)
            && !journals.contains(path)
            && path != journal_template
            && path != weekly_template
            && path != monthly_template
            && !is_hidden(path)
            && !is_plugin_folder(path)
            && (in_templates.is_empty() || !path.starts_with(&in_templates))
            // weekly and monthly notes, like the days
            && periodic_note_from_path(path, &settings).is_none()
    };

    let mut out = Vec::new();
    for path in index.paths().iter() {
        // The index holds canvases alongside Markdown notes so their cards are searchable and
        // linked, and Obsidian Excalidraw drawings (`*.excalidraw.md` or notes with the plugin's
        // frontmatter key) are drawings, not notes to offer as orphan pages.
        if !left(path)
            || !paths::is_markdown(path)
            || ends_with_ignoring_case(path, ".excalidraw.md")
            || index
                .content(path)
                .is_some_and(|c| looks_like_excalidraw_markdown(c.as_bytes()))
        {
            continue;
        }
        let tasks = index.tasks_of(path);
        let reminders = index.reminders_of(path);
        out.push(UnreferencedFile {
            path: path.to_string(),
            attachment: false,
            open_tasks: tasks.iter().filter(|t| is_open(t.task.status)).count(),
            // Without the reminders of closed tasks.
            reminders: reminders
                .iter()
                .filter(|r| r.task.as_ref().is_none_or(|t| is_open(t.status)))
                .count(),
        });
    }

    // The index knows standalone Bases, encrypted notes and standalone `.excalidraw` drawings by
    // name among the attachments (so links resolve to them), but they are notebook views/notes/
    // drawings, never attachments to clean up.
    let attachments: Vec<String> = index
        .attachments()
        .iter()
        .filter(|p| {
            left(p)
                && !paths::is_base_path(p)
                && !is_encrypted_note_path(p)
                && !ends_with_ignoring_case(p, ".excalidraw")
        })
        .map(|p| p.to_string())
        .collect();
    let named = attachments_named_in_text(index, &attachments);
    for path in attachments {
        if !named.contains(&path) {
            out.push(UnreferencedFile {
                path,
                attachment: true,
                ..UnreferencedFile::default()
            });
        }
    }
    out
}
