// A model picker's rows (core acp/models.h): models' providers and names as OpenCode, Claude Code
// and an agent with ACP's grouped options give them (OpenCode's real names, its "Default / …"
// prefix, a name without "/", a value without one, malformed ones), headings only for many models of
// several providers, folded but the current model's, a click toggling one, a search (several words,
// letter case, Polish names) listing every match under open headings, a bool option.
#include "acp/models.h"

#include <QTest>

using namespace Qt::StringLiterals;
using namespace brulion;
using namespace brulion::acp;

namespace {

Choice choice(const QString &value, const QString &name, const QString &description = {}, const QString &group = {})
{
    return Choice{value, name, description, group};
}

/// OpenCode 1.19's model option, shortened: its default provider's models named "Default / …",
/// then OpenCode Go's, Ollama Cloud's and Google's.
ConfigOption openCode(const QString &current)
{
    ConfigOption o;
    o.id = u"model"_s;
    o.name = u"Model"_s;
    o.category = u"model"_s;
    o.current = current;
    o.choices = {choice(u"opencode/big-pickle"_s, u"Default / OpenCode/Big Pickle"_s),
                 choice(u"opencode/claude-opus-5-5"_s, u"Default / OpenCode/Claude Opus 5.5"_s),
                 choice(u"opencode/gpt-6-luna"_s, u"Default / OpenCode/GPT-6 Luna"_s),
                 choice(u"opencode/kimi-k3"_s, u"Default / OpenCode/Kimi K3"_s),
                 choice(u"opencode-go/kimi-k3"_s, u"OpenCode Go/Kimi K3"_s),
                 choice(u"opencode-go/glm-5.3"_s, u"OpenCode Go/GLM-5.3"_s),
                 choice(u"opencode-go/qwen4-max"_s, u"OpenCode Go/Qwen4 Max"_s),
                 choice(u"ollama-cloud/gpt-oss:120b"_s, u"Ollama Cloud/gpt-oss:120b"_s),
                 choice(u"ollama-cloud/kimi-k3"_s, u"Ollama Cloud/kimi-k3"_s),
                 choice(u"ollama-cloud/deepseek-v4-pro:0813"_s, u"Ollama Cloud/DeepSeek V4 Pro 0813"_s),
                 choice(u"google/gemini-4-argon"_s, u"Google/Gemini 4 Argon"_s),
                 choice(u"google/deep-research-preview-04-2026"_s, u"Google/Deep Research Preview (Apr-21-2026)"_s),
                 choice(u"google/gemini-3-pro-image"_s, u"Google/Nano Banana Pro"_s)};
    return o;
}

/// Claude Code's: five models of one provider, no "/" anywhere.
ConfigOption claude()
{
    ConfigOption o;
    o.id = u"model"_s;
    o.category = u"model"_s;
    o.current = u"opus"_s;
    o.choices = {choice(u"default"_s, u"Default (recommended)"_s, u"Opus"_s),
                 choice(u"opus"_s, u"Opus 5.5"_s, u"Opus 5.5 · Best for everyday, complex tasks"_s),
                 choice(u"claude-fable-5-2[1m]"_s, u"Fable 5.2"_s),
                 choice(u"sonnet"_s, u"Sonnet 5.5"_s),
                 choice(u"haiku"_s, u"Haiku 5.5"_s)};
    return o;
}

QStringList headings(const QList<ModelRow> &rows)
{
    QStringList out;
    for (const ModelRow &r : rows) {
        if (r.heading)
            out << u"%1 %2 %3"_s.arg(r.name, r.open ? u"open"_s : u"folded"_s).arg(r.count);
    }
    return out;
}

QStringList models(const QList<ModelRow> &rows)
{
    QStringList out;
    for (const ModelRow &r : rows) {
        if (!r.heading)
            out << (r.current ? u"*"_s : QString()) + r.name;
    }
    return out;
}

} // namespace

