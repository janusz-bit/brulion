//! An extension tried in a sandbox (`sandbox.h`, docs/EXTENSIONS.md "Written by an AI agent"):
//! loaded in an engine of its own over the notebook, with a dry-run [`NotebookHost`], so that its
//! top-level code runs as when the app loads it, but nothing is written and nothing stays
//! registered. `brulion-cli extension check / write` and `brulion.checkExtension` (the AI
//! assistant's check_extension) report the same.
//!
//! The report (a [`VariantMap`]; also what `brulion.checkExtension` returns):
//!
//! * `ok` — it loads
//! * `error` — why not (first line), `line` the page's line it names (1-based), `traceback`,
//!   `status` (error | timeout | out_of_memory | stack_overflow)
//! * `commands` — `[{name, label, block}]`, `views` — `[{name, label, icon, actions}]`, `hooks` —
//!   `[event]`, `macros`, `variables`; what it puts into the app: `contributions`, `theme`,
//!   `inputRules`, `tagStyles`, `replacedViews`
//! * `printed` — what `print` / `brulion.log` wrote while loading
//! * `writes` — `[{path, created, before, after}]`: what its top-level code would have written
//!
//! [`check_extension_page`] adds what the page says: `isExtension`, `id`, `title`, `path`,
//! `permissions`, `description`, `overrides`, `problems`, `blocks`, `codeHash` — and `types`, what
//! Luau's type checker finds (`[{line, column, message, kind}]`; `typesChecked` false without one:
//! [`Options::type_checker`]).
//!
//! A check never nests: called while one runs (code being checked calls
//! `brulion.checkExtension`), it reports an error instead.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use brulion_index::VaultIndex;
use brulion_markdown::parse_note;
use brulion_notebook::dialect_config;
use brulion_vault::Vault;

use crate::appapi::{
    contribution_table, input_rule_table, tag_style_table, theme_layer_table,
    view_replacement_table,
};
use crate::builtin::{builtin_extension, builtin_for};
use crate::engine::{Engine, Extension, Limits, Status};
use crate::host::{Variant, VariantMap, vmap, vtext};
use crate::notebookhost::{NotebookHost, Options};
use crate::pageextension::{error_line, is_extension_page, read_page_extension};
use crate::typecheck::{NoTypeChecker, TypeChecker};

thread_local! {
    /// Checks running on this thread (an engine and its host live on one thread).
    static DEPTH: Cell<i32> = const { Cell::new(0) };
}

struct Depth;

impl Depth {
    fn enter() -> Depth {
        DEPTH.with(|d| d.set(d.get() + 1));
        Depth
    }
}

impl Drop for Depth {
    fn drop(&mut self) {
        DEPTH.with(|d| d.set(d.get() - 1));
    }
}

fn strings(items: Vec<String>) -> Variant {
    Variant::StringList(items)
}

