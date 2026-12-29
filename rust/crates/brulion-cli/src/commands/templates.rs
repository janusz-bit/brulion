//! Template commands: `template list` and `template apply <template> --title <title>`.
//! Matches `docs/TEMPLATES.md` and `brulion-app-shell/src/lifecycle.rs`.

use brulion_index::VaultIndex;
use brulion_markdown::{
    TemplateVars, apply_template, find_frontmatter, is_encrypted_note_path, parse_note_mode,
};
use brulion_notebook::{create_page, new_page_text, next_free_page_path, planned_page};
use brulion_qtjson::{Object, Value};
use brulion_text::{compare_names, fold_key};
use brulion_tr::tr;
use brulion_util::paths;
use brulion_util::unicode::to_lower;
use brulion_vault::config::VaultConfig;
use brulion_vault::{ChangeSource, Vault};

use crate::commands::common::{int, problem_error};
use crate::commands::pages::destination_folder;
use crate::context::Call;
use crate::notes::trimmed;
use crate::output::unified_diff;
use crate::types::{CommandResult, EXIT_NOT_FOUND, EXIT_USAGE};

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

fn is_in_templates_folder(path: &str, config: &VaultConfig) -> bool {
    let configured = paths::normalize(&config.templates_folder);
    (!configured.is_empty() && is_under_folder_ci(path, &configured))
        || is_under_folder_ci(path, "templates")
}

fn template_preview(content: &str) -> String {
    let body_start = find_frontmatter(content).map_or(0, |fm| fm.body_start);
    let body = &content[body_start..];
    let mut compact = String::new();
    for line in body.lines() {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        if !compact.is_empty() {
            compact.push(' ');
        }
        compact.push_str(t);
        if compact.chars().count() >= 140 {
            break;
        }
    }
    let truncated: String = compact.chars().take(140).collect();
    if compact.chars().count() > 140 {
        format!("{}…", truncated.trim_end())
    } else {
        truncated
    }
}

fn relative_in_templates(path: &str, configured: &str) -> String {
    let stripped = paths::strip_markdown_extension(path);
    for folder in [configured, "templates"] {
        if !folder.is_empty() && is_under_folder_ci(path, folder) {
            let prefix_len = folder.len() + 1;
            if stripped.len() > prefix_len && stripped.is_char_boundary(prefix_len) {
                return stripped[prefix_len..].to_owned();
            }
        }
    }
    stripped.to_owned()
}

/// Resolves a template reference by exact vault path, relative path inside templates folder,
/// template title (diacritic-folded), or link lookup inside templates folder.
fn resolve_template_path(raw: &str, vault: &Vault, index: &VaultIndex) -> Option<String> {
    let clean = trimmed(raw);
    if clean.is_empty()
        || clean.contains('\0')
        || clean.contains('\\')
        || clean.starts_with('/')
        || clean.split('/').any(|s| s == "..")
    {
        return None;
    }

    let config = vault.config();
    let configured = paths::normalize(&config.templates_folder);
    let norm = paths::normalize(clean);
    let no_ext = paths::strip_markdown_extension(&norm);
    let key = fold_key(no_ext);
    let files = vault.markdown_files();

    // 1. Exact vault path match (with or without `.md`, case-insensitive).
    for f in &files {
        if paths::is_conflict_copy(&f.path) {
            continue;
        }
        let p_no_ext = paths::strip_markdown_extension(&f.path);
        if to_lower(&f.path) == to_lower(&norm) || to_lower(p_no_ext) == to_lower(no_ext) {
            return Some(f.path.clone());
        }
    }

    // 2. Relative path or title inside templates folder (diacritic-folded).
    let mut by_title: Option<String> = None;
    for f in &files {
        if paths::is_conflict_copy(&f.path) || !is_in_templates_folder(&f.path, config) {
            continue;
        }
        let rel = relative_in_templates(&f.path, &configured);
        if fold_key(&rel) == key {
            return Some(f.path.clone());
        }
        if by_title.is_none() && fold_key(paths::page_title(&f.path)) == key {
            by_title = Some(f.path.clone());
        }
    }
    if by_title.is_some() {
        return by_title;
    }

    // 3. Fallback wikilink resolution inside templates folder.
    index
        .resolve_link(no_ext, "")
        .filter(|linked| paths::is_markdown(linked) && is_in_templates_folder(linked, config))
        .map(|linked| linked.to_string())
}

