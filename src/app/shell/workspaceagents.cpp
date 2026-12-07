#include "workspaceagents.h"

#include "chatlineage.h"
#include "chattools.h"
#include "codeprojects.h"
#include "computerchats.h"
#include "deviceaccess.h"
#include "devicedirectory.h"
#include "devicepublisher.h"
#include "remoteprojects.h"
#include "workspace.h"

#include "acp/codehost.h"
#include "acp/hostoffer.h"
#include "chat/chat.h"
#include "codefiles/viewer.h"
#include "index/vaultindex.h"
#include "log/categories.h"
#include "markdown/encrypted.h"
#include "markdown/frontmatter.h"
#include "sync/http.h"
#include "util/paths.h"
#include "vault/localstore.h"
#include "vault/vault.h"

#include <QCoreApplication>
#include <QDateTime>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QJsonDocument>
#include <QPointer>
#include <QLocale>
#if QT_CONFIG(process) // (not in the browser: AI agents run in the desktop app)
#include <QProcess>
#include <QRegularExpression>
#endif
#include <QSaveFile> // writeFile: a Code mode thread's files (also built in the browser)
#include <QStandardPaths>
#include <QSysInfo>
#include <QTimer>
#include <QUrl>
#include <QUuid>

#include <algorithm>
#include <initializer_list>

#ifndef BRULION_VERSION
#define BRULION_VERSION "0.0.0"
#endif

using namespace Qt::StringLiterals;

