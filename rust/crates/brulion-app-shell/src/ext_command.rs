//! Commands of WASM extensions run in the shell itself (the browser edition; the desktop and
//! Android apps run theirs in `src-tauri`'s VM): the call that may ask questions.
//!
//! `AppShell` keeps no engine between two requests (`WasmEngine` is `!Send`), so a command that
//! asks (`brulion.ask`, `choose`, `form`) is not kept waiting: with the answer it is run again
//! from the start, its earlier questions answered as before. Nothing is lost by that, because a
//! run writes into a dry host and only a command that has ended is written into the notebook. A
//! question that is no longer the one that was answered (the notebook changed meanwhile) ends the
//! command instead of being given another one's answer.

use brulion_extensions::{CallResult, Status, Variant, VariantExt, VariantMap, vtext};
use brulion_util::paths;
use brulion_wasm_plugins::{WasmEngine, json_to_variant, variant_to_json};
use jiff::civil::DateTime;
use serde_json::{Map, Value as JsonValue};

use crate::ext_overlay::one_line_label;
use crate::protocol::{
    ExtensionActivateContributionParams, ExtensionQuestionDto, ExtensionQuestionFieldDto,
    ExtensionSharedDto,
};

/// The most characters of `ctx.selection` (docs/EXTENSIONS.md "Commands").
pub(crate) const MAX_SELECTION_CHARS: usize = 200_000;

/// What a command learns of where it was run (`ctx`, docs/EXTENSIONS.md "Commands"): the page,
/// the block, the selection, the tree's row, the share.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct CommandContext {
    /// `ctx.page`: the page's name, "" when there is none.
    pub page: String,
    /// The block's page and its 0-based line (`ctx.block`), read from the notebook as the command
    /// starts.
    pub block_at: Option<(String, usize)>,
    /// `ctx.selection`.
    pub selection: String,
    /// `ctx.path`: the tree's row (`folderMenu`).
    pub path: Option<String>,
    /// `ctx.folder`: the tree's row when it is a folder.
    pub folder: Option<String>,
    /// `ctx.shared` (`share`).
    pub shared: Option<ExtensionSharedDto>,
}

impl CommandContext {
    /// Run from the palette, a toast's button or the command line: the page on screen only.
    pub fn on_page(page: &str) -> Self {
        Self {
            page: page.to_owned(),
            ..Self::default()
        }
    }

    /// What an item of the UI in `slot` gives its command (docs/EXTENSIONS.md "Items of the
    /// UI"): the block in the editor's places, the row in the folder tree's menu, the share in
    /// the share dialogs; the page wherever there is one. `slot` is the item's own, not the
    /// caller's word for it.
    pub fn for_item(slot: &str, params: &ExtensionActivateContributionParams) -> Self {
        let page_path = params
            .page_path
            .as_deref()
            .map(paths::normalize)
            .filter(|p| !p.is_empty());
        let page_of = |path: &str| {
            if paths::is_markdown(path) {
                paths::page_title(path).to_owned()
            } else {
                String::new()
            }
        };
        let mut ctx = Self {
            page: page_path.as_deref().map(page_of).unwrap_or_default(),
            selection: params
                .selection
                .as_deref()
                .map(|s| s.chars().take(MAX_SELECTION_CHARS).collect())
                .unwrap_or_default(),
            ..Self::default()
        };
        match slot {
            "blockMenu" | "slash" | "keyboardToolbar" | "mobileBar" => {
                ctx.block_at =
                    page_path.zip(params.line.and_then(|line| usize::try_from(line).ok()));
            }
            "folderMenu" => {
                let path = paths::normalize(params.path.as_deref().unwrap_or_default());
                if params.folder {
                    ctx.page = String::new();
                    ctx.folder = Some(path.clone());
                } else {
                    ctx.page = page_of(&path);
                }
                ctx.path = Some(path);
            }
            "share" => {
                ctx.shared = Some(params.shared.clone().unwrap_or_default());
            }
            _ => {}
        }
        ctx
    }

    /// The `ctx` table, `block` being the block map read for `block_at` (empty: none).
    pub fn to_ctx(&self, block: VariantMap) -> VariantMap {
        let mut ctx = VariantMap::new();
        ctx.insert("page".into(), vtext(&self.page));
        ctx.insert("selection".into(), vtext(&self.selection));
        ctx.insert("args".into(), Variant::Map(VariantMap::new()));
        if !block.is_empty() {
            ctx.insert("block".into(), Variant::Map(block));
        }
        if let Some(path) = &self.path {
            ctx.insert("path".into(), vtext(path));
        }
        if let Some(folder) = &self.folder {
            ctx.insert("folder".into(), vtext(folder));
        }
        if let Some(shared) = &self.shared {
            ctx.insert("shared".into(), Variant::Map(shared_map(shared)));
        }
        ctx
    }
}