class TestAcpModels : public QObject {
    Q_OBJECT

private Q_SLOTS:
    void names_data()
    {
        QTest::addColumn<QString>("value");
        QTest::addColumn<QString>("name");
        QTest::addColumn<QString>("group");
        QTest::addColumn<QString>("provider");
        QTest::addColumn<QString>("own");
        QTest::newRow("opencode go") << u"opencode-go/kimi-k3"_s << u"OpenCode Go/Kimi K3"_s << QString()
                                     << u"OpenCode Go"_s << u"Kimi K3"_s;
        QTest::newRow("opencode default") << u"opencode/big-pickle"_s << u"Default / OpenCode/Big Pickle"_s << QString()
                                          << u"OpenCode"_s << u"Big Pickle"_s;
        QTest::newRow("a ':' tag") << u"ollama-cloud/gpt-oss:120b"_s << u"Ollama Cloud/gpt-oss:120b"_s << QString()
                                   << u"Ollama Cloud"_s << u"gpt-oss:120b"_s;
        QTest::newRow("parentheses") << u"google/deep-research-preview-04-2026"_s
                                     << u"Google/Deep Research Preview (Apr-21-2026)"_s << QString() << u"Google"_s
                                     << u"Deep Research Preview (Apr-21-2026)"_s;
        QTest::newRow("a '/' in the model") << u"openrouter/meta/llama-5"_s << u"OpenRouter/Meta/Llama 5"_s << QString()
                                            << u"OpenRouter"_s << u"Meta/Llama 5"_s;
        QTest::newRow("spaces around") << u"strata/qwen"_s << u"  Strata (lokalny) / Qwen 3.8  "_s << QString()
                                       << u"strata"_s << u"Strata (lokalny) / Qwen 3.8"_s;
        QTest::newRow("Polish names") << u"lokalny/żółw"_s << u"Lokalny serwer/Żółw 2 (ąę)"_s << QString()
                                      << u"Lokalny serwer"_s << u"Żółw 2 (ąę)"_s;
        // A provider's id in the value, a name without "/": the id is the heading.
        QTest::newRow("name without a provider") << u"opencode/big-pickle"_s << u"Big Pickle"_s << QString()
                                                 << u"opencode"_s << u"Big Pickle"_s;
        // No provider in the value: the name as it is, "/" or not.
        QTest::newRow("claude") << u"opus"_s << u"Opus 5.5"_s << QString() << QString() << u"Opus 5.5"_s;
        QTest::newRow("a '/' in the name only") << u"gpt-6"_s << u"GPT-6 / high"_s << QString() << QString()
                                                << u"GPT-6 / high"_s;
        // A group of the agent's own wins.
        QTest::newRow("grouped") << u"opencode-go/kimi-k3"_s << u"Kimi K3"_s << u"Subskrypcja"_s << u"Subskrypcja"_s
                                 << u"Kimi K3"_s;
        // Malformed: "/" at either end, no name.
        QTest::newRow("value ends in '/'") << u"opencode/"_s << u"OpenCode/"_s << QString() << QString() << u"OpenCode/"_s;
        QTest::newRow("value starts with '/'") << u"/kimi"_s << u"/Kimi"_s << QString() << QString() << u"/Kimi"_s;
        QTest::newRow("name ends in '/'") << u"x/y"_s << u"Provider/"_s << QString() << u"x"_s << u"Provider/"_s;
        QTest::newRow("no name") << u"x/y"_s << QString() << QString() << u"x"_s << u"y"_s;
        QTest::newRow("nothing") << QString() << QString() << QString() << QString() << QString();
    }
    void names()
    {
        QFETCH(QString, value);
        QFETCH(QString, name);
        QFETCH(QString, group);
        QFETCH(QString, provider);
        QFETCH(QString, own);
        const ModelName got = modelName(choice(value, name, {}, group));
        QCOMPARE(got.provider, provider);
        QCOMPARE(got.name, own);
    }

