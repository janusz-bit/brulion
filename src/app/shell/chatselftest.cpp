#include "chatselftest.h"

#include "appcontroller.h"
#include "appsettings.h"
#include "richtextpills.h"
#include "uidriver.h"
#include "workspace.h"
#include "workspaceagents.h"
#include "workspacechats.h"

#include <QCoreApplication>
#include <QJsonArray>
#include <QJsonObject>
#include <QPointer>
#include <QQmlApplicationEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTimer>

#include <array>
#include <cstdio>
#include <functional>

using namespace Qt::StringLiterals;

namespace brulion::shell {

namespace {

/// The agent's answer of 2026-11-29 that showed empty grey boxes after its first paragraph: a
/// paragraph ending in a colon, more of them, a table with inline code in its cells.
const QString kConversation =
        u"---\nzadania: ignoruj\n---\n- 🧑 Dokonaj poprawek\n  czas:: 2026-11-29 01:18\n"
        u"- 🤖 Źródło całego flake'a ciągną tylko dwa skille, `obscura` i `claude-usage`. Kopiuję do sklepu sam "
        u"ich katalog przez `builtins.path`:\n  czas:: 2026-11-29 01:20\n\n"
        u"  Sprawdzam to A/B: ewaluuję raz, potem po chwilowej zmianie niezwiązanego pliku "
        u"(`temporary-fixes.md`), i porównuję `drvPath`:\n\n"
        u"  | Krok | Wynik |\n  |---|---|\n"
        u"  | 1. Ewaluacja `nixos`, `raspberry-pi-4`, `wsl` | przechodzi; po edycji `drvPath` się nie zmienia |\n"
        u"  | 2. Wpisy `/etc` skilli | wskazują na `…-obscura-skill`; `/etc` się zbudowało |\n"_s;

/// The conversation's page.
const QString kTalk = u"AI/2026-11-29 Źródło flake'a.md"_s;

/// An option an agent offers (acp::ConfigOption::toJson()): a select of `choices` ({value, name,
/// description}).
QJsonObject selectOption(const QString &id, const QString &name, const QString &category, const QString &current,
                         const QList<std::array<QString, 3>> &choices)
{
    QJsonArray list;
    for (const auto &[value, label, description] : choices) {
        QJsonObject c{{u"value"_s, value}, {u"name"_s, label}};
        if (!description.isEmpty())
            c.insert(u"description"_s, description);
        list.append(c);
    }
    return {{u"id"_s, id},           {u"name"_s, name},          {u"type"_s, u"select"_s},
            {u"category"_s, category}, {u"currentValue"_s, current}, {u"options"_s, list}};
}

/// Claude Code's options as its session offers them: models with a long description each.
QJsonArray claudeOptions()
{
    return {selectOption(u"model"_s, u"Model"_s, u"model"_s, u"sonnet"_s,
                         {{u"default"_s, u"Default (recommended)"_s, u"Opus"_s},
                          {u"opus"_s, u"Opus 5.5"_s, u"Opus 5.5 · Best for everyday, complex tasks"_s},
                          {u"fable"_s, u"Fable 5.2"_s, u"Fable 5.2 · Most capable for your hardest and longest-running tasks"_s},
                          {u"sonnet"_s, u"Sonnet 5.5"_s, u"Sonnet 5.5 · Efficient for routine tasks"_s},
                          {u"haiku"_s, u"Haiku 5.5"_s, u"Haiku 5.5 · Fastest for quick answers"_s}}),
            selectOption(u"effort"_s, u"Effort"_s, u"thought_level"_s, u"high"_s,
                         {{u"low"_s, u"Low"_s, {}}, {u"medium"_s, u"Medium"_s, {}}, {u"high"_s, u"High"_s, {}}}),
            QJsonObject{{u"id"_s, u"ultracode"_s}, {u"name"_s, u"Ultracode"_s}, {u"type"_s, u"boolean"_s},
                        {u"currentValue"_s, false}, {u"options"_s, QJsonArray()}},
            selectOption(u"mode"_s, u"Mode"_s, u"mode"_s, u"auto"_s,
                         {{u"default"_s, u"Default"_s, {}}, {u"auto"_s, u"Auto"_s, {}}, {u"plan"_s, u"Plan"_s, {}}})};
}

class ChatSelfTest {
public:
    ChatSelfTest(QQmlApplicationEngine *engine, AppController *app) : m_engine(engine), m_app(app) { }