fn shared_map(shared: &ExtensionSharedDto) -> VariantMap {
    let mut map = VariantMap::new();
    map.insert("text".into(), vtext(&shared.text));
    map.insert("title".into(), vtext(&shared.title));
    map.insert("incoming".into(), Variant::Bool(shared.incoming));
    if !shared.files.is_empty() {
        let files = shared
            .files
            .iter()
            .map(|f| {
                let mut file = VariantMap::new();
                file.insert("name".into(), vtext(&f.name));
                file.insert("title".into(), vtext(&f.title));
                file.insert("text".into(), vtext(&f.text));
                Variant::Map(file)
            })
            .collect();
        map.insert("files".into(), Variant::List(files));
    }
    map
}

/// The most questions (and refused `brulion.ai` calls) of one run of a command.
const MAX_STEPS: usize = 64;

/// What `brulion.ai` answers a command run here.
const NO_MODEL_HERE: &str =
    "no model can be asked in the browser edition: run it in the desktop or Android app";

/// One question of a command and what it was answered.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct AnsweredQuestion {
    question: JsonValue,
    pub answer: JsonValue,
}

/// Who asked a question, and so goes on with its answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Asker {
    /// The command of a plugin.
    Plugin,
    /// The Gym's menu item "Log workout set" (`crate::gym_set_item`).
    GymSet,
}

/// A command that waits for the answer to its question `serial`.
#[derive(Debug, Clone)]
pub(crate) struct PendingCommand {
    pub asker: Asker,
    pub serial: u64,
    pub vault_root: String,
    pub extension_id: String,
    pub command_id: String,
    /// Where it was run: every run of the command is given the same `ctx`.
    pub context: CommandContext,
    /// The time of the first run: every run of the command sees the same one.
    pub started: DateTime,
    pub answered: Vec<AnsweredQuestion>,
    question: JsonValue,
}

impl PendingCommand {
    /// The questions answered so far with `answer` for the one it waits on.
    pub fn answered_with(&self, answer: JsonValue) -> Vec<AnsweredQuestion> {
        let mut answered = self.answered.clone();
        answered.push(AnsweredQuestion {
            question: self.question.clone(),
            answer,
        });
        answered
    }
}

/// What a run of a command came to.
pub(crate) enum CommandRun {
    /// It ended, well or with an error.
    Ended(CallResult),
    /// It asks this question, and there is no answer to it yet.
    Asks(JsonValue),
    /// A question is not the one answered before.
    Changed,
}

/// Runs `command` of the loaded plugin `id` with `ctx`, answering its questions from `answered`.
pub(crate) fn run_answering(
    engine: &WasmEngine,
    id: &str,
    command: &str,
    ctx: &VariantMap,
    answered: &[AnsweredQuestion],
) -> CommandRun {
    let mut answers = answered.iter();
    let mut result = engine.run_command(id, command, ctx);
    for _ in 0..MAX_STEPS {
        if result.status != Status::Suspended {
            return CommandRun::Ended(result);
        }
        if result.value.get("kind").to_qstring() == "ai" {
            let mut refused = VariantMap::new();
            refused.insert("error".into(), vtext(NO_MODEL_HERE));
            result = engine.resume_call(result.call, &Variant::Map(refused));
            continue;
        }
        let question = variant_to_json(&result.value);
        let Some(step) = answers.next() else {
            return CommandRun::Asks(question);
        };
        if step.question != question {
            return CommandRun::Changed;
        }
        let answer = json_to_variant(&step.answer).unwrap_or(Variant::Null);
        result = engine.resume_call(result.call, &answer);
    }
    CommandRun::Ended(CallResult {
        status: Status::Error,
        value: Variant::Null,
        error: format!("the command asked more than {MAX_STEPS} times"),
        call: 0,
    })
}

/// The command waiting on `question`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn pending(
    asker: Asker,
    serial: u64,
    vault_root: &str,
    extension_id: &str,
    command_id: &str,
    context: &CommandContext,
    started: DateTime,
    answered: Vec<AnsweredQuestion>,
    question: JsonValue,
) -> PendingCommand {
    PendingCommand {
        asker,
        serial,
        vault_root: vault_root.to_owned(),
        extension_id: extension_id.to_owned(),
        command_id: command_id.to_owned(),
        context: context.clone(),
        started,
        answered,
        question,
    }
}