/// Loads `extension` in a fresh engine over `vault` and `index` (`host` with `dry_run` forced on).
pub fn check_extension(
    vault: Rc<RefCell<Vault>>,
    index: Rc<RefCell<VaultIndex>>,
    extension: &Extension,
    host: &Options,
    limits: Limits,
) -> VariantMap {
    let mut out = VariantMap::new();
    out.insert("ok".into(), Variant::Bool(false));
    if DEPTH.with(Cell::get) > 0 {
        out.insert("status".into(), vtext("error"));
        out.insert(
            "error".into(),
            vtext("an extension cannot be checked while another check runs"),
        );
        return out;
    }
    let _depth = Depth::enter();
    let mut options = host.clone();
    options.dry_run = true;
    let printed: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let notebook = Rc::new(RefCell::new(NotebookHost::new(vault, index, options)));
    {
        let printed = printed.clone();
        notebook.borrow_mut().on_log = Some(Box::new(move |_, text| {
            printed.borrow_mut().push(text.to_string());
        }));
    }
    let engine = Engine::new();
    if let Err(error) = engine.start(notebook.clone(), limits) {
        out.insert("status".into(), vtext("error"));
        out.insert(
            "error".into(),
            vtext(format!("the Luau engine did not start: {error}")),
        );
        return out;
    }
    let r = engine.load(extension);
    out.insert("ok".into(), Variant::Bool(r.ok()));
    if r.ok() {
        let own = |id: &str| id == extension.id;
        let commands: Vec<Variant> = engine
            .commands()
            .into_iter()
            .filter(|c| own(&c.extension))
            .map(|c| {
                vmap([
                    ("name", vtext(c.name)),
                    ("label", vtext(c.label)),
                    ("block", Variant::Bool(c.needs_block)),
                ])
            })
            .collect();
        let views: Vec<Variant> = engine
            .views()
            .into_iter()
            .filter(|v| own(&v.extension))
            .map(|v| {
                vmap([
                    ("name", vtext(v.name)),
                    ("label", vtext(v.label)),
                    ("icon", vtext(v.icon)),
                    ("actions", strings(v.actions)),
                ])
            })
            .collect();
        let hooks: Vec<String> = engine
            .hooks("")
            .into_iter()
            .filter(|h| own(&h.extension))
            .map(|h| h.event)
            .collect();
        // Macros and template variables (docs/EXTENSIONS.md "Macros", "Template variables").
        let macros: Vec<Variant> = engine
            .macros()
            .into_iter()
            .filter(|m| own(&m.extension))
            .map(|m| {
                vmap([
                    ("name", vtext(m.name)),
                    ("description", vtext(m.description)),
                    ("args", strings(m.arguments)),
                    ("example", vtext(m.example)),
                ])
            })
            .collect();
        let variables: Vec<Variant> = engine
            .variables()
            .into_iter()
            .filter(|v| own(&v.extension))
            .map(|v| {
                vmap([
                    ("name", vtext(v.name)),
                    ("description", vtext(v.description)),
                ])
            })
            .collect();
        out.insert("commands".into(), Variant::List(commands));
        out.insert("views".into(), Variant::List(views));
        out.insert("hooks".into(), strings(hooks));
        out.insert("macros".into(), Variant::List(macros));
        out.insert("variables".into(), Variant::List(variables));
        // What it puts into the app's UI and its theme (brulion.app.contribute, brulion.app.theme).
        let contributions: Vec<Variant> = engine
            .contributions("")
            .iter()
            .filter(|c| own(&c.extension))
            .map(|c| Variant::Map(contribution_table(c)))
            .collect();
        if !contributions.is_empty() {
            out.insert("contributions".into(), Variant::List(contributions));
        }
        for theme in engine.themes() {
            if own(&theme.extension) {
                out.insert(
                    "theme".into(),
                    Variant::Map(theme_layer_table(&theme.layer)),
                );
            }
        }
        // Its input rules and styles of blocks by tag (brulion.app.inputRule, brulion.app.tagStyle).
        let rules: Vec<Variant> = engine
            .input_rules()
            .iter()
            .filter(|r| own(&r.extension))
            .map(|r| Variant::Map(input_rule_table(r)))
            .collect();
        let styles: Vec<Variant> = engine
            .tag_styles()
            .iter()
            .filter(|s| own(&s.extension))
            .map(|s| Variant::Map(tag_style_table(s)))
            .collect();
        if !rules.is_empty() {
            out.insert("inputRules".into(), Variant::List(rules));
        }
        if !styles.is_empty() {
            out.insert("tagStyles".into(), Variant::List(styles));
        }
        let replaced: Vec<Variant> = engine
            .view_replacements()
            .iter()
            .filter(|r| own(&r.extension))
            .map(|r| Variant::Map(view_replacement_table(r)))
            .collect();
        if !replaced.is_empty() {
            out.insert("replacedViews".into(), Variant::List(replaced));
        }
    } else {
        let mut message = r.error.clone();
        if message.is_empty() {
            message = match r.status {
                Status::Timeout => "the extension took too long",
                Status::OutOfMemory => "the extension ran out of memory",
                _ => "the extension failed",
            }
            .to_string();
        }
        out.insert("status".into(), vtext(r.status.name()));
        out.insert(
            "error".into(),
            vtext(message.split('\n').next().unwrap_or("")),
        );
        if message.contains('\n') {
            out.insert("traceback".into(), vtext(&message));
        }
        let name = if extension.name.is_empty() {
            &extension.id
        } else {
            &extension.name
        };
        if let Some(line) = error_line(name, &message) {
            out.insert("line".into(), Variant::Int(line as i64 + 1));
        }
    }
    out.insert("printed".into(), strings(printed.borrow().clone()));
    let writes: Vec<Variant> = notebook
        .borrow()
        .dry_writes()
        .iter()
        .map(|w| {
            vmap([
                ("path", vtext(&w.path)),
                ("created", Variant::Bool(!w.existed)),
                ("before", vtext(&w.before)),
                ("after", vtext(&w.after)),
            ])
        })
        .collect();
    if !writes.is_empty() {
        out.insert("writes".into(), Variant::List(writes));
    }
    out
}

