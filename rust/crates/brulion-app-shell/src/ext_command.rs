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
use brulion_wasm_plugins::{WasmEngine, json_to_variant, variant_to_json};
use jiff::civil::DateTime;
use serde_json::{Map, Value as JsonValue};

use crate::ext_overlay::one_line_label;
use crate::protocol::{ExtensionQuestionDto, ExtensionQuestionFieldDto};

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
    pub page: String,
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

/// Runs `command` of the loaded plugin `id`, answering its questions from `answered`.
pub(crate) fn run_answering(
    engine: &WasmEngine,
    id: &str,
    command: &str,
    page: &str,
    answered: &[AnsweredQuestion],
) -> CommandRun {
    let mut ctx = VariantMap::new();
    ctx.insert("page".into(), vtext(page));
    ctx.insert("selection".into(), vtext(""));
    ctx.insert("args".into(), Variant::Map(VariantMap::new()));

    let mut answers = answered.iter();
    let mut result = engine.run_command(id, command, &ctx);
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
    page: &str,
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
        page: page.to_owned(),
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