namespace brulion::shell {

/// One agent's program and the protocol over its standard input and output.
struct WorkspaceAgents::Process
{
    AgentConfig config;
    QProcess *process = nullptr;         // a program of this device, or
    acp::RemoteStream *remote = nullptr; // an agent on another computer
    acp::Client *client = nullptr;
    QString errors;    // the end of what it wrote to its standard error
    bool lost = false; // its stream to another computer ended by itself (its turns are recovered)
    QString grant;     // the token of its grant of the running app (appAccess), "" none
    /// An agent on another computer: the handles its sessions' requests name for the app's tools
    /// (acp/apptunnel.h) — handle → its conversation, whether it may change the app, its chat grant.
    struct AppHandle {
        QString path;
        bool control = false;
        QString chatToken;
    };
    QHash<QString, AppHandle> handles;
    QStringList handleOrder; // oldest first (at most MaxAppHandles)
};

/// A command an agent runs (terminal/create): its output as it comes, its end.
struct WorkspaceAgents::Terminal
{
    QString agent;
    QString key;
    QProcess *process = nullptr;
    QByteArray output;
    qint64 limit = 0;
    bool truncated = false;
    bool ended = false;
    QJsonValue exitCode; // null: killed by a signal
    QString signal;
    QList<QJsonValue> waiting; // terminal/wait_for_exit requests to answer when it ends
};

namespace {

// (What only the desktop app uses is [[maybe_unused]] where there are no programs: the browser.)
/// The longest end of an agent's standard error kept (its last line says why it stopped).
[[maybe_unused]] constexpr qsizetype MaxErrorChars = 4000;
/// The output a terminal keeps when the agent names no limit.
[[maybe_unused]] constexpr qint64 DefaultOutputLimit = 1024 * 1024;
/// The terminals one agent may have at once.
[[maybe_unused]] constexpr int MaxTerminals = 32;
/// The handles one agent on another computer keeps for the app's tools (its sessions'; the oldest go).
constexpr int MaxAppHandles = 64;
/// The key of an agent's check (no conversation's path starts with it).
const QString CheckKey = u"\x1f" "check"_s;
const QString StoreKey = u"acp/sessions"_s;
/// The projects the computers paired here offered last (RemoteProjects).
const QString RemoteProjectsKey = u"code/remoteProjects"_s;
/// What this device allows each device of its hosts (deviceaccess.h allowJson()).
const QString DeviceAllowKey = u"devices/allow"_s;
/// What each host said last (DeviceDirectory: its devices, their last conversations).
const QString DevicesKnownKey = u"devices/known"_s;
/// The approvals of conversations ({path → mode}) and the mode chosen last ("" key).
const QString ApprovalsKey = u"chat/approvals"_s;

/// The last line of `errors` that says something ("" none).
[[maybe_unused]] QString lastLine(const QString &errors)
{
    const QStringList lines = errors.split(u'\n', Qt::SkipEmptyParts);
    for (qsizetype i = lines.size() - 1; i >= 0; --i) {
        const QString line = lines.at(i).simplified();
        if (!line.isEmpty())
            return line.left(300);
    }
    return {};
}

QString fileUrl(const QString &root, const QString &path)
{
    return QUrl::fromLocalFile(QDir(root).filePath(path)).toString(QUrl::FullyEncoded);
}

[[maybe_unused]] QString findProgram(const QString &program)
{
    return QStandardPaths::findExecutable(program);
}

[[maybe_unused]] bool windows()
{
#ifdef Q_OS_WIN
    return true;
#else
    return false;
#endif
}

/// `command` split as a shell would.
QStringList splitCommand(const QString &command)
{
#if QT_CONFIG(process)
    return QProcess::splitCommand(command);
#else
    return command.split(u' ', Qt::SkipEmptyParts);
#endif
}

/// A program and its arguments as `commandLine()` resolves them on Windows.
QStringList resolved(QStringList parts, bool onWindows, const std::function<QString(const QString &)> &find)
{
    if (parts.isEmpty() || !onWindows || !find)
        return parts;
    const QString program = parts.first();
    const QString found = QFileInfo(program).isAbsolute() ? program : find(program);
    if (found.isEmpty())
        return parts;
    const QString suffix = QFileInfo(found).suffix().toLower();
    if (suffix == u"cmd" || suffix == u"bat")
        return QStringList{u"cmd.exe"_s, u"/c"_s, QDir::toNativeSeparators(found)} + parts.mid(1);
    parts[0] = found;
    return parts;
}


QList<acp::ConfigOption> optionsOf(const QJsonArray &known)
{
    QList<acp::ConfigOption> out;
    for (const QJsonValue &v : known) {
        if (std::optional<acp::ConfigOption> o = acp::ConfigOption::fromJson(v.toObject()))
            out << *o;
    }
    return out;
}

} // namespace

QVariantMap agentOptionRow(const acp::ConfigOption &o)
{
    QVariantList choices;
    for (const acp::Choice &c : o.choices)
        choices.append(QVariantMap{{u"value"_s, c.value},
                                   {u"name"_s, c.name},
                                   {u"description"_s, c.description},
                                   {u"group"_s, c.group}});
    const QString current = o.boolean ? (o.current.toBool() ? u"true"_s : u"false"_s) : o.current.toString();
    QVariantMap row{{u"id"_s, o.id},
                    {u"name"_s, o.name},
                    {u"description"_s, o.description},
                    {u"category"_s, o.category},
                    {u"boolean"_s, o.boolean},
                    {u"current"_s, current},
                    {u"currentName"_s, o.currentName()},
                    {u"choices"_s, choices}};
    // A select of just "Off" and "On" (Claude Code's "Fast mode", "Ultracode") is a switch to the
    // person choosing (ChatAgentOptions): the chip names the option and shows its state, instead
    // of a bare "Off" no one can place. Its two values, and which one is on.
    if (!o.boolean && o.choices.size() == 2) {
        const auto isWord = [](const acp::Choice &c, std::initializer_list<QStringView> words) {
            return std::ranges::any_of(words, [&c](QStringView w) {
                return c.name.compare(w, Qt::CaseInsensitive) == 0 || c.value.compare(w, Qt::CaseInsensitive) == 0;
            });
        };
        const std::initializer_list<QStringView> on{u"on", u"true", u"enabled", u"yes"};
        const std::initializer_list<QStringView> off{u"off", u"false", u"disabled", u"no"};
        const acp::Choice &a = o.choices.at(0), &b = o.choices.at(1);
        const acp::Choice *onChoice = isWord(a, on) && isWord(b, off) ? &a : isWord(b, on) && isWord(a, off) ? &b : nullptr;
        if (onChoice) {
            const acp::Choice *offChoice = onChoice == &a ? &b : &a;
            row.insert(u"onOff"_s, true);
            row.insert(u"onValue"_s, onChoice->value);
            row.insert(u"offValue"_s, offChoice->value);
            row.insert(u"isOn"_s, current == onChoice->value);
        }
    }
    return row;
}

WorkspaceAgents::WorkspaceAgents(Workspace *workspace, QObject *parent)
    : QObject(parent), m_workspace(workspace), m_activityTimer(new QTimer(this))
{
    // Code mode's projects of the computers whose agents are paired here: listed with this
    // device's (CodeProjects), their last lists kept in the notebook's device state.
    m_remoteProjects = new RemoteProjects(this);
    m_remoteProjects->setTransport([this] { return transport(); });
    // The conversations the app on those computers runs (WorkspaceChats follows them).
    m_computerChats = new ComputerChats(this);
    m_computerChats->setTransport([this] { return transport(); });
    // The user's devices: those hosts again, the devices they relay, this one.
    m_devices = new DeviceDirectory(this);
    m_devices->setTransport([this] { return transport(); });
    m_devices->setClock([this] { return m_workspace ? m_workspace->now().toUTC() : QDateTime::currentDateTimeUtc(); });
    m_devices->setThisDevice(deviceName(), deviceKind());
    m_devices->setHostChats([this] { return m_computerChats->chats(); });
    m_devices->setStorage(
            [this]() -> QByteArray {
                LocalStore *local = m_workspace && m_workspace->vault() ? m_workspace->vault()->store() : nullptr;
                return local ? QJsonDocument(local->get(DevicesKnownKey).toObject()).toJson(QJsonDocument::Compact)
                             : QByteArray();
            },
            [this](const QByteArray &json) {
                if (LocalStore *local = m_workspace && m_workspace->vault() ? m_workspace->vault()->store() : nullptr)
                    local->set(DevicesKnownKey, QJsonDocument::fromJson(json).object());
            });
    m_devices->setHostAgents([this](const QString &url) { return m_computerChats->agentsOf(url); });
    connect(m_computerChats, &ComputerChats::changed, m_devices, &DeviceDirectory::refresh);
    // A new conversation on another device (Agenci, a device's "New conversation…"): started by its
    // app there (POST chats/start, through its host for a device it relays), followed as its other
    // conversations are.
    connect(m_devices->threads(), &DeviceThreads::startRequested, this,
            [this](const QString &deviceId, const QString &partner, const QString &text) {
                const QString address = DeviceDirectory::addressOf(deviceId);
                if (address.isEmpty())
                    return;
                const QPointer<DeviceThreads> threads = m_devices->threads();
                m_computerChats->start(address, QString(), text, partner, QString(), QString(), {},
                                       [threads, deviceId](const QString &path, const QString &error) {
                                           if (threads)
                                               Q_EMIT threads->started(deviceId, path, error);
                                       });
            });
    // (Screenshots of Agenci's devices: a sample, no host asked — tst_newlook_goldens.)
    if (qEnvironmentVariableIsSet("BRULION_TEST_SAMPLE_DEVICES"))
        m_devices->showSample(m_workspace ? m_workspace->now().toUTC() : QDateTime::currentDateTimeUtc());
    // The devices the hosts relay are followed (and steered) as those hosts' apps are.
    connect(m_devices, &DeviceDirectory::relayedChanged, this,
            [this] { m_computerChats->setComputers(m_hostComputers + m_devices->relayed()); });
    m_publisher = new DevicePublisher(this);
    m_publisher->setTransport([this] { return transport(); });
    m_publisher->setKind(deviceKind());
    m_remoteProjects->setStorage(
            [this]() -> QByteArray {
                LocalStore *local = m_workspace && m_workspace->vault() ? m_workspace->vault()->store() : nullptr;
                return local ? QJsonDocument(local->get(RemoteProjectsKey).toObject()).toJson(QJsonDocument::Compact)
                             : QByteArray();
            },
            [this](const QByteArray &json) {
                if (LocalStore *local = m_workspace && m_workspace->vault() ? m_workspace->vault()->store() : nullptr)
                    local->set(RemoteProjectsKey, QJsonDocument::fromJson(json).object());
            });
    if (m_workspace)
        m_workspace->projects()->setRemote(m_remoteProjects);
    m_activityTimer->setSingleShot(true);
    m_activityTimer->setInterval(100);
    connect(m_activityTimer, &QTimer::timeout, this, [this] {
        for (const QString &path : std::exchange(m_activityPending, {}))
            Q_EMIT activityChanged(path);
    });
    // A conversation renamed: its session, and the record of it, go along (while it answers, once
    // its turn ended: the turn finishes under the path it started with).
    // A conversation deleted: its sessions closed, its record dropped.
    connect(m_workspace, &Workspace::pathRemoved, this, [this](const QString &path) {
        // Its chat grants end (its sessions close).
        for (auto it = m_chatGrants.begin(); it != m_chatGrants.end();) {
            if (it->conversation != path) {
                ++it;
                continue;
            }
            if (it->local && m_appControl.revoke)
                m_appControl.revoke(it.key());
            else if (!it->local && m_chatRevoke)
                m_chatRevoke(it.key());
            it = m_chatGrants.erase(it);
        }
        if (m_turns.contains(path))
            stop(path);
        m_renamedDuringTurn.removeIf([&path](const auto &entry) { return entry.value() == path; });
        for (Process *p : std::as_const(m_processes))
            p->client->close(path);
        store(path, std::nullopt);
        if (m_changes.remove(path))
            Q_EMIT changesChanged(path);
        if (LocalStore *local = m_workspace->vault() ? m_workspace->vault()->store() : nullptr) {
            QJsonObject all = local->get(ApprovalsKey).toObject();
            if (all.contains(path)) {
                all.remove(path);
                local->set(ApprovalsKey, all);
            }
        }
    });
    connect(m_workspace, &Workspace::pathRenamed, this, [this](const QString &from, const QString &to) {
        // (Its approvals and the changes of its last turn go along, also while it answers.)
        if (LocalStore *local = m_workspace->vault() ? m_workspace->vault()->store() : nullptr) {
            QJsonObject all = local->get(ApprovalsKey).toObject();
            if (all.contains(from)) {
                all.insert(to, all.take(from));
                local->set(ApprovalsKey, all);
            }
        }
        if (m_changes.contains(from)) {
            m_changes.insert(to, m_changes.take(from));
            Q_EMIT changesChanged(to);
        }
        // A chat grant goes with its conversation (its sub-conversations name the new page).
        for (ChatGrant &g : m_chatGrants) {
            if (g.conversation == from)
                g.conversation = to;
        }
        // (Renamed again while the turn of its first name still runs: that rename goes further.)
        for (QString &target : m_renamedDuringTurn) {
            if (target == from)
                target = to;
        }
        if (m_turns.contains(from)) {
            m_renamedDuringTurn.insert(from, to);
            return;
        }
        for (Process *p : std::as_const(m_processes))
            p->client->rename(from, to);
        if (const std::optional<Stored> entry = stored(from)) {
            store(from, std::nullopt);
            store(to, entry);
        }
    });
}

WorkspaceAgents::~WorkspaceAgents()
{
    for (Process *p : std::as_const(m_processes))
        releaseGrant(p);
    for (Terminal *t : std::as_const(m_terminals))
        delete t; // (their programs: below)
    m_terminals.clear();
    for (auto it = m_processes.begin(); it != m_processes.end();) {
        Process *p = it.value();
        if (!p->remote) {
            ++it;
            continue;
        }
        p->client->blockSignals(true);
        p->remote->disconnect(this);
        p->remote->stop(); // (the agent's process ends on that computer)
        delete p->remote;
        delete p->client;
        delete p;
        it = m_processes.erase(it);
    }
#if QT_CONFIG(process)
    for (Process *p : std::as_const(m_processes)) {
        p->client->blockSignals(true);
        p->process->disconnect(this);
        delete p->client;
        delete p;
    }
    // Every program still running ends now (also those asked to end a moment ago: stopProcess()).
    for (QProcess *process : findChildren<QProcess *>(Qt::FindDirectChildrenOnly)) {
        process->disconnect();
        if (process->state() != QProcess::NotRunning) {
            process->kill();
            process->waitForFinished(2000);
        }
        delete process;
    }
#endif
}

// ---- pure parts ---------------------------------------------------------------------------------------

bool WorkspaceAgents::isAgent(const QString &partner)
{
    return partner.trimmed().startsWith(Prefix);
}

bool WorkspaceAgents::available()
{
#if defined(Q_OS_ANDROID) || defined(Q_OS_WASM) || !QT_CONFIG(process)
    return false;
#else
    return true;
#endif
}

acp::DeviceKind WorkspaceAgents::deviceKind()
{
#if defined(Q_OS_ANDROID)
    return acp::DeviceKind::Phone;
#elif defined(Q_OS_WASM)
    return acp::DeviceKind::Browser;
#else
    return acp::deviceKindFrom(qEnvironmentVariable("BRULION_TEST_DEVICE_KIND")).value_or(acp::DeviceKind::Computer);
#endif
}

bool WorkspaceAgents::publishes()
{
    return deviceKind() != acp::DeviceKind::Computer;
}

bool WorkspaceAgents::remoteAvailable()
{
    // (Also the browser: the computer lets the app's site call it, --allowed-origin.)
    return true;
}

QString WorkspaceAgents::deviceName()
{
    if (const QString named = qEnvironmentVariable("BRULION_DEVICE_NAME").trimmed(); !named.isEmpty())
        return named;
    const QString host = QSysInfo::machineHostName().trimmed();
    if (!host.isEmpty() && host != u"localhost")
        return host;
    return QSysInfo::prettyProductName();
}

QString WorkspaceAgents::remoteEndText(const QString &host, acp::RemoteStream::End why, const QString &detail)
{
    using End = acp::RemoteStream::End;
    switch (why) {
    case End::AgentEnded: return detail.isEmpty() ? tr("it ended on %1").arg(host) : tr("%1 (on %2)").arg(detail, host);
    case End::Unauthorized:
        return tr("this device is no longer paired with %1 — pair it again in Settings → AI → AI agents")
                .arg(host);
    case End::Gone:
        return tr("%1 no longer knows this conversation's agent (it was started again) — try again").arg(host);
    case End::Unreachable:
        return tr("%1 could not be reached for a while (%2) — is it on, and is this device in its network?")
                .arg(host, detail);
    case End::Refused:
        return detail.isEmpty() ? tr("%1 did not start it").arg(host) : tr("%1 did not start it: %2").arg(host, detail);
    case End::Version:
        return tr("%1 runs another version of Brulion's agent server — update Brulion there and here").arg(host);
    }
    return detail;
}

QString WorkspaceAgents::remoteErrorText(const QString &address, const acp::RemoteError &error)
{
    using Kind = acp::RemoteError::Kind;
    switch (error.kind) {
    case Kind::None: return {};
    case Kind::Network:
        return tr("%1 could not be reached (%2): is the computer on, and is this device in its network?")
                .arg(address, error.detail);
    case Kind::Unauthorized: return tr("%1 does not know this device: pair it again with a new code.").arg(address);
    case Kind::Refused:
        if (error.code == u"bad_code")
            return tr("That is not the code: run acp pair on the computer again and type the new one.");
        if (error.code == u"no_code")
            return tr("No pairing code is valid now: run acp pair on the computer (a code is valid for 10 minutes, "
                      "once).");
        if (error.code == u"too_many_tries")
            return tr("Too many tries: wait a minute, then pair with a new code.");
        return tr("%1 refused: %2").arg(address, error.detail);
    case Kind::Server: return tr("%1 failed: %2").arg(address, error.detail);
    case Kind::Malformed:
        return tr("%1 answered in a way Brulion does not understand (%2): is it the address of brulion-cli acp serve?")
                .arg(address, error.detail);
    case Kind::Version:
        return tr("%1 runs another version of Brulion's agent server: update Brulion there and here.").arg(address);
    }
    return error.detail;
}

QList<AgentConfig> WorkspaceAgents::presets()
{
    return {{u"claude"_s, u"Claude Code"_s, u"npx -y @agentclientprotocol/claude-agent-acp"_s},
            {u"codex"_s, u"Codex"_s, u"npx -y @agentclientprotocol/codex-acp"_s},
            {u"gemini"_s, u"Gemini CLI"_s, u"npx -y @google/gemini-cli --acp"_s},
            {u"opencode"_s, u"OpenCode"_s, u"npx -y opencode-ai acp"_s}};
}

QString WorkspaceAgents::toolsProgram()
{
    // Next to the app (installed, packaged), else in a build tree's src/cli beside src/app — a build's
    // app with another version's brulion-cli from PATH would offer options that one does not know
    // (an agent's MCP server then fails to start) —, else on PATH.
    const QDir dir(QCoreApplication::applicationDirPath());
    for (const QString &folder : {QString(), u"../cli/"_s}) {
        for (const QString &name : {u"brulion-cli"_s, u"brulion-cli.exe"_s}) {
            const QFileInfo cli(dir.filePath(folder + name));
            if (cli.isFile() && cli.isExecutable())
                return QDir::cleanPath(cli.absoluteFilePath());
        }
    }
    return QStandardPaths::findExecutable(u"brulion-cli"_s);
}

QStringList WorkspaceAgents::commandLine(const QString &command, bool onWindows,
                                         const std::function<QString(const QString &)> &find)
{
    return resolved(splitCommand(command), onWindows, find);
}

QString WorkspaceAgents::context(const QString &root, const QString &conversation, const QString &page, bool tools,
                                 bool app, bool chat, const QString &device)
{
    QStringList lines;
    lines << u"You are answering in the AI chat of Brulion, the user's notes app. Their notebook is the folder "_s
                     + root
                     + u": Markdown notes linked with [[wiki links]], daily notes, tasks (\"- [ ]\" lines) and reminders."_s;
    if (tools)
        lines << u"The MCP server \"brulion\" has tools for this notebook (search, queries, tasks, journals, pages): "
                 u"use them to find and change notes rather than reading every file."_s;
    if (tools && app && !device.isEmpty())
        lines << u"Its brulion_app_* tools also let you see and change the Brulion app on the user's device \"%1\" "
                 u"(where they talk with you, not the computer you run on) live while you work, over the network: "
                 u"evaluate Luau (brulion_app_eval), load extensions for this run (brulion_app_load), set theme "
                 u"tokens (brulion_app_theme) and settings (brulion_app_set), read and change the window's items "
                 u"(brulion_app_inspect, brulion_app_set_property) — the app shows the user each change and they "
                 u"can undo all of them."_s.arg(device);
    if (tools && app && device.isEmpty())
        lines << u"Its brulion_app_* tools also let you see and change the running Brulion app live while you work: "
                 u"evaluate Luau (brulion_app_eval), load extensions for this run (brulion_app_load), set theme "
                 u"tokens (brulion_app_theme) and settings (brulion_app_set), read and change the window's items "
                 u"(brulion_app_inspect, brulion_app_set_property) — the app shows the user each change and they "
                 u"can undo all of them."_s;
    if (tools && chat)
        lines << u"Its brulion_app_chat_* tools reach the app's other AI partners (brulion_app_chat_partners: other "
                 u"agents, the assistant): brulion_app_chat_start gives one a task as a sub-conversation of this one "
                 u"and brulion_app_chat_wait returns its answer — for a second opinion or a subtask. With wake true "
                 u"you need not wait: end your turn, and its end comes back as a message of this conversation that "
                 u"starts with \"↩\" (from the app, not the user). When you need a token, a password, a PIN or a key "
                 u"only the user can give, ask with brulion_app_chat_request_secret (a private card in the app) — "
                 u"never in the chat, where it would be kept in the conversation's note. When the user asks to be "
                 u"told of something (\"let me know when it is done\"), brulion_app_chat_notify shows them a "
                 u"notification on their device; a click opens this conversation."_s;
    lines << u"This conversation is kept in the note \"%1\" and the app writes your answers into it: never change "
             u"that note yourself."_s.arg(conversation);
    if (!page.isEmpty())
        lines << u"The conversation is about the note \"%1\" (attached)."_s.arg(page);
    lines << u"Answer in Markdown, in the language of the user's message."_s;
    // (The chat draws these: docs/UI.md "AI chat". Not in the built-in assistant's prompts, which a
    // model trained for them depends on: docs/FINETUNE.md.)
    lines << u"The chat draws ```mermaid diagrams (flowchart, sequenceDiagram, pie), a ```chart block under a "
             u"Markdown table (lines \"type: bar\" — or line, pie — and \"title: …\") and $$…$$ formulas: use "
             u"them when a picture says it better."_s;
    return lines.join(u'\n');
}

QString WorkspaceAgents::transcript(const QVariantList &history)
{
    QStringList parts;
    for (qsizetype i = 0; i + 1 < history.size(); ++i) {
        const QVariantMap m = history.at(i).toMap();
        const QString content = m.value(u"content"_s).toString().trimmed();
        if (content.isEmpty())
            continue;
        parts << (m.value(u"role"_s).toString() == u"assistant" ? u"🤖 "_s : u"🧑 "_s) + content;
    }
    if (parts.isEmpty())
        return {};
    return u"The conversation so far (🧑 the user's messages, 🤖 your answers):\n\n"_s + parts.join(u"\n\n"_s);
}

QString WorkspaceAgents::lines(const QString &text, int line, int limit)
{
    if (line <= 1 && limit <= 0)
        return text;
    qsizetype from = 0;
    for (int n = 1; n < line && from >= 0; ++n) {
        from = text.indexOf(u'\n', from);
        if (from >= 0)
            ++from;
    }
    if (from < 0)
        return {};
    if (limit <= 0)
        return text.mid(from);
    qsizetype end = from;
    for (int n = 0; n < limit && end >= 0; ++n) {
        end = text.indexOf(u'\n', end);
        if (end >= 0)
            ++end;
    }
    return end < 0 ? text.mid(from) : text.mid(from, end - from);
}

QByteArray WorkspaceAgents::keepLast(const QByteArray &output, qint64 limit, bool *cut)
{
    if (limit <= 0 || output.size() <= limit) {
        if (cut)
            *cut = false;
        return output;
    }
    qsizetype from = output.size() - limit;
    // (Not in the middle of a character: UTF-8's continuation bytes are 10xxxxxx.)
    while (from < output.size() && (static_cast<unsigned char>(output.at(from)) & 0xC0) == 0x80)
        ++from;
    if (cut)
        *cut = true;
    return output.mid(from);
}

QString WorkspaceAgents::usageText(const acp::Usage &usage)
{
    QStringList parts;
    if (usage.size > 0 && usage.used > 0) {
        const double percent = 100.0 * double(usage.used) / double(usage.size);
        parts << tr("%1 % of the context").arg(QLocale().toString(percent, 'f', percent < 10 ? 1 : 0));
    }
    if (usage.cost >= 0)
        parts << QLocale().toString(usage.cost, 'f', 2) + (usage.currency.isEmpty() ? QString() : u' ' + usage.currency);
    return parts.join(u" · "_s);
}

// ---- the agents ---------------------------------------------------------------------------------------

void WorkspaceAgents::setAppGrants(GrantFunction grant, RevokeFunction revoke)
{
    m_grant = std::move(grant);
    m_revoke = std::move(revoke);
}

void WorkspaceAgents::setChatGrants(GrantFunction grant, RevokeFunction revoke)
{
    m_chatGrant = std::move(grant);
    m_chatRevoke = std::move(revoke);
}

void WorkspaceAgents::setAppControl(AppControl control)
{
    m_appControl = std::move(control);
}

QString WorkspaceAgents::remoteClient(const AgentConfig &agent)
{
    const QString host = agent.host.isEmpty() ? QUrl(agent.url).host() : agent.host;
    return host.isEmpty() ? agent.name
                          : tr("%1 on %2", "an AI agent on its computer: “Claude Code on raspberry-pi-4”")
                                    .arg(agent.name, host);
}

void WorkspaceAgents::setLineage(std::function<int(const QString &)> depth, std::function<bool(const QString &)> isChild)
{
    m_depth = std::move(depth);
    m_isChild = std::move(isChild);
}

QString WorkspaceAgents::grantConversation(const QString &token) const
{
    const auto it = m_chatGrants.constFind(token);
    return it == m_chatGrants.cend() ? QString() : it->conversation;
}

QString WorkspaceAgents::chatGrantFor(const AgentConfig &config, const QString &path)
{
    // (An agent on another computer: that computer's tools, this app answering in process.)
    if (config.isRemote() ? !m_appControl.isSet() || !config.tools
                          : !m_chatGrant || !config.tools || toolsProgram().isEmpty())
        return {};
    // (A conversation that deep starts no sub-conversations of its own.)
    if (m_depth && m_depth(path) >= ChatLineage::MaxDepth)
        return {};
    for (auto it = m_chatGrants.cbegin(); it != m_chatGrants.cend(); ++it) {
        if (it->agent == config.id && it->conversation == path)
            return it.key();
    }
    const QString token = config.isRemote() ? m_appControl.grant(remoteClient(config), true) : m_chatGrant(config.name);
    if (!token.isEmpty())
        m_chatGrants.insert(token, ChatGrant{config.id, path, config.isRemote()});
    return token;
}

void WorkspaceAgents::releaseGrant(Process *p)
{
    // Its conversations' chat grants (their sessions end with it).
    for (auto it = m_chatGrants.begin(); it != m_chatGrants.end();) {
        if (it->agent != p->config.id) {
            ++it;
            continue;
        }
        if (it->local && m_appControl.revoke)
            m_appControl.revoke(it.key());
        else if (!it->local && m_chatRevoke)
            m_chatRevoke(it.key());
        it = m_chatGrants.erase(it);
    }
    p->handles.clear();
    p->handleOrder.clear();
    if (p->grant.isEmpty())
        return;
    if (p->remote && m_appControl.revoke)
        m_appControl.revoke(p->grant);
    else if (!p->remote && m_revoke)
        m_revoke(p->grant);
    p->grant.clear();
}

QString WorkspaceAgents::appHandle(Process *p, const QString &path, bool control, const QString &chatToken)
{
    for (auto it = p->handles.begin(); it != p->handles.end(); ++it) {
        if (it->path == path && it->control == control && it->chatToken == chatToken)
            return it.key();
    }
    // Random, of this stream alone: no secret (the grants' tokens stay here).
    const QString handle = u"h_"_s + QUuid::createUuid().toString(QUuid::Id128).left(24);
    p->handles.insert(handle, Process::AppHandle{path, control, chatToken});
    p->handleOrder.append(handle);
    while (p->handleOrder.size() > MaxAppHandles)
        p->handles.remove(p->handleOrder.takeFirst());
    return handle;
}

void WorkspaceAgents::appCall(Process *p, const QJsonValue &id, const QString &method, const QJsonObject &params)
{
    const QPointer<acp::Client> client = p->client;
    if (method != acp::AppMethod) {
        client->respondError(id, acp::MethodNotFound, u"Method not found: %1"_s.arg(method));
        return;
    }
    QString error;
    const std::optional<acp::AppCall> call = acp::AppCall::fromMessage(
            QJsonObject{{u"jsonrpc"_s, u"2.0"_s}, {u"id"_s, id}, {u"method"_s, method}, {u"params"_s, params}}, &error);
    if (!call) {
        client->respondError(id, acp::InvalidParams, error);
        return;
    }
    // The answer goes back over the stream (nobody hears it once the agent is gone).
    const auto answer = [client, id](const acp::AppAnswer &a) {
        if (client)
            client->respond(id, acp::appAnswerMessage(id, a).value(u"result"_s));
    };
    const auto h = p->handles.constFind(call->handle);
    if (!m_appControl.isSet() || h == p->handles.cend()) {
        answer(acp::AppAnswer::failure(
                u"unauthorized"_s, u"This app gives the agent's session no tools of its own (no such grant here)"_s));
        return;
    }
    const bool control = call->scope == acp::AppScopeControl;
    const QString token = control ? (h->control ? p->grant : QString()) : h->chatToken;
    if (token.isEmpty()) {
        answer(acp::AppAnswer::failure(u"unauthorized"_s,
                                       control ? u"The user did not let this agent change the app (Settings → "
                                                 u"AI → AI agents → Edit… → Let it change the app while it "
                                                 u"runs), or this is a sub-conversation's agent"_s
                                               : u"This conversation's agent has no grant of the app's chat"_s));
        return;
    }
    qCDebug(logging::lcApp, "AI agent %s on %s calls the app: %s", qUtf8Printable(p->config.name),
            qUtf8Printable(p->config.host), qUtf8Printable(call->method));
    m_appControl.call(token, call->method, call->params, answer, [client] { return !client.isNull(); });
}

void WorkspaceAgents::setAgents(const QList<AgentConfig> &agents)
{
    // An agent removed or changed stops (its turns fail: it is no longer what was asked); a new
    // name, or options remembered, change nothing that runs.
    for (const QString &id : m_processes.keys()) {
        const auto same = std::ranges::find_if(agents, [&id](const AgentConfig &a) { return a.id == id; });
        if (same == agents.end() || !same->sameProgram(m_processes.value(id)->config))
            stopProcess(id);
        else
            m_processes.value(id)->config = *same;
    }
    m_agents = agents;
    // (The computers of the agents paired here: their projects asked for. Two agents of one computer
    // — opencode and Claude Code paired from the same "acp serve" — are one computer: one device in
    // Agenci, its threads listed once.)
    QList<RemoteProjects::Computer> computers;
    QList<ComputerChats::Computer> apps;
    for (const AgentConfig &a : m_agents) {
        if (!a.isRemote() || a.token.isEmpty())
            continue;
        const QString normal = acp::normalizeRemoteBase(a.url).toString();
        const QString url = normal.isEmpty() ? a.url : normal; // (a device's address "<url>#<id>" as it is)
        if (std::ranges::any_of(apps, [&url](const ComputerChats::Computer &c) { return c.url == url; }))
            continue;
        computers.append({url, a.token, a.host});
        apps.append({url, a.token, a.host});
    }
    m_remoteProjects->setComputers(computers);
    m_hostComputers = apps;
    m_computerChats->setComputers(apps + m_devices->relayed());
    updateDeviceHosts();
    QList<DevicePublisher::Host> publishTo;
    if (publishes())
        for (const ComputerChats::Computer &c : std::as_const(apps))
            publishTo.append({c.url, c.token});
    m_publisher->setAllow(deviceAllow()); // (the notebook's: read again as its hosts are given)
    m_publisher->setHosts(publishTo);
    Q_EMIT sessionChanged(QString());
}

void WorkspaceAgents::setOwnHost(const QString &url, const QString &token)
{
    if (url == m_ownUrl && token == m_ownToken)
        return;
    m_ownUrl = url;
    m_ownToken = token;
    updateDeviceHosts();
}

QHash<QString, acp::Scopes> WorkspaceAgents::deviceAllow() const
{
    LocalStore *local = m_workspace && m_workspace->vault() ? m_workspace->vault()->store() : nullptr;
    return local ? allowFromJson(local->get(DeviceAllowKey).toObject()) : QHash<QString, acp::Scopes>();
}

void WorkspaceAgents::setDeviceScope(const QString &key, acp::Scope scope, bool on)
{
    LocalStore *local = m_workspace && m_workspace->vault() ? m_workspace->vault()->store() : nullptr;
    if (!local || key.isEmpty())
        return;
    const QHash<QString, acp::Scopes> allow = withScope(deviceAllow(), key, scope, on);
    local->set(DeviceAllowKey, allowJson(allow));
    m_publisher->setAllow(allow);
    Q_EMIT deviceAllowChanged();
}

void WorkspaceAgents::updateDeviceHosts()
{
    QList<DeviceDirectory::Host> hosts;
    for (const ComputerChats::Computer &c : std::as_const(m_hostComputers))
        hosts.append({c.url, c.token, c.host.isEmpty() ? QUrl(c.url).host() : c.host});
    if (!m_ownUrl.isEmpty() && !m_ownToken.isEmpty()
        && std::ranges::none_of(hosts, [this](const DeviceDirectory::Host &h) { return acp::sameHost(h.url, m_ownUrl); }))
        hosts.append({m_ownUrl, m_ownToken, deviceName(), true});
    m_devices->setHosts(hosts);
}

const AgentConfig *WorkspaceAgents::config(const QString &id) const
{
    const auto it = std::ranges::find_if(m_agents, [&id](const AgentConfig &a) { return a.id == id; });
    return it == m_agents.end() ? nullptr : &*it;
}

QVariantList WorkspaceAgents::partners() const
{
    QVariantList out;
    for (const AgentConfig &a : m_agents) {
        if (!runs(a))
            continue;
        out.append(QVariantMap{{u"id"_s, QString(Prefix + a.id)},
                               {u"label"_s, a.name},
                               {u"extension"_s, a.isRemote() ? tr("AI agent on %1").arg(a.host) : tr("AI agent")}});
    }
    return out;
}

QString WorkspaceAgents::label(const QString &partner) const
{
    const AgentConfig *a = config(partner.trimmed().mid(Prefix.size()));
    return a ? a->name : QString();
}

QString WorkspaceAgents::programName(const QString &id) const
{
    const Process *p = m_processes.value(id);
    return p && p->client ? p->client->agentName() : QString();
}

WorkspaceAgents::Process *WorkspaceAgents::processFor(const AgentConfig &config)
{
    if (Process *p = m_processes.value(config.id))
        return p;
    if (!runs(config))
        return nullptr;
    auto *p = new Process;
    p->config = config;
    if (config.isRemote()) {
        p->remote = new acp::RemoteStream(transport(), QUrl(config.url), config.token, config.remote, this);
        QPointer<acp::RemoteStream> stream = p->remote;
        p->client = new acp::Client(
                [stream](const QByteArray &line) {
                    if (stream)
                        stream->write(line);
                },
                QStringLiteral(BRULION_VERSION), this);
        // (The other computer serves the agent its files and terminals: none from here.)
        p->client->setCapabilities({false, false});
        p->client->setHandler([p](const QString &, const QJsonValue &id, const QString &method, const QJsonObject &) {
            p->client->respondError(id, acp::MethodNotFound, u"Method not found: %1"_s.arg(method));
        });
        // Its tools there reach this app (acp/apptunnel.h): the stream says this app answers them,
        // and with "Let it change the app" a grant of its own, answered in process. Its threads of
        // Code mode work in that computer's projects (acp/codehost.h).
        p->remote->setFeatures(
                m_appControl.isSet()
                        ? QStringList{QString(acp::AppFeature), QString(acp::CodeFeature), QString(acp::ScratchFeature)}
                        : QStringList{QString(acp::CodeFeature), QString(acp::ScratchFeature)});
        if (m_appControl.isSet()) {
            p->client->setExtensionHandler([this, p](const QJsonValue &id, const QString &method,
                                                     const QJsonObject &params) { appCall(p, id, method, params); });
            if (config.tools && config.appAccess)
                p->grant = m_appControl.grant(remoteClient(config), false);
        }
    } else {
#if QT_CONFIG(process)
        p->process = new QProcess(this);
        QPointer<QProcess> process = p->process;
        p->client = new acp::Client(
                [process](const QByteArray &line) {
                    if (process && process->state() != QProcess::NotRunning)
                        process->write(line);
                },
                QStringLiteral(BRULION_VERSION), this);
        p->client->setCapabilities({true, true});
        p->client->setHandler([this, p](const QString &key, const QJsonValue &id, const QString &method,
                                        const QJsonObject &params) { handle(p, key, id, method, params); });
        // "Let it change the app": a grant for this process's tools, ended when it stops.
        if (config.tools && config.appAccess && m_grant && !toolsProgram().isEmpty())
            p->grant = m_grant(config.name);
#endif
    }
    m_processes.insert(config.id, p);
    connectClient(p);
    if (p->remote)
        startRemote(p);
    else
        startProgram(p);
    return p;
}

void WorkspaceAgents::connectClient(Process *p)
{
    const QString id = p->config.id;
    acp::Client *client = p->client;
    const auto name = [p] { return p->config.name; };
    connect(client, &acp::Client::progress, this,
            [this](const QString &path, const QString &text, const QString &thoughts) {
                if (m_turns.contains(path))
                    Q_EMIT partial(path, text, thoughts);
            });
    connect(client, &acp::Client::status, this, [this](const QString &path, const QString &text) {
        if (m_turns.contains(path))
            Q_EMIT status(path, text);
    });
    connect(client, &acp::Client::activityChanged, this, [this, client](const QString &path) {
        if (!m_turns.contains(path))
            return;
        followTools(client, path); // (at once: a file is kept before the agent changes it)
        activityDue(path);
    });
    connect(client, &acp::Client::sessionChanged, this, [this, id](const QString &path) {
        learn(id, path);
        Q_EMIT sessionChanged(path);
    });
    // The checkpoint the computer of a thread's project took before its turn (acp/codehost.h).
    connect(client, &acp::Client::extensionNotified, this,
            [this](const QString &path, const QString &method, const QJsonObject &params) {
                if (path.isEmpty() || method != acp::CheckpointMethod)
                    return;
                if (const std::optional<acp::RemoteCheckpoint> c = acp::readCheckpoint(params))
                    Q_EMIT checkpointMade(path, c->id, c->at);
            });
    connect(client, &acp::Client::sessionStarted, this, [this, id](const QString &path, const QString &session, bool resumed) {
        // A new session saw the conversation up to its newest message (its first prompt).
        if (!resumed && m_turns.value(path) == id) {
            const auto remote = m_remoteTurns.value(path);
            store(path, Stored{id, session, m_seen.value(path) - 2, remote.first, remote.second});
        }
    });
    connect(client, &acp::Client::opened, this, [this, id, client, name](const QString &key) {
        if (key != CheckKey || !m_checks.contains(id))
            return;
        m_checks.remove(id);
        QStringList said;
        for (const acp::ConfigOption &o : client->session(key).options) {
            if (!o.boolean && !o.currentName().isEmpty())
                said << o.name + u": "_s + o.currentName();
        }
        const QString agent = QString(client->agentName() + u' ' + client->agentVersion()).trimmed();
        QString text = tr("%1 works (%2).").arg(name(), agent.isEmpty() ? name() : agent);
        if (!said.isEmpty())
            text += u' ' + said.join(u" · "_s);
        client->forget(key);
        Q_EMIT checked(id, true, text);
    });
    connect(client, &acp::Client::permissionAsked, this,
            [this, name, client](const QString &path, const acp::Permission &permission) {
                // The files it would change, as they are before it does (it waits for the answer).
                for (const acp::Diff &d : permission.diffs)
                    snapshot(path, notebookPath(d.path));
                // The conversation's approvals may answer it by themselves (never a plan or a sign-in).
                if (const QString option = autoAnswer(approvals(path), permission);
                    !option.isEmpty() && m_turns.contains(path)) {
                    client->answer(path, option);
                    Q_EMIT autoAnswered(path, tr("Allowed by your approvals: %1")
                                                      .arg(permission.title.isEmpty() ? name() : permission.title));
                    return;
                }
                setQuestion(path, permissionQuestion(name(), permission));
            });
    connect(client, &acp::Client::authRequired, this,
            [this, id, p, name](const QString &path, const QList<acp::AuthMethod> &methods, const QString &message) {
                Question q;
                q.signIn = true;
                QStringList details;
                if (!message.trimmed().isEmpty())
                    details << message.trimmed();
                QStringList terminal;
                const QStringList program = splitCommand(p->config.command);
                for (const acp::AuthMethod &m : methods) {
                    if (m.terminal) {
                        terminal << (program + m.args).join(u' ');
                        continue;
                    }
                    q.options << m.name;
                    q.ids << m.id;
                    if (!m.description.isEmpty())
                        details << m.name + u": "_s + m.description;
                }
                QString why = terminal.isEmpty()
                                      ? tr("%1 asks you to sign in: sign in with its own program, then try again.")
                                                .arg(name())
                                      : tr("%1 asks you to sign in: run %2 in a terminal, then try again.")
                                                .arg(name(), terminal.join(tr(" or ")));
                if (p->config.isRemote())
                    why = terminal.isEmpty() ? tr("%1 asks you to sign in on %2: sign in with its own program there, "
                                                  "then try again.")
                                                       .arg(name(), p->config.host)
                                             : tr("%1 asks you to sign in on %2: run %3 in a terminal there (on NixOS: "
                                                  "sudo brulion-acp login …), then try again.")
                                                       .arg(name(), p->config.host, terminal.join(tr(" or ")));
                if (path == CheckKey) {
                    p->client->cancel(path);
                    m_checks.remove(id);
                    Q_EMIT checked(id, false, why);
                    return;
                }
                if (q.options.isEmpty()) {
                    // Only a sign-in in a terminal: the user does it there and tries again.
                    p->client->cancel(path);
                    finish(path);
                    Q_EMIT failed(path, why);
                    return;
                }
                q.options << tr("Cancel");
                q.ids << QString();
                q.text = tr("%1 asks you to sign in.").arg(name());
                if (!details.isEmpty())
                    q.text += u'\n' + details.join(u'\n');
                setQuestion(path, q);
            });
    // The agent goes on by itself (its work in the background ended): a turn of its own.
    connect(client, &acp::Client::ownTurnStarted, this, [this, id, name](const QString &path) {
        if (path == CheckKey || m_turns.contains(path) || m_recovering.contains(path))
            return;
        m_turns.insert(path, id);
        m_ownTurns.insert(path);
        // (The session sees its own answer. The history it is given joins the messages of one
        // side that follow each other: after the agent's answer, this one makes it no longer.)
        const std::optional<Stored> record = stored(path);
        bool ok = false;
        const chat::Conversation c = chat::parse(m_workspace->read(path, &ok));
        const bool afterAnswer = ok && !c.messages.isEmpty() && c.messages.last().role == chat::Role::Assistant;
        m_seen.insert(path, record && record->agent == id && record->seen >= 0 ? record->seen + (afterAnswer ? 0 : 1) : -1);
        noteWorking();
        Q_EMIT ownTurn(path);
        Q_EMIT status(path, tr("%1 is working…").arg(name()));
    });
    connect(client, &acp::Client::backgroundChanged, this, [this, name](const QString &path, int count) {
        if (path == CheckKey)
            return;
        Q_EMIT backgroundChanged(path, count > 0 ? tr("%1 is waiting for %n task(s) running in the background and "
                                                      "goes on when they end.",
                                                      nullptr, count)
                                                           .arg(name())
                                                 : QString());
    });
    connect(client, &acp::Client::finished, this, [this, id, client](const QString &path, const QString &text, const QString &) {
        if (!m_turns.contains(path))
            return;
        const bool own = m_ownTurns.remove(path);
        if (own && text.isEmpty() && (!client->lastTurn(path) || client->lastTurn(path)->tools.isEmpty())) {
            // (Its turn of its own said nothing and did nothing: no message of it.)
            finish(path);
            Q_EMIT ownTurnEmpty(path);
            return;
        }
        QString answer = text;
        if (answer.isEmpty()) {
            // A turn of tool calls only: what it did, in words and as a list (chattools.h).
            QList<ToolStep> steps;
            QStringList titles;
            if (const acp::TurnState *turn = client->lastTurn(path)) {
                for (const acp::ToolCall &t : turn->tools) {
                    steps.append({t.kind, t.status});
                    titles << t.title;
                }
            }
            answer = toolsAnswer(steps, titles);
        }
        store(path, Stored{id, client->sessionId(path), m_seen.value(path)});
        finish(path);
        Q_EMIT answered(path, answer);
    });
    connect(client, &acp::Client::failed, this, [this, id, p, name](const QString &path, const acp::Failure &failure) {
        if (path == CheckKey) {
            if (m_checks.remove(id))
                Q_EMIT checked(id, false, failureText(name(), failure));
            return;
        }
        if (!m_turns.contains(path))
            return;
        std::optional<Stored> record = stored(path);
        if (p->lost && failure.kind == acp::Failure::Kind::Closed && record && record->agent == id
            && record->pending > 0) {
            // The stream ended, the turn may not have: the computer keeps how it goes on.
            m_turns.remove(path);
            m_seen.remove(path);
            m_activityPending.remove(path);
            clearQuestion(path);
            m_recovering.insert(path, Recovery{id, record->session, record->seen, record->turn});
            m_remoteTurns.remove(path);
            noteWorking();
            Q_EMIT status(path, tr("%1 is still working on %2…").arg(name(), p->config.host));
            pollRecovery(path);
            return;
        }
        if (record && record->pending > 0) {
            record->pending = 0;
            store(path, record);
        }
        finish(path);
        Q_EMIT failed(path, failureText(name(), failure));
    });
}

void WorkspaceAgents::startProgram(Process *p)
{
#if !QT_CONFIG(process)
    Q_UNUSED(p)
#else
    QProcess *proc = p->process;
    const QString id = p->config.id;
    acp::Client *client = p->client;
    const QStringList parts = commandLine(p->config.command, windows(), findProgram);
    proc->setProgram(parts.value(0));
    proc->setArguments(parts.mid(1));
    proc->setWorkingDirectory(m_workspace->rootPath());
    proc->setProcessChannelMode(QProcess::SeparateChannels);
    connect(proc, &QProcess::readyReadStandardOutput, this, [proc, client] { client->received(proc->readAllStandardOutput()); });
    connect(proc, &QProcess::readyReadStandardError, this, [p] {
        const QString text = QString::fromUtf8(p->process->readAllStandardError());
        p->errors = QString(p->errors + text).right(MaxErrorChars);
        for (const QString &line : text.split(u'\n', Qt::SkipEmptyParts))
            qCInfo(logging::lcApp, "AI agent %s: %s", qUtf8Printable(p->config.name), qUtf8Printable(line.left(500)));
    });
    const auto gone = [this, id, p](const QString &why) { ended(id, p, why); };
    // (A program that cannot start may say so within start(): heard from the event loop, once this
    // function has returned the process and its turn is known.)
    connect(proc, &QProcess::errorOccurred, this, [this, proc, gone](QProcess::ProcessError error) {
        if (error != QProcess::FailedToStart)
            return;
        const QString why = tr("it could not be started (%1)").arg(proc->errorString());
        QTimer::singleShot(0, this, [gone, why] { gone(why); });
    });
    connect(proc, &QProcess::finished, this, [p, gone](int code, QProcess::ExitStatus exit) {
        const QString line = lastLine(p->errors);
        const QString why = exit == QProcess::CrashExit ? tr("it crashed") : tr("it ended with code %1").arg(code);
        gone(line.isEmpty() ? why : why + u": "_s + line);
    });
    qCInfo(logging::lcApp, "AI agent %s: starting %s", qUtf8Printable(p->config.name),
           qUtf8Printable(p->config.command));
    proc->start();
#endif
}

void WorkspaceAgents::startRemote(Process *p)
{
    const QString id = p->config.id;
    acp::RemoteStream *stream = p->remote;
    connect(stream, &acp::RemoteStream::received, p->client, &acp::Client::received);
    connect(stream, &acp::RemoteStream::started, this, [p](const QString &root) {
        if (!root.isEmpty())
            p->config.root = root; // (the computer's notebook folder as it says now)
    });
    connect(stream, &acp::RemoteStream::ended, this,
            [this, id, p](acp::RemoteStream::End why, const QString &detail, const QString &) {
                ended(id, p,
                      remoteEndText(p->config.host.isEmpty() ? QUrl(p->config.url).host() : p->config.host, why,
                                    detail));
            });
    qCInfo(logging::lcApp, "AI agent %s: connecting to %s (%s there)", qUtf8Printable(p->config.name),
           qUtf8Printable(p->config.url), qUtf8Printable(p->config.remote));
    stream->start();
}

void WorkspaceAgents::ended(const QString &id, Process *p, const QString &why)
{
    // The program or the stream is gone: every turn of it fails, and the next turn starts it again.
    if (m_processes.value(id) != p)
        return; // (stopped meanwhile: stopProcess())
    m_processes.remove(id);
    qCInfo(logging::lcApp, "AI agent %s ended: %s", qUtf8Printable(p->config.name), qUtf8Printable(why));
    releaseGrant(p);
    endTerminals(id);
    p->lost = p->remote != nullptr;
    p->client->closed(why);
    p->client->deleteLater();
#if QT_CONFIG(process)
    if (p->process)
        p->process->deleteLater();
#endif
    if (p->remote)
        p->remote->deleteLater();
    delete p;
}

sync::HttpTransport *WorkspaceAgents::transport()
{
    if (!m_transport) {
        auto *network = new sync::NetworkHttpTransport;
        m_ownTransport.reset(network);
        m_transport = network;
    }
    return m_transport;
}

void WorkspaceAgents::activityDue(const QString &path)
{
    // The first change at once, those after it ten times a second at most.
    if (!m_activityTimer->isActive()) {
        m_activityTimer->start();
        Q_EMIT activityChanged(path);
        return;
    }
    m_activityPending.insert(path);
}

void WorkspaceAgents::stopProcess(const QString &id)
{
    Process *p = m_processes.take(id);
    if (!p)
        return;
    releaseGrant(p);
    endTerminals(id);
    // Its turns fail: the agent was stopped (a notebook closed says nothing: reset()).
    if (p->remote) {
        p->remote->disconnect(this);
        p->client->closed(tr("it was stopped"));
        p->client->deleteLater();
        p->remote->stop(); // (its process ends on that computer)
        p->remote->deleteLater();
        delete p;
        return;
    }
#if QT_CONFIG(process)
    QProcess *proc = p->process;
    proc->disconnect(this);
    p->client->closed(tr("it was stopped"));
    p->client->deleteLater();
    // Asked to end (its input closed, then a signal), made to after a while.
    connect(proc, &QProcess::finished, proc, &QObject::deleteLater);
    proc->closeWriteChannel();
    proc->terminate();
    QTimer::singleShot(3000, proc, [proc] { proc->kill(); });
#endif
    delete p;
}

namespace {

/// The agent's options, as remembered for its sessions, into `input`.
void addOptions(const AgentConfig &config, acp::TurnInput &input)
{
    for (auto it = config.options.constBegin(); it != config.options.constEnd(); ++it)
        input.config.insert(it.key(), it.value());
}

} // namespace

acp::TurnInput WorkspaceAgents::baseInput(const AgentConfig &config, const Process *p, const QString &chatToken,
                                          bool child, const QString &codeFolder) const
{
    acp::TurnInput input;
    addOptions(config, input);
    // (On another computer: that computer's notebook folder; its server gives the session Brulion's
    // tools there.)
    if (config.isRemote()) {
        input.cwd = config.root;
        return input;
    }
    input.cwd = QDir(codeFolder.isEmpty() ? m_workspace->rootPath() : codeFolder).absolutePath();
    // The tools that change the running app: they reach it with the process's grant. Not for a
    // sub-conversation: an agent's task for another never gets more than the chat.
    const QString grant = p && !child ? p->grant : QString();
    if (std::optional<acp::McpServer> server = toolsServer(config, input.cwd, codeFolder, grant, chatToken))
        input.mcpServers << *server;
    return input;
}

std::optional<acp::McpServer> WorkspaceAgents::toolsServer(const AgentConfig &config, const QString &cwd,
                                                           const QString &codeFolder, const QString &grant,
                                                           const QString &chatToken) const
{
    const QString program = config.tools ? toolsProgram() : QString();
    // (A thread of Code mode works in a project: the app's tools without the notebook's — none at
    // all without the app's either.)
    const bool app = !grant.isEmpty() || !chatToken.isEmpty();
    if (program.isEmpty() || (!codeFolder.isEmpty() && !app))
        return std::nullopt;
    acp::McpServer server{u"brulion"_s, program,
                          codeFolder.isEmpty() ? notesToolsArgs(cwd) : QStringList{u"mcp"_s, u"--no-notes"_s}};
    addAppAccess(server, config.name, grant, chatToken);
    return server;
}

QStringList WorkspaceAgents::notesToolsArgs(const QString &root) const
{
    // The app's own device state of the notebook (the pages' history, the write lock), named: an
    // agent may start its tools with an environment of its own (Codex: HOME, PATH, LANG … alone),
    // in which brulion-cli would find the default profile's folder instead.
    QStringList args{u"mcp"_s, u"--vault"_s, root};
    const Vault *vault = m_workspace ? m_workspace->vault() : nullptr;
    if (vault && !vault->deviceStatePath().isEmpty() && QDir(vault->rootPath()) == QDir(root))
        args << u"--state-dir"_s << vault->deviceStatePath();
    return args;
}

void WorkspaceAgents::addAppAccess(acp::McpServer &server, const QString &client, const QString &grant,
                                   const QString &chatToken) const
{
    // The live tools: the grant's token only in their environment, never in the arguments others
    // can list.
    if (!grant.isEmpty()) {
        server.args << u"--app-control"_s;
        server.env = {{u"BRULION_APP_TOKEN"_s, grant}, {u"BRULION_APP_CLIENT"_s, client}};
    }
    // The app's chat (other partners, sub-conversations of this conversation).
    if (!chatToken.isEmpty() && grant.isEmpty()) {
        server.args << u"--app-chat"_s;
        server.env << std::pair{u"BRULION_APP_CLIENT"_s, client};
    }
    if (!chatToken.isEmpty())
        server.env << std::pair{u"BRULION_APP_CHAT_TOKEN"_s, chatToken};
    // Which app they reach (setAppInstance()): the agent may not pass on the environment its
    // socket is found from.
    if ((!grant.isEmpty() || !chatToken.isEmpty()) && !m_appInstance.isEmpty())
        server.env << std::pair{u"BRULION_APP_INSTANCE"_s, m_appInstance};
}

void WorkspaceAgents::run(const QString &path, const QString &partner, const QVariantList &history, const QString &page)
{
    // A thread of Code mode runs where its project is: this device's agents for one of its own, the
    // agents of the computer whose project it is for one of another (the partner's, else the same
    // agent there, else its first).
    CodePlace code = codePlace(path);
    const QString asked = partner.trimmed().mid(Prefix.size());
    const AgentConfig *agent = threadPartner(code, asked);
    const QString id = agent ? agent->id : asked;
    if (!code.project.isEmpty() && code.remote && !agent) {
        Q_EMIT failed(path, tr("The project “%1” is on %2: pair this device with an AI agent shared there (Settings → "
                               "AI → AI agents).")
                                    .arg(code.name, code.host));
        return;
    }
    if (!code.project.isEmpty() && !code.remote && !agent && config(asked)) {
        Q_EMIT failed(path, noLocalAgentMessage());
        return;
    }
    if (!agent && !available() && !remoteAvailable()) {
        Q_EMIT failed(path, tr("AI agents run only in the desktop app: choose another partner for this conversation."));
        return;
    }
    if (!agent) {
        Q_EMIT failed(path, tr("The AI agent “%1” is not set up on this device: add it in Settings → AI → AI "
                               "agents, or choose another partner.")
                                    .arg(id));
        return;
    }
    if (!runs(*agent)) {
        Q_EMIT failed(path,
                      agent->isRemote()
                              ? tr("An AI agent on another computer cannot be reached from here: choose another "
                                   "partner for this conversation.")
                              : tr("AI agents run only in the desktop app: on this device an agent on another computer "
                                   "can answer (Settings → AI → AI agents), or choose another partner."));
        return;
    }
    if (!agent->isRemote() && splitCommand(agent->command).isEmpty()) {
        Q_EMIT failed(path, tr("The AI agent “%1” has no command: set it in Settings → AI → AI agents.").arg(agent->name));
        return;
    }
    if (history.isEmpty() || m_turns.contains(path) || m_recovering.contains(path)) {
        Q_EMIT failed(path, tr("There is no question to answer: write one."));
        return;
    }
    if (!code.project.isEmpty() && !code.error.isEmpty()) {
        Q_EMIT failed(path, code.error);
        return;
    }
    // The notebook's folder as the agent sees it: this device's, or that computer's copy of it.
    const QString root = !code.project.isEmpty() ? code.folder
                         : agent->isRemote()     ? agent->root
                                                 : m_workspace->rootPath();
    const QString conversation = path.endsWith(u".md"_s, Qt::CaseInsensitive) ? path.chopped(3) : path;
    Process *p = processFor(*agent);
    if (!p) {
        Q_EMIT failed(path, tr("AI agents run only in the desktop app: choose another partner for this conversation."));
        return;
    }
    if (code.remote && p->remote && p->remote->isStarted()) {
        if (const QString refused = hostRefusal(code, p->remote->hostFeatures()); !refused.isEmpty()) {
            Q_EMIT failed(path, refused);
            return;
        }
    }
    // A sub-conversation (an agent's task for this one) gets no live tools; the chat's grant goes
    // with the conversation (none from ChatLineage::MaxDepth levels down).
    const bool child = m_isChild && m_isChild(path);
    const QString chatToken = chatGrantFor(*agent, path);
    acp::TurnInput input = baseInput(*agent, p, chatToken, child, code.folder);
    // An agent on another computer: what its session may do with this app, named in its request
    // (that computer gives the session's tools grants of its own and calls back with the handle).
    const bool remoteControl = agent->isRemote() && !p->grant.isEmpty() && !child;
    if (agent->isRemote() && (remoteControl || !chatToken.isEmpty()))
        input.sessionMeta = QJsonObject{{acp::AppMetaKey, acp::AppSession{appHandle(p, path, remoteControl, chatToken),
                                                                          remoteControl, !chatToken.isEmpty()}
                                                                  .toJson()}};
    // A thread of that computer's project: the session works there (its folder or the worktree).
    if (code.remote) {
        input.cwd = code.folder;
        input.sessionMeta.insert(acp::CodeMetaKey, codeSessionOf(code).toJson());
    }

    // The user's newest message, its pictures as pictures (a link to the file where the agent
    // takes none — or where a picture cannot be read).
    const QVariantMap newest = history.last().toMap();
    input.prompt << acp::Block::textBlock(newest.value(u"content"_s).toString());
    for (const QString &name : newest.value(u"images"_s).toStringList()) {
        const QString picture = m_workspace->resolveLink(name, path);
        if (picture.isEmpty())
            continue;
        const QString url = fileUrl(agent->isRemote() ? agent->root : m_workspace->rootPath(), picture);
        if (const std::optional<ai::Image> image = m_workspace->aiPicture(name))
            input.prompt << acp::Block::image(image->data, image->mediaType, url, QFileInfo(picture).fileName());
        else
            input.prompt << acp::Block::link(url, QFileInfo(picture).fileName());
    }
    // A thread's @-mentions (docs/CODE-FILES.md "@-mentions"): each file of its folder the message
    // names ("@src/main.cpp") also goes as a link to it, at most 10; folders and files that are not
    // there stay text.
    if (!code.project.isEmpty()) {
        int linked = 0;
        for (const QString &named : codefiles::mentionedPaths(newest.value(u"content"_s).toString())) {
            const QString relative = codefiles::relativeInside(code.folder, named);
            if (relative.isEmpty() || !QFileInfo(QDir(code.folder).filePath(relative)).isFile())
                continue;
            if (++linked > 10)
                break;
            input.prompt << acp::Block::link(fileUrl(code.folder, relative), QFileInfo(relative).fileName());
        }
        // Other threads of the project named with "#[Title]": their pages as links (at most 5).
        int threads = 0;
        for (const QString &title : codefiles::threadsNamed(newest.value(u"content"_s).toString())) {
            const QString thread = m_workspace->chats()->threadTitled(code.project, title);
            if (thread.isEmpty() || thread.compare(path, Qt::CaseInsensitive) == 0 || ++threads > 5)
                continue;
            input.prompt << acp::Block::link(fileUrl(agent->isRemote() ? agent->root : m_workspace->rootPath(), thread),
                                             QFileInfo(thread).fileName());
        }
    }
    // The pages the message names ([[…]], as T3 Code's @-mentions): their text where the agent
    // takes it (at most 5, not the conversation itself nor the page it is about).
    const QString pagePath =
            page.isEmpty() || !code.project.isEmpty() ? QString() : m_workspace->resolveLink(page, path);
    if (code.project.isEmpty()) {
        static const QRegularExpression wiki(u"(?<!!)\\[\\[([^\\[\\]|#^\\n]+)(?:[|#^][^\\[\\]\\n]*)?\\]\\]"_s);
        QStringList named;
        for (auto it = wiki.globalMatch(newest.value(u"content"_s).toString()); it.hasNext() && named.size() < 5;) {
            const QString target = m_workspace->resolveLink(it.next().captured(1).trimmed(), path);
            if (target.isEmpty() || named.contains(target) || target.compare(path, Qt::CaseInsensitive) == 0
                || target == pagePath || !target.endsWith(u".md"_s, Qt::CaseInsensitive))
                continue;
            named << target;
            bool ok = false;
            const QString text = markdown::isEncryptedNotePath(target) ? QString() : m_workspace->read(target, &ok);
            const QString url = fileUrl(root, target);
            if (ok)
                input.prompt << acp::Block::resource(url, QFileInfo(target).fileName(), text, u"text/markdown"_s);
            else
                input.prompt << acp::Block::link(url, QFileInfo(target).fileName(), u"text/markdown"_s);
        }
    }
    // A new session: what the agent needs to know first, the page (its text where the agent takes
    // it), the conversation so far.
    // (That computer's server gives each session Brulion's tools there, unless it was started
    // without them: its info said so at pairing.)
    const bool tools = agent->isRemote() ? agent->tools : !input.mcpServers.isEmpty();
    // (A computer whose server tunnels nothing — an older one — gives its tools no app: not said.
    // Before its stream started, it is not known yet.)
    const bool tunnel = !agent->isRemote() || !p->remote || !p->remote->isStarted()
                        || p->remote->hostFeatures().contains(QString(acp::AppFeature));
    if (!code.project.isEmpty())
        input.firstPrompt << acp::Block::textBlock(codeContext(code.name, code.folder, code.branch,
                                                               tools && !p->grant.isEmpty() && !child && tunnel,
                                                               tools && !chatToken.isEmpty() && tunnel, code.pullRequest));
    else
        input.firstPrompt << acp::Block::textBlock(context(root, conversation, pagePath.isEmpty() ? QString() : page,
                                                           tools, !p->grant.isEmpty() && !child && tunnel,
                                                           !chatToken.isEmpty() && tunnel,
                                                           agent->isRemote() ? deviceName() : QString()));
    if (!pagePath.isEmpty()) {
        bool ok = false;
        const QString text = markdown::isEncryptedNotePath(pagePath) ? QString() : m_workspace->read(pagePath, &ok);
        const QString url = fileUrl(root, pagePath);
        if (ok)
            input.firstPrompt << acp::Block::resource(url, QFileInfo(pagePath).fileName(), text, u"text/markdown"_s);
        else
            input.firstPrompt << acp::Block::link(url, QFileInfo(pagePath).fileName(), u"text/markdown"_s);
    }
    if (const QString before = transcript(history); !before.isEmpty())
        input.firstPrompt << acp::Block::textBlock(before);
    input.firstPrompt << input.prompt;

    // The session goes on only if it has seen the conversation up to this message — else (another
    // partner answered meanwhile, a message written on another device) a new one gets it all.
    const int seenNow = int(history.size()) - 1;
    const std::optional<Stored> record = stored(path);
    const bool current = record && record->agent == id && record->seen == seenNow;
    // (A thread that works in another folder now — its worktree set or gone: its session is made, or
    // resumed, there.)
    if (!code.project.isEmpty()) {
        if (const auto was = m_threadFolders.constFind(path); was != m_threadFolders.cend() && *was != code.folder)
            p->client->forget(path);
        m_threadFolders.insert(path, code.folder);
    }
    if (!current)
        p->client->forget(path);
    else if (!p->client->hasSession(path))
        input.resume = record->session;
    // A turn of an agent on another computer is recorded as running (its id in its prompt) until it
    // ends here: the computer goes on with it when this device is gone, recover() asks later.
    if (agent->isRemote()) {
        bool ok = false;
        const int messages = int(chat::parse(m_workspace->read(path, &ok)).messages.size());
        input.turnId = QUuid::createUuid().toString(QUuid::WithoutBraces);
        m_remoteTurns.insert(path, {ok ? messages : 0, input.turnId});
    }
    m_turns.insert(path, id);
    m_seen.insert(path, int(history.size()) + 1);
    // What this turn changes in the notebook (of this device's agents: one on another computer
    // changes that computer's files).
    if (m_changes.remove(path))
        Q_EMIT changesChanged(path);
    // (A thread's changes are its project's: git's checkpoints show them, docs/CODE.md.)
    if (!agent->isRemote() && code.project.isEmpty())
        m_tracking.insert(path, {});
    noteWorking();
    Q_EMIT status(path, tr("%1 is working…").arg(agent->name));
    if (!p->client->prompt(path, input)) {
        m_turns.remove(path);
        m_tracking.remove(path);
        m_remoteTurns.remove(path);
        noteWorking();
        Q_EMIT failed(path, tr("There is no question to answer: write one."));
        return;
    }
    // (A new session is recorded when it starts.)
    if (const auto remote = m_remoteTurns.value(path); agent->isRemote() && current && remote.first > 0)
        store(path, Stored{id, record->session, record->seen, remote.first, remote.second});
}

void WorkspaceAgents::noteWorking()
{
    const bool remote = !remoteTurns().isEmpty();
    // (Its notification follows the turns, their questions too: AppController asks remoteWork().)
    Q_EMIT remoteWorkChanged();
    if (remote == m_remoteWorking)
        return;
    m_remoteWorking = remote;
    Q_EMIT remoteWorkingChanged();
}

QStringList WorkspaceAgents::remoteTurns() const
{
    QStringList out = m_recovering.keys();
    for (auto it = m_turns.cbegin(); it != m_turns.cend(); ++it) {
        if (const AgentConfig *a = config(it.value()); a && a->isRemote())
            out << it.key();
    }
    out.sort();
    return out;
}

WorkspaceAgents::RemoteWork WorkspaceAgents::remoteWork() const
{
    RemoteWork work;
    const QStringList paths = remoteTurns();
    if (paths.isEmpty())
        return work;
    QStringList conversations;
    QString asked;
    int waiting = 0;
    for (const QString &path : paths) {
        conversations << QFileInfo(path).completeBaseName();
        if (const auto q = m_questions.constFind(path); q != m_questions.cend()) {
            ++waiting;
            if (asked.isEmpty())
                asked = q->text.section(u'\n', 0, 0);
        }
    }
    work.waiting = waiting == paths.size();
    const QString first = paths.first();
    const AgentConfig *agent =
            config(m_recovering.contains(first) ? m_recovering.value(first).agent : m_turns.value(first));
    const QString name = agent ? agent->name : tr("The AI agent");
    const QString host = agent ? (agent->host.isEmpty() ? QUrl(agent->url).host() : agent->host) : QString();
    if (!asked.isEmpty())
        work.title = asked;
    else if (paths.size() == 1)
        work.title = tr("%1 is answering…").arg(name);
    else
        work.title = tr("%n AI agents are answering…", nullptr, int(paths.size()));
    work.text = paths.size() == 1 && !host.isEmpty() ? tr("On %1 · %2").arg(host, conversations.first())
                                                     : conversations.join(u" · "_s);
    return work;
}

void WorkspaceAgents::stop(const QString &path)
{
    if (m_recovering.contains(path)) {
        const Recovery r = m_recovering.take(path);
        clearQuestion(path);
        noteWorking();
        if (const AgentConfig *a = config(r.agent); a && a->isRemote())
            acp::cancelRemoteTurn(transport(), QUrl(a->url), a->token, r.session);
        store(path, Stored{r.agent, r.session, r.seen});
        return;
    }
    if (std::optional<Stored> record = stored(path); record && record->pending > 0) {
        record->pending = 0;
        store(path, record);
    }
    m_released.removeIf([&path](const auto &entry) { return entry.value().first == path; });
    settleChanges(path);
    const QString id = m_turns.take(path);
    m_ownTurns.remove(path);
    m_remoteTurns.remove(path);
    noteWorking();
    m_activityPending.remove(path);
    clearQuestion(path);
    if (Process *p = m_processes.value(id)) {
        p->client->cancel(path);
        endTerminals(id, path); // (its commands end with it, whatever the agent does)
    }
    followRename(path);
}

bool WorkspaceAgents::running(const QString &path) const
{
    return m_turns.contains(path) || m_recovering.contains(path);
}

// ---- a turn on another computer this device lost the stream of ------------------------------------------

QStringList WorkspaceAgents::recoverable() const
{
    QStringList out;
    LocalStore *local = m_workspace->vault() ? m_workspace->vault()->store() : nullptr;
    if (!local)
        return out;
    const QJsonObject all = local->get(StoreKey).toObject();
    for (auto it = all.constBegin(); it != all.constEnd(); ++it) {
        const QString path = it.key();
        const int pending = it.value().toObject().value(u"pending"_s).toInt();
        if (pending <= 0 || running(path))
            continue;
        const AgentConfig *agent = config(it.value().toObject().value(u"agent"_s).toString());
        if (!agent || !agent->isRemote() || !runs(*agent) || !m_workspace->exists(path))
            continue;
        // Only while the conversation still waits for that answer: nothing written after it.
        bool ok = false;
        const chat::Conversation c = chat::parse(m_workspace->read(path, &ok));
        if (ok && c.messages.size() == pending && c.messages.last().role == chat::Role::User)
            out << path;
    }
    return out;
}

void WorkspaceAgents::recover(const QString &path)
{
    const std::optional<Stored> record = stored(path);
    const AgentConfig *agent = record ? config(record->agent) : nullptr;
    if (!record || record->pending <= 0 || !agent || !agent->isRemote() || running(path))
        return;
    m_recovering.insert(path, Recovery{record->agent, record->session, record->seen, record->turn});
    noteWorking();
    qCInfo(logging::lcApp, "AI agent %s: asking %s how the turn of %s went", qUtf8Printable(agent->name),
           qUtf8Printable(agent->host), qUtf8Printable(path));
    Q_EMIT recovering(path);
    Q_EMIT status(path, tr("%1 is still working on %2…").arg(agent->name, agent->host));
    pollRecovery(path);
}

void WorkspaceAgents::pollRecovery(const QString &path)
{
    const auto it = m_recovering.constFind(path);
    if (it == m_recovering.cend())
        return;
    const AgentConfig *agent = config(it->agent);
    if (!agent || !agent->isRemote()) {
        const Recovery r = m_recovering.take(path);
        noteWorking();
        store(path, Stored{r.agent, r.session, r.seen});
        Q_EMIT failed(path, tr("The AI agent is not set up on this device any more."));
        return;
    }
    const std::weak_ptr<bool> alive = m_alive;
    const QString session = it->session;
    acp::fetchRemoteTurn(transport(), QUrl(agent->url), agent->token, session, acp::RemoteWaitSeconds,
                         [this, alive, path, session](const acp::RemoteTurn &turn, const acp::RemoteError &error) {
                             if (alive.expired())
                                 return;
                             const auto found = m_recovering.constFind(path);
                             if (found == m_recovering.cend() || found->session != session)
                                 return; // (stopped meanwhile)
                             recovered(path, turn, error);
                         });
}

void WorkspaceAgents::recovered(const QString &path, const acp::RemoteTurn &turn, const acp::RemoteError &error)
{
    Recovery &r = m_recovering[path];
    const AgentConfig *agent = config(r.agent);
    const QString name = agent ? agent->name : r.agent;
    const QString host = agent ? agent->host : QString();
    const auto end = [this, &path](const Recovery &done, int seen) {
        m_recovering.remove(path);
        clearQuestion(path);
        noteWorking();
        store(path, Stored{done.agent, done.session, seen, 0});
    };
    if (error.failed()) {
        if (error.kind == acp::RemoteError::Kind::Network || error.kind == acp::RemoteError::Kind::Server) {
            // Tried again a while (as a stream is: 1, 2, 5, 10, 30 s …), 15 minutes at most.
            const qint64 t = QDateTime::currentMSecsSinceEpoch();
            if (r.failingSince < 0)
                r.failingSince = t;
            if (t - r.failingSince < 15 * 60 * 1000) {
                static constexpr int Delays[] = {1000, 2000, 5000, 10000, 30000};
                const int delay = Delays[std::min<int>(r.failures++, int(std::size(Delays)) - 1)];
                const std::weak_ptr<bool> alive = m_alive;
                const QString session = r.session;
                QTimer::singleShot(delay, this, [this, alive, path, session] {
                    if (!alive.expired() && m_recovering.value(path).session == session)
                        pollRecovery(path);
                });
                return;
            }
        }
        const Recovery done = r;
        end(done, done.seen);
        if (error.kind == acp::RemoteError::Kind::Refused && error.status == 404)
            Q_EMIT failed(path,
                          tr("The answer of %1 was lost: %2 does not know the turn (it was started again meanwhile, or "
                             "Brulion was ended before the question was sent). Ask again.")
                                  .arg(name, host));
        else if (error.kind == acp::RemoteError::Kind::Unauthorized)
            Q_EMIT failed(path,
                          tr("The AI agent “%1” stopped: %2.")
                                  .arg(name, remoteEndText(host, acp::RemoteStream::End::Unauthorized, QString())));
        else
            Q_EMIT failed(path, tr("The answer of %1 could not be fetched from %2: %3")
                                        .arg(name, host, remoteErrorText(agent ? agent->url : host, error)));
        return;
    }
    r.failures = 0;
    r.failingSince = -1;
    // (A thread's turn: the checkpoint that computer took before it, which this device missed.)
    if (!turn.checkpoint.isEmpty() && (r.turn.isEmpty() || turn.id == r.turn) && r.checkpoint != turn.checkpoint) {
        r.checkpoint = turn.checkpoint;
        Q_EMIT checkpointMade(path, turn.checkpoint, turn.checkpointAt);
    }
    if (!r.turn.isEmpty() && turn.id != r.turn) {
        // The computer's last turn of the session is another one: the question never reached it
        // (this device was gone before it was sent).
        const Recovery done = r;
        end(done, done.seen);
        Q_EMIT failed(path, tr("%1 on %2 did not get the question: Brulion was ended before it was sent. Ask again.")
                                    .arg(name, host));
        return;
    }
    if (turn.state == acp::RemoteTurn::State::Running) {
        // A question the agent asked meanwhile waits there for this device: the conversation's
        // question, answered there (answer()). (An older computer keeps none: it answers it
        // "cancelled".)
        const std::optional<acp::Permission> permission = turn.question.isEmpty() || turn.question.id == r.answered
                                                                  ? std::nullopt
                                                                  : acp::readPermission(turn.question.request, {});
        if (permission) {
            Question q = permissionQuestion(name, *permission);
            q.remote = turn.question.id;
            const auto shown = m_questions.constFind(path);
            if (shown == m_questions.cend() || shown->remote != q.remote) {
                setQuestion(path, q);
                Q_EMIT status(path, tr("%1 on %2 waits for your answer…").arg(name, host));
            }
        } else {
            if (const auto shown = m_questions.constFind(path); shown != m_questions.cend() && !shown->remote.isEmpty())
                clearQuestion(path); // (answered: here, or by the time limit there)
            Q_EMIT status(path, turn.asking && turn.question.isEmpty() && r.answered.isEmpty()
                                        ? tr("%1 is still working on %2 (a question it asked meanwhile is "
                                             "answered “cancelled”)…")
                                                  .arg(name, host)
                                        : tr("%1 is still working on %2…").arg(name, host));
        }
        pollRecovery(path);
        return;
    }
    const Recovery done = r;
    if (turn.state == acp::RemoteTurn::State::Failed) {
        end(done, done.seen);
        Q_EMIT failed(path, turn.error.isEmpty() ? tr("The AI agent “%1” stopped.").arg(name)
                                                 : tr("The AI agent “%1” stopped: %2.").arg(name, turn.error));
        return;
    }
    if (turn.stopReason == u"cancelled" && turn.text.trimmed().isEmpty()) {
        end(done, done.seen);
        Q_EMIT failed(path, tr("%1 stopped on %2 without an answer: a question it asked got no answer from this "
                               "device in time. Ask again.")
                                    .arg(name, host));
        return;
    }
    QString answer = turn.text;
    if (answer.trimmed().isEmpty()) {
        // (The computer keeps only the calls' titles: other steps of an unknown kind.)
        QList<ToolStep> steps;
        for (qsizetype i = 0; i < turn.tools.size(); ++i)
            steps.append({QString(), u"completed"_s});
        answer = toolsAnswer(steps, turn.tools);
    }
    qCInfo(logging::lcApp, "AI agent %s: the answer of %s fetched from %s", qUtf8Printable(name), qUtf8Printable(path),
           qUtf8Printable(host));
    end(done, done.seen + 2);
    Q_EMIT answered(path, answer);
}

QString WorkspaceAgents::questionText(const QString &path) const
{
    return m_questions.value(path).text;
}

QStringList WorkspaceAgents::questionOptions(const QString &path) const
{
    return m_questions.value(path).options;
}

QVariantMap WorkspaceAgents::questionDiff(const QString &path) const
{
    const acp::Diff diff = m_questions.value(path).diff;
    if (diff.path.isEmpty())
        return {};
    return {{u"path"_s, diff.path}, {u"oldText"_s, diff.oldText}, {u"newText"_s, diff.newText}};
}

void WorkspaceAgents::answer(const QString &path, const QString &option)
{
    const auto it = m_questions.constFind(path);
    if (it == m_questions.cend())
        return;
    const Question q = *it;
    const qsizetype index = q.options.indexOf(option);
    if (index < 0)
        return;
    clearQuestion(path);
    if (m_recovering.contains(path)) {
        if (!q.remote.isEmpty())
            answerRecovered(path, q, q.ids.at(index));
        return;
    }
    Process *p = m_processes.value(m_turns.value(path));
    if (!p)
        return;
    if (!q.signIn) {
        p->client->answer(path, q.ids.at(index));
        return;
    }
    if (q.ids.at(index).isEmpty()) { // Cancel
        const QString name = p->config.name;
        p->client->cancel(path);
        finish(path);
        Q_EMIT failed(path, tr("Not signed in to %1.").arg(name));
        return;
    }
    Q_EMIT status(path, tr("Signing in to %1…").arg(p->config.name));
    p->client->authenticate(path, q.ids.at(index));
}

WorkspaceAgents::Question WorkspaceAgents::permissionQuestion(const QString &name, const acp::Permission &permission)
{
    Question q;
    q.text = permission.title.isEmpty() ? tr("%1 asks for your permission.").arg(name)
                                        : tr("%1 asks: %2").arg(name, permission.title);
    if (!permission.details.isEmpty())
        q.text += u'\n' + permission.details;
    for (const acp::PermissionOption &o : permission.options) {
        q.options << o.name;
        q.ids << o.id;
    }
    if (!permission.diffs.isEmpty())
        q.diff = permission.diffs.first();
    q.plan = permission.plan;
    return q;
}

void WorkspaceAgents::answerRecovered(const QString &path, const Question &q, const QString &optionId)
{
    Recovery &r = m_recovering[path];
    const AgentConfig *agent = config(r.agent);
    if (!agent || !agent->isRemote())
        return;
    r.answered = q.remote;
    const QString name = agent->name;
    const QString host = agent->host;
    Q_EMIT status(path, tr("%1 is still working on %2…").arg(name, host));
    const std::weak_ptr<bool> alive = m_alive;
    const QString session = r.session;
    acp::answerRemoteQuestion(
            transport(), QUrl(agent->url), agent->token, session, q.remote, optionId,
            [this, alive, path, session, q, name, host](const acp::RemoteTurn &, const acp::RemoteError &error) {
                if (alive.expired() || m_recovering.value(path).session != session || !error.failed())
                    return; // (the turn's poll tells how it goes on)
                qCInfo(logging::lcApp, "AI agent %s: the answer to its question did not reach %s: %s",
                       qUtf8Printable(name), qUtf8Printable(host), qUtf8Printable(error.detail));
                if (error.kind == acp::RemoteError::Kind::Refused && error.status == 404)
                    return; // (it waits no more there: answered "cancelled" — the turn says how it ended)
                // Not sent (the network): asked again, for another try.
                m_recovering[path].answered.clear();
                setQuestion(path, q);
                Q_EMIT status(path, tr("Your answer did not reach %1: answer again.").arg(host));
            });
}

void WorkspaceAgents::setQuestion(const QString &path, const Question &question)
{
    if (!m_turns.contains(path) && !m_recovering.contains(path))
        return;
    m_questions.insert(path, question);
    Q_EMIT questionChanged(path);
    if (m_remoteWorking)
        Q_EMIT remoteWorkChanged();
}

void WorkspaceAgents::clearQuestion(const QString &path)
{
    if (!m_questions.remove(path))
        return;
    Q_EMIT questionChanged(path);
    if (m_remoteWorking)
        Q_EMIT remoteWorkChanged();
}

void WorkspaceAgents::finish(const QString &path)
{
    settleChanges(path);
    m_remoteTurns.remove(path);
    m_released.removeIf([&path](const auto &entry) { return entry.value().first == path; });
    m_turns.remove(path);
    m_ownTurns.remove(path);
    m_seen.remove(path);
    noteWorking();
    m_activityPending.remove(path);
    clearQuestion(path);
    followRename(path);
}

void WorkspaceAgents::followRename(const QString &path)
{
    const QString to = m_renamedDuringTurn.take(path);
    if (to.isEmpty() || to == path)
        return;
    // (acp::Client finds a session by its own serial: a stopped turn's answer still on its way
    // ends the session's turn under the new name, so the next one goes on in that session.)
    for (Process *p : std::as_const(m_processes))
        p->client->rename(path, to);
    if (const std::optional<Stored> entry = stored(path)) {
        store(path, std::nullopt);
        store(to, entry);
    }
}

QString WorkspaceAgents::failureText(const QString &name, const acp::Failure &failure) const
{
    switch (failure.kind) {
    case acp::Failure::Kind::Closed:
        return failure.detail.isEmpty() ? tr("The AI agent “%1” stopped.").arg(name)
                                        : tr("The AI agent “%1” stopped: %2.").arg(name, failure.detail);
    case acp::Failure::Kind::Version:
        return tr("The AI agent “%1” speaks version %2 of the Agent Client Protocol, Brulion version %3.")
                .arg(name, failure.detail)
                .arg(acp::ProtocolVersion);
    case acp::Failure::Kind::Error:
        return failure.detail.isEmpty() ? tr("The AI agent “%1” failed.").arg(name)
                                        : tr("The AI agent “%1” failed: %2").arg(name, failure.detail);
    case acp::Failure::Kind::Refusal:
        return tr("The AI agent “%1” refused to answer.").arg(name);
    case acp::Failure::Kind::Empty:
        return tr("The AI agent “%1” gave no answer (%2).").arg(name, failure.detail);
    case acp::Failure::Kind::Malformed:
        return tr("The AI agent “%1” answered in a way Brulion does not understand: %2").arg(name, failure.detail);
    }
    return {};
}

// ---- what a turn and a session show -------------------------------------------------------------------

QString WorkspaceAgents::plainOutput(const QString &text)
{
    // (Claude Code's agent sends a command's output as Markdown: one fenced block, "```console".)
    const QString t = text.trimmed();
    if (!t.startsWith(u"```"_s) || !t.endsWith(u"```"_s) || t.size() < 6)
        return text;
    const qsizetype firstEnd = t.indexOf(u'\n');
    const qsizetype lastStart = t.lastIndexOf(u'\n');
    if (firstEnd < 0 || lastStart <= firstEnd || t.mid(lastStart + 1).trimmed() != u"```"_s)
        return text;
    const QString inner = t.mid(firstEnd + 1, lastStart - firstEnd - 1);
    // (Only one block: a fence inside means it was more than that.)
    return inner.contains(u"\n```"_s) || inner.startsWith(u"```"_s) ? text : inner;
}

QVariantList WorkspaceAgents::tools(const QString &path) const
{
    QVariantList out;
    const Process *p = m_processes.value(m_turns.value(path));
    const acp::TurnState *turn = p ? p->client->turn(path) : nullptr;
    if (!turn)
        return out;
    for (const acp::ToolCall &t : turn->tools) {
        QString output = plainOutput(t.output);
        const Terminal *term = m_terminals.value(t.terminal);
        if (term || m_released.contains(t.terminal)) {
            const QByteArray bytes = term ? term->output : m_released.value(t.terminal).second;
            output = QString::fromUtf8(keepLast(bytes, acp::MaxToolOutputChars)).trimmed();
            if (bytes.size() > acp::MaxToolOutputChars)
                output.prepend(u'…');
        }
        out.append(QVariantMap{{u"title"_s, t.title.isEmpty() ? t.kind : t.title},
                               {u"status"_s, t.status},
                               {u"kind"_s, t.kind},
                               {u"output"_s, output},
                               {u"diffPath"_s, t.diff ? t.diff->path : QString()},
                               {u"diffOld"_s, t.diff ? t.diff->oldText : QString()},
                               {u"diffNew"_s, t.diff ? t.diff->newText : QString()},
                               {u"paths"_s, t.paths}});
    }
    return out;
}

QVariantList WorkspaceAgents::plan(const QString &path) const
{
    QVariantList out;
    const Process *p = m_processes.value(m_turns.value(path));
    const acp::TurnState *turn = p ? p->client->turn(path) : nullptr;
    if (!turn)
        return out;
    for (const acp::PlanEntry &e : turn->plan)
        out.append(QVariantMap{{u"content"_s, e.content}, {u"status"_s, e.status}, {u"priority"_s, e.priority}});
    return out;
}

QVariantList WorkspaceAgents::options(const QString &path, const QString &partner) const
{
    QVariantList out;
    const QString id = partner.trimmed().mid(Prefix.size());
    const AgentConfig *agent = config(id);
    if (!agent)
        return out;
    QList<acp::ConfigOption> options;
    const Process *p = m_processes.value(id);
    if (p && !path.isEmpty() && p->client->hasSession(path)) {
        options = p->client->session(path).options;
    } else {
        // Before a session: the options the agent's last one offered, as they will be set.
        options = optionsOf(agent->known);
        for (acp::ConfigOption &o : options) {
            if (agent->options.contains(o.id))
                o.current = agent->options.value(o.id);
        }
    }
    for (const acp::ConfigOption &o : std::as_const(options))
        out.append(agentOptionRow(o));
    return out;
}

void WorkspaceAgents::setOption(const QString &path, const QString &partner, const QString &option, const QString &value)
{
    const QString id = partner.trimmed().mid(Prefix.size());
    const auto it = std::ranges::find_if(m_agents, [&id](const AgentConfig &a) { return a.id == id; });
    if (it == m_agents.end())
        return;
    // A bool or a choice's value, as the option is.
    bool boolean = false;
    for (const QVariant &row : options(path, partner)) {
        const QVariantMap o = row.toMap();
        if (o.value(u"id"_s).toString() == option)
            boolean = o.value(u"boolean"_s).toBool();
    }
    const QJsonValue v = boolean ? QJsonValue(value == u"true") : QJsonValue(value);
    it->options.insert(option, v);
    if (Process *p = m_processes.value(id); p && !path.isEmpty())
        p->client->setOption(path, option, v);
    Q_EMIT remembered(id, it->options, it->known);
    Q_EMIT sessionChanged(path);
}

QVariantList WorkspaceAgents::commands(const QString &path, const QString &partner) const
{
    QVariantList out;
    const QString id = partner.trimmed().mid(Prefix.size());
    const Process *p = m_processes.value(id);
    if (p && !path.isEmpty() && p->client->hasSession(path)) {
        for (const acp::Command &c : p->client->session(path).commands)
            out.append(QVariantMap{{u"name"_s, c.name}, {u"description"_s, c.description}, {u"hint"_s, c.hint}});
        return out;
    }
    for (const QJsonValue &v : m_commands.value(id))
        out.append(v.toObject().toVariantMap());
    return out;
}

QString WorkspaceAgents::usage(const QString &path) const
{
    for (const Process *p : m_processes) {
        if (!path.isEmpty() && p->client->hasSession(path))
            return usageText(p->client->session(path).usage);
    }
    return {};
}

void WorkspaceAgents::learn(const QString &agent, const QString &key)
{
    const Process *p = m_processes.value(agent);
    const auto it = std::ranges::find_if(m_agents, [&agent](const AgentConfig &a) { return a.id == agent; });
    if (!p || it == m_agents.end())
        return;
    const acp::SessionInfo info = p->client->session(key);
    QJsonArray commands;
    for (const acp::Command &c : info.commands)
        commands.append(QJsonObject{{u"name"_s, c.name}, {u"description"_s, c.description}, {u"hint"_s, c.hint}});
    if (!commands.isEmpty())
        m_commands.insert(agent, commands);
    QJsonArray known;
    for (const acp::ConfigOption &o : info.options)
        known.append(o.toJson());
    if (known.isEmpty() || known == it->known)
        return;
    it->known = known;
    Q_EMIT remembered(agent, it->options, it->known);
}

void WorkspaceAgents::check(const QString &id)
{
    const AgentConfig *agent = config(id);
    if (!agent || !runs(*agent) || (!agent->isRemote() && splitCommand(agent->command).isEmpty())) {
        Q_EMIT checked(id, false, tr("The AI agent “%1” has no command: set it in Settings → AI → AI agents.")
                                          .arg(agent ? agent->name : id));
        return;
    }
    if (!agent->isRemote() && m_workspace->rootPath().isEmpty()) {
        Q_EMIT checked(id, false, tr("Open a notebook first: the agent works in its folder."));
        return;
    }
    Process *p = processFor(*agent);
    if (!p) {
        Q_EMIT checked(id, false, tr("The AI agent “%1” stopped.").arg(agent->name));
        return;
    }
    m_checks.insert(id, CheckKey);
    p->client->forget(CheckKey);
    if (!p->client->open(CheckKey, baseInput(*agent, p))) {
        m_checks.remove(id);
        Q_EMIT checked(id, false, tr("The AI agent “%1” stopped.").arg(agent->name));
    }
}

// ---- an agent on another computer: pairing ---------------------------------------------------------------

void WorkspaceAgents::pair(const QString &address, const QString &code, const QString &only)
{
    const QUrl base = acp::normalizeRemoteBase(address);
    if (!base.isValid() || base.isEmpty()) {
        Q_EMIT paired(
                false,
                tr("“%1” is no address of a computer: type it as the computer shows it (https://agent.example.com).")
                        .arg(address.trimmed()),
                {});
        return;
    }
    if (!remoteAvailable()) {
        Q_EMIT paired(false, tr("An AI agent on another computer cannot be reached from here."), {});
        return;
    }
    const QString shown = base.toString();
    QPointer<WorkspaceAgents> self(this);
    // The agents of that computer, with this device's token for it (`only`: just that one).
    const auto added = [self, base, shown, only](const QString &token) {
        acp::fetchRemoteInfo(
                self->transport(), base, token,
                [self, base, shown, token, only](const acp::RemoteInfo &info, const acp::RemoteError &e) {
                    if (!self)
                        return;
                    if (e.failed()) {
                        Q_EMIT self->paired(false, remoteErrorText(shown, e), {});
                        return;
                    }
                    if (info.agents.isEmpty()) {
                        Q_EMIT self->paired(false, tr("%1 offers no agent: start acp serve there with --agent.").arg(shown),
                                            {});
                        return;
                    }
                    const QString host = info.host.isEmpty() ? base.host() : info.host;
                    QList<AgentConfig> agents;
                    QStringList names;
                    for (const acp::RemoteAgent &a : info.agents) {
                        if (!only.isEmpty() && a.id != only)
                            continue;
                        AgentConfig c;
                        c.name = a.name;
                        c.command = a.command;
                        c.tools = info.tools;
                        c.url = base.toString();
                        c.remote = a.id;
                        c.host = host;
                        c.root = info.root;
                        c.token = token;
                        agents << c;
                        names << a.name;
                    }
                    if (agents.isEmpty()) {
                        Q_EMIT self->paired(false, tr("%1 no longer offers that agent.").arg(host), {});
                        return;
                    }
                    qCInfo(logging::lcApp, "AI agents: paired with %s (%s): %s", qUtf8Printable(host),
                           qUtf8Printable(shown), qUtf8Printable(names.join(u", "_s)));
                    Q_EMIT self->paired(true, tr("Paired with %1: %2.").arg(host, names.join(u", "_s)), agents);
                });
    };
    // Paired with that computer already (another of its agents is here): its token again.
    if (code.trimmed().isEmpty()) {
        for (const AgentConfig &a : std::as_const(m_agents)) {
            if (a.isRemote() && !a.token.isEmpty() && acp::normalizeRemoteBase(a.url) == base) {
                added(a.token);
                return;
            }
        }
    }
    // Without a code the computer judges this device by who it is in their tailnet (`acp serve
    // --tailscale`): its own user's pairs at once, any other is asked for the code.
    acp::pairRemote(transport(), base, code, deviceName(),
                    [self, shown, code, added](const acp::RemotePairing &pairing, const acp::RemoteError &error) {
                        if (!self)
                            return;
                        if (error.failed()) {
                            const bool needsCode = code.trimmed().isEmpty() && error.kind == acp::RemoteError::Kind::Refused
                                                   && (error.code == u"code_needed" || error.code == u"bad_request");
                            if (needsCode) {
                                qCInfo(logging::lcApp, "AI agents: %s asks for its pairing code (%s)",
                                       qUtf8Printable(shown), qUtf8Printable(error.detail));
                                Q_EMIT self->codeNeeded(shown);
                                Q_EMIT self->paired(false, QString(), {});
                                return;
                            }
                            Q_EMIT self->paired(false, remoteErrorText(shown, error), {});
                            return;
                        }
                        added(pairing.token);
                    });
}

// ---- what the agent asks of the app: files, terminals ----------------------------------------------------

void WorkspaceAgents::handle(Process *p, const QString &key, const QJsonValue &id, const QString &method,
                             const QJsonObject &params)
{
    if (method == u"fs/read_text_file")
        readFile(p->client, key, id, params);
    else if (method == u"fs/write_text_file")
        writeFile(p->client, key, id, params);
    else if (method.startsWith(u"terminal/"_s))
        terminalRequest(p, key, id, method, params);
    else
        p->client->respondError(id, acp::MethodNotFound, u"Method not found: %1"_s.arg(method));
}

QString WorkspaceAgents::notebookPath(const QString &file) const
{
    const QString root = QDir::cleanPath(QDir(m_workspace->rootPath()).absolutePath());
    if (root.isEmpty() || file.isEmpty())
        return {};
    const QString full = QDir::cleanPath(QDir(root).absoluteFilePath(file));
    if (!full.startsWith(root + u'/'))
        return {};
    // (A link out of the notebook is outside it too.)
    const QString canonicalRoot = QFileInfo(root).canonicalFilePath();
    QFileInfo info(full);
    while (!info.exists() && info.absolutePath() != info.absoluteFilePath())
        info = QFileInfo(info.absolutePath());
    const QString real = info.canonicalFilePath();
    if (!canonicalRoot.isEmpty() && !real.isEmpty() && real != canonicalRoot && !real.startsWith(canonicalRoot + u'/'))
        return {};
    return full.mid(root.size() + 1);
}

WorkspaceAgents::CodePlace WorkspaceAgents::codePlace(const QString &path) const
{
    CodePlace place;
    bool ok = false;
    const QString content = path.isEmpty() ? QString() : m_workspace->read(path, &ok);
    const chat::Conversation c = path.isEmpty() ? chat::Conversation{} : chat::parse(content);
    if (!ok || c.project.isEmpty())
        return place;
    const CodeProjects *projects = m_workspace->projects();
    place.project = c.project;
    place.pullRequest = markdown::parseFrontmatter(content).data.value(u"pr"_s).toString().simplified().left(200);
    place.name = projects->contains(c.project) ? projects->nameOf(c.project) : c.project;
    place.branch = c.worktree.isEmpty() ? QString() : c.branch;
    place.scratch = projects->isScratch(c.project);
    place.partner = c.partner;
    place.thread = acp::projectSlug(paths::pageTitle(path)).left(60); // ("2026-11-29-hejo": its date and name)
    // A project of another computer: its folder (or the worktree) there, never looked for here.
    if (projects->isRemote(c.project)) {
        const std::optional<RemoteProjects::Project> r = m_remoteProjects->find(c.project);
        place.remote = true;
        place.url = r->url;
        place.host = r->host;
        place.worktree = c.worktree.isEmpty() ? QString() : QDir::cleanPath(c.worktree);
        place.folder = place.worktree.isEmpty() ? QDir::cleanPath(r->path) : place.worktree;
        return place;
    }
    place.folder = !c.worktree.isEmpty() ? c.worktree : projects->folderOf(c.project);
    if (place.folder.isEmpty())
        place.error = tr("The project “%1” is not on this device: add its folder in Code mode.").arg(c.project);
    else if (!QFileInfo(place.folder).isDir())
        place.error = tr("The folder %1 of this thread is not there any more.").arg(place.folder);
    else
        place.folder = QDir::cleanPath(QFileInfo(place.folder).absoluteFilePath());
    return place;
}

const AgentConfig *WorkspaceAgents::threadPartner(CodePlace &code, const QString &asked) const
{
    const AgentConfig *agent = code.project.isEmpty() ? config(asked) : threadAgent(code, asked);
    placeScratchOn(code, agent);
    return agent;
}

std::optional<WorkspaceAgents::RemoteTerminalTarget> WorkspaceAgents::remoteTerminalOf(const QString &path) const
{
    CodePlace code = codePlace(path);
    if (code.project.isEmpty())
        return std::nullopt;
    // (The thread's partner decides where one without a project works, as run() does.)
    const AgentConfig *agent = threadPartner(code, code.partner.trimmed().mid(Prefix.size()));
    if (!code.remote || !agent || agent->token.isEmpty())
        return std::nullopt;
    const acp::CodeSession there = codeSessionOf(code);
    return RemoteTerminalTarget{
            acp::normalizeRemoteBase(agent->url), agent->token, there.project, there.worktree, code.host, there.thread};
}

bool WorkspaceAgents::runsHere(const QString &path, const QString &partner) const
{
    CodePlace code = codePlace(path);
    threadPartner(code, partner.trimmed().mid(Prefix.size()));
    return !code.remote;
}

void WorkspaceAgents::placeScratchOn(CodePlace &code, const AgentConfig *agent)
{
    if (!code.scratch || !agent || !agent->isRemote())
        return;
    code.remote = true;
    code.url = acp::normalizeRemoteBase(agent->url).toString();
    code.host = agent->host.isEmpty() ? QUrl(agent->url).host() : agent->host;
    code.folder.clear();
    code.worktree.clear();
    code.branch.clear();
    code.error.clear();
}

QString WorkspaceAgents::noLocalAgentMessage() const
{
    // (Said as this device is: a phone runs no agents of its own.)
    return available() ? tr("A thread of a project runs with an AI agent of this computer: choose one of them.")
                       : tr("This project's folder is on this device, where AI agents do not run: open "
                            "it on a computer, or add its folder there and share that computer's agents.");
}

QString WorkspaceAgents::hostRefusal(const CodePlace &code, const QStringList &hostFeatures)
{
    // A computer whose server runs no threads — an older one — would let the agent work in its
    // notebook instead: refused. Before its stream started, its projects' list said it does. Nor
    // does an older one make a thread without a project its folder.
    if (code.scratch)
        return hostFeatures.contains(QString(acp::ScratchFeature))
                       ? QString()
                       : tr("%1 runs no threads without a project yet: update Brulion there, and share its agents "
                            "again — or start the thread in a project of %1.")
                                 .arg(code.host);
    return hostFeatures.contains(QString(acp::CodeFeature))
                   ? QString()
                   : tr("%1 runs no threads of Code mode: update Brulion there, and share its agents again.")
                             .arg(code.host);
}

acp::CodeSession WorkspaceAgents::codeSessionOf(const CodePlace &code) const
{
    // The project's id there: another computer's of the same id is "<id>~<computer>" here.
    if (code.scratch)
        return acp::CodeSession{QString(acp::ScratchProject), {}, {}, code.thread};
    return acp::CodeSession{m_remoteProjects->remoteIdOf(code.project), code.worktree, code.branch};
}

const AgentConfig *WorkspaceAgents::threadAgent(const CodePlace &code, const QString &id) const
{
    // Where the project is decides: this device's agents for one of its own, that computer's for one
    // of another computer; a thread without a project, any (this device's first, where they run).
    const auto fits = [&code](const AgentConfig &a) {
        return code.scratch
               || (code.remote ? a.isRemote() && acp::normalizeRemoteBase(a.url).toString() == code.url
                               : !a.isRemote());
    };
    const AgentConfig *named = config(id);
    if (named && fits(*named) && runs(*named))
        return named;
    // The same agent of the other side: its id there (an agent paired from a computer keeps it as
    // `remote`; the app names it "<computer>-<id>") …
    const QString there = named && named->isRemote() ? named->remote : id;
    for (const AgentConfig &a : m_agents) {
        if (!fits(a) || !runs(a))
            continue;
        if (code.remote ? a.remote == there || there.endsWith(u'-' + a.remote) : a.id == there || there.endsWith(u'-' + a.id))
            return &a;
    }
    // … else the first one there.
    for (const AgentConfig &a : m_agents) {
        if (fits(a) && runs(a) && (a.isRemote() || !splitCommand(a.command).isEmpty()))
            return &a;
    }
    return nullptr;
}

QString WorkspaceAgents::threadPartnerFor(const QString &project, const QString &partner) const
{
    CodePlace code;
    code.project = project;
    const CodeProjects *projects = m_workspace->projects();
    if (projects->isRemote(project)) {
        code.remote = true;
        code.url = m_remoteProjects->find(project)->url;
    }
    const AgentConfig *a = threadAgent(code, partner.trimmed().mid(Prefix.size()));
    return a ? QString(Prefix + a->id) : QString();
}

QString WorkspaceAgents::codeFile(const QString &folder, const QString &file)
{
    if (file.isEmpty() || folder.isEmpty())
        return {};
    return QDir::cleanPath(QDir::isAbsolutePath(file) ? file : QDir(folder).absoluteFilePath(file));
}

QString WorkspaceAgents::codeContext(const QString &name, const QString &folder, const QString &branch, bool app,
                                     bool chat, const QString &pullRequest)
{
    QStringList lines;
    lines << u"You are working on the software project \"%1\" in the folder %2, for the user of Brulion's Code "
             u"mode (a desktop app for coding agents, like T3 Code)."_s.arg(name, folder);
    if (!branch.isEmpty())
        lines << u"That folder is a git worktree of its own on the branch \"%1\": commit there; the user merges it or "
                 u"opens a pull request from the app."_s.arg(branch);
    if (!pullRequest.isEmpty())
        lines << u"The branch checked out there is that of the pull request %1: the user wants you to work on it (review "
                 u"it, fix it, finish it); its commits go to that pull request when pushed."_s.arg(pullRequest);
    lines << u"The user sees the project's changes as a git diff after each of your turns and can revert a turn, "
             u"commit, push and open a pull request in the app."_s;
    if (app)
        lines << u"Its brulion_app_* tools let you see and change the running Brulion app live; change only what "
                 u"the user asks for."_s;
    if (chat)
        lines << u"Its brulion_app_chat_* tools reach the app's other AI partners: brulion_app_chat_start gives one a "
                 u"task as a sub-conversation of this thread (a second opinion, a review) and brulion_app_chat_wait "
                 u"returns its answer (with wake true, end your turn instead: its end comes back as a message starting "
                 u"with \"↩\"). A token, a password or a key only the user can give: brulion_app_chat_request_secret "
                 u"(a private card in the app) — never in the chat. When the user asks to be told of something (\"let "
                 u"me know when the tests pass\"), brulion_app_chat_notify shows them a notification on their device; "
                 u"a click opens this thread."_s;
    lines << u"Answer in Markdown, in the language of the user's message; keep the chat short and put the work into "
             u"the project."_s;
    return lines.join(u'\n');
}

void WorkspaceAgents::readFile(acp::Client *client, const QString &key, const QJsonValue &id, const QJsonObject &params)
{
    // A thread of Code mode reads the project's files (and any other the agent names: it runs with
    // the user's rights anyway — its own permissions decide).
    if (const CodePlace code = codePlace(key); !code.project.isEmpty()) {
        const QString file = codeFile(code.folder, params.value(u"path"_s).toString());
        QFile f(file);
        if (file.isEmpty() || !f.open(QIODevice::ReadOnly)) {
            client->respondError(id, acp::ResourceNotFound, u"No such file: %1"_s.arg(file));
            return;
        }
        const QString text = QString::fromUtf8(f.readAll());
        client->respond(id, QJsonObject{{u"content"_s, lines(text, params.value(u"line"_s).toInt(),
                                                             params.value(u"limit"_s).toInt())}});
        return;
    }
    const QString path = notebookPath(params.value(u"path"_s).toString());
    if (path.isEmpty()) {
        client->respondError(id, acp::InvalidParams, u"Only files of the notebook can be read: %1"_s.arg(m_workspace->rootPath()));
        return;
    }
    bool ok = false;
    const QString text = m_workspace->exists(path) || QFileInfo::exists(m_workspace->absoluteFilePath(path))
                                 ? m_workspace->read(path, &ok)
                                 : QString();
    if (!ok) {
        client->respondError(id, acp::ResourceNotFound, u"No such file: %1"_s.arg(path));
        return;
    }
    client->respond(id, QJsonObject{{u"content"_s, lines(text, params.value(u"line"_s).toInt(), params.value(u"limit"_s).toInt())}});
}

void WorkspaceAgents::writeFile(acp::Client *client, const QString &key, const QJsonValue &id, const QJsonObject &params)
{
    if (const CodePlace code = codePlace(key); !code.project.isEmpty()) {
        const QString file = codeFile(code.folder, params.value(u"path"_s).toString());
        QDir().mkpath(QFileInfo(file).absolutePath());
        QSaveFile f(file);
        const QByteArray bytes = params.value(u"content"_s).toString().toUtf8();
        if (file.isEmpty() || !f.open(QIODevice::WriteOnly) || f.write(bytes) != bytes.size() || !f.commit()) {
            client->respondError(id, -32603, u"%1 could not be written"_s.arg(file));
            return;
        }
        client->respond(id, QJsonValue());
        return;
    }
    const QString path = notebookPath(params.value(u"path"_s).toString());
    if (path.isEmpty()) {
        client->respondError(id, acp::InvalidParams, u"Only files of the notebook can be written: %1"_s.arg(m_workspace->rootPath()));
        return;
    }
    if (markdown::isEncryptedNotePath(path)) {
        client->respondError(id, acp::InvalidParams, u"%1 is an encrypted page: it is changed only in Brulion"_s.arg(path));
        return;
    }
    snapshot(key, path); // (the turn's changes: undone from here)
    if (!m_workspace->write(path, params.value(u"content"_s).toString())) {
        client->respondError(id, -32603, u"%1 could not be written"_s.arg(path));
        return;
    }
    client->respond(id, QJsonValue());
}

void WorkspaceAgents::terminalRequest(Process *p, const QString &key, const QJsonValue &id, const QString &method,
                                      const QJsonObject &params)
{
    acp::Client *client = p->client;
#if !QT_CONFIG(process)
    Q_UNUSED(key)
    Q_UNUSED(params)
    client->respondError(id, acp::MethodNotFound, u"Method not found: %1"_s.arg(method));
#else
    if (method == u"terminal/create") {
        const QString agent = p->config.id;
        const auto count = std::ranges::count_if(m_terminals, [&agent](const Terminal *t) { return t->agent == agent; });
        const QString command = params.value(u"command"_s).toString();
        if (command.isEmpty() || count >= MaxTerminals) {
            client->respondError(id, acp::InvalidParams, command.isEmpty() ? u"No command"_s : u"Too many terminals"_s);
            return;
        }
        QStringList args;
        for (const QJsonValue &a : params.value(u"args"_s).toArray())
            args << a.toString();
        const QStringList parts = resolved(QStringList{command} + args, windows(), findProgram);
        auto *t = new Terminal;
        t->agent = agent;
        t->key = key;
        t->limit = std::max<qint64>(0, static_cast<qint64>(params.value(u"outputByteLimit"_s).toDouble()));
        if (t->limit == 0)
            t->limit = DefaultOutputLimit;
        t->process = new QProcess(this);
        QProcessEnvironment env = QProcessEnvironment::systemEnvironment();
        for (const QJsonValue &v : params.value(u"env"_s).toArray())
            env.insert(v.toObject().value(u"name"_s).toString(), v.toObject().value(u"value"_s).toString());
        t->process->setProcessEnvironment(env);
        const QString cwd = params.value(u"cwd"_s).toString();
        // (A thread of Code mode: its project's folder by default.)
        const CodePlace code = codePlace(key);
        const QString home = code.project.isEmpty() || !code.error.isEmpty() ? m_workspace->rootPath() : code.folder;
        t->process->setWorkingDirectory(cwd.isEmpty() || !QDir(cwd).exists() ? home : cwd);
        t->process->setProcessChannelMode(QProcess::MergedChannels);
        t->process->setProgram(parts.value(0));
        t->process->setArguments(parts.mid(1));
        const QString terminalId = u"term-%1"_s.arg(m_nextTerminal++);
        m_terminals.insert(terminalId, t);
        const auto changed = [this, t] { activityDue(t->key); };
        connect(t->process, &QProcess::readyReadStandardOutput, this, [t, changed] {
            bool cut = false;
            t->output = keepLast(t->output + t->process->readAllStandardOutput(), t->limit, &cut);
            t->truncated = t->truncated || cut;
            changed();
        });
        const auto ended = [this, t, changed](const QJsonValue &code, const QString &signal) {
            if (t->ended)
                return;
            t->ended = true;
            t->exitCode = code;
            t->signal = signal;
            Process *owner = m_processes.value(t->agent);
            for (const QJsonValue &waiter : std::exchange(t->waiting, {})) {
                if (owner)
                    owner->client->respond(waiter, QJsonObject{{u"exitCode"_s, code},
                                                               {u"signal"_s, signal.isEmpty() ? QJsonValue() : QJsonValue(signal)}});
            }
            changed();
        };
        connect(t->process, &QProcess::finished, this, [ended](int code, QProcess::ExitStatus exit) {
            if (exit == QProcess::CrashExit)
                ended(QJsonValue(), u"SIGKILL"_s);
            else
                ended(code, QString());
        });
        connect(t->process, &QProcess::errorOccurred, this, [t, ended](QProcess::ProcessError error) {
            if (error != QProcess::FailedToStart)
                return;
            t->output += t->process->errorString().toUtf8() + '\n';
            ended(127, QString());
        });
        qCInfo(logging::lcApp, "AI agent %s runs %s", qUtf8Printable(p->config.name), qUtf8Printable(parts.join(u' ')));
        t->process->start();
        client->respond(id, QJsonObject{{u"terminalId"_s, terminalId}});
        return;
    }
    const QString terminalId = params.value(u"terminalId"_s).toString();
    Terminal *t = m_terminals.value(terminalId);
    if (!t || t->agent != p->config.id) {
        client->respondError(id, acp::InvalidParams, u"No such terminal: %1"_s.arg(terminalId));
        return;
    }
    const QJsonValue exit = t->ended ? QJsonValue(QJsonObject{{u"exitCode"_s, t->exitCode},
                                                              {u"signal"_s, t->signal.isEmpty() ? QJsonValue() : QJsonValue(t->signal)}})
                                     : QJsonValue();
    if (method == u"terminal/output") {
        client->respond(id, QJsonObject{{u"output"_s, QString::fromUtf8(t->output)},
                                        {u"truncated"_s, t->truncated},
                                        {u"exitStatus"_s, exit}});
    } else if (method == u"terminal/wait_for_exit") {
        if (t->ended)
            client->respond(id, exit);
        else
            t->waiting << id;
    } else if (method == u"terminal/kill") {
        if (t->process->state() != QProcess::NotRunning)
            t->process->kill();
        client->respond(id, QJsonValue());
    } else if (method == u"terminal/release") {
        m_terminals.remove(terminalId);
        if (m_turns.contains(t->key))
            m_released.insert(terminalId, {t->key, t->output});
        t->process->disconnect(this);
        if (t->process->state() != QProcess::NotRunning) {
            connect(t->process, &QProcess::finished, t->process, &QObject::deleteLater);
            t->process->kill();
        } else {
            t->process->deleteLater();
        }
        for (const QJsonValue &waiter : std::as_const(t->waiting))
            client->respond(waiter, QJsonObject{{u"exitCode"_s, QJsonValue()}, {u"signal"_s, u"SIGKILL"_s}});
        delete t;
        client->respond(id, QJsonValue());
    } else {
        client->respondError(id, acp::MethodNotFound, u"Method not found: %1"_s.arg(method));
    }
#endif
}

void WorkspaceAgents::endTerminals(const QString &agent, const QString &key)
{
#if !QT_CONFIG(process)
    Q_UNUSED(agent)
    Q_UNUSED(key)
#else
    for (auto it = m_terminals.begin(); it != m_terminals.end();) {
        Terminal *t = it.value();
        if (t->agent != agent || (!key.isEmpty() && t->key != key)) {
            ++it;
            continue;
        }
        it = m_terminals.erase(it);
        t->process->disconnect(this);
        if (t->process->state() != QProcess::NotRunning) {
            connect(t->process, &QProcess::finished, t->process, &QObject::deleteLater);
            t->process->kill();
        } else {
            t->process->deleteLater();
        }
        delete t;
    }
#endif
}


// ---- approvals ------------------------------------------------------------------------------------------

QString WorkspaceAgents::approvals(const QString &path) const
{
    LocalStore *local = m_workspace->vault() ? m_workspace->vault()->store() : nullptr;
    if (!local)
        return u"ask"_s;
    const QJsonObject all = local->get(ApprovalsKey).toObject();
    const QString mode = all.value(path.isEmpty() ? QString() : path).toString();
    const QString chosen = !mode.isEmpty() ? mode : all.value(QString()).toString();
    return chosen == u"edits" || chosen == u"all" ? chosen : u"ask"_s;
}

void WorkspaceAgents::setApprovals(const QString &path, const QString &mode)
{
    LocalStore *local = m_workspace->vault() ? m_workspace->vault()->store() : nullptr;
    if (!local)
        return;
    const QString value = mode == u"edits" || mode == u"all" ? mode : u"ask"_s;
    QJsonObject all = local->get(ApprovalsKey).toObject();
    all.insert(QString(), value);
    if (!path.isEmpty())
        all.insert(path, value);
    // (At most the newest 500 conversations: the oldest by their names' dates go first.)
    while (all.size() > 501) {
        const QStringList keys = all.keys();
        all.remove(keys.value(keys.first().isEmpty() ? 1 : 0));
    }
    local->set(ApprovalsKey, all);
    Q_EMIT approvalsChanged();
}

QString WorkspaceAgents::autoAnswer(const QString &mode, const acp::Permission &permission)
{
    if (mode != u"edits" && mode != u"all")
        return {};
    // A plan is the user's to approve, whatever the mode.
    if (!permission.plan.isEmpty() || permission.kind == u"switch_mode")
        return {};
    static const QStringList edits{u"edit"_s, u"move"_s, u"read"_s, u"search"_s, u"think"_s};
    if (mode == u"edits" && !edits.contains(permission.kind))
        return {};
    for (const char *kind : {"allow_once", "allow_always"}) {
        for (const acp::PermissionOption &o : permission.options) {
            if (o.kind == QLatin1StringView(kind))
                return o.id;
        }
    }
    return {};
}

QString WorkspaceAgents::questionPlan(const QString &path) const
{
    return m_questions.value(path).plan;
}

// ---- the files a turn changes ---------------------------------------------------------------------------

QString WorkspaceAgents::textBefore(const QString &snapshot, const std::optional<acp::Diff> &diff, bool done,
                                    bool *known)
{
    if (known)
        *known = true;
    if (!diff || diff->newText.isEmpty() || diff->oldText == diff->newText)
        return snapshot;
    // (A diff cut short tells nothing sure.)
    const bool whole = diff->oldText.size() < acp::MaxDiffChars && diff->newText.size() < acp::MaxDiffChars;
    const bool hasNew = snapshot.contains(diff->newText);
    const bool hasOld = !diff->oldText.isEmpty() && snapshot.contains(diff->oldText);
    if (!hasNew || hasOld) {
        // Not changed yet — unless the call is done and the file says nothing either way.
        if (done && !hasNew && !hasOld && known)
            *known = false;
        return snapshot;
    }
    if (!whole || snapshot.count(diff->newText) != 1) {
        if (known)
            *known = !done;
        return snapshot;
    }
    QString before = snapshot;
    before.replace(before.indexOf(diff->newText), diff->newText.size(), diff->oldText);
    return before;
}

void WorkspaceAgents::snapshot(const QString &path, const QString &file, const std::optional<acp::Diff> &diff, bool done)
{
    const auto it = m_tracking.find(path);
    if (it == m_tracking.end() || file.isEmpty() || file.compare(path, Qt::CaseInsensitive) == 0)
        return;
    if (std::ranges::any_of(*it, [&file](const FileChange &c) { return c.path == file; }))
        return;
    FileChange change;
    change.path = file;
    change.existed = QFileInfo::exists(m_workspace->absoluteFilePath(file));
    bool ok = false;
    const QString text = change.existed ? m_workspace->read(file, &ok) : QString();
    if (change.existed && !ok)
        return; // (no text: nothing to put back)
    change.before = textBefore(text, diff, done, &change.known);
    // A file the call made already (its diff has no old text, the file is its new one).
    if (diff && diff->oldText.isEmpty() && change.existed && text == diff->newText && done)
        change.existed = false;
    it->append(change);
}

void WorkspaceAgents::followTools(acp::Client *client, const QString &path)
{
    if (!m_tracking.contains(path))
        return;
    const acp::TurnState *turn = client->turn(path);
    if (!turn)
        turn = client->lastTurn(path); // (it just ended)
    if (!turn)
        return;
    static const QStringList changing{u"edit"_s, u"delete"_s, u"move"_s};
    for (const acp::ToolCall &call : turn->tools) {
        if (!changing.contains(call.kind) && !call.diff)
            continue;
        const bool done = call.status == u"completed" || call.status == u"failed";
        for (const QString &file : call.paths) {
            const QString inNotebook = notebookPath(file);
            snapshot(path, inNotebook, call.diff && call.diff->path == file ? call.diff : std::nullopt, done);
        }
    }
}

bool WorkspaceAgents::runsCommand(const QString &path) const
{
    const Process *p = m_processes.value(m_turns.value(path));
    const acp::TurnState *turn = p ? p->client->turn(path) : nullptr;
    if (p && !turn)
        turn = p->client->lastTurn(path); // (it just ended)
    return turn && std::ranges::any_of(turn->tools, [](const acp::ToolCall &call) { return call.kind == u"execute"; });
}

void WorkspaceAgents::keepBefore(const QString &path, const QString &file, const QString &before, bool existed,
                                 bool known)
{
    const auto it = m_tracking.find(path);
    if (it == m_tracking.end() || file.isEmpty() || file.compare(path, Qt::CaseInsensitive) == 0)
        return;
    if (std::ranges::any_of(*it, [&file](const FileChange &c) { return c.path == file; }))
        return;
    FileChange change;
    change.path = file;
    change.before = before;
    change.existed = existed;
    change.known = known;
    it->append(change);
}

QStringList WorkspaceAgents::commandTurns() const
{
    QStringList turns;
    for (auto it = m_tracking.cbegin(); it != m_tracking.cend(); ++it)
        if (runsCommand(it.key()))
            turns << it.key();
    return turns;
}

void WorkspaceAgents::keepExternal(const QStringList &turns, const VaultChange &change)
{
    // A file as the notebook saw it: a note's text in the index (null when it is not one: not
    // known; a file made has none there).
    const auto keep = [&](const QString &file, bool existed) {
        const VaultIndex *index = m_workspace->index();
        const QString text = index ? index->content(file) : QString();
        for (const QString &turn : turns)
            keepBefore(turn, file, text, existed, !existed || !text.isNull());
    };
    switch (change.type) {
    case ChangeType::Created: keep(change.path, false); break;
    case ChangeType::Renamed:
        keep(change.oldPath, true);
        keep(change.path, false);
        break;
    default: keep(change.path, true); // Modified, Deleted
    }
}

void WorkspaceAgents::notesChanging(const QList<VaultChange> &changes)
{
    const QStringList turns = commandTurns();
    if (turns.isEmpty())
        return;
    for (const VaultChange &c : changes)
        if (c.source == ChangeSource::External)
            keepExternal(turns, c);
}

void WorkspaceAgents::lastLook(const QString &path)
{
    // (The calls' last updates: a file named only when the call ended.)
    if (Process *p = m_processes.value(m_turns.value(path)))
        followTools(p->client, path);
    // A command's changes the file watcher has not told yet (it waits a moment, and a quick agent
    // ends its turn first): the notebook looked at now, notesChanging() keeps them.
    if (runsCommand(path) && m_workspace->vault())
        m_workspace->vault()->rescan();
}

std::optional<WorkspaceAgents::FileChange> WorkspaceAgents::settled(FileChange change) const
{
    change.exists = QFileInfo::exists(m_workspace->absoluteFilePath(change.path));
    bool ok = false;
    change.after = change.exists ? m_workspace->read(change.path, &ok) : QString();
    if (change.exists && !ok)
        return std::nullopt;
    if (change.exists == change.existed && change.after == change.before)
        return std::nullopt; // (nothing changed in the end)
    return change;
}

void WorkspaceAgents::settleChanges(const QString &path)
{
    if (!m_tracking.contains(path))
        return;
    lastLook(path);
    QList<FileChange> changed;
    for (const FileChange &c : m_tracking.take(path))
        if (const std::optional<FileChange> now = settled(c))
            changed.append(*now);
    if (changed.isEmpty() && !m_changes.contains(path))
        return;
    if (changed.isEmpty())
        m_changes.remove(path);
    else
        m_changes.insert(path, changed);
    Q_EMIT changesChanged(path);
}

QVariantList WorkspaceAgents::changes(const QString &path) const
{
    QVariantList out;
    for (const FileChange &c : m_changes.value(path))
        out.append(QVariantMap{{u"path"_s, c.path},
                               {u"oldText"_s, c.before},
                               {u"newText"_s, c.after},
                               {u"existed"_s, c.existed},
                               {u"exists"_s, c.exists},
                               {u"known"_s, c.known}});
    return out;
}

QVariantMap WorkspaceAgents::undoChanges(const QString &path)
{
    int undone = 0;
    QStringList skipped;
    const QList<FileChange> list = m_changes.take(path);
    for (auto it = list.crbegin(); it != list.crend(); ++it) {
        const FileChange &c = *it;
        const bool exists = QFileInfo::exists(m_workspace->absoluteFilePath(c.path));
        bool ok = false;
        const QString now = exists ? m_workspace->read(c.path, &ok) : QString();
        // Only what is still as the turn left it (the user's own changes since stay).
        if (!c.known || exists != c.exists || (exists && (!ok || now != c.after))) {
            skipped << c.path;
            continue;
        }
        bool done = false;
        if (c.existed)
            done = m_workspace->write(c.path, c.before);
        else
            done = !m_workspace->deletePage(c.path).isEmpty();
        if (done)
            ++undone;
        else
            skipped << c.path;
    }
    if (!list.isEmpty())
        Q_EMIT changesChanged(path);
    return {{u"undone"_s, undone}, {u"skipped"_s, skipped}};
}

void WorkspaceAgents::forgetChanges(const QString &path)
{
    if (m_changes.remove(path))
        Q_EMIT changesChanged(path);
}

// ---- the record of sessions ---------------------------------------------------------------------------

std::optional<WorkspaceAgents::Stored> WorkspaceAgents::stored(const QString &path) const
{
    LocalStore *local = m_workspace->vault() ? m_workspace->vault()->store() : nullptr;
    if (!local)
        return std::nullopt;
    const QJsonObject entry = local->get(StoreKey).toObject().value(path).toObject();
    if (entry.value(u"session"_s).toString().isEmpty())
        return std::nullopt;
    return Stored{entry.value(u"agent"_s).toString(), entry.value(u"session"_s).toString(),
                  entry.value(u"seen"_s).toInt(-1), entry.value(u"pending"_s).toInt(),
                  entry.value(u"turn"_s).toString()};
}

void WorkspaceAgents::store(const QString &path, const std::optional<Stored> &entry)
{
    LocalStore *local = m_workspace->vault() ? m_workspace->vault()->store() : nullptr;
    if (!local || path.isEmpty() || path == CheckKey)
        return;
    QJsonObject all = local->get(StoreKey).toObject();
    if (entry && !entry->session.isEmpty()) {
        QJsonObject o{{u"agent"_s, entry->agent}, {u"session"_s, entry->session}, {u"seen"_s, entry->seen}};
        if (entry->pending > 0) {
            o.insert(u"pending"_s, entry->pending);
            o.insert(u"turn"_s, entry->turn);
        }
        all.insert(path, o);
    } else
        all.remove(path);
    // (At most the newest 500 conversations are kept: the oldest go first, by their names' dates.)
    while (all.size() > 500)
        all.remove(all.keys().first());
    local->set(StoreKey, all);
}

void WorkspaceAgents::abandon()
{
    m_alive = std::make_shared<bool>(true);
    m_recovering.clear();
    m_turns.clear();
    m_seen.clear();
    m_ownTurns.clear();
    m_renamedDuringTurn.clear();
    for (Process *p : std::as_const(m_processes)) {
        releaseGrant(p);
        p->client->blockSignals(true);
        p->client->deleteLater();
        if (p->remote) {
            p->remote->disconnect(this);
            p->remote->deleteLater();
        }
#if QT_CONFIG(process)
        if (p->process) {
            p->process->disconnect(this);
            p->process->kill();
            p->process->deleteLater();
        }
#endif
        delete p;
    }
    m_processes.clear();
    noteWorking();
}

void WorkspaceAgents::reset()
{
    m_remoteProjects->reload(); // (the next notebook's lists, once it is open)
    m_devices->reload();
    m_threadFolders.clear();
    m_released.clear();
    m_turns.clear();
    m_renamedDuringTurn.clear();
    m_recovering.clear();
    m_remoteTurns.clear();
    m_alive = std::make_shared<bool>(true); // (what is on its way is not heard)
    noteWorking();
    m_seen.clear();
    m_ownTurns.clear();
    m_activityPending.clear();
    m_checks.clear();
    const QStringList asked = m_questions.keys();
    m_questions.clear();
    for (const QString &path : asked)
        Q_EMIT questionChanged(path);
    for (const QString &id : m_processes.keys()) {
        if (Process *p = m_processes.value(id))
            p->client->blockSignals(true); // (nothing is said of its turns)
        stopProcess(id);
    }
}

} // namespace brulion::shell
#include "moc_workspaceagents.cpp"
