//! `tst_acp_models.cpp`: a model picker's rows.

use brulion_acp::{Choice, ConfigOption, MODEL_HEADINGS_FROM, ModelRow, model_name, model_rows};
use brulion_qtjson::Value;

fn choice(value: &str, name: &str, description: &str, group: &str) -> Choice {
    Choice {
        value: value.to_owned(),
        name: name.to_owned(),
        description: description.to_owned(),
        group: group.to_owned(),
    }
}

fn c(value: &str, name: &str) -> Choice {
    choice(value, name, "", "")
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

/// OpenCode 1.19's model option, shortened: its default provider's models named "Default / …",
/// then OpenCode Go's, Ollama Cloud's and Google's.
fn open_code(current: &str) -> ConfigOption {
    ConfigOption {
        id: "model".to_owned(),
        name: "Model".to_owned(),
        category: "model".to_owned(),
        current: Value::from(current),
        choices: vec![
            c("opencode/big-pickle", "Default / OpenCode/Big Pickle"),
            c(
                "opencode/claude-opus-5-5",
                "Default / OpenCode/Claude Opus 5.5",
            ),
            c("opencode/gpt-6-luna", "Default / OpenCode/GPT-6 Luna"),
            c("opencode/kimi-k3", "Default / OpenCode/Kimi K3"),
            c("opencode-go/kimi-k3", "OpenCode Go/Kimi K3"),
            c("opencode-go/glm-5.3", "OpenCode Go/GLM-5.3"),
            c("opencode-go/qwen4-max", "OpenCode Go/Qwen4 Max"),
            c("ollama-cloud/gpt-oss:120b", "Ollama Cloud/gpt-oss:120b"),
            c("ollama-cloud/kimi-k3", "Ollama Cloud/kimi-k3"),
            c(
                "ollama-cloud/deepseek-v4-pro:0813",
                "Ollama Cloud/DeepSeek V4 Pro 0813",
            ),
            c("google/gemini-4-argon", "Google/Gemini 4 Argon"),
            c(
                "google/deep-research-preview-04-2026",
                "Google/Deep Research Preview (Apr-21-2026)",
            ),
            c("google/gemini-3-pro-image", "Google/Nano Banana Pro"),
        ],
        ..ConfigOption::default()
    }
}

/// Claude Code's: five models of one provider, no "/" anywhere.
fn claude() -> ConfigOption {
    ConfigOption {
        id: "model".to_owned(),
        category: "model".to_owned(),
        current: Value::from("opus"),
        choices: vec![
            choice("default", "Default (recommended)", "Opus", ""),
            choice(
                "opus",
                "Opus 5.5",
                "Opus 5.5 · Best for everyday, complex tasks",
                "",
            ),
            c("claude-fable-5-2[1m]", "Fable 5.2"),
            c("sonnet", "Sonnet 5.5"),
            c("haiku", "Haiku 5.5"),
        ],
        ..ConfigOption::default()
    }
}

fn headings(rows: &[ModelRow]) -> Vec<String> {
    rows.iter()
        .filter(|r| r.heading)
        .map(|r| {
            format!(
                "{} {} {}",
                r.name,
                if r.open { "open" } else { "folded" },
                r.count
            )
        })
        .collect()
}

fn models(rows: &[ModelRow]) -> Vec<String> {
    rows.iter()
        .filter(|r| !r.heading)
        .map(|r| format!("{}{}", if r.current { "*" } else { "" }, r.name))
        .collect()
}

#[test]
fn names() {
    // value, name, group, provider, own
    let rows = [
        (
            "opencode go",
            "opencode-go/kimi-k3",
            "OpenCode Go/Kimi K3",
            "",
            "OpenCode Go",
            "Kimi K3",
        ),
        (
            "opencode default",
            "opencode/big-pickle",
            "Default / OpenCode/Big Pickle",
            "",
            "OpenCode",
            "Big Pickle",
        ),
        (
            "a ':' tag",
            "ollama-cloud/gpt-oss:120b",
            "Ollama Cloud/gpt-oss:120b",
            "",
            "Ollama Cloud",
            "gpt-oss:120b",
        ),
        (
            "parentheses",
            "google/deep-research-preview-04-2026",
            "Google/Deep Research Preview (Apr-21-2026)",
            "",
            "Google",
            "Deep Research Preview (Apr-21-2026)",
        ),
        (
            "a '/' in the model",
            "openrouter/meta/llama-5",
            "OpenRouter/Meta/Llama 5",
            "",
            "OpenRouter",
            "Meta/Llama 5",
        ),
        (
            "spaces around",
            "strata/qwen",
            "  Strata (lokalny) / Qwen 3.8  ",
            "",
            "strata",
            "Strata (lokalny) / Qwen 3.8",
        ),
        (
            "Polish names",
            "lokalny/żółw",
            "Lokalny serwer/Żółw 2 (ąę)",
            "",
            "Lokalny serwer",
            "Żółw 2 (ąę)",
        ),
        // A provider's id in the value, a name without "/": the id is the heading.
        (
            "name without a provider",
            "opencode/big-pickle",
            "Big Pickle",
            "",
            "opencode",
            "Big Pickle",
        ),
        // No provider in the value: the name as it is, "/" or not.
        ("claude", "opus", "Opus 5.5", "", "", "Opus 5.5"),
        (
            "a '/' in the name only",
            "gpt-6",
            "GPT-6 / high",
            "",
            "",
            "GPT-6 / high",
        ),
        // A group of the agent's own wins.
        (
            "grouped",
            "opencode-go/kimi-k3",
            "Kimi K3",
            "Subskrypcja",
            "Subskrypcja",
            "Kimi K3",
        ),
        // Malformed: "/" at either end, no name.
        (
            "value ends in '/'",
            "opencode/",
            "OpenCode/",
            "",
            "",
            "OpenCode/",
        ),
        ("value starts with '/'", "/kimi", "/Kimi", "", "", "/Kimi"),
        ("name ends in '/'", "x/y", "Provider/", "", "x", "Provider/"),
        ("no name", "x/y", "", "", "x", "y"),
        ("nothing", "", "", "", "", ""),
    ];
    for (row, value, name, group, provider, own) in rows {
        let got = model_name(&choice(value, name, "", group));
        assert_eq!(got.provider, provider, "{row}");
        assert_eq!(got.name, own, "{row}");
    }
}

#[test]
fn headings_folded_but_the_current_one() {
    let rows = model_rows(&open_code("opencode-go/glm-5.3"), "", &[]);
    assert_eq!(
        headings(&rows),
        strings(&[
            "OpenCode folded 4",
            "OpenCode Go open 3",
            "Ollama Cloud folded 3",
            "Google folded 3"
        ])
    );
    assert_eq!(
        models(&rows),
        strings(&["Kimi K3", "*GLM-5.3", "Qwen4 Max"])
    );
    // The heading holding the current model says so; the models keep their values.
    assert!(rows[1].current);
    assert!(!rows[0].current);
    assert_eq!(rows[2].value, "opencode-go/kimi-k3");
    assert_eq!(rows[2].provider, "OpenCode Go");
}

#[test]
fn toggled() {
    let o = open_code("opencode-go/glm-5.3");
    // A folded heading clicked opens, the current one clicked folds.
    let clicked = strings(&["Google", "OpenCode Go"]);
    assert_eq!(
        headings(&model_rows(&o, "", &clicked)),
        strings(&[
            "OpenCode folded 4",
            "OpenCode Go folded 3",
            "Ollama Cloud folded 3",
            "Google open 3"
        ])
    );
    assert_eq!(
        models(&model_rows(&o, "", &clicked)),
        strings(&[
            "Gemini 4 Argon",
            "Deep Research Preview (Apr-21-2026)",
            "Nano Banana Pro"
        ])
    );
    // A provider that is not there changes nothing.
    assert_eq!(
        model_rows(&o, "", &strings(&["Anthropic"])),
        model_rows(&o, "", &[])
    );
    // No model chosen (or one no longer offered): all folded.
    assert!(models(&model_rows(&open_code("gone/model"), "", &[])).is_empty());
}

#[test]
fn search() {
    // query, headings, models
    let rows: Vec<(&str, &str, Vec<&str>, Vec<&str>)> = vec![
        (
            "a model of three providers",
            "kimi",
            vec![
                "OpenCode open 1",
                "OpenCode Go open 1",
                "Ollama Cloud open 1",
            ],
            vec!["Kimi K3", "Kimi K3", "kimi-k3"],
        ),
        (
            "letter case, two words",
            "KIMI  go",
            vec!["OpenCode Go open 1"],
            vec!["Kimi K3"],
        ),
        (
            "the provider",
            "google",
            vec!["Google open 3"],
            vec![
                "Gemini 4 Argon",
                "Deep Research Preview (Apr-21-2026)",
                "Nano Banana Pro",
            ],
        ),
        (
            "the value",
            "gemini-3-pro",
            vec!["Google open 1"],
            vec!["Nano Banana Pro"],
        ),
        (
            "the current one",
            "glm",
            vec!["OpenCode Go open 1"],
            vec!["*GLM-5.3"],
        ),
        ("nothing", "żółw", vec![], vec![]),
        // No search: the headings as clicked (the current one folded by its click).
        (
            "spaces only",
            "   ",
            vec![
                "OpenCode folded 4",
                "OpenCode Go folded 3",
                "Ollama Cloud folded 3",
                "Google folded 3",
            ],
            vec![],
        ),
    ];
    for (row, query, want_headings, want_models) in rows {
        // (A search opens every heading, whatever was clicked.)
        let got = model_rows(
            &open_code("opencode-go/glm-5.3"),
            query,
            &strings(&["OpenCode Go"]),
        );
        assert_eq!(headings(&got), strings(&want_headings), "{row}");
        assert_eq!(models(&got), strings(&want_models), "{row}");
    }
}

#[test]
fn one_list_for_few_models_or_one_provider() {
    // Claude Code: one list, the current one marked.
    assert!(headings(&model_rows(&claude(), "", &[])).is_empty());
    assert_eq!(
        models(&model_rows(&claude(), "", &[])),
        strings(&[
            "Default (recommended)",
            "*Opus 5.5",
            "Fable 5.2",
            "Sonnet 5.5",
            "Haiku 5.5"
        ])
    );
    assert_eq!(
        models(&model_rows(&claude(), "5.5", &[])),
        strings(&["*Opus 5.5", "Sonnet 5.5", "Haiku 5.5"])
    );
    // Twelve models of two providers: one list still, each with its own name and provider.
    let mut few = open_code("google/gemini-4-argon");
    few.choices.pop();
    assert_eq!(few.choices.len(), MODEL_HEADINGS_FROM);
    let rows = model_rows(&few, "", &[]);
    assert!(headings(&rows).is_empty());
    assert_eq!(rows.len(), MODEL_HEADINGS_FROM);
    assert_eq!(rows[4].name, "Kimi K3");
    assert_eq!(rows[4].provider, "OpenCode Go");
    // Many models of one provider: one list.
    let mut one = ConfigOption {
        current: Value::from("p/m3"),
        ..ConfigOption::default()
    };
    for i in 0..30 {
        one.choices
            .push(c(&format!("p/m{i}"), &format!("Provider/Model {i}")));
    }
    assert!(headings(&model_rows(&one, "", &[])).is_empty());
    assert_eq!(model_rows(&one, "", &[]).len(), 30);
    assert!(model_rows(&one, "", &[])[3].current);
}

#[test]
fn models_of_no_provider_first() {
    // An agent's own "default" among many providers' models: listed first, without a heading.
    let mut o = open_code("default");
    o.choices
        .insert(0, choice("default", "Default", "The agent's choice", ""));
    let rows = model_rows(&o, "", &[]);
    assert!(!rows[0].heading);
    assert!(rows[0].current);
    assert_eq!(rows[0].description, "The agent's choice");
    assert_eq!(headings(&rows).len(), 4);
    assert_eq!(models(&rows), strings(&["*Default"]));
}

#[test]
fn groups_of_the_agent() {
    // ACP's grouped options: the groups are the headings.
    let mut o = ConfigOption {
        current: Value::from("b7"),
        ..ConfigOption::default()
    };
    for i in 0..14 {
        o.choices.push(choice(
            &format!("{}{i}", if i < 7 { "a" } else { "b" }),
            &format!("Model {i}"),
            "",
            if i < 7 { "Szybkie" } else { "Mądre" },
        ));
    }
    assert_eq!(
        headings(&model_rows(&o, "", &[])),
        strings(&["Szybkie folded 7", "Mądre open 7"])
    );
    assert_eq!(
        models(&model_rows(&o, "mądre 7", &[])),
        strings(&["*Model 7"])
    );
}

#[test]
fn bool_or_empty() {
    let fast = ConfigOption {
        boolean: true,
        current: Value::Bool(true),
        ..ConfigOption::default()
    };
    assert!(model_rows(&fast, "", &[]).is_empty());
    assert!(model_rows(&ConfigOption::default(), "", &[]).is_empty());
    assert!(model_rows(&ConfigOption::default(), "x", &strings(&["x"])).is_empty());
}
