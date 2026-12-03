#pragma once
// A model picker's rows for an AI agent's model option (T3 Code's model picker, docs/UI.md
// "AI agents (ACP)" → "The model picker"): an agent that serves the models of many providers —
// OpenCode's 131 of OpenCode Zen, OpenCode Go, Ollama Cloud, Google … — lists them under their
// providers' headings, folded but for the one holding the model chosen now, and a search finds
// any of them. Pure functions over acp::ConfigOption (acp.h).

#include "acp/acp.h"

#include <QList>
#include <QString>
#include <QStringList>

namespace brulion::acp {

/// A model as the picker names it: the provider it comes from and its own name.
struct ModelName
{
    QString provider; ///< "" none known
    QString name;
    friend bool operator==(const ModelName &, const ModelName &) = default;
};

/// The provider and the name of a model's choice. A choice in a group of the agent's own (ACP's
/// grouped options): that group, its name as it is. An agent that serves many providers' models
/// names them "Provider/Model" with the provider's id before a "/" of the value (OpenCode: value
/// "opencode-go/kimi-k3", name "OpenCode Go/Kimi K3"; its default provider's "Default /
/// OpenCode/Big Pickle" — what precedes a " / " is no part of either): {"OpenCode Go", "Kimi K3"}.
/// Anything else (Claude Code's "Opus 5.5", a name or a value without "/"): no provider, its name
/// as it is.
ModelName modelName(const Choice &choice);

/// A row of the picker: a provider's heading or a model.
struct ModelRow
{
    bool heading = false;
    QString provider;
    QString value; ///< a model's value ("" a heading)
    QString name;  ///< a heading: the provider; a model: its own name (modelName())
    QString description;
    /// A model: chosen now; a heading: it holds the model chosen now.
    bool current = false;
    /// A heading: its models are listed under it.
    bool open = false;
    /// A heading: its models (those that match a search).
    int count = 0;
    friend bool operator==(const ModelRow &, const ModelRow &) = default;
};

/// More models than this from two providers or more are listed under the providers' headings;
/// fewer are one list (a heading for each of three models would be more to read, not less).
inline constexpr int ModelHeadingsFrom = 12;

/// The rows of the picker for the model option `option`, in the agent's order. `query` searches
/// (every word of it in the model's provider, name or value, letter case aside; "" lists all);
/// `toggled`: the providers whose heading was clicked — a heading is open when it holds the model
/// chosen now or is the only one, a click turns it the other way. Headings only for more than
/// ModelHeadingsFrom models of two providers or more (modelName()); a search lists every model that
/// matches, each provider's under its open heading.
QList<ModelRow> modelRows(const ConfigOption &option, const QString &query, const QStringList &toggled);

} // namespace brulion::acp