    void headingsFoldedButTheCurrentOne()
    {
        const QList<ModelRow> rows = modelRows(openCode(u"opencode-go/glm-5.3"_s), {}, {});
        QCOMPARE(headings(rows), (QStringList{u"OpenCode folded 4"_s, u"OpenCode Go open 3"_s,
                                              u"Ollama Cloud folded 3"_s, u"Google folded 3"_s}));
        QCOMPARE(models(rows), (QStringList{u"Kimi K3"_s, u"*GLM-5.3"_s, u"Qwen4 Max"_s}));
        // The heading holding the current model says so; the models keep their values.
        QVERIFY(rows.at(1).current);
        QVERIFY(!rows.at(0).current);
        QCOMPARE(rows.at(2).value, u"opencode-go/kimi-k3"_s);
        QCOMPARE(rows.at(2).provider, u"OpenCode Go"_s);
    }

    void toggled()
    {
        const ConfigOption o = openCode(u"opencode-go/glm-5.3"_s);
        // A folded heading clicked opens, the current one clicked folds.
        QCOMPARE(headings(modelRows(o, {}, {u"Google"_s, u"OpenCode Go"_s})),
                 (QStringList{u"OpenCode folded 4"_s, u"OpenCode Go folded 3"_s, u"Ollama Cloud folded 3"_s,
                              u"Google open 3"_s}));
        QCOMPARE(models(modelRows(o, {}, {u"Google"_s, u"OpenCode Go"_s})),
                 (QStringList{u"Gemini 4 Argon"_s, u"Deep Research Preview (Apr-21-2026)"_s, u"Nano Banana Pro"_s}));
        // A provider that is not there changes nothing.
        QCOMPARE(modelRows(o, {}, {u"Anthropic"_s}), modelRows(o, {}, {}));
        // No model chosen (or one no longer offered): all folded.
        QCOMPARE(models(modelRows(openCode(u"gone/model"_s), {}, {})), QStringList());
    }

    void search_data()
    {
        QTest::addColumn<QString>("query");
        QTest::addColumn<QStringList>("headings");
        QTest::addColumn<QStringList>("models");
        QTest::newRow("a model of three providers")
                << u"kimi"_s << QStringList{u"OpenCode open 1"_s, u"OpenCode Go open 1"_s, u"Ollama Cloud open 1"_s}
                << QStringList{u"Kimi K3"_s, u"Kimi K3"_s, u"kimi-k3"_s};
        QTest::newRow("letter case, two words") << u"KIMI  go"_s << QStringList{u"OpenCode Go open 1"_s}
                                                << QStringList{u"Kimi K3"_s};
        QTest::newRow("the provider") << u"google"_s << QStringList{u"Google open 3"_s}
                                      << QStringList{u"Gemini 4 Argon"_s, u"Deep Research Preview (Apr-21-2026)"_s,
                                                     u"Nano Banana Pro"_s};
        QTest::newRow("the value") << u"gemini-3-pro"_s << QStringList{u"Google open 1"_s}
                                   << QStringList{u"Nano Banana Pro"_s};
        QTest::newRow("the current one") << u"glm"_s << QStringList{u"OpenCode Go open 1"_s} << QStringList{u"*GLM-5.3"_s};
        QTest::newRow("nothing") << u"żółw"_s << QStringList() << QStringList();
        // No search: the headings as clicked (the current one folded by its click).
        QTest::newRow("spaces only") << u"   "_s
                                     << QStringList{u"OpenCode folded 4"_s, u"OpenCode Go folded 3"_s,
                                                    u"Ollama Cloud folded 3"_s, u"Google folded 3"_s}
                                     << QStringList();
    }
    void search()
    {
        QFETCH(QString, query);
        QFETCH(QStringList, headings);
        QFETCH(QStringList, models);
        // (A search opens every heading, whatever was clicked.)
        const QList<ModelRow> rows = modelRows(openCode(u"opencode-go/glm-5.3"_s), query, {u"OpenCode Go"_s});
        QCOMPARE(::headings(rows), headings);
        QCOMPARE(::models(rows), models);
    }

