//! Flashcards (`commands_cards.cpp`, docs/SYNTAX.md "Flashcards"): `card list`, `card due`,
//! `card show`, `card review` (`card grade`), `card notes`, `card review-note`, `card stats` — run
//! by the built-in flashcards extension (`fiszki.luau`) over a dry-run [`NotebookHost`], its
//! writes going through [`Call::edit`] — and `card fit` over `brulion_fsrsfit` and the notebook's
//! `review_log`.

use std::cell::RefCell;
use std::rc::Rc;

use brulion_extensions::builtin::builtin_extension;
use brulion_extensions::notebookhost::{DryWrite, NotebookHost};
use brulion_extensions::{Engine, Host, Limits, Variant, VariantExt, VariantMap, vtext};
use brulion_fsrsfit::{FitResult, Options, default_weights, fit};
use brulion_notebook::{notebook_weights, review_log};
use brulion_qt::{number_g, simplified};
use brulion_qtjson::{Object, Value};
use brulion_tr::tr;
use brulion_vault::config::flashcards_settings;
use brulion_wasm_plugins::{WasmEngine, WasmLimits, builtin_wasm_plugin};

use crate::commands::common::{
    extension_host_options, int, variant_array_json, variant_map_json, write_dry_changes,
};
use crate::context::Call;
use crate::types::{CommandResult, EXIT_INTERNAL, EXIT_NOT_FOUND, EXIT_USAGE};

const CARDS_ID: &str = "fiszki";
const TRACKED_PLUGIN_DIRS: [&str; 2] = [
    ".obsidian/plugins/obsidian-spaced-repetition-recall",
    ".obsidian/plugins/obsidian-spaced-repetition",
];
const TRACKED_FILE_NAME: &str = "tracked_files.json";
const MAX_TRACKED_BYTES: u64 = 64 * 1024 * 1024;

/// A located Obsidian Spaced Repetition (recall fork) `tracked_files.json` store:
/// its vault-relative path and exact raw UTF-8 text.
struct TrackedOverlay {
    path: String,
    text: String,
}

fn read_vault_dot_file(vault: &brulion_vault::Vault, rel: &str) -> Option<String> {
    let abs = vault.absolute_path(rel);
    let bytes = vault.fs().read(&abs, MAX_TRACKED_BYTES).ok().flatten()?;
    String::from_utf8(bytes).ok()
}

fn tracked_store_path_of(plugin_dir: &str, data_json: Option<&str>) -> String {
    let default = format!("{plugin_dir}/{TRACKED_FILE_NAME}");
    let Some(raw) = data_json else {
        return default;
    };
    let clean = raw.strip_prefix('\u{FEFF}').unwrap_or(raw);
    let Ok(doc) = brulion_qtjson::parse(clean.as_bytes()) else {
        return default;
    };
    let Some(root) = doc.as_object() else {
        return default;
    };
    let settings = root.value("settings").as_object().unwrap_or(root);
    let location = settings.value("dataLocation").to_qstring();
    match location.as_str() {
        "In Vault Folder" => TRACKED_FILE_NAME.to_string(),
        "In the folder specified below" => {
            let custom = settings.value("customFolder").to_qstring();
            let custom = custom.trim().trim_matches('/');
            if custom.is_empty()
                || custom.contains('\0')
                || custom.starts_with('/')
                || custom.starts_with('\\')
                || custom.split(['/', '\\']).any(|s| s == "..")
            {
                default
            } else if custom.to_ascii_lowercase().ends_with(".json") {
                custom.to_string()
            } else {
                format!("{custom}/{TRACKED_FILE_NAME}")
            }
        }
        _ => default,
    }
}

fn is_valid_tracked_json(text: &str) -> bool {
    let clean = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let Ok(doc) = brulion_qtjson::parse(clean.as_bytes()) else {
        return false;
    };
    let Some(obj) = doc.as_object() else {
        return false;
    };
    obj.value("items").is_array() && obj.value("trackedFiles").is_array()
}