/// The same for a page text: `content` as the extension page at `path` would be — not tagged as
/// an extension, or without code, it does not load (`isExtension`, `problems`). A page that
/// overrides a built-in extension runs under the built-in's id, with its data, as in the app.
pub fn check_extension_page(
    vault: Rc<RefCell<Vault>>,
    index: Rc<RefCell<VaultIndex>>,
    path: &str,
    content: &str,
    host: &Options,
    limits: Limits,
) -> VariantMap {
    let note = {
        let config = dialect_config(vault.borrow().config());
        let zone = index.borrow().time_zone().clone();
        parse_note(path, content, &config, &zone)
    };
    let page = read_page_extension(path, &note, content);
    let tagged = is_extension_page(&note);
    let builtin = builtin_for(if page.overrides.is_empty() {
        &page.id
    } else {
        &page.overrides
    });
    let mut out = if !tagged {
        vmap_of([
            ("ok", Variant::Bool(false)),
            ("status", vtext("error")),
            (
                "error",
                vtext("not an extension page: its properties need the tag (tags: [extension])"),
            ),
        ])
    } else if page.blocks == 0 {
        vmap_of([
            ("ok", Variant::Bool(false)),
            ("status", vtext("error")),
            ("error", vtext("no ```luau block")),
        ])
    } else {
        let mut x = page.extension();
        if !builtin.is_empty() {
            x.id = builtin.clone();
            x.data = builtin_extension(&builtin).data;
        }
        check_extension(vault, index, &x, host, limits)
    };
    out.insert("isExtension".into(), Variant::Bool(tagged));
    out.insert(
        "id".into(),
        vtext(if builtin.is_empty() {
            &page.id
        } else {
            &builtin
        }),
    );
    out.insert("title".into(), vtext(&page.title));
    out.insert("path".into(), vtext(path));
    out.insert("permissions".into(), strings(page.permissions.clone()));
    out.insert("description".into(), vtext(&page.description));
    if !builtin.is_empty() {
        out.insert("overrides".into(), vtext(&builtin));
    }
    out.insert("problems".into(), strings(page.problems.clone()));
    out.insert("blocks".into(), Variant::Int(page.blocks as i64));
    out.insert("codeHash".into(), vtext(&page.hash));
    // What Luau's type checker finds (typecheck.rs; nothing without one): warnings with the
    // page's lines, the code runs all the same.
    if tagged && page.blocks > 0 {
        let checker: Rc<dyn TypeChecker> = host
            .type_checker
            .clone()
            .unwrap_or_else(|| Rc::new(NoTypeChecker));
        let types: Vec<Variant> = checker
            .check(&page.source, limits.timeout_ms.max(100))
            .into_iter()
            .map(|p| {
                vmap([
                    ("line", Variant::Int(p.line)),
                    ("column", Variant::Int(p.column)),
                    ("message", vtext(p.message)),
                    ("kind", vtext(p.kind)),
                ])
            })
            .collect();
        out.insert("types".into(), Variant::List(types));
        out.insert("typesChecked".into(), Variant::Bool(checker.available()));
    }
    out
}

fn vmap_of<const N: usize>(pairs: [(&str, Variant); N]) -> VariantMap {
    pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect()
}