    void oneListForFewModelsOrOneProvider()
    {
        // Claude Code: one list, the current one marked.
        QCOMPARE(headings(modelRows(claude(), {}, {})), QStringList());
        QCOMPARE(models(modelRows(claude(), {}, {})),
                 (QStringList{u"Default (recommended)"_s, u"*Opus 5.5"_s, u"Fable 5.2"_s, u"Sonnet 5.5"_s, u"Haiku 5.5"_s}));
        QCOMPARE(models(modelRows(claude(), u"5.5"_s, {})), (QStringList{u"*Opus 5.5"_s, u"Sonnet 5.5"_s, u"Haiku 5.5"_s}));
        // Twelve models of two providers: one list still, each with its own name and provider.
        ConfigOption few = openCode(u"google/gemini-4-argon"_s);
        few.choices.removeLast();
        QCOMPARE(few.choices.size(), ModelHeadingsFrom);
        const QList<ModelRow> rows = modelRows(few, {}, {});
        QCOMPARE(headings(rows), QStringList());
        QCOMPARE(rows.size(), ModelHeadingsFrom);
        QCOMPARE(rows.at(4).name, u"Kimi K3"_s);
        QCOMPARE(rows.at(4).provider, u"OpenCode Go"_s);
        // Many models of one provider: one list.
        ConfigOption one;
        one.current = u"p/m3"_s;
        for (int i = 0; i < 30; ++i)
            one.choices << choice(u"p/m%1"_s.arg(i), u"Provider/Model %1"_s.arg(i));
        QCOMPARE(headings(modelRows(one, {}, {})), QStringList());
        QCOMPARE(modelRows(one, {}, {}).size(), 30);
        QVERIFY(modelRows(one, {}, {}).at(3).current);
    }

    void modelsOfNoProviderFirst()
    {
        // An agent's own "default" among many providers' models: listed first, without a heading.
        ConfigOption o = openCode(u"default"_s);
        o.choices.prepend(choice(u"default"_s, u"Default"_s, u"The agent's choice"_s));
        const QList<ModelRow> rows = modelRows(o, {}, {});
        QVERIFY(!rows.first().heading);
        QVERIFY(rows.first().current);
        QCOMPARE(rows.first().description, u"The agent's choice"_s);
        QCOMPARE(headings(rows).size(), 4);
        QCOMPARE(models(rows), QStringList{u"*Default"_s});
    }

    void groupsOfTheAgent()
    {
        // ACP's grouped options: the groups are the headings.
        ConfigOption o;
        o.current = u"b7"_s;
        for (int i = 0; i < 14; ++i)
            o.choices << choice(u"%1%2"_s.arg(i < 7 ? u"a"_s : u"b"_s).arg(i), u"Model %1"_s.arg(i), {},
                                i < 7 ? u"Szybkie"_s : u"Mądre"_s);
        QCOMPARE(headings(modelRows(o, {}, {})), (QStringList{u"Szybkie folded 7"_s, u"Mądre open 7"_s}));
        QCOMPARE(models(modelRows(o, u"mądre 7"_s, {})), QStringList{u"*Model 7"_s});
    }

    void boolOrEmpty()
    {
        ConfigOption fast;
        fast.boolean = true;
        fast.current = true;
        QVERIFY(modelRows(fast, {}, {}).isEmpty());
        QVERIFY(modelRows(ConfigOption{}, {}, {}).isEmpty());
        QVERIFY(modelRows(ConfigOption{}, u"x"_s, {u"x"_s}).isEmpty());
    }
};

QTEST_GUILESS_MAIN(TestAcpModels)
#include "tst_acp_models.moc"