fn is_safe_tracked_path(rel: &str) -> bool {
    !rel.is_empty()
        && !rel.contains('\0')
        && !rel.starts_with('/')
        && !rel.starts_with('\\')
        && !rel.split(['/', '\\']).any(|s| s == "..")
        && !rel.trim().to_ascii_lowercase().ends_with(".mdenc")
}

fn locate_tracked_files(vault: &brulion_vault::Vault) -> Option<TrackedOverlay> {
    let mut candidates: Vec<String> = Vec::new();
    for dir in TRACKED_PLUGIN_DIRS {
        let data = read_vault_dot_file(vault, &format!("{dir}/data.json"));
        let path = tracked_store_path_of(dir, data.as_deref());
        if !candidates.contains(&path) {
            candidates.push(path);
        }
    }
    let root = TRACKED_FILE_NAME.to_string();
    if !candidates.contains(&root) {
        candidates.push(root);
    }
    candidates.into_iter().find_map(|path| {
        if !is_safe_tracked_path(&path) {
            return None;
        }
        let text = read_vault_dot_file(vault, &path)?;
        if !is_valid_tracked_json(&text) {
            return None;
        }
        Some(TrackedOverlay { path, text })
    })
}

fn write_tracked_files_atomic(vault: &brulion_vault::Vault, rel: &str, text: &str) -> bool {
    use std::io::Write;
    if !is_safe_tracked_path(rel) {
        return false;
    }
    let fs = vault.fs();
    let abs = vault.absolute_path(rel);
    let tmp = format!("{abs}.brulion-tmp");
    let Ok(mut w) = fs.create_truncate(&tmp) else {
        return false;
    };
    if w.write_all(text.as_bytes()).is_err() || w.sync().is_err() {
        drop(w);
        fs.remove_file(&tmp);
        return false;
    }
    drop(w);
    match fs.replace(&tmp, &abs) {
        brulion_vault::Replaced::Done => true,
        _ => {
            fs.remove_file(&tmp);
            false
        }
    }
}

/// The settings every card command takes: the notebook's, `--deck`, `--tags`, `--review-tags`,
/// `--new-per-day`, `--retention`, and the recall fork's `tracked_files.json` overlay if present.
fn settings_args(call: &mut Call<'_>) -> Option<VariantMap> {
    settings_args_with_tracked(call).map(|(args, _)| args)
}

fn settings_args_with_tracked(call: &mut Call<'_>) -> Option<(VariantMap, Option<TrackedOverlay>)> {
    let deck = call.str("deck");
    let tags = call.str("tags");
    let review_tags = call.str("reviewTags");
    let has_new_per_day = call.args.contains_key("newPerDay");
    let new_per_day = call.integer("newPerDay", 20);
    let has_retention = call.args.contains_key("retention");
    let retention = call.integer("retention", 90);
    let nb = call.nb()?;
    let mut args = flashcards_settings(&nb.vault().config().flashcards);
    let tracked = locate_tracked_files(nb.vault());
    if let Some(ref ov) = tracked {
        args.insert("trackedFiles".into(), vtext(&ov.text));
    }
    if !deck.is_empty() {
        args.insert("deck".into(), vtext(deck));
    }
    if !tags.is_empty() {
        args.insert("tags".into(), vtext(tags));
    }
    if !review_tags.is_empty() {
        args.insert("reviewTags".into(), vtext(review_tags));
    }
    if has_new_per_day {
        args.insert("newPerDay".into(), Variant::Int(i64::from(new_per_day)));
    }
    if has_retention {
        args.insert("retention".into(), Variant::Int(i64::from(retention)));
    }
    Some((args, tracked))
}