/// The question a command waits on, for the window's dialog (`ShellExtensionQuestion`).
pub(crate) fn question_dto(
    pending: &PendingCommand,
    extension_title: &str,
) -> ExtensionQuestionDto {
    let question = &pending.question;
    let text = |key: &str| {
        question
            .get(key)
            .and_then(JsonValue::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let kind = text("kind");
    let heading = if kind == "form" {
        text("title")
    } else {
        text("prompt")
    };
    let (title, details) = match heading.split_once('\n') {
        Some((first, rest)) => (first.trim().to_owned(), rest.trim().to_owned()),
        None => (heading.trim().to_owned(), String::new()),
    };
    let options = question
        .get("options")
        .and_then(JsonValue::as_array)
        .map(|list| {
            list.iter()
                .map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    let fields = question
        .get("fields")
        .and_then(JsonValue::as_array)
        .map(|list| {
            list.iter()
                .enumerate()
                .filter_map(|(i, f)| f.as_object().map(|f| question_field(f, i)))
                .collect()
        })
        .unwrap_or_default();
    ExtensionQuestionDto {
        serial: pending.serial,
        extension_id: pending.extension_id.clone(),
        extension_title: one_line_label(extension_title, &pending.extension_id),
        kind,
        title,
        details,
        placeholder: text("placeholder"),
        options,
        fields,
    }
}

fn question_field(field: &Map<String, JsonValue>, index: usize) -> ExtensionQuestionFieldDto {
    let text = |key: &str| {
        field
            .get(key)
            .and_then(JsonValue::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let number = |key: &str| field.get(key).and_then(JsonValue::as_f64);
    let key = match text("key") {
        key if key.is_empty() => format!("field_{index}"),
        key => key,
    };
    let label = match text("label") {
        label if label.is_empty() => key.clone(),
        label => label,
    };
    let is_number = match text("kind").as_str() {
        "" => {
            number("value").is_some()
                || ["step", "min", "max"]
                    .iter()
                    .any(|k| field.contains_key(*k))
        }
        kind => kind == "number",
    };
    ExtensionQuestionFieldDto {
        key,
        kind: if is_number { "number" } else { "text" }.to_owned(),
        label,
        placeholder: text("placeholder"),
        unit: text("unit"),
        text_value: if is_number {
            String::new()
        } else {
            text("value")
        },
        number_value: number("value").unwrap_or(0.0),
        step: number("step").unwrap_or(1.0),
        min: number("min"),
        max: number("max"),
    }
}

/// What a command returned, as its message: a text, or the `message` of a table
/// (docs/EXTENSIONS.md "Commands"); `None` for anything else.
pub(crate) fn result_message(value: &Variant) -> Option<String> {
    let text = match value {
        Variant::String(s) => s.clone(),
        Variant::Map(map) => map.get("message").map(Variant::to_qstring)?,
        _ => return None,
    };
    (!text.trim().is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::ExtensionSharedFileDto;

    fn params(slot: &str) -> ExtensionActivateContributionParams {
        ExtensionActivateContributionParams {
            extension: "x".into(),
            id: "item".into(),
            slot: slot.into(),
            ..ExtensionActivateContributionParams::default()
        }
    }

    #[test]
    fn a_blocks_places_give_its_page_and_line_and_the_selection() {
        for slot in ["blockMenu", "slash", "keyboardToolbar", "mobileBar"] {
            let ctx = CommandContext::for_item(
                slot,
                &ExtensionActivateContributionParams {
                    page_path: Some("Projekty/Żółw.md".into()),
                    line: Some(3),
                    selection: Some("źdźbło".into()),
                    ..params(slot)
                },
            );
            assert_eq!(ctx.page, "Żółw", "{slot}");
            assert_eq!(
                ctx.block_at,
                Some(("Projekty/Żółw.md".to_owned(), 3)),
                "{slot}"
            );
            assert_eq!(ctx.selection, "źdźbło", "{slot}");
            assert_eq!((ctx.path, ctx.folder, ctx.shared), (None, None, None));
        }
        // A negative line or no page is no block.
        let ctx = CommandContext::for_item(
            "blockMenu",
            &ExtensionActivateContributionParams {
                page_path: Some("A.md".into()),
                line: Some(-1),
                ..params("blockMenu")
            },
        );
        assert_eq!(ctx.block_at, None);
        let ctx = CommandContext::for_item(
            "blockMenu",
            &ExtensionActivateContributionParams {
                line: Some(2),
                ..params("blockMenu")
            },
        );
        assert_eq!(ctx.block_at, None);
    }

    #[test]
    fn other_places_give_no_block_even_when_a_line_is_sent() {
        for slot in [
            "pageMenu",
            "tabMenu",
            "toolbar",
            "sidebar",
            "statusbar",
            "bottomNav",
        ] {
            let ctx = CommandContext::for_item(
                slot,
                &ExtensionActivateContributionParams {
                    page_path: Some("Dom.md".into()),
                    line: Some(0),
                    path: Some("Dom".into()),
                    folder: true,
                    shared: Some(ExtensionSharedDto::default()),
                    ..params(slot)
                },
            );
            assert_eq!(ctx.page, "Dom", "{slot}");
            assert_eq!(ctx.block_at, None, "{slot}");
            assert_eq!((ctx.path, ctx.folder, ctx.shared), (None, None, None));
        }
        // A tab that shows no page: `ctx.page` is "".
        let ctx = CommandContext::for_item("tabMenu", &params("tabMenu"));
        assert_eq!(ctx.page, "");
    }

    #[test]
    fn the_folder_trees_row_is_its_path_and_a_folder_or_a_page() {
        let row = |path: &str, folder: bool| {
            CommandContext::for_item(
                "folderMenu",
                &ExtensionActivateContributionParams {
                    path: Some(path.into()),
                    folder,
                    // (The row is what counts, not the page on screen.)
                    page_path: Some("Inna.md".into()),
                    ..params("folderMenu")
                },
            )
        };
        let folder = row("Projekty/Dom/", true);
        assert_eq!(folder.path.as_deref(), Some("Projekty/Dom"));
        assert_eq!(folder.folder.as_deref(), Some("Projekty/Dom"));
        assert_eq!(folder.page, "");
        let page = row("Projekty/Dom/Plan.md", false);
        assert_eq!(page.path.as_deref(), Some("Projekty/Dom/Plan.md"));
        assert_eq!(page.folder, None);
        assert_eq!(page.page, "Plan");
        let attachment = row("assets/zdjęcie.png", false);
        assert_eq!(attachment.page, "");
        assert_eq!(attachment.path.as_deref(), Some("assets/zdjęcie.png"));
        let root = row("", true);
        assert_eq!(root.folder.as_deref(), Some(""));
    }

    #[test]
    fn a_share_action_gets_what_is_shared() {
        let shared = ExtensionSharedDto {
            text: "Zażółć gęślą jaźń".into(),
            title: "Notatka".into(),
            incoming: true,
            files: vec![ExtensionSharedFileDto {
                name: "a.md".into(),
                title: "a".into(),
                text: "- jeden".into(),
            }],
        };
        let ctx = CommandContext::for_item(
            "share",
            &ExtensionActivateContributionParams {
                shared: Some(shared.clone()),
                ..params("share")
            },
        );
        assert_eq!(ctx.shared, Some(shared));
        let map = ctx.to_ctx(VariantMap::new());
        let Some(Variant::Map(got)) = map.get("shared") else {
            panic!("no ctx.shared: {map:?}");
        };
        assert_eq!(
            got.get("text").map(Variant::to_qstring).as_deref(),
            Some("Zażółć gęślą jaźń")
        );
        assert_eq!(got.get("incoming"), Some(&Variant::Bool(true)));
        let Some(Variant::List(files)) = got.get("files") else {
            panic!("no files: {got:?}");
        };
        assert_eq!(files.len(), 1);
        // A share without what is shared is still a share: an empty one, not none.
        let empty = CommandContext::for_item("share", &params("share"));
        assert_eq!(empty.shared, Some(ExtensionSharedDto::default()));
    }

    #[test]
    fn the_selection_is_cut_to_its_limit_by_characters() {
        let long: String = "ż".repeat(MAX_SELECTION_CHARS + 5);
        let ctx = CommandContext::for_item(
            "keyboardToolbar",
            &ExtensionActivateContributionParams {
                selection: Some(long),
                ..params("keyboardToolbar")
            },
        );
        assert_eq!(ctx.selection.chars().count(), MAX_SELECTION_CHARS);
    }

    #[test]
    fn the_ctx_table_has_only_the_fields_given() {
        let mut block = VariantMap::new();
        block.insert("text".into(), vtext("- a"));
        let ctx = CommandContext {
            page: "Dom".into(),
            path: Some("Dom.md".into()),
            ..CommandContext::default()
        }
        .to_ctx(block.clone());
        assert_eq!(
            ctx.get("page").map(Variant::to_qstring).as_deref(),
            Some("Dom")
        );
        assert_eq!(
            ctx.get("selection").map(Variant::to_qstring).as_deref(),
            Some("")
        );
        assert_eq!(ctx.get("block"), Some(&Variant::Map(block)));
        assert_eq!(
            ctx.get("path").map(Variant::to_qstring).as_deref(),
            Some("Dom.md")
        );
        assert!(!ctx.contains_key("folder") && !ctx.contains_key("shared"));
        let bare = CommandContext::on_page("Dom").to_ctx(VariantMap::new());
        assert!(!bare.contains_key("block"));
        assert!(matches!(bare.get("args"), Some(Variant::Map(m)) if m.is_empty()));
    }
}