/// `template list`.
pub(super) fn template_list(call: &mut Call<'_>) -> CommandResult {
    let Some(nb) = call.nb() else {
        return call.failed();
    };
    let vault = nb.vault();
    let config = vault.config().clone();
    let configured = paths::normalize(&config.templates_folder);
    let journal_tpl = to_lower(&paths::normalize(&config.journal_template));
    let weekly_tpl = to_lower(&paths::normalize(&config.weekly_template));
    let monthly_tpl = to_lower(&paths::normalize(&config.monthly_template));

    let mut entries: Vec<(String, String, String, String)> = Vec::new();
    for file in vault.markdown_files() {
        if paths::is_conflict_copy(&file.path) || !is_in_templates_folder(&file.path, &config) {
            continue;
        }
        let content = vault.read_text(&file.path).unwrap_or_default();
        let name = paths::page_title(&file.path).to_owned();
        let rel = relative_in_templates(&file.path, &configured);
        let preview = template_preview(&content);
        entries.push((name, file.path, rel, preview));
    }

    entries.sort_by(|a, b| compare_names(&a.0, &b.0).then_with(|| a.1.cmp(&b.1)));

    let mut out = Vec::with_capacity(entries.len());
    let mut text = String::new();
    for (name, path, rel, preview) in entries {
        let lower_path = to_lower(&paths::normalize(&path));
        let mut o = Object::new();
        o.insert("name", name.as_str());
        o.insert("path", path.as_str());
        o.insert("relativePath", rel.as_str());
        o.insert("preview", preview.as_str());
        if !journal_tpl.is_empty() && lower_path == journal_tpl {
            o.insert("isJournalTemplate", true);
        }
        if !weekly_tpl.is_empty() && lower_path == weekly_tpl {
            o.insert("isWeeklyTemplate", true);
        }
        if !monthly_tpl.is_empty() && lower_path == monthly_tpl {
            o.insert("isMonthlyTemplate", true);
        }
        text.push_str(&format!("{name}  ({path})\n"));
        out.push(Value::Object(o));
    }
    if out.is_empty() {
        text = format!("{}\n", tr!("brulion::cli", "No templates found"));
    }

    let folder_label = if configured.is_empty() {
        "templates"
    } else {
        configured.as_str()
    };
    let mut res = Object::new();
    res.insert("folder", folder_label);
    res.insert("total", int(out.len()));
    res.insert("templates", out);
    call.ok(res, &text)
}