/// Runs command `name` of the built-in flashcards extension with `args` (its `ctx.args`) over a
/// dry-run host; returns the result map and its dry writes, or `None` with `call.error`.
fn run_cards(
    call: &mut Call<'_>,
    name: &str,
    args: VariantMap,
) -> Option<(VariantMap, Vec<DryWrite>)> {
    let options = extension_host_options(call);
    let nb = call.nb()?;
    let outcome: Result<(VariantMap, Vec<DryWrite>), (&'static str, String)> = nb
        .with_shared_parts(|vault, index| {
            let host = Rc::new(RefCell::new(NotebookHost::new(vault, index, options)));
            let mut ctx = VariantMap::new();
            ctx.insert("page".into(), vtext(""));
            ctx.insert("selection".into(), vtext(""));
            ctx.insert("args".into(), Variant::Map(args));
            let r = if let Some(wasm_plugin) = builtin_wasm_plugin(CARDS_ID) {
                let engine = WasmEngine::new();
                if let Err(error) = engine.start(
                    Rc::clone(&host) as Rc<RefCell<dyn Host>>,
                    WasmLimits::default(),
                ) {
                    return Err((
                        "engine_unavailable",
                        tr!("brulion::cli", "The WASM engine did not start: %1", error),
                    ));
                }
                let loaded = engine.load(&wasm_plugin);
                if !loaded.ok() {
                    return Err((
                        "extension_error",
                        tr!(
                            "brulion::cli",
                            "The flashcards extension does not load: %1",
                            loaded.error
                        ),
                    ));
                }
                engine.run_command(CARDS_ID, name, &ctx)
            } else {
                let engine = Engine::new();
                if let Err(error) =
                    engine.start(Rc::clone(&host) as Rc<RefCell<dyn Host>>, Limits::default())
                {
                    return Err((
                        "engine_unavailable",
                        tr!("brulion::cli", "The Luau engine did not start: %1", error),
                    ));
                }
                let loaded = engine.load(&builtin_extension(CARDS_ID));
                if !loaded.ok() {
                    return Err((
                        "extension_error",
                        tr!(
                            "brulion::cli",
                            "The flashcards extension does not load: %1",
                            loaded.error
                        ),
                    ));
                }
                engine.run_command(CARDS_ID, name, &ctx)
            };
            if !r.ok() {
                let first = r.error.split('\n').next().unwrap_or("");
                return Err((
                    "extension_error",
                    tr!("brulion::cli", "The flashcards extension failed: %1", first),
                ));
            }
            let writes = host.borrow().dry_writes().to_vec();
            Ok((r.value.to_map(), writes))
        });
    match outcome {
        Ok(pair) => Some(pair),
        Err((code, message)) => {
            call.set_error(EXIT_INTERNAL, code, &message, Object::new());
            None
        }
    }
}

/// One card as `--format text` shows it: "a1b2c3d4  Geografia  Stolica Peru → Lima  (review, 2026-11-23)".
fn card_line(o: &Object) -> String {
    let m = o.value("memory");
    let state = m.get("state").to_qstring();
    let when = m.get("due").to_qstring();
    let question = simplified(&o.value("question").to_qstring());
    let answer = simplified(&o.value("answer").to_qstring());
    let status = if when.is_empty() {
        state
    } else {
        format!("{state}, {when}")
    };
    format!(
        "{}  {}  {question} → {answer}  ({status})",
        o.value("id").to_qstring(),
        o.value("page").to_qstring()
    )
}

/// `card list`.
pub(super) fn card_list(call: &mut Call<'_>) -> CommandResult {
    card_list_impl(call, false)
}

/// `card due`.
pub(super) fn card_due(call: &mut Call<'_>) -> CommandResult {
    card_list_impl(call, true)
}

/// `card list` / `card due`.
fn card_list_impl(call: &mut Call<'_>, due_only: bool) -> CommandResult {
    let Some(mut args) = settings_args(call) else {
        return call.failed();
    };
    args.insert("due".into(), Variant::Bool(due_only));
    let limit = call
        .integer("limit", if due_only { 100 } else { 1000 })
        .clamp(1, 10000);
    args.insert("limit".into(), Variant::Int(i64::from(limit)));
    let Some((r, _)) = run_cards(call, "list", args) else {
        return call.failed();
    };
    let cards = variant_array_json(r.get("cards").unwrap_or(&Variant::Null));
    let mut text = String::new();
    for v in &cards {
        if let Some(o) = v.as_object() {
            text.push_str(&card_line(o));
            text.push('\n');
        }
    }
    let counts = variant_map_json(
        &r.get("counts")
            .map_or_else(VariantMap::new, VariantExt::to_map),
    );
    if cards.is_empty() {
        text = if due_only {
            format!("{}\n", tr!("brulion::cli", "Nothing to study now"))
        } else {
            format!(
                "{}\n",
                tr!(
                    "brulion::cli",
                    "No flashcards: write \"Question::Answer\" in a note tagged #flashcards"
                )
            )
        };
    }
    let now = r.get("now").map(Variant::to_qstring).unwrap_or_default();
    let mut o = Object::new();
    o.insert("cards", cards);
    o.insert("counts", counts);
    o.insert("now", now);
    call.ok(o, &text)
}

/// `card show <id>`.
pub(super) fn card_show(call: &mut Call<'_>) -> CommandResult {
    let Some(mut args) = settings_args(call) else {
        return call.failed();
    };
    let id = call.str("id");
    args.insert("id".into(), vtext(&id));
    let Some((r, _)) = run_cards(call, "show", args) else {
        return call.failed();
    };
    if r.get("error").map(Variant::to_qstring).as_deref() == Some("card_not_found") {
        let mut details = Object::new();
        details.insert("id", id.as_str());
        return call.fail(
            EXIT_NOT_FOUND,
            "card_not_found",
            &r.get("message")
                .map(Variant::to_qstring)
                .unwrap_or_default(),
            details,
        );
    }
    let o = variant_map_json(&r);
    let text = format!(
        "{}\n---\n{}\n",
        o.value("question").to_qstring(),
        o.value("answer").to_qstring()
    );
    call.ok(o, &text)
}

/// `card grade <id> <grade>` (alias of `card review`).
pub(super) fn card_grade(call: &mut Call<'_>) -> CommandResult {
    card_review(call)
}

/// `card review <id> <grade>` / `card grade <id> <grade>`.
pub(super) fn card_review(call: &mut Call<'_>) -> CommandResult {
    let Some((mut args, tracked)) = settings_args_with_tracked(call) else {
        return call.failed();
    };
    let id = call.str("id");
    let grade = call.str("grade");
    args.insert("id".into(), vtext(&id));
    args.insert("grade".into(), vtext(&grade));
    let Some((r, dry_writes)) = run_cards(call, "grade", args) else {
        return call.failed();
    };
    let error = r.get("error").map(Variant::to_qstring).unwrap_or_default();
    if error == "bad_argument" {
        let mut details = Object::new();
        details.insert("grade", grade.as_str());
        return call.fail(
            EXIT_USAGE,
            "bad_argument",
            &tr!(
                "brulion::cli",
                "A grade is 1-4 or again, hard, good, easy (znowu, trudne, dobrze, łatwe)"
            ),
            details,
        );
    }
    if error == "card_not_found" {
        let mut details = Object::new();
        details.insert("id", id.as_str());
        return call.fail(
            EXIT_NOT_FOUND,
            "card_not_found",
            &tr!("brulion::cli", "No card %1", id),
            details,
        );
    }
    if !error.is_empty() {
        return call.fail(
            EXIT_INTERNAL,
            "extension_error",
            &r.get("message")
                .map(Variant::to_qstring)
                .unwrap_or_default(),
            Object::new(),
        );
    }
    let Some(writes) = write_dry_changes(call, &dry_writes) else {
        return call.failed();
    };
    if let (Some(ov), Some(Variant::String(updated))) = (tracked.as_ref(), r.get("trackedFiles"))
        && updated != &ov.text
        && !call.dry_run()
    {
        if !call.lock() {
            return call.failed();
        }
        let Some(nb) = call.nb() else {
            return call.failed();
        };
        if !write_tracked_files_atomic(nb.vault(), &ov.path, updated) {
            return call.fail(
                EXIT_INTERNAL,
                "write_failed",
                &tr!("brulion::cli", "Cannot write the review to %1", ov.path),
                Object::new(),
            );
        }
    }
    let mut o = variant_map_json(&r);
    o.insert("writes", writes);
    let text = format!(
        "{}\n",
        tr!(
            "brulion::cli",
            "%1: next %2 (%3)",
            simplified(&o.value("question").to_qstring()),
            o.value("after").get("due").to_qstring(),
            o.value("interval").to_qstring()
        )
    );
    call.ok(o, &text)
}

/// One note as `--format text` shows it.
fn note_line(o: &Object) -> String {
    let status = o.value("status").to_qstring();
    let path = o.value("path").to_qstring();
    if status == "new" {
        return format!("{path}  {}", tr!("brulion::cli", "new"));
    }
    let label = if status == "due" {
        tr!("brulion::cli", "due")
    } else {
        tr!("brulion::cli", "scheduled")
    };
    let detail = tr!(
        "brulion::cli",
        "interval %1, ease %2",
        number_g(o.value("interval").to_double(), 6),
        number_g(o.value("ease").to_double(), 6)
    );
    format!("{path}  {label} {} ({detail})", o.value("due").to_qstring())
}

/// `card notes [--due] [--limit N] [--review-tags T]`.
pub(super) fn card_notes(call: &mut Call<'_>) -> CommandResult {
    let due_only = call.flag("due");
    let Some(mut args) = settings_args(call) else {
        return call.failed();
    };
    args.insert("due".into(), Variant::Bool(due_only));
    let limit = call.integer("limit", 1000).clamp(1, 10000);
    args.insert("limit".into(), Variant::Int(i64::from(limit)));
    let Some((r, _)) = run_cards(call, "notes", args) else {
        return call.failed();
    };
    let notes = variant_array_json(r.get("notes").unwrap_or(&Variant::Null));
    let tags: Vec<String> = r
        .get("tags")
        .map(Variant::to_string_list)
        .unwrap_or_default();
    let mut text = String::new();
    for v in &notes {
        if let Some(o) = v.as_object() {
            text.push_str(&note_line(o));
            text.push('\n');
        }
    }
    if notes.is_empty() {
        let first_tag = tags.first().map(String::as_str).unwrap_or("");
        text = format!(
            "{}\n",
            tr!(
                "brulion::cli",
                "No notes to review: tag a note #%1",
                first_tag
            )
        );
    }
    let mut o = Object::new();
    o.insert("notes", notes);
    o.insert(
        "counts",
        variant_map_json(
            &r.get("counts")
                .map_or_else(VariantMap::new, VariantExt::to_map),
        ),
    );
    o.insert(
        "today",
        r.get("today").map(Variant::to_qstring).unwrap_or_default(),
    );
    o.insert(
        "tags",
        tags.iter()
            .map(|t| Value::from(t.as_str()))
            .collect::<Vec<_>>(),
    );
    call.ok(o, &text)
}

/// `card review-note <page> <grade>`.
pub(super) fn card_review_note(call: &mut Call<'_>) -> CommandResult {
    let Some(mut args) = settings_args(call) else {
        return call.failed();
    };
    let page = call.str("page");
    let grade = call.str("grade");
    args.insert("page".into(), vtext(&page));
    args.insert("grade".into(), vtext(&grade));
    let Some((r, dry_writes)) = run_cards(call, "review-note", args) else {
        return call.failed();
    };
    let error = r.get("error").map(Variant::to_qstring).unwrap_or_default();
    if error == "bad_argument" {
        let mut details = Object::new();
        details.insert("grade", grade.as_str());
        return call.fail(
            EXIT_USAGE,
            "bad_argument",
            &tr!(
                "brulion::cli",
                "A note's grade is hard, good or easy (2-4, trudne, dobrze, łatwe)"
            ),
            details,
        );
    }
    if error == "note_not_found" {
        let mut details = Object::new();
        details.insert("page", page.as_str());
        return call.fail(
            EXIT_NOT_FOUND,
            "note_not_found",
            &tr!("brulion::cli", "No note %1", page),
            details,
        );
    }
    if error == "not_review_note" {
        let mut details = Object::new();
        details.insert("page", page.as_str());
        return call.fail(
            EXIT_USAGE,
            "not_review_note",
            &r.get("message")
                .map(Variant::to_qstring)
                .unwrap_or_default(),
            details,
        );
    }
    if !error.is_empty() {
        return call.fail(
            EXIT_INTERNAL,
            "extension_error",
            &r.get("message")
                .map(Variant::to_qstring)
                .unwrap_or_default(),
            Object::new(),
        );
    }
    let Some(writes) = write_dry_changes(call, &dry_writes) else {
        return call.failed();
    };
    let mut o = variant_map_json(&r);
    o.insert("writes", writes);
    let text = format!(
        "{}\n",
        tr!(
            "brulion::cli",
            "%1: next %2 (%3)",
            o.value("page").to_qstring(),
            o.value("after").get("due").to_qstring(),
            o.value("interval").to_qstring()
        )
    );
    call.ok(o, &text)
}

/// `card stats`.
pub(super) fn card_stats(call: &mut Call<'_>) -> CommandResult {
    let Some(args) = settings_args(call) else {
        return call.failed();
    };
    let Some((r, _)) = run_cards(call, "stats", args) else {
        return call.failed();
    };
    let o = variant_map_json(&r);
    let mut text = tr!(
        "brulion::cli",
        "%1 cards: %2 new, %3 learning, %4 young, %5 mature; %6 to study now, %7 reviewed today",
        o.value("total").to_int(),
        o.value("new").to_int(),
        o.value("learning").to_int(),
        o.value("young").to_int(),
        o.value("mature").to_int(),
        o.value("due").to_int(),
        o.value("reviewedToday").to_int()
    );
    if o.value("retention").is_double() {
        let pct = (o.value("retention").to_double() * 1000.0).round() / 10.0;
        text.push_str("; ");
        text.push_str(&tr!("brulion::cli", "retention %1 %", number_g(pct, 6)));
    }
    text.push('\n');
    call.ok(o, &text)
}

/// What `card fit` says of `r`.
fn fit_text(r: &FitResult) -> String {
    let needed = Options::default().min_reviews;
    if r.reviews < needed {
        return tr!(
            "brulion::cli",
            "Not enough reviews to fit FSRS: %1 of the %2 needed (reviews a day or more after the last, of cards first seen in the log)",
            r.reviews,
            needed
        );
    }
    if !r.fitted {
        return tr!(
            "brulion::cli",
            "The parameters in use already fit the %1 reviews best (log loss %2)",
            r.reviews,
            format!("{:.4}", r.loss_before)
        );
    }
    tr!(
        "brulion::cli",
        "Fitted to %1 reviews of %2 cards: log loss %3 → %4",
        r.reviews,
        r.cards,
        format!("{:.4}", r.loss_before),
        format!("{:.4}", r.loss_after)
    )
}

/// What `card fit` returns of a fit (`saved` false: [`card_fit`] sets it).
fn fit_json(r: &FitResult) -> Object {
    let weights: Vec<Value> = r.weights.iter().copied().map(Value::from).collect();
    let mut o = Object::new();
    o.insert("fitted", r.fitted);
    o.insert("cards", int(r.cards));
    o.insert("reviews", int(r.reviews));
    o.insert("needed", int(Options::default().min_reviews));
    o.insert("lossBefore", r.loss_before);
    o.insert("lossAfter", r.loss_after);
    o.insert("weights", weights);
    o.insert("saved", false);
    o
}

/// `weights` as the notebook's FSRS parameters, under the lock (nothing written by a dry run);
/// false, with the call's error, when the settings could not be saved.
fn save_weights(call: &mut Call<'_>, weights: &[f64]) -> bool {
    if call.dry_run() {
        return true;
    }
    if !call.lock() {
        return false;
    }
    let Some(nb) = call.nb() else {
        return false;
    };
    let vault = nb.vault();
    let mut next = vault.config().clone();
    next.flashcards.fsrs_weights = weights.to_vec();
    if vault.save_config(&next) {
        return true;
    }
    call.set_error(
        EXIT_INTERNAL,
        "config_not_saved",
        &tr!("brulion::cli", "The notebook's settings could not be saved"),
        Object::new(),
    );
    false
}

/// `card fit [--save] [--from-defaults]`: FSRS's parameters fitted to the review log, saved into
/// the notebook's settings with `--save`.
pub(super) fn card_fit(call: &mut Call<'_>) -> CommandResult {
    let from_defaults = call.flag("fromDefaults");
    let Some(nb) = call.nb() else {
        return call.failed();
    };
    let vault = nb.vault();
    let start = if from_defaults {
        *default_weights()
    } else {
        notebook_weights(&vault.config().flashcards)
    };
    let log = review_log(vault);
    let r = fit(&log, &start, &Options::default());
    let mut o = fit_json(&r);
    let mut text = fit_text(&r);
    if r.fitted && call.flag("save") {
        if !save_weights(call, &r.weights) {
            return call.failed();
        }
        let dry = call.dry_run();
        o.insert("saved", !dry);
        text.push_str(&if dry {
            tr!("brulion::cli", "; not saved (a dry run)")
        } else {
            tr!("brulion::cli", "; saved in the notebook's settings")
        });
    }
    text.push('\n');
    call.ok(o, &text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use brulion_fsrsfit::DEFAULT_WEIGHTS;
    use brulion_qtjson::{JsonFormat, to_json};

    #[test]
    fn a_fit_as_json_byte_for_byte() {
        let r = FitResult {
            weights: DEFAULT_WEIGHTS,
            reviews: 1,
            cards: 1,
            loss_before: 0.5,
            loss_after: 0.5,
            ..FitResult::default()
        };
        assert_eq!(
            to_json(&Value::Object(fit_json(&r)), JsonFormat::Compact),
            "{\"cards\":1,\"fitted\":false,\"lossAfter\":0.5,\"lossBefore\":0.5,\"needed\":64,\
             \"reviews\":1,\"saved\":false,\"weights\":[0.212,1.2931,2.3065,8.2956,6.4133,0.8334,\
             3.0194,0.001,1.8722,0.1666,0.796,1.4835,0.0614,0.2629,1.6483,0.6014,1.8729,0.5425,\
             0.0912,0.0658,0.1542]}"
        );
    }

    #[test]
    fn what_a_fit_says() {
        let few = FitResult {
            reviews: 3,
            ..FitResult::default()
        };
        assert_eq!(
            fit_text(&few),
            "Not enough reviews to fit FSRS: 3 of the 64 needed (reviews a day or more after the last, of cards first seen in the log)"
        );
        let same = FitResult {
            reviews: 200,
            cards: 100,
            loss_before: 0.123_456,
            loss_after: 0.123_456,
            ..FitResult::default()
        };
        assert_eq!(
            fit_text(&same),
            "The parameters in use already fit the 200 reviews best (log loss 0.1235)"
        );
        let better = FitResult {
            fitted: true,
            loss_after: 0.1,
            ..same
        };
        assert_eq!(
            fit_text(&better),
            "Fitted to 200 reviews of 100 cards: log loss 0.1235 → 0.1000"
        );
    }
}
