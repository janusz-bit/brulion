//! A model picker's rows for an AI agent's model option (`models.h`): an agent that serves the
//! models of many providers lists them under their providers' headings, folded but for the one
//! holding the model chosen now, and a search finds any of them. Pure functions over
//! [`ConfigOption`].

use std::collections::HashMap;

use brulion_qt::{contains_ignoring_case, simplified};

use crate::acp::{Choice, ConfigOption};
use crate::text::trimmed;

/// A model as the picker names it: the provider it comes from and its own name.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ModelName {
    /// "": none known.
    pub provider: String,
    pub name: String,
}

/// The provider and the name of a model's choice. A choice in a group of the agent's own (ACP's
/// grouped options): that group, its name as it is. An agent that serves many providers' models
/// names them "Provider/Model" with the provider's id before a "/" of the value (OpenCode: value
/// "opencode-go/kimi-k3", name "OpenCode Go/Kimi K3"; its default provider's "Default /
/// OpenCode/Big Pickle" — what precedes a " / " is no part of either): {"OpenCode Go", "Kimi K3"}.
/// Anything else (Claude Code's "Opus 5.5", a name or a value without "/"): no provider, its name
/// as it is.
pub fn model_name(choice: &Choice) -> ModelName {
    let name = if trimmed(&choice.name).is_empty() {
        choice.value.clone()
    } else {
        trimmed(&choice.name).to_owned()
    };
    if !trimmed(&choice.group).is_empty() {
        return ModelName {
            provider: trimmed(&choice.group).to_owned(),
            name,
        };
    }
    // A provider's id before the value's first "/" ("opencode-go/kimi-k3"): the name says the
    // provider's own name the same way ("OpenCode Go/Kimi K3").
    let id_end = match choice.value.find('/') {
        Some(at) if at > 0 && at != choice.value.len() - 1 => at,
        _ => {
            return ModelName {
                provider: String::new(),
                name,
            };
        }
    };
    let mut named: &str = &name;
    // (What precedes a " / " is no part of the provider's name: OpenCode's "Default / OpenCode/…".)
    if let Some(prefix) = named.rfind(" / ") {
        named = trimmed(&named[prefix + 3..]);
    }
    if let Some(slash) = named.find('/')
        && slash > 0
        && slash < named.len() - 1
    {
        let provider = trimmed(&named[..slash]);
        let own = trimmed(&named[slash + 1..]);
        if !provider.is_empty() && !own.is_empty() {
            return ModelName {
                provider: provider.to_owned(),
                name: own.to_owned(),
            };
        }
    }
    // The name says no provider: the value's id is the heading, the name stays as it is.
    ModelName {
        provider: choice.value[..id_end].to_owned(),
        name,
    }
}

/// A row of the picker: a provider's heading or a model.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ModelRow {
    pub heading: bool,
    pub provider: String,
    /// A model's value ("" a heading).
    pub value: String,
    /// A heading: the provider; a model: its own name ([`model_name`]).
    pub name: String,
    pub description: String,
    /// A model: chosen now; a heading: it holds the model chosen now.
    pub current: bool,
    /// A heading: its models are listed under it.
    pub open: bool,
    /// A heading: its models (those that match a search).
    pub count: i32,
}

/// More models than this from two providers or more are listed under the providers' headings;
/// fewer are one list (a heading for each of three models would be more to read, not less).
pub const MODEL_HEADINGS_FROM: usize = 12;

fn matches(words: &[&str], name: &ModelName, choice: &Choice) -> bool {
    let text = format!("{} {} {}", name.provider, name.name, choice.value);
    words.iter().all(|word| contains_ignoring_case(&text, word))
}

/// The rows of the picker for the model option `option`, in the agent's order. `query` searches
/// (every word of it in the model's provider, name or value, letter case aside; "" lists all);
/// `toggled`: the providers whose heading was clicked — a heading is open when it holds the model
/// chosen now or is the only one, a click turns it the other way. Headings only for more than
/// [`MODEL_HEADINGS_FROM`] models of two providers or more ([`model_name`]); a search lists every
/// model that matches, each provider's under its open heading.
pub fn model_rows(option: &ConfigOption, query: &str, toggled: &[String]) -> Vec<ModelRow> {
    let mut rows = Vec::new();
    if option.boolean {
        return rows;
    }
    let current = option.current.to_qstring();
    let simple = simplified(query);
    let words: Vec<&str> = simple.split(' ').filter(|w| !w.is_empty()).collect();
    let searching = !words.is_empty();

    let mut names: Vec<ModelName> = Vec::with_capacity(option.choices.len());
    let mut providers: Vec<String> = Vec::new(); // in the agent's order, each once
    for c in &option.choices {
        let name = model_name(c);
        if !name.provider.is_empty() && !providers.contains(&name.provider) {
            providers.push(name.provider.clone());
        }
        names.push(name);
    }
    let model_row = |i: usize| {
        let c = &option.choices[i];
        ModelRow {
            provider: names[i].provider.clone(),
            value: c.value.clone(),
            name: names[i].name.clone(),
            description: c.description.clone(),
            current: c.value == current,
            ..ModelRow::default()
        }
    };

    let headings = providers.len() >= 2 && option.choices.len() > MODEL_HEADINGS_FROM;
    if !headings {
        for i in 0..option.choices.len() {
            if !searching || matches(&words, &names[i], &option.choices[i]) {
                rows.push(model_row(i));
            }
        }
        return rows;
    }

    // The models of no provider first, without a heading; then each provider's under its own.
    let mut by_provider: HashMap<&str, Vec<usize>> = HashMap::new();
    for i in 0..option.choices.len() {
        if searching && !matches(&words, &names[i], &option.choices[i]) {
            continue;
        }
        if names[i].provider.is_empty() {
            rows.push(model_row(i));
        } else {
            by_provider.entry(&names[i].provider).or_default().push(i);
        }
    }
    for provider in &providers {
        let Some(models) = by_provider.get(provider.as_str()) else {
            continue;
        };
        if models.is_empty() {
            continue;
        }
        let holds = models.iter().any(|&i| option.choices[i].value == current);
        let open = searching || (holds != toggled.contains(provider));
        rows.push(ModelRow {
            heading: true,
            provider: provider.clone(),
            name: provider.clone(),
            count: models.len() as i32,
            current: holds,
            open,
            ..ModelRow::default()
        });
        if open {
            for &i in models {
                rows.push(model_row(i));
            }
        }
    }
    rows
}