/// `template apply <template> --title <title> [--folder F] [--mode outline|document]`.
pub(super) fn template_apply(call: &mut Call<'_>) -> CommandResult {
    let raw_template = call.str("template");
    let raw_title = call.str("title");
    let title = trimmed(&raw_title).to_owned();
    if title.is_empty() {
        return call.fail(
            EXIT_USAGE,
            "title_required",
            &tr!("brulion::cli", "Give the new page's title with --title"),
            Object::new(),
        );
    }

    let mut folder: Option<String> = None;
    if call.has("folder") {
        let Some(f) = destination_folder(call, "folder") else {
            return call.failed();
        };
        folder = Some(f);
    }
    let mode = if call.has("mode") {
        parse_note_mode(&call.str("mode"))
    } else {
        None
    };

    let template_path = {
        let Some(nb) = call.nb() else {
            return call.failed();
        };
        let (vault, index) = nb.vault_and_index();
        match resolve_template_path(&raw_template, vault, index) {
            Some(p) => p,
            None => {
                let mut details = Object::new();
                details.insert("template", raw_template.as_str());
                return call.fail(
                    EXIT_NOT_FOUND,
                    "template_not_found",
                    &tr!("brulion::cli", "No template %1", raw_template),
                    details,
                );
            }
        }
    };

    let Some(tpl_current) = call.read_note(&template_path) else {
        return call.failed();
    };
    if !tpl_current.valid_utf8 {
        let mut details = Object::new();
        details.insert("template", template_path.as_str());
        return call.fail(
            EXIT_USAGE,
            "invalid_utf8",
            &tr!(
                "brulion::cli",
                "Template %1 is not valid UTF-8",
                template_path
            ),
            details,
        );
    }

    let now = call.ctx.now().datetime;
    let locale = call.ctx.locale();
    let dry = call.dry_run();
    let want_diff = call.ctx.globals.diff;

    let planned = {
        let Some(nb) = call.nb() else {
            return call.failed();
        };
        planned_page(nb.vault(), &title, folder.as_deref())
    };
    if planned.path.is_empty() {
        return CommandResult::failure(problem_error(&planned.problem));
    }
    if planned.existing {
        let message = if is_encrypted_note_path(&planned.path) {
            tr!(
                "brulion::cli",
                "%1 is the encrypted page %2",
                planned.wanted,
                planned.path
            )
        } else {
            tr!(
                "brulion::cli",
                "%1 is the page %2 (names that differ only in letter case are one page)",
                planned.wanted,
                planned.path
            )
        };
        call.warn("existing_page", &message, Object::new());
        let mut o = Object::new();
        o.insert("path", planned.path.as_str());
        o.insert("template", template_path.as_str());
        o.insert("created", false);
        o.insert("existing", true);
        return call.ok(o, "");
    }

    let page_title_for_vars = paths::page_title(&planned.path).to_owned();
    let expanded = apply_template(
        &tpl_current.text,
        &TemplateVars {
            now,
            title: &page_title_for_vars,
            locale,
            end: None,
            variable: None,
        },
    );

    if dry {
        let Some(nb) = call.nb() else {
            return call.failed();
        };
        let vault = nb.vault();
        let wanted = vault.existing_case(&planned.path);
        let path = next_free_page_path(vault, &planned.path);
        let text = new_page_text(vault, &path, mode, &expanded.text);
        let mut o = Object::new();
        o.insert("path", path.as_str());
        o.insert("title", paths::page_title(&path));
        o.insert("template", template_path.as_str());
        o.insert("created", false);
        o.insert("dryRun", true);
        o.insert("content", text.as_str());
        o.insert("diff", unified_diff("", &text, &path, ""));
        if path != wanted {
            let message = tr!(
                "brulion::cli",
                "%1 exists: the new page is %2",
                wanted,
                path
            );
            call.warn("name_taken", &message, Object::new());
        }
        return call.ok(o, &format!("{path}\n"));
    }

    if !call.lock() {
        return call.failed();
    }
    let Some(nb) = call.nb() else {
        return call.failed();
    };
    let wanted = nb.vault().existing_case(&planned.path);
    let page = create_page(
        nb.vault(),
        &title,
        folder.as_deref(),
        mode,
        &expanded.text,
        ChangeSource::User,
    );
    if page.path.is_empty() {
        return CommandResult::failure(problem_error(&page.problem));
    }
    if page.existing {
        let message = if is_encrypted_note_path(&page.path) {
            tr!(
                "brulion::cli",
                "%1 is the encrypted page %2",
                page.wanted,
                page.path
            )
        } else {
            tr!(
                "brulion::cli",
                "%1 is the page %2 (names that differ only in letter case are one page)",
                page.wanted,
                page.path
            )
        };
        call.warn("existing_page", &message, Object::new());
        let mut o = Object::new();
        o.insert("path", page.path.as_str());
        o.insert("template", template_path.as_str());
        o.insert("created", false);
        o.insert("existing", true);
        return call.ok(o, "");
    }
    let written = nb.read(&page.path);
    if page.path != wanted {
        let message = tr!(
            "brulion::cli",
            "%1 exists: the new page is %2",
            wanted,
            page.path
        );
        call.warn("name_taken", &message, Object::new());
    }
    let mut o = Object::new();
    o.insert("path", page.path.as_str());
    o.insert("title", paths::page_title(&page.path));
    o.insert("template", template_path.as_str());
    o.insert("created", true);
    o.insert("hash", written.hash.as_str());
    if want_diff {
        o.insert("diff", unified_diff("", &written.text, &page.path, ""));
    }
    call.ok(o, &format!("{}\n", page.path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_preview_skips_frontmatter_and_truncates() {
        let md = "---\ntags: [szablon]\n---\n\n# Nagłówek\nPierwsza linia z żółwiem.\n";
        assert_eq!(template_preview(md), "# Nagłówek Pierwsza linia z żółwiem.");
    }

    #[test]
    fn matches_templates_folder_case_insensitively() {
        let cfg = VaultConfig {
            templates_folder: "Szablony".to_owned(),
            ..VaultConfig::default()
        };
        assert!(is_in_templates_folder("szablony/Spotkanie.md", &cfg));
        assert!(is_in_templates_folder("templates/Default.md", &cfg));
        assert!(!is_in_templates_folder("Notatki/Spotkanie.md", &cfg));
    }
}