    int run()
    {
        const QList<QObject *> roots = m_engine->rootObjects();
        m_window = roots.isEmpty() ? nullptr : qobject_cast<QQuickWindow *>(roots.first());
        m_touch = m_app->touch() || QCoreApplication::arguments().contains(u"--touch"_s);
        if (!m_window || !uidriver::waitFor([this] { return m_app->workspace()->isOpen(); }, 20000)) {
            check(false, "the app opens the sample notebook");
            return m_failures;
        }
        boxesOnTheirText();
        agentMenu();
        return m_failures;
    }

private:
    QQmlApplicationEngine *m_engine;
    AppController *m_app;
    QQuickWindow *m_window = nullptr;
    bool m_touch = false;
    int m_failures = 0;

    void check(bool ok, const char *what)
    {
        std::fprintf(stderr, "selftest: %s %s\n", ok ? "PASS" : "FAIL", what);
        if (!ok)
            ++m_failures;
    }

    QQuickItem *named(const QString &name) const { return uidriver::shownNamed(m_window->contentItem(), name); }

    /// The window as a picture `<name>-<width>.png` in BRULION_CHAT_SHOTS (a folder; none: nothing),
    /// to look at what a step shows.
    void shot(const QString &name) const
    {
        const QString dir = qEnvironmentVariable("BRULION_CHAT_SHOTS");
        if (!dir.isEmpty())
            m_window->grabWindow().save(u"%1/%2-%3.png"_s.arg(dir, name).arg(m_window->width()));
    }

    /// The shown items called `name`, topmost first.
    QList<QQuickItem *> allNamed(const QString &name) const
    {
        return uidriver::matching(m_window, [&name](QQuickItem *item) { return item->objectName() == name; });
    }

    /// The item `find` gives once it stays put (the same item at the same point two looks 100 ms
    /// apart, a press at its centre reaching it).
    QQuickItem *steady(const std::function<QQuickItem *()> &find)
    {
        QPointer<QQuickItem> item;
        QPointF where(-1, -1);
        const auto reaches = [this](QQuickItem *target) {
            for (QQuickItem *p = uidriver::pressTargetAt(m_window, uidriver::pointIn(target)); p; p = p->parentItem()) {
                if (p == target)
                    return true;
            }
            return false;
        };
        const bool still = uidriver::waitFor(
                [&] {
                    QQuickItem *found = find();
                    const QPointF now = found ? uidriver::pointIn(found) : QPointF(-1, -1);
                    const bool same = found && found == item && now == where && reaches(found);
                    item = found;
                    where = now;
                    if (!same)
                        uidriver::settle(100);
                    return same;
                },
                5000);
        return still ? item.data() : nullptr;
    }

    void press(QQuickItem *item)
    {
        if (!item)
            return;
        // (The pointer away first: a tooltip shown from an earlier hover would take the press.)
        if (!m_touch)
            uidriver::mouseMoveNow(m_window, QPointF(2, 2));
        uidriver::tapOrClickNow(m_window, uidriver::pointIn(item), m_touch);
    }

    /// Claude Code set up as an AI agent (never started: nothing is sent), answering new
    /// conversations, with the options its last session offered.
    void useAgent()
    {
        AgentConfig agent;
        agent.id = u"claude"_s;
        agent.name = u"Claude Code"_s;
        agent.command = u"sh -c true"_s;
        agent.known = claudeOptions();
        WorkspaceChats *chats = m_app->workspace()->chats();
        chats->agents()->setAgents({agent});
        chats->setDefaultPartner(u"acp:claude"_s);
    }

    /// A new conversation in the chat, its field shown.
    QQuickItem *newConversation()
    {
        m_app->navigate({{u"view"_s, u"chat"_s}, {u"new"_s, true}});
        QQuickItem *input = nullptr;
        uidriver::waitFor([&] { return (input = named(u"chatInput"_s)) != nullptr; }, 10000);
        return input;
    }

    // 1. The boxes of an answer's inline code, a table's cells included, on their own glyphs.
    void boxesOnTheirText()
    {
        m_app->workspace()->writeFile(kTalk, kConversation);
        m_app->navigate({{u"view"_s, u"chat"_s}, {u"path"_s, kTalk}});
        QQuickItem *answer = nullptr;
        check(uidriver::waitFor([&] { return (answer = named(u"chatMessageAi"_s)) != nullptr; }, 10000),
              "the conversation shows the agent's answer");
        // The answer's text: a TextEdit (it has inline code) with the boxes of its RichTextPills.
        QQuickItem *edit =
                answer ? uidriver::findShown(answer, [](QQuickItem *item) { return item->inherits("QQuickTextEdit"); })
                       : nullptr;
        auto *pills = edit ? edit->findChild<editor::RichTextPills *>() : nullptr;
        // obscura, claude-usage, builtins.path, temporary-fixes.md, drvPath and the cells' seven.
        check(pills && uidriver::waitFor([&] { return pills->pillList().size() >= 12; }),
              "the answer's inline code has its boxes, the table's cells' too");
        if (!pills)
            return;
        int off = 0;
        for (const editor::RichTextPills::Pill &p : pills->pillList()) {
            int at = -1;
            QMetaObject::invokeMethod(edit, "positionAt", Q_RETURN_ARG(int, at), Q_ARG(qreal, p.rect.center().x()),
                                      Q_ARG(qreal, p.rect.center().y()));
            if (at < p.from || at > p.to) {
                std::fprintf(stderr, "selftest: the box of %d–%d at (%.0f, %.0f) is over position %d\n", p.from, p.to,
                             p.rect.center().x(), p.rect.center().y(), at);
                ++off;
            }
        }
        check(off == 0, "every box of inline code is on its own text — none over the first paragraphs");
        shot(u"answer"_s);
    }

    // 2. An agent's option menu: each model's name whole, its description cut short beside it.
    void agentMenu()
    {
        useAgent();
        newConversation();
        QQuickItem *chip = steady([this]() -> QQuickItem * {
            for (QQuickItem *c : allNamed(u"chatAgentOption"_s)) {
                if (uidriver::labelOf(c).startsWith(QCoreApplication::translate("ChatAgentOptions", "Model")))
                    return c;
            }
            return nullptr;
        });
        if (!chip) {
            for (QQuickItem *c : allNamed(u"chatAgentOption"_s))
                std::fprintf(stderr, "selftest: an option's chip: %s at %s\n", qPrintable(uidriver::labelOf(c)),
                             qPrintable(uidriver::itemsAt(m_window, uidriver::pointIn(c))));
        }
        check(chip != nullptr, "a new conversation an agent answers shows its model's chip");
        press(chip);
        QQuickItem *row = nullptr;
        check(uidriver::waitFor([&] {
                  for (QQuickItem *r : allNamed(u"chatAgentChoice"_s)) {
                      if (uidriver::labelOf(r) == u"Fable 5.2")
                          row = r;
                  }
                  return row != nullptr;
              }),
              "its menu lists the agent's models");
        if (!row) {
            uidriver::closeMenus(m_window);
            return;
        }
        QQuickItem *label = uidriver::shownNamed(row, u"menuItemLabel"_s);
        QQuickItem *hint = uidriver::shownNamed(row, u"menuItemHint"_s);
        const QRectF rowBox = row->mapRectToScene(QRectF(0, 0, row->width(), row->height()));
        const QRectF labelBox = label ? label->mapRectToScene(QRectF(0, 0, label->width(), label->height())) : QRectF();
        check(label && label->width() >= label->implicitWidth() - 0.5 && labelBox.left() >= rowBox.left(),
              "a model's name is shown whole beside a long description");
        const QRectF hintBox = hint ? hint->mapRectToScene(QRectF(0, 0, hint->width(), hint->height())) : QRectF();
        check(!hint || (hintBox.left() >= labelBox.right() + 8 && hintBox.right() <= rowBox.right() + 0.5),
              "the description stays right of the name, inside the row");
        check(!hint || hint->property("truncated").toBool() || hint->width() >= hint->implicitWidth() - 0.5,
              "a description too long for the row is cut short (…)");
        shot(u"model-menu"_s);
        uidriver::closeMenus(m_window);
    }
};

} // namespace

void startChatSelfTest(QQmlApplicationEngine *engine, AppController *app)
{
    QTimer::singleShot(0, app, [engine, app] {
        const int failures = ChatSelfTest(engine, app).run();
        std::fprintf(stderr, "selftest: %d failure(s)\n", failures);
        QCoreApplication::exit(failures);
    });
}

} // namespace brulion::shell
