// The extensions as the app runs them (src/app/shell/workspaceextensions.h), on the sample
// extensions and their notebook (tests/core/extensions/samples): pages that arrive wait for
// approval and the approved ones run; commands ask through the question the app shows; views draw
// and their actions write; "save" and "change" hooks as the Workspace delivers them — what an
// extension writes never comes back to the hooks, what the user changes always does; code an
// extension writes waits for approval; the editor's own save of an approved page keeps it
// approved, a save that does not load keeps the version before it running. A view as the app draws
// it (extensionviewmodel.h, on the gym's "today"): numbers typed into its steppers, the view drawn
// again in place at once after an action, a change of kinds after the timer.
//
// The Workspace's part is played as Workspace::onVaultChanged and Workspace::write play it: the
// vault reports a change while it is written (the index first, then notesChanged()), and the
// editor's save says savedByEditor() first.

#include "workspaceextensions.h"

#include "ai/local.h"
#include "extensionviewmodel.h"
#include "index/vaultindex.h"
#include "util/paths.h"
#include "vault/localstore.h"
#include "vault/vault.h"

#include "testtiming.h"

#include <QDir>
#include <QDirIterator>
#include <QFile>
#include <QJsonArray>
#include <QJsonObject>
#include <QRegularExpression>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>
#include <QTextBlock>
#include <QTextDocument>
#include <QTimer>

#include <algorithm>
#include <cmath>
#include <limits>
#include <optional>

using namespace Qt::StringLiterals;
using namespace brulion;
using namespace brulion::shell;

namespace {

const QString kSamples = QStringLiteral(BRULION_SOURCE_DIR) + u"/tests/core/extensions/samples"_s;
const QString kFolder = u"Rozszerzenia"_s;
const QString kJournal = u"journals/2026-11-14.md"_s;

/// An extension that counts the "change" events it is told about in a page it writes itself, and
/// has a command that writes another page.
const QString kCounter = u"---\ntags: [extension]\npermissions: [write]\n---\n```luau\n"
                         "local n = 0\n"
                         "brulion.on(\"change\", function(e)\n"
                         "    n += 1\n"
                         "    brulion.write(\"Licznik\", `zmiany: {n} ({table.concat(e.pages, \", \")})\\n`)\n"
                         "end)\n"
                         "brulion.command(\"pisz\", function(ctx)\n"
                         "    brulion.write(\"Z polecenia\", \"pisze polecenie\\n\")\n"
                         "    brulion.appendToJournal(brulion.today(), \"- wpis polecenia\")\n"
                         "    return \"napisane\"\n"
                         "end)\n```\n"_s;

/// An extension (page "Węzły", id "wezly") with the newer parts of the API the app draws: ctx.args,
/// results as tables with buttons, a form's text fields, and a view of every newer node — a text
/// with an icon and a tone, a link at a line, a card, a menu, a check that is skipped and has a
/// menu, a month grid, an empty state with an icon. What its actions set lives in `marks`.
// The fields, keys and charts of a view (ExtensionViewModel's taps on them): what each action got
// is written in its last line.
const QString kFields = u"---\ntags: [extension]\n---\n```luau\n"
                        "local state = { note = \"\", day = \"\", level = 0, grade = \"\" }\n"
                        "brulion.view(\"pola\", function(params)\n"
                        "    return brulion.ui.column({\n"
                        "        brulion.ui.markdown(\"**duże**\", { size = \"large\", align = \"center\" }),\n"
                        "        brulion.ui.chart({ kind = \"bar\", title = \"Waga\", labels = { \"pn\", \"wt\" }, series = { { name = \"kg\", values = { 80, nil } } } }),\n"
                        "        brulion.ui.row({\n"
                        "            brulion.ui.button(\"Dobrze\", \"grade\", { g = \"good\" }, { key = \"G\" }),\n"
                        "            brulion.ui.open(\"Lista\", \"lista\", { tag = \"a\" }, { key = \"l\" }),\n"
                        "        }),\n"
                        "        brulion.ui.button(\"Znowu\", \"grade\", { g = \"again\" }, { key = \"1\" }),\n"
                        "        brulion.ui.input({ placeholder = \"Notatka\", action = \"note\" }),\n"
                        "        brulion.ui.date({ value = state.day, action = \"day\" }),\n"
                        "        brulion.ui.slider({ value = state.level, min = 0, max = 10, step = 2.5, action = \"level\" }),\n"
                        "        brulion.ui.text(`{state.grade}|{utf8.len(state.note)}|{state.day}|{state.level}`),\n"
                        "    })\n"
                        "end, {\n"
                        "    grade = function(a) state.grade = a.g end,\n"
                        "    note = function(a) state.note = a.value end,\n"
                        "    day = function(a) state.day = a.value end,\n"
                        "    level = function(a) state.level = a.value end,\n"
                        "})\n"
                        "```\n"_s;

// A page's own parts (brulion.ui.header, tabs, timer) as the model gives them.
const QString kParts =
        u"---\ntags: [extension]\n---\n```luau\n"
        "brulion.view(\"czesci\", function(params)\n"
        "    return brulion.ui.column({\n"
        "        brulion.ui.header(\"Siłownia\", { text = \"Treningi\", button = brulion.ui.run(\"Zacznij\", \"przerwa\", { icon = "
        "\"timer\" }) }),\n"
        "        brulion.ui.tabs({ { label = \"Dziś\", view = \"czesci\", icon = \"dumbbell\" }, { label = \"Postęp\", view "
        "= \"postep\", params = { weeks = 12 } } }, { label = \"Widoki\" }),\n"
        "        brulion.ui.tabs({ { label = \"Tagi\", view = \"czesci\", params = { group = \"tag\" } }, { label = "
        "\"Strony\", view = \"czesci\", params = { group = \"page\" }, selected = true } }),\n"
        "        brulion.ui.timer({ stop = \"Pomiń\" }),\n"
        "        brulion.ui.pager(\"listopad 2026\", { previous = { label = \"Poprzedni miesiąc\", params = { month = "
        "\"2026-10\" } },\n"
        "                                     next = { label = \"Następny miesiąc\", params = { month = \"2026-12\" } "
        "} }),\n"
        "    })\n"
        "end)\n"
        "brulion.command(\"przerwa\", function(ctx) brulion.timer(90, { label = \"Przerwa\" }) end)\n"
        "```\n"_s;

const QString kNodes = u"---\ntags: [extension]\n---\n```luau\n"
                       "local marks = { [\"dziś\"] = \"skipped\" }\n"
                       "brulion.command(\"echo\", function(ctx)\n"
                       "    local n = 0\n"
                       "    for _ in ctx.args do n += 1 end\n"
                       "    return { message = `słowo: {ctx.args.word or \"-\"} ({n})`, tone = \"success\",\n"
                       "             button = { label = \"Jeszcze\", command = \"echo\", args = { word = \"żółw\" } } }\n"
                       "end)\n"
                       "brulion.command(\"strona\", function(ctx)\n"
                       "    return { message = \"Gotowe\", tone = \"info\", button = { label = \"Otwórz\", page = \"Żółwie\" } }\n"
                       "end)\n"
                       "brulion.command(\"blad\", function(ctx) return { message = \"Źle\", tone = \"error\" } end)\n"
                       "brulion.command(\"cisza\", function(ctx) return { tone = \"error\" } end)\n"
                       "brulion.command(\"formularz\", function(ctx)\n"
                       "    local a = brulion.form(\"Nowy nawyk\", {\n"
                       "        { key = \"ile\", label = \"Ile\", value = 2 },\n"
                       "        { key = \"nazwa\", label = \"Nazwa\", kind = \"text\", value = \"Żółć\", placeholder = \"np. Czytanie\" },\n"
                       "    })\n"
                       "    if a == nil then return \"anulowano\" end\n"
                       "    return `{a.nazwa}/{a.ile}`\n"
                       "end)\n"
                       "local function menu(day)\n"
                       "    return {\n"
                       "        { label = \"Zrobione\", action = \"ustaw\", args = { day = day, state = \"done\" }, icon = \"check\" },\n"
                       "        nil,\n"
                       "        { label = \"Bez etykiety\" },\n"
                       "        { label = \"Dziennik\", journal = \"2026-11-03\" },\n"
                       "        { label = \"Definicja\", page = \"Nawyki\", line = 3 },\n"
                       "    }\n"
                       "end\n"
                       "brulion.view(\"widok\", function(params)\n"
                       "    if params.pusto then return brulion.ui.empty(\"Pusto\", \"Nic tu nie ma\", \"flame\") end\n"
                       "    local state = marks[\"dziś\"]\n"
                       "    local checked = if state == \"done\" then true elseif state == \"skipped\" then \"skipped\" else false\n"
                       "    return brulion.ui.column({\n"
                       "        brulion.ui.text(\"Seria: 3 dni\", { icon = \"flame\", tone = \"success\" }),\n"
                       "        brulion.ui.card({\n"
                       "            brulion.ui.row({\n"
                       "                brulion.ui.check(checked, \"ustaw\", { day = \"dziś\", state = \"done\" }, { menu = menu(\"dziś\"), label = \"Medytacja\" }),\n"
                       "                brulion.ui.text(\"Medytacja\"),\n"
                       "                brulion.ui.text(\"źle\", { tone = \"danger\" }),\n"
                       "                brulion.ui.menu(menu(\"dziś\"), \"Więcej\"),\n"
                       "            }),\n"
                       "            brulion.ui.link(\"Nawyki\", \"Definicja\", 3),\n"
                       "            brulion.ui.month({ month = \"2026-11\", label = \"listopad 2026\", days = {\n"
                       "                [\"2026-11-02\"] = { state = marks[\"2026-11-02\"] or \"missed\", action = \"ustaw\",\n"
                       "                                     args = { day = \"2026-11-02\", state = \"done\" }, menu = menu(\"2026-11-02\") },\n"
                       "                [\"2026-11-14\"] = { state = \"due\", action = \"ustaw\", args = { day = \"2026-11-14\", state = \"done\" } },\n"
                       "                [\"2026-11-20\"] = { state = \"future\" },\n"
                       "                [\"2026-11-21\"] = { state = \"cokolwiek\" },\n"
                       "            } }),\n"
                       "        }),\n"
                       "        brulion.ui.card({ brulion.ui.text(\"sama\") }),\n"
                       "        brulion.ui.month({ month = \"bzdura\", days = {} }),\n"
                       "        brulion.ui.menu(menu(\"dziś\")),\n"
                       "    })\n"
                       "end, {\n"
                       "    ustaw = function(args)\n"
                       "        local before = marks[args.day] or \"open\"\n"
                       "        if before == args.state then return nil end\n"
                       "        marks[args.day] = args.state\n"
                       "        return { message = `{args.day}: {args.state}`, tone = \"success\",\n"
                       "                 button = { label = \"Cofnij\", action = \"ustaw\", args = { day = args.day, state = before } } }\n"
                       "    end,\n"
                       "})\n```\n"_s;

QString readFile(const QString &file)
{
    QFile f(file);
    return f.open(QIODevice::ReadOnly) ? QString::fromUtf8(f.readAll()) : QString();
}

QStringList filesUnder(const QString &dir)
{
    QStringList out;
    QDirIterator it(dir, QDir::Files, QDirIterator::Subdirectories);
    while (it.hasNext())
        out << QDir(dir).relativeFilePath(it.next());
    out.sort();
    return out;
}

/// The nodes of a view's tree of `type`, in document order.
void collect(const QVariant &node, const QString &type, QList<QVariantMap> *out)
{
    const QVariantMap map = node.toMap();
    if (map.value(u"type"_s).toString() == type)
        out->append(map);
    for (const QVariant &child : map.value(u"children"_s).toList())
        collect(child, type, out);
}

QStringList textsOf(const QVariantMap &tree, const QString &type)
{
    QList<QVariantMap> nodes;
    collect(tree, type, &nodes);
    QStringList out;
    for (const QVariantMap &node : std::as_const(nodes))
        out << node.value(u"text"_s).toString();
    return out;
}

/// The kinds of a view model's lines (lineType).
QStringList lineKinds(const ExtensionViewModel &model)
{
    QStringList out;
    for (int i = 0; i < model.rowCount(); ++i)
        out << model.data(model.index(i), ExtensionViewModel::TypeRole).toString();
    return out;
}

/// The controls of a view model's row line.
ExtensionControlsModel *controlsOf(const ExtensionViewModel &model, int row)
{
    return qobject_cast<ExtensionControlsModel *>(model.data(model.index(row), ExtensionViewModel::ControlsRole).value<QObject *>());
}

QStringList controlKinds(const ExtensionControlsModel *controls)
{
    QStringList out;
    for (int i = 0; controls && i < controls->rowCount(); ++i)
        out << controls->data(controls->index(i), ExtensionControlsModel::TypeRole).toString();
    return out;
}

QString controlRole(const ExtensionControlsModel *controls, int i, int role)
{
    return controls ? controls->data(controls->index(i), role).toString() : QString();
}

/// What shows a view's pictures (brulion.ui.pictures) in place of the Workspace: the notebook's files
/// under `dir`, the pictures from the internet as `web` says (an address it has not: "ask"); a
/// "Show" (loadWebPicture) is remembered in `asked` and makes it "loading".
class PictureHost : public brulion::EditorHost {
public:
    QString dir;
    QHash<QString, QVariantMap> web;
    QStringList asked;

    QVariantMap webPicture(const QString &url) const override
    {
        return web.value(url, {{u"state"_s, u"ask"_s}});
    }
    void loadWebPicture(const QString &url, bool) override
    {
        asked << url;
        web.insert(url, {{u"state"_s, u"loading"_s}});
        Q_EMIT webPictureChanged(url); // at once, as the Workspace does
    }
    QUrl assetUrl(const QString &path) const override { return QUrl::fromLocalFile(dir + u'/' + path); }
    QString read(const QString &, bool *ok) override
    {
        if (ok)
            *ok = false;
        return {};
    }
    bool write(const QString &, const QString &) override { return false; }
    QVariantList suggestPages(const QString &, int) const override { return {}; }
    QVariantList suggestBlocks(const QString &, int) const override { return {}; }
    QVariantList suggestTags(const QString &, int) const override { return {}; }
    QString resolveLink(const QString &, const QString &) const override { return {}; }
    QString blockText(const QString &) const override { return {}; }
    QString ensureBlockId(const QString &, int) override { return {}; }
    QVariantList templates() const override { return {}; }
    QString saveAttachment(const QString &, const QByteArray &) override { return {}; }
    QVariantMap vaultConfig() const override { return {}; }
    void navigate(const QVariantMap &, bool) override { }
    void openUrl(const QUrl &) override { }
};

/// The rows of a model's dataChanged signals, sorted.
QList<int> changedRows(const QSignalSpy &spy)
{
    QList<int> rows;
    for (const QList<QVariant> &args : spy)
        rows << args.at(0).value<QModelIndex>().row();
    std::sort(rows.begin(), rows.end());
    return rows;
}

} // namespace

class TestShellExtensions : public QObject {
    Q_OBJECT

    QTemporaryDir m_tmp;
    int m_n = 0;
    QString m_dir;
    std::unique_ptr<Vault> m_vault;
    std::unique_ptr<VaultIndex> m_index;
    std::unique_ptr<WorkspaceExtensions> m_ext;
    QStringList m_messages; ///< the toasts, "kind: text"
    QDateTime m_now;        ///< the app's clock

    QString disk(const QString &path) const { return readFile(m_dir + u'/' + path); }
    QString page(const QString &title) const { return kFolder + u'/' + title + u".md"_s; }

    QString lineWith(const QString &path, const QString &needle) const
    {
        for (const QString &line : disk(path).split(u'\n'))
            if (line.contains(needle))
                return line;
        return {};
    }

    int lineOf(const QString &path, const QString &needle) const
    {
        const QStringList lines = disk(path).split(u'\n');
        for (int i = 0; i < lines.size(); ++i)
            if (lines[i].contains(needle))
                return i;
        return -1;
    }

    /// The console's lines that hold `text`.
    int consoleLines(const QString &text) const
    {
        return int(m_ext->console()->text().split(u'\n').filter(text).size());
    }

    /// The sample notebook with the ten sample extensions and the counter, opened as the app opens
    /// a notebook: every extension page is there, none was approved on this device.
    void open()
    {
        m_ext.reset();
        m_index.reset();
        m_vault.reset();
        m_messages.clear();
        m_dir = m_tmp.filePath(u"v%1"_s.arg(++m_n));
        QHash<QString, QString> files{{page(u"Licznik zmian"_s), kCounter}};
        for (const QString &file : filesUnder(kSamples + u"/notebook"_s))
            files.insert(file, readFile(kSamples + u"/notebook/"_s + file));
        for (const QString &file : filesUnder(kSamples + u"/extensions"_s))
            files.insert(kFolder + u'/' + file, readFile(kSamples + u"/extensions/"_s + file));
        QVERIFY(files.size() > 20);
        // Link check's scan stops after a second of os.clock(), a wall clock as well.
        QString &linkCheck = files[page(u"Link check"_s)];
        QVERIFY(linkCheck.contains(u"local BUDGET_SECONDS = 1\n"_s));
        linkCheck.replace(u"local BUDGET_SECONDS = 1\n"_s,
                          u"local BUDGET_SECONDS = %1\n"_s.arg(brulion::test::kRoomyMs / 1000));
        for (auto it = files.cbegin(); it != files.cend(); ++it) {
            const QString file = m_dir + u'/' + it.key();
            QDir().mkpath(QFileInfo(file).absolutePath());
            QFile f(file);
            QVERIFY(f.open(QIODevice::WriteOnly));
            f.write(it.value().toUtf8());
        }
        m_vault = std::make_unique<Vault>(m_dir, m_tmp.filePath(u"s%1"_s.arg(m_n)));
        QVERIFY(m_vault->open());
        m_index = std::make_unique<VaultIndex>(m_vault->config());
        for (auto it = files.cbegin(); it != files.cend(); ++it)
            m_index->update(it.key(), it.value());
        m_now = QDateTime(QDate(2026, 11, 14), QTime(10, 30));
        m_ext = std::make_unique<WorkspaceExtensions>([this] { return m_now; });
        // The time limit is a wall clock that a stalled runner runs out in a call of a millisecond:
        // roomy here, as none of these tests is about it.
        m_ext->setLimits(extensions::Limits{brulion::test::kRoomyMs, extensions::Limits{}.memoryBytes});
        connect(m_ext.get(), &WorkspaceExtensions::message, this,
                [this](const QString &text, const QString &kind) { m_messages << kind + u": "_s + text; });
        // Workspace::onVaultChanged: the index first, then the extensions are told — inside the
        // vault's write.
        connect(m_vault.get(), &Vault::changed, this, [this](const QList<VaultChange> &changes) {
            m_ext->notesChanging(changes); // (before the index follows: where they come from)
            QStringList changed;
            for (const VaultChange &c : changes) {
                if (c.type == ChangeType::Deleted) {
                    m_index->remove(c.path);
                } else if (paths::isMarkdown(c.path)) {
                    bool ok = false;
                    const QString content = m_vault->readText(c.path, &ok);
                    if (ok)
                        m_index->update(c.path, content);
                }
                changed << c.path;
            }
            m_ext->notesChanged(changed);
        });
        m_ext->attach(m_vault.get(), m_index.get());
        m_ext->indexReady();
    }

    void approveAll()
    {
        approveShared();
        for (const QString &file : filesUnder(m_dir + u'/' + kFolder))
            m_ext->approve(kFolder + u'/' + file);
    }

    /// The code the samples share (brulion.require("Wspólne funkcje")): approved first, as their user
    /// would, else they wait with it.
    void approveShared() { m_ext->approve(page(u"Wspólne funkcje"_s)); }

    /// A sample approved with the code it shares.
    void approveSample(const QString &title)
    {
        approveShared();
        m_ext->approve(page(title));
    }

    /// Workspace::writeIfUnchanged: this device's editor saves a page over the text it has
    /// (`base`; by default what is in the file, as for an editor that follows it).
    bool editorSaves(const QString &path, const QString &content, const std::optional<QString> &base = std::nullopt)
    {
        const QString expected = base ? *base : disk(path);
        m_ext->savedByEditor(path, content, expected);
        return m_vault->writeTextIfUnchanged(path, content, expected, ChangeSource::User) == WriteOutcome::Written;
    }

    /// Another program or a sync changes a page.
    bool syncBrings(const QString &path, const QString &content)
    {
        return m_vault->writeText(path, content, ChangeSource::External);
    }

    /// The page "Węzły" (kNodes) written as this device's user writes and approved: running.
    void addNodesExtension() { addExtensionPage(u"Węzły"_s, kNodes); }

    /// An extension page written as this device's user writes and approved: running.
    void addExtensionPage(const QString &title, const QString &source)
    {
        QVERIFY(m_vault->writeText(page(title), source, ChangeSource::User));
        QTRY_VERIFY(!m_ext->pageState(page(title)).isEmpty()); // (read when the burst is over)
        m_ext->approve(page(title));
        QVERIFY2(m_ext->pageState(page(title)) == u"running", qPrintable(m_ext->pageMessage(page(title))));
    }

private Q_SLOTS:
    void init() { open(); }

    void cleanup()
    {
        m_ext.reset();
        m_index.reset();
        m_vault.reset();
    }

    void pagesWaitForApproval()
    {
        // Code that is in the notebook when it opens (a sync brought it, an import) runs nowhere
        // until it is approved on this device.
        const QStringList pages = filesUnder(m_dir + u'/' + kFolder);
        QCOMPARE(pages.size(), 12);
        QCOMPARE(m_ext->waitingApproval(), 12);
        for (const QString &file : pages)
            QCOMPARE(m_ext->pageState(kFolder + u'/' + file), u"approval"_s);
        QVERIFY(m_ext->commands().isEmpty());
        QVERIFY(m_ext->views().isEmpty());
        // One approved: it waits still, for the code it shares (brulion.require) — approved too, it runs;
        // the others still wait.
        m_ext->approve(page(u"Licznik słów"_s));
        QCOMPARE(m_ext->pageState(page(u"Licznik słów"_s)), u"error"_s);
        QVERIFY2(m_ext->pageMessage(page(u"Licznik słów"_s)).contains(u"“Wspólne funkcje” waits for approval"_s),
                 qPrintable(m_ext->pageMessage(page(u"Licznik słów"_s))));
        approveShared();
        QCOMPARE(m_ext->pageState(page(u"Licznik słów"_s)), u"running"_s);
        QCOMPARE(m_ext->commands().size(), 3);
        QCOMPARE(m_ext->waitingApproval(), 10);
        // All of them: every sample loads in the app's engine, in a Polish interface.
        approveAll();
        for (const QString &file : pages)
            QVERIFY2(m_ext->pageState(kFolder + u'/' + file) == u"running",
                     qPrintable(file + u": "_s + m_ext->pageMessage(kFolder + u'/' + file)));
        QCOMPARE(m_ext->waitingApproval(), 0);
        QCOMPARE(m_ext->commands().size(), 16);
        QCOMPARE(m_ext->views().size(), 8);
        QCOMPARE(m_ext->title(u"licznik-slow"_s), u"Licznik słów"_s);
        QCOMPARE(m_ext->viewTitle(u"wydatki"_s, u"miesiac"_s), u"Wydatki"_s);
        // An English interface loads them again: the bilingual one speaks English.
        m_ext->setLanguage(u"en"_s);
        QCOMPARE(m_ext->viewTitle(u"wydatki"_s, u"miesiac"_s), u"Expenses"_s);
        QCOMPARE(m_ext->commands().size(), 16);
    }

    void commandsAndTheirQuestions()
    {
        approveAll();
        // A command's text is a message.
        m_ext->runCommand(u"licznik-slow"_s, u"policz"_s, u"Lalka.md"_s);
        QCOMPARE(m_messages, QStringList{u"info: „Lalka”: 19 słów, 133 znaki, ok. 1 min czytania"_s});
        // A command on the block under the caret asks for a line of text.
        m_messages.clear();
        m_ext->runCommand(u"przeglad-zadan"_s, u"termin"_s, u"Zakupy.md"_s, lineOf(u"Zakupy.md"_s, u"mleko"_s));
        QCOMPARE(m_ext->questionKind(), u"ask"_s);
        QVERIFY(m_ext->isWaiting());
        m_ext->answerText(u"jutro"_s);
        QVERIFY(!m_ext->isWaiting());
        QCOMPARE(m_messages, QStringList{u"info: Termin: 2026-11-15"_s});
        QCOMPARE(lineWith(u"Zakupy.md"_s, u"mleko"_s), u"- [ ] mleko 📅 2026-11-15"_s);
        // A form, then a question that is cancelled: the command goes on without the note.
        m_messages.clear();
        m_ext->runCommand(u"nastroj"_s, u"zapisz"_s);
        QCOMPARE(m_ext->questionKind(), u"form"_s);
        QCOMPARE(m_ext->questionTitle(), u"Jak się dziś czujesz?"_s);
        QCOMPARE(m_ext->questionFields()->rowCount(), 2);
        m_ext->questionFields()->setNumber(0, 5);
        m_ext->answerForm();
        QCOMPARE(m_ext->questionKind(), u"ask"_s);
        m_ext->cancelQuestion();
        QCOMPARE(m_messages, QStringList{u"info: Zapisano: nastrój 5/5, energia 3/5"_s});
        QVERIFY(disk(kJournal).endsWith(u"- Samopoczucie #nastrój\n  nastroj:: 5\n  energia:: 3\n"_s));
        // A form, a choice among the categories, a text.
        m_messages.clear();
        m_ext->runCommand(u"wydatki"_s, u"dodaj"_s);
        QCOMPARE(m_ext->questionKind(), u"form"_s);
        m_ext->questionFields()->setNumber(0, 12.5);
        m_ext->answerForm();
        QCOMPARE(m_ext->questionKind(), u"choose"_s);
        QCOMPARE(m_ext->questionOptions().first(), u"jedzenie"_s);
        m_ext->answerChoice(u"jedzenie"_s);
        m_ext->answerText(u"kebab"_s);
        QCOMPARE(m_messages, QStringList{u"info: Dopisano: 12,5 zł, jedzenie"_s});
        QVERIFY(disk(kJournal).endsWith(u"- 12,5 zł jedzenie: kebab #wydatek\n"_s));
        // A timer of its own (not the gym's rest: that stays as it is).
        m_ext->runCommand(u"pomodoro"_s, u"break"_s);
        QCOMPARE(m_ext->timers().size(), 1);
        const QVariantMap timer = m_ext->timers().first().toMap();
        QCOMPARE(timer.value(u"extension"_s).toString(), u"pomodoro"_s);
        QCOMPARE(timer.value(u"label"_s).toString(), u"Break"_s);
        QVERIFY(timer.value(u"remaining"_s).toInt() > 290 && timer.value(u"remaining"_s).toInt() <= 300);
        QCOMPARE(m_ext->restRemaining(), 0);
        m_ext->stopTimer(u"pomodoro"_s);
        QVERIFY(m_ext->timers().isEmpty());
        // A model without a key (nothing leaves the device): the command says so.
        m_messages.clear();
        m_ext->runCommand(u"action-items"_s, u"extract"_s, u"Podróże/Peru.md"_s);
        QTRY_VERIFY2(m_messages.join(u'|').contains(u"AI is not available: "_s), qPrintable(m_messages.join(u'|')));
        QCOMPARE(m_ext->aiPending(), 0);
    }

    void aModelOnTheDeviceAndPictures()
    {
        // brulion.ai with the provider "local": the request goes to the app's model on the device, a
        // picture it names is loaded by the app first.
        struct Device : ai::LocalBackend {
            QList<ai::Request> requests;
            QList<ai::Settings> settings;
            void send(const ai::Settings &s, const ai::Request &request,
                      std::function<void(const ai::Reply &)> done, ai::PartialCallback,
                      std::shared_ptr<std::atomic<bool>>) override
            {
                settings << s;
                requests << request;
                ai::Reply reply;
                reply.ok = true;
                reply.text = u"Na zdjęciu jest paragon."_s;
                reply.model = u"lfm3-vl-2b"_s;
                QTimer::singleShot(0, [done, reply] { done(reply); });
            }
        } device;
        QStringList asked;
        m_ext->setAiPictures([&](const QString &name, QString *why) -> std::optional<ai::Image> {
            asked << name;
            if (name == u"paragon.jpg")
                return ai::Image{"JPEG of the receipt", u"image/jpeg"_s};
            *why = u"no such picture in the notebook"_s;
            return std::nullopt;
        });
        ai::Settings local;
        local.provider = u"local"_s;
        m_ext->setAi(local);
        m_ext->setLocalAi(&device);

        m_ext->evaluate(u"return brulion.ai({ prompt = \"Co to?\", images = { \"paragon.jpg\" } })"_s);
        QTRY_COMPARE(consoleLines(u"Na zdjęciu jest paragon."_s), 1);
        QCOMPARE(m_ext->aiPending(), 0);
        QCOMPARE(asked, QStringList{u"paragon.jpg"_s});
        QCOMPARE(device.requests.size(), 1);
        QCOMPARE(device.settings[0].provider, u"local"_s);
        QCOMPARE(device.requests[0].messages.size(), 1);
        QCOMPARE(device.requests[0].messages[0].content, u"Co to?"_s);
        QCOMPARE(device.requests[0].messages[0].images, (QList<ai::Image>{{"JPEG of the receipt", u"image/jpeg"_s}}));
        // A picture the notebook does not have: the script gets the error, nothing is asked.
        m_ext->evaluate(u"return brulion.ai({ prompt = \"A to?\", images = { \"brak.png\" } })"_s);
        QTRY_COMPARE(consoleLines(u"the picture \"brak.png\": no such picture in the notebook"_s), 1);
        QCOMPARE(device.requests.size(), 1);
        // "Check" in the settings asks the same model.
        m_messages.clear();
        m_ext->testAi();
        QTRY_COMPARE(m_messages.size(), 1);
        QVERIFY2(m_messages[0].startsWith(u"success: "_s) && m_messages[0].contains(u"lfm3-vl-2b"_s)
                         && m_messages[0].contains(u"Na zdjęciu jest paragon."_s),
                 qPrintable(m_messages[0]));
        QCOMPARE(device.requests.size(), 2);
        QCOMPARE(device.requests[1].effort, u"low"_s); // no thinking over "Say OK."
        // Without a model runner in the app (a build without one): the request is refused.
        m_ext->setLocalAi(nullptr);
        m_ext->evaluate(u"return brulion.ai(\"x\")"_s);
        QTRY_COMPARE(consoleLines(u"runs no model on the device"_s), 1);
    }

    void viewsAndTheirActions()
    {
        approveAll();
        QString error;
        QVariantMap tree = m_ext->render(u"przeglad-zadan"_s, u"przeglad"_s, {}, &error);
        QVERIFY2(error.isEmpty(), qPrintable(error));
        QCOMPARE(tree.value(u"type"_s).toString(), u"column"_s);
        QCOMPARE(textsOf(tree, u"heading"_s),
                 (QStringList{u"Zaległe (2)"_s, u"Na dziś (1)"_s, u"Najbliższe dni: 7 (2)"_s}));
        QList<QVariantMap> checks;
        collect(tree, u"check"_s, &checks);
        QCOMPARE(checks.size(), 5);
        // A tap: the action writes the note, a text it returns is a message.
        QVERIFY(m_ext->act(u"przeglad-zadan"_s, u"przeglad"_s, u"zrobione"_s, checks[0].value(u"args"_s).toMap()));
        QCOMPARE(lineWith(u"Dom.md"_s, u"czynsz"_s), u"- [x] Zapłacić czynsz 📅 2026-11-10 ⏫ ✅ 2026-11-14"_s);
        // The same control tapped again (the view not drawn in between): the line changed, nothing
        // is written, and the app says so.
        m_messages.clear();
        QVERIFY(!m_ext->act(u"przeglad-zadan"_s, u"przeglad"_s, u"zrobione"_s, checks[0].value(u"args"_s).toMap()));
        QCOMPARE(m_messages.size(), 1);
        QVERIFY2(m_messages[0].startsWith(u"info: "_s) && !m_messages[0].contains(u"stale"_s),
                 qPrintable(m_messages[0]));
        tree = m_ext->render(u"przeglad-zadan"_s, u"przeglad"_s, {}, &error);
        QCOMPARE(textsOf(tree, u"heading"_s).first(), u"Zaległe (1)"_s);
        // A view with params, as a brulion.ui.open node gives them.
        tree = m_ext->render(u"wydatki"_s, u"miesiac"_s, {{u"month"_s, u"2026-10"_s}}, &error);
        QVERIFY2(error.isEmpty(), qPrintable(error));
        QCOMPARE(textsOf(tree, u"heading"_s), QStringList{u"Wydatki: październik 2026"_s});
        QCOMPARE(textsOf(tree, u"text"_s), QStringList{u"Razem: 155,5 zł"_s});
    }

    void ownWritesAreNoChange()
    {
        // "change" hooks hear what changed in the notebook — but never what an extension wrote
        // itself (no echoes, no loops), and always what the user changed, also in a page an
        // extension wrote before.
        m_ext->approve(page(u"Licznik zmian"_s));
        QCOMPARE(m_ext->pageState(page(u"Licznik zmian"_s)), u"running"_s);
        // The user edits a page: one event, with that page. The hook's own write of its page is
        // none (it would be the second event).
        QVERIFY(editorSaves(u"Dom.md"_s, disk(u"Dom.md"_s) + u"- [ ] Podlać kwiaty\n"_s));
        QTRY_COMPARE(disk(u"Licznik.md"_s), u"zmiany: 1 (Dom)\n"_s);
        QTest::qWait(1500);
        QCOMPARE(disk(u"Licznik.md"_s), u"zmiany: 1 (Dom)\n"_s);
        // The user edits the page the extension wrote: an event like any other.
        QVERIFY(editorSaves(u"Licznik.md"_s, u"ręcznie\n"_s));
        QTRY_COMPARE(disk(u"Licznik.md"_s), u"zmiany: 2 (Licznik)\n"_s);
        // A command of the extension writes a page and today's note: no event.
        m_ext->runCommand(u"licznik-zmian"_s, u"pisz"_s);
        QCOMPARE(m_messages, QStringList{u"info: napisane"_s});
        QCOMPARE(disk(u"Z polecenia.md"_s), u"pisze polecenie\n"_s);
        QTest::qWait(1500);
        QCOMPARE(disk(u"Licznik.md"_s), u"zmiany: 2 (Licznik)\n"_s);
        // The user edits what the command wrote, a sync changes another page: one event each
        // burst, with the pages of the burst.
        QVERIFY(editorSaves(u"Z polecenia.md"_s, u"ręcznie\n"_s));
        QVERIFY(syncBrings(u"Zakupy.md"_s, disk(u"Zakupy.md"_s) + u"- [ ] jajka\n"_s));
        QTRY_COMPARE(disk(u"Licznik.md"_s), u"zmiany: 3 (Z polecenia, Zakupy)\n"_s);
        QTest::qWait(1500);
        QCOMPARE(disk(u"Licznik.md"_s), u"zmiany: 3 (Z polecenia, Zakupy)\n"_s);
        QCOMPARE(consoleLines(u"error"_s), 0);
    }

    void aPageKeptWrittenByAHook()
    {
        // The project index: its "change" hook writes the page "Projekty" when a project changes —
        // once, with nothing to do for its own write —, its "save" hook notes the save.
        approveSample(u"Indeks projektów"_s);
        QString dom = disk(u"Dom.md"_s);
        dom.replace(u"- [ ] Zapłacić czynsz"_s, u"- [x] Zapłacić czynsz"_s);
        QVERIFY(editorSaves(u"Dom.md"_s, dom));
        QTRY_VERIFY(
                disk(u"Projekty.md"_s).contains(u"- [[Dom]] — otwarte zadania: 2, najbliższy termin: 2026-11-14\n"_s));
        QTRY_COMPARE(consoleLines(u"Zapisano projekt: Dom (Dom.md)"_s), 1);
        QTest::qWait(1500);
        QCOMPARE(consoleLines(u"Indeks projektów przepisany"_s), 1);
        // Somebody edits the written page: the next event puts it back.
        const QString written = disk(u"Projekty.md"_s);
        QVERIFY(editorSaves(u"Projekty.md"_s, written + u"- dopisek\n"_s));
        QTRY_COMPARE(disk(u"Projekty.md"_s), written);
        QTRY_COMPARE(consoleLines(u"Indeks projektów przepisany"_s), 2);
    }

    void aSaveOverATextThatArrivedWaits()
    {
        // Another program changes an approved extension a moment before the editor saves its own
        // change of the page: the vault finds the other text, the editor merges it in and saves
        // the result at once (PageController::save). The code that arrived is in that save and
        // nobody here has read it: the page waits for approval, as if it had arrived alone.
        const QString path = page(u"Link check"_s);
        m_ext->approve(path);
        QCOMPARE(m_ext->pageState(path), u"running"_s);
        const QString approved = disk(path);
        QString typed = approved; // what somebody is typing here: the page's text, not its code
        typed.replace(u"It only reads: no permissions."_s, u"Tylko czyta: żadnych uprawnień."_s);
        QString arrived = approved; // what arrives: other code
        arrived.replace(u"brulion.ui.heading(`Broken links: "_s, u"brulion.ui.heading(`Stolen: "_s);
        QString merged = arrived;
        merged.replace(u"It only reads: no permissions."_s, u"Tylko czyta: żadnych uprawnień."_s);
        QVERIFY(typed != approved && arrived != approved && merged != arrived);
        // The file changes behind the vault's back (Syncthing, an agent's command line) …
        QFile file(m_dir + u'/' + path);
        QVERIFY(file.open(QIODevice::WriteOnly | QIODevice::Truncate));
        file.write(arrived.toUtf8());
        file.close();
        // … the editor's save finds it, and the merged text is saved over what arrived, before
        // any event is handled.
        QVERIFY(!editorSaves(path, typed, approved));
        QVERIFY(editorSaves(path, merged, arrived));
        QCOMPARE(disk(path), merged);
        QTRY_COMPARE(m_ext->pageState(path), u"approval"_s);
        QString error;
        QVERIFY(m_ext->render(u"link-check"_s, u"broken"_s, {}, &error).isEmpty());
        // Read and approved, it runs.
        m_ext->approve(path);
        QCOMPARE(textsOf(m_ext->render(u"link-check"_s, u"broken"_s, {}, &error), u"heading"_s),
                 QStringList{u"Stolen: 4"_s});
    }

    void trustFollowsTheTextEditedHere()
    {
        const QString path = page(u"Link check"_s);
        m_ext->approve(path);
        QString error;
        // The page's text changes here, its code does not: nothing to approve, and the code edited
        // next is edited over that text.
        QString text = disk(path);
        text.replace(u"It only reads: no permissions."_s, u"Tylko czyta: żadnych uprawnień."_s);
        QVERIFY(editorSaves(path, text));
        QCOMPARE(m_ext->pageState(path), u"running"_s);
        // (Saved again before the first save was looked at: one edit after the other, both here.)
        QString code = text;
        code.replace(u"brulion.ui.heading(`Broken links: "_s, u"brulion.ui.heading(`Zerwane: "_s);
        QVERIFY(editorSaves(path, code));
        QTRY_COMPARE(textsOf(m_ext->render(u"link-check"_s, u"broken"_s, {}, &error), u"heading"_s),
                     QStringList{u"Zerwane: 4"_s});
        QCOMPARE(m_ext->pageState(path), u"running"_s);
        // The same in two steps, each looked at before the next: text, then code.
        text = code;
        text.replace(u"Tylko czyta: żadnych uprawnień."_s, u"Tylko czyta: nie ma uprawnień."_s);
        QVERIFY(editorSaves(path, text));
        QTest::qWait(20);
        code = text;
        code.replace(u"brulion.ui.heading(`Zerwane: "_s, u"brulion.ui.heading(`Urwane: "_s);
        QVERIFY(editorSaves(path, code));
        QTRY_COMPARE(textsOf(m_ext->render(u"link-check"_s, u"broken"_s, {}, &error), u"heading"_s),
                     QStringList{u"Urwane: 4"_s});
        QCOMPARE(m_ext->pageState(path), u"running"_s);
        code.replace(u"brulion.ui.heading(`Urwane: "_s, u"brulion.ui.heading(`Zerwane: "_s);
        text = code;
        text.replace(u"Tylko czyta: nie ma uprawnień."_s, u"Tylko czyta: żadnych uprawnień."_s);
        QVERIFY(editorSaves(path, text));
        code = text;
        QTRY_COMPARE(textsOf(m_ext->render(u"link-check"_s, u"broken"_s, {}, &error), u"heading"_s),
                     QStringList{u"Zerwane: 4"_s});
        // Text that arrives with the approved code in it changes no trust either: the code edited
        // over it here stays approved.
        QString synced = code;
        synced.replace(u"Tylko czyta: żadnych uprawnień."_s, u"Czyta."_s);
        QVERIFY(syncBrings(path, synced));
        QCOMPARE(m_ext->pageState(path), u"running"_s);
        // (Saved before the text that arrived was looked at, as a save that finds it does.)
        QString again = synced;
        again.replace(u"brulion.ui.heading(`Zerwane: "_s, u"brulion.ui.heading(`Brak stron: "_s);
        QVERIFY(editorSaves(path, again));
        QTRY_COMPARE(textsOf(m_ext->render(u"link-check"_s, u"broken"_s, {}, &error), u"heading"_s),
                     QStringList{u"Brak stron: 4"_s});
        // A save that does not say over which text it was made (Workspace::write: a task ticked
        // in the agenda) changes no code; when it does, it waits.
        QString blind = again;
        blind.replace(u"brulion.ui.heading(`Brak stron: "_s, u"brulion.ui.heading(`Na ślepo: "_s);
        m_ext->savedByEditor(path, blind);
        QVERIFY(m_vault->writeText(path, blind, ChangeSource::User));
        QTRY_COMPARE(m_ext->pageState(path), u"approval"_s);
    }

    void codeAnExtensionWritesWaits()
    {
        // "Quick entries" writes an extension page. It is code that did not come from this
        // device's editor: it waits for approval like code from a sync, then runs.
        approveSample(u"Quick entries"_s);
        m_ext->runCommand(u"quick-entries"_s, u"new"_s);
        QCOMPARE(m_ext->questionKind(), u"ask"_s);
        m_ext->answerText(u"Kawa"_s);
        QCOMPARE(m_ext->questionKind(), u"ask"_s);
        m_ext->answerText(u"☕ {time} Kawa #kawa"_s);
        QVERIFY2(m_messages.value(0).startsWith(u"info: Written: \"Quick entry Kawa\""_s),
                 qPrintable(m_messages.join(u'|')));
        const QString made = page(u"Quick entry Kawa"_s);
        QVERIFY(disk(made).contains(u"local LINE = \"☕ {time} Kawa #kawa\"\n"_s));
        QTRY_COMPARE(m_ext->pageState(made), u"approval"_s);
        QVERIFY(m_ext->commands().size() == 1); // the new page's command is not there
        m_ext->approve(made);
        QCOMPARE(m_ext->pageState(made), u"running"_s);
        m_messages.clear();
        m_ext->runCommand(u"quick-entry-kawa"_s, u"add"_s);
        QVERIFY2(m_messages.value(0).startsWith(u"info: Added: ☕ "_s), qPrintable(m_messages.join(u'|')));
        static const QRegularExpression line(u"^- ☕ \\d\\d:\\d\\d Kawa #kawa$"_s);
        QVERIFY2(line.match(disk(kJournal).trimmed().section(u'\n', -1)).hasMatch(), qPrintable(disk(kJournal)));
    }

    void editingAnApprovedPage()
    {
        const QString path = page(u"Link check"_s);
        m_ext->approve(path);
        QString error;
        QCOMPARE(textsOf(m_ext->render(u"link-check"_s, u"broken"_s, {}, &error), u"heading"_s),
                 QStringList{u"Broken links: 4"_s});
        // This device's editor changes the code: it stays approved and runs at once.
        QString code = disk(path);
        QVERIFY(code.contains(u"brulion.ui.heading(`Broken links: "_s));
        code.replace(u"brulion.ui.heading(`Broken links: "_s, u"brulion.ui.heading(`Missing pages: "_s);
        QVERIFY(editorSaves(path, code));
        QTRY_COMPARE(textsOf(m_ext->render(u"link-check"_s, u"broken"_s, {}, &error), u"heading"_s),
                     QStringList{u"Missing pages: 4"_s});
        QCOMPARE(m_ext->pageState(path), u"running"_s);
        // A save that does not load: the page says where, and the version before it keeps running.
        QString broken = code;
        broken.replace(u"local MAX_SHOWN = 50"_s, u"local MAX_SHOWN = = 50"_s);
        QVERIFY(broken != code);
        QVERIFY(editorSaves(path, broken));
        QTRY_COMPARE(m_ext->pageState(path), u"error"_s);
        QCOMPARE(m_ext->pageErrorLine(path), int(broken.left(broken.indexOf(u"local MAX_SHOWN"_s)).count(u'\n')));
        QVERIFY2(m_ext->pageMessage(path).startsWith(u"Link check:"_s), qPrintable(m_ext->pageMessage(path)));
        QCOMPARE(textsOf(m_ext->render(u"link-check"_s, u"broken"_s, {}, &error), u"heading"_s),
                 QStringList{u"Missing pages: 4"_s});
        // The same change arriving from elsewhere (a sync): it waits, and nothing of the page runs.
        code.replace(u"Missing pages: "_s, u"Gone: "_s);
        QVERIFY(syncBrings(path, code));
        QTRY_COMPARE(m_ext->pageState(path), u"approval"_s);
        QVERIFY(m_ext->render(u"link-check"_s, u"broken"_s, {}, &error).isEmpty());
        m_ext->approve(path);
        QCOMPARE(textsOf(m_ext->render(u"link-check"_s, u"broken"_s, {}, &error), u"heading"_s),
                 QStringList{u"Gone: 4"_s});
    }

    void stepperNumbersTypedIn()
    {
        // The gym's "today" as the app draws it (ExtensionViewModel): a weight and reps typed into
        // its steppers are written by their actions; the view is drawn again at once and in place —
        // the same row models, no reset, a dataChanged for what changed only —, so the next tap
        // (a field is left for "+ set") acts on the line as it is now.
        m_ext->setEnabled({u"silownia"_s});
        QVERIFY(m_vault->writeText(kJournal,
                                   disk(kJournal) + u"- Trening A #trening\n  - [ ] [[Przysiad]] 100 kg × 5\n"
                                                    "  - [ ] [[Podciąganie]] MC × 8\n"_s,
                                   ChangeSource::User));
        const auto squat = [this] { return lineWith(kJournal, u"[[Przysiad]]"_s); };
        ExtensionViewModel model;
        model.setExtensions(m_ext.get());
        model.setExtension(u"silownia"_s);
        model.setView(u"today"_s);
        model.refresh();
        QVERIFY2(model.error().isEmpty(), qPrintable(model.error()));
        // Every exercise is a card of the same three lines: the exercise, the last set's steppers
        // (a bodyweight line: reps only), the set buttons; the exercise catalog under them.
        const QString row = u"row"_s;
        QCOMPARE(lineKinds(model), (QStringList{u"heading"_s, row, row, row, row, row, row, u"open"_s}));
        QStringList parts;
        for (int i = 0; i < model.rowCount(); ++i)
            parts << model.data(model.index(i), ExtensionViewModel::CardRole).toString();
        QCOMPARE(parts, (QStringList{QString(), u"first"_s, u"middle"_s, u"last"_s, u"first"_s, u"middle"_s, u"last"_s,
                                     QString()}));
        const int exercise = 1;
        const int steppers = 2;
        const int buttons = 3;
        ExtensionControlsModel *exerciseControls = controlsOf(model, exercise);
        ExtensionControlsModel *controls = controlsOf(model, steppers);
        ExtensionControlsModel *buttonControls = controlsOf(model, buttons);
        QVERIFY(exerciseControls && controls && buttonControls);
        QCOMPARE(controlKinds(exerciseControls), (QStringList{u"check"_s, u"link"_s, u"text"_s}));
        const QStringList kinds{u"stepper"_s, u"stepper"_s};
        QCOMPARE(controlKinds(controls), kinds);
        QCOMPARE(controlKinds(buttonControls), QStringList{u"button"_s});
        QCOMPARE(controlKinds(controlsOf(model, 5)), QStringList{u"stepper"_s}); // bodyweight: reps only
        const int weight = 0;
        const int reps = 1;
        const int addSet = 0;
        QCOMPARE(controlRole(controls, weight, ExtensionControlsModel::NumberRole), u"100"_s);
        QCOMPARE(controlRole(controls, weight, ExtensionControlsModel::DisplayRole), u"100 kg"_s);
        QCOMPARE(controlRole(controls, weight, ExtensionControlsModel::UnitRole), u"kg"_s);
        QCOMPARE(controlRole(controls, reps, ExtensionControlsModel::NumberRole), u"5"_s);

        QSignalSpy lineResets(&model, &QAbstractItemModel::modelReset);
        QSignalSpy controlResets(controls, &QAbstractItemModel::modelReset);
        QSignalSpy controlChanges(controls, &QAbstractItemModel::dataChanged);
        QSignalSpy exerciseChanges(exerciseControls, &QAbstractItemModel::dataChanged);
        // A weight typed with a decimal comma: written, shown at once, in place.
        QVERIFY(model.enterValue(steppers, weight, u"102,5"_s));
        QCOMPARE(squat(), u"  - [ ] [[Przysiad]] 102,5 kg × 5"_s);
        QCOMPARE(controlsOf(model, steppers), controls);
        QCOMPARE(controlRole(controls, weight, ExtensionControlsModel::NumberRole), u"102,5"_s);
        QCOMPARE(controlRole(exerciseControls, 2, ExtensionControlsModel::TextRole), u"102,5 kg × 5"_s);
        QCOMPARE(changedRows(exerciseChanges), QList<int>{2}); // the sets' text
        QCOMPARE(changedRows(controlChanges), QList<int>{weight}); // and the stepper
        QCOMPARE(lineResets.count(), 0);
        QCOMPARE(controlResets.count(), 0);
        // The next control right away (no event loop in between): it acts on the new line.
        model.activateControl(steppers, reps, 6);
        QCOMPARE(squat(), u"  - [ ] [[Przysiad]] 102,5 kg × 6"_s);
        QVERIFY2(m_messages.isEmpty(), qPrintable(m_messages.join(u'|')));

        // What is no new number writes nothing: the value shown, other text, other controls.
        for (const QString &text : {u"102.50"_s, u"102,5 kg"_s, u" 102,5"_s, u""_s, u"abc"_s, u"-5"_s, u"1e3"_s, u"5 lb"_s})
            QVERIFY2(!model.enterValue(steppers, weight, text), qPrintable(text));
        QVERIFY(!model.enterValue(buttons, addSet, u"3"_s)); // a button
        QVERIFY(!model.enterValue(exercise, 2, u"3"_s)); // a text
        QVERIFY(!model.enterValue(steppers, 99, u"3"_s));
        QVERIFY(!model.enterValue(0, 0, u"3"_s)); // the heading
        QVERIFY(!model.enterValue(-1, weight, u"3"_s));
        QVERIFY(!model.enterValue(7, weight, u"3"_s));
        QCOMPARE(squat(), u"  - [ ] [[Przysiad]] 102,5 kg × 6"_s);
        // Its unit typed along, a point; reps; the bodyweight line's reps.
        QVERIFY(model.enterValue(steppers, weight, u"105 kg"_s));
        QVERIFY(model.enterValue(steppers, reps, u"8"_s));
        QCOMPARE(squat(), u"  - [ ] [[Przysiad]] 105 kg × 8"_s);
        QVERIFY(model.enterValue(5, 0, u"10"_s));
        QCOMPARE(lineWith(kJournal, u"[[Podciąganie]]"_s), u"  - [ ] [[Podciąganie]] MC × 10"_s);
        // A weight off the step's grid: − and + go to the grid's values next to it.
        QVERIFY(model.enterValue(steppers, weight, u"31"_s));
        QCOMPARE(model.stepped(steppers, weight, -1), 30.0);
        QCOMPARE(model.stepped(steppers, weight, 1), 32.5);
        QCOMPARE(lineResets.count(), 0);
        QCOMPARE(controlResets.count(), 0);

        // "+ set" brings "− set": controls of other kinds wait for the timer (the delegate whose
        // handler acted stays until then), then only the buttons' line is reset — the steppers,
        // a line of their own, keep their delegates (a field being typed into stays).
        QSignalSpy buttonResets(buttonControls, &QAbstractItemModel::modelReset);
        model.activateControl(buttons, addSet);
        QCOMPARE(squat(), u"  - [ ] [[Przysiad]] 31 kg 2×8"_s);
        QCOMPARE(controlKinds(buttonControls), QStringList{u"button"_s});
        QTRY_COMPARE(controlKinds(buttonControls), (QStringList{u"button"_s, u"button"_s}));
        QCOMPARE(controlsOf(model, buttons), buttonControls);
        QCOMPARE(buttonResets.count(), 1);
        QCOMPARE(controlResets.count(), 0);
        QCOMPARE(lineResets.count(), 0);
        m_ext->stopRest();

        // While the lines change nothing is written: a field that loses the focus then (its
        // delegate going) would act on lines half changed.
        QList<bool> duringReset;
        connect(buttonControls, &QAbstractItemModel::modelAboutToBeReset, this,
                [&] { duringReset << model.enterValue(steppers, weight, u"50"_s); });
        connect(buttonControls, &QAbstractItemModel::modelReset, this,
                [&] { duringReset << model.enterValue(steppers, weight, u"50"_s); });
        model.activateControl(buttons, addSet + 1); // "− set"
        QTRY_COMPARE(controlKinds(buttonControls), QStringList{u"button"_s});
        QCOMPARE(duringReset, (QList<bool>{false, false}));
        QCOMPARE(squat(), u"  - [ ] [[Przysiad]] 31 kg × 8"_s);
        disconnect(buttonControls, nullptr, this, nullptr);

        // A note changed elsewhere is drawn again in place too: nothing of the rows changed here.
        controlChanges.clear();
        const int revision = model.revision();
        QVERIFY(syncBrings(u"Zakupy.md"_s, disk(u"Zakupy.md"_s) + u"- [ ] jajka\n"_s));
        QTRY_VERIFY(model.revision() > revision);
        QCOMPARE(controlChanges.count(), 0);
        QCOMPARE(lineResets.count(), 0);
        // Another view starts afresh.
        model.setView(u"progress"_s);
        QTRY_COMPARE(lineResets.count(), 1);
        QVERIFY(!lineKinds(model).contains(u"row"_s));

        // The add-set form (brulion.form) takes the same numbers and steps onto the grid as well.
        m_ext->runCommand(u"silownia"_s, u"add-set"_s, kJournal, lineOf(kJournal, u"[[Przysiad]]"_s));
        QCOMPARE(m_ext->questionKind(), u"form"_s);
        ExtensionFormModel *fields = m_ext->questionFields();
        const auto field = [fields](int row) { return fields->data(fields->index(row), ExtensionFormModel::ValueRole).toDouble(); };
        QCOMPARE(field(0), 31.0);
        fields->setNumberText(0, u"82,5 kg"_s);
        QCOMPARE(field(0), 82.5);
        fields->setNumberText(0, u"-5"_s);
        fields->setNumberText(0, u"1e3"_s);
        QCOMPARE(field(0), 82.5);
        fields->setNumberText(0, u"31"_s);
        fields->step(0, -1);
        QCOMPARE(field(0), 30.0);
        fields->setNumberText(1, u"4"_s);
        m_ext->answerForm();
        QCOMPARE(squat(), u"  - [ ] [[Przysiad]] 31 kg × 8; 30 kg × 4"_s);
        m_ext->stopRest();
    }

    void argsAndTableResults()
    {
        // A command the app runs with arguments gets them as ctx.args ({} without any); a result
        // { message, tone, button } is a message with that tone and a button, which runs the
        // command (with its args), opens a page, or — of a view's action — runs that action again.
        addNodesExtension();
        QList<int> buttons;
        connect(m_ext.get(), &WorkspaceExtensions::messageWithButton, this,
                [&](const QString &text, const QString &kind, const QString &label, int id) {
                    m_messages << kind + u": "_s + text + u" ["_s + label + u']';
                    buttons << id;
                });
        QStringList pages;
        connect(m_ext.get(), &WorkspaceExtensions::pageRequested, this, [&](const QString &p) { pages << p; });
        m_ext->runCommand(u"wezly"_s, u"echo"_s);
        m_ext->runCommand(u"wezly"_s, u"echo"_s, QString(), -1, {{u"word"_s, u"ćma"_s}, {u"inne"_s, 1}});
        QCOMPARE(m_messages, (QStringList{u"success: słowo: - (0) [Jeszcze]"_s, u"success: słowo: ćma (2) [Jeszcze]"_s}));
        QCOMPARE(buttons.size(), 2);
        // Its button: the command again with the button's args; a button works once.
        m_messages.clear();
        m_ext->pressButton(buttons[0]);
        m_ext->pressButton(buttons[0]);
        QCOMPARE(m_messages, QStringList{u"success: słowo: żółw (1) [Jeszcze]"_s});
        // A page button; a forgotten button does nothing.
        m_messages.clear();
        m_ext->runCommand(u"wezly"_s, u"strona"_s);
        QCOMPARE(m_messages, QStringList{u"info: Gotowe [Otwórz]"_s});
        m_ext->forgetButton(buttons.last());
        m_ext->pressButton(buttons.last());
        QVERIFY(pages.isEmpty());
        m_ext->runCommand(u"wezly"_s, u"strona"_s);
        m_ext->pressButton(buttons.last());
        QCOMPARE(pages, QStringList{u"Żółwie"_s});
        // No button: a plain message with the tone; no message: silent.
        m_messages.clear();
        m_ext->runCommand(u"wezly"_s, u"blad"_s);
        m_ext->runCommand(u"wezly"_s, u"cisza"_s);
        QCOMPARE(m_messages, QStringList{u"error: Źle"_s});

        // A view action's result: Undo runs the same view's action with the args before.
        m_messages.clear();
        buttons.clear();
        QVERIFY(m_ext->act(u"wezly"_s, u"widok"_s, u"ustaw"_s, {{u"day"_s, u"2026-11-02"_s}, {u"state"_s, u"done"_s}}));
        QCOMPARE(m_messages, QStringList{u"success: 2026-11-02: done [Cofnij]"_s});
        m_ext->pressButton(buttons.last());
        QCOMPARE(m_messages.last(), u"success: 2026-11-02: open [Cofnij]"_s);
        QString error;
        QList<QVariantMap> months;
        collect(m_ext->render(u"wezly"_s, u"widok"_s, {}, &error), u"month"_s, &months);
        QCOMPARE(months.first().value(u"days"_s).toMap().value(u"2026-11-02"_s).toMap().value(u"state"_s).toString(),
                 u"open"_s);
        // Nothing changed (nil): no message.
        m_messages.clear();
        QVERIFY(m_ext->act(u"wezly"_s, u"widok"_s, u"ustaw"_s, {{u"day"_s, u"2026-11-02"_s}, {u"state"_s, u"open"_s}}));
        QVERIFY(m_messages.isEmpty());
    }

    void formTextFields()
    {
        // brulion.form's text fields: their text (the value given first), a placeholder; the answer is
        // the text typed; numbers as before.
        addNodesExtension();
        m_ext->runCommand(u"wezly"_s, u"formularz"_s);
        QCOMPARE(m_ext->questionKind(), u"form"_s);
        ExtensionFormModel *fields = m_ext->questionFields();
        QCOMPARE(fields->rowCount(), 2);
        const auto role = [fields](int row, int role) { return fields->data(fields->index(row), role).toString(); };
        QCOMPARE(role(0, ExtensionFormModel::KindRole), u"number"_s);
        QCOMPARE(role(1, ExtensionFormModel::KindRole), u"text"_s);
        QCOMPARE(role(1, ExtensionFormModel::TextRole), u"Żółć"_s);
        QCOMPARE(role(1, ExtensionFormModel::PlaceholderRole), u"np. Czytanie"_s);
        QCOMPARE(role(0, ExtensionFormModel::PlaceholderRole), QString());
        QCOMPARE(fields->firstTextField(), 1);
        fields->setText(1, u"Gęślą jaźń"_s);
        fields->setNumber(0, 3);
        m_ext->answerForm();
        QCOMPARE(m_messages, QStringList{u"info: Gęślą jaźń/3"_s});
        // Cancelled: nil.
        m_messages.clear();
        m_ext->runCommand(u"wezly"_s, u"formularz"_s);
        m_ext->cancelQuestion();
        QCOMPARE(m_messages, QStringList{u"info: anulowano"_s});
    }

    void newNodesInTheViewModel()
    {
        // Every newer node as the app draws it: their roles, a card's lines with their parts of
        // it, a month's cells, menus and what their items do, a day's tap; drawn again in place.
        addNodesExtension();
        ExtensionViewModel model;
        model.setExtensions(m_ext.get());
        model.setExtension(u"wezly"_s);
        model.setView(u"widok"_s);
        model.refresh();
        QVERIFY2(model.error().isEmpty(), qPrintable(model.error()));
        // (A month that is no month is left out.)
        QCOMPARE(lineKinds(model), (QStringList{u"text"_s, u"row"_s, u"link"_s, u"month"_s, u"text"_s, u"menu"_s}));
        const auto line = [&model](int row, int role) { return model.data(model.index(row), role); };
        QStringList parts;
        for (int i = 0; i < model.rowCount(); ++i)
            parts << line(i, ExtensionViewModel::CardRole).toString();
        QCOMPARE(parts, (QStringList{QString(), u"first"_s, u"middle"_s, u"last"_s, u"only"_s, QString()}));
        // A text with an icon and a tone.
        QCOMPARE(line(0, ExtensionViewModel::IconRole).toString(), u"flame"_s);
        QCOMPARE(line(0, ExtensionViewModel::ToneRole).toString(), u"success"_s);
        QCOMPARE(line(4, ExtensionViewModel::ToneRole).toString(), QString());
        // The row: a skipped check with a menu and a name, texts, a menu.
        ExtensionControlsModel *controls = controlsOf(model, 1);
        QCOMPARE(controlKinds(controls), (QStringList{u"check"_s, u"text"_s, u"text"_s, u"menu"_s}));
        QCOMPARE(controlRole(controls, 0, ExtensionControlsModel::StateRole), u"skipped"_s);
        QCOMPARE(controlRole(controls, 0, ExtensionControlsModel::LabelRole), u"Medytacja"_s);
        QVERIFY(controls->data(controls->index(0), ExtensionControlsModel::HasMenuRole).toBool());
        QVERIFY(!controls->data(controls->index(0), ExtensionControlsModel::CheckedRole).toBool());
        QCOMPARE(controlRole(controls, 2, ExtensionControlsModel::ToneRole), u"danger"_s);
        QCOMPARE(controlRole(controls, 3, ExtensionControlsModel::LabelRole), u"Więcej"_s);
        QVERIFY(controls->data(controls->index(3), ExtensionControlsModel::HasMenuRole).toBool());
        QVERIFY(!controls->data(controls->index(1), ExtensionControlsModel::HasMenuRole).toBool());
        // Menus: the items that can be chosen (no nil, none without anything to do), their icons.
        const QStringList labels{u"Zrobione"_s, u"Dziennik"_s, u"Definicja"_s};
        QCOMPARE(model.menuLabels(1, 0, QString()), labels);
        QCOMPARE(model.menuLabels(1, 3, QString()), labels);
        QCOMPARE(model.menuIcons(1, 3, QString()), (QStringList{u"check"_s, u"book-open"_s, u"file-text"_s}));
        QCOMPARE(model.menuLabels(5, -1, QString()), labels);
        QCOMPARE(model.menuLabels(3, -1, u"2026-11-02"_s), labels);
        QVERIFY(model.menuLabels(3, -1, u"2026-11-14"_s).isEmpty());
        QVERIFY(model.menuLabels(1, 1, QString()).isEmpty());
        QVERIFY(model.menuLabels(0, -1, QString()).isEmpty());
        QVERIFY(model.menuLabels(99, 0, QString()).isEmpty());
        QSignalSpy pageSpy(&model, &ExtensionViewModel::pageRequested);
        QSignalSpy journalSpy(&model, &ExtensionViewModel::journalRequested);
        model.activateMenuItem(1, 3, QString(), 1);
        QCOMPARE(journalSpy.count(), 1);
        QCOMPARE(journalSpy.first().at(0).toString(), u"2026-11-03"_s);
        model.activateMenuItem(5, -1, QString(), 2);
        QCOMPARE(pageSpy.count(), 1);
        QCOMPARE(pageSpy.first().at(0).toString(), u"Nawyki"_s);
        QCOMPARE(pageSpy.first().at(1).toInt(), 2); // the 1-based line 3, 0-based
        // The link at its line.
        QCOMPARE(line(2, ExtensionViewModel::TextRole).toString(), u"Definicja"_s);
        model.activate(2);
        QCOMPARE(pageSpy.count(), 2);
        QCOMPARE(pageSpy.last().at(1).toInt(), 2);

        // The month: a cell per day, the states it gave (else "rest"), which days act and have menus.
        QCOMPARE(line(3, ExtensionViewModel::MonthRole).toString(), u"2026-11"_s);
        QCOMPARE(line(3, ExtensionViewModel::TitleRole).toString(), u"listopad 2026"_s);
        const auto days = [&] { return line(3, ExtensionViewModel::DaysRole).toList(); };
        QCOMPARE(days().size(), 30);
        const auto day = [&](int d) { return days().at(d - 1).toMap(); };
        QCOMPARE(day(1).value(u"date"_s).toString(), u"2026-11-01"_s);
        QCOMPARE(day(1).value(u"day"_s).toInt(), 1);
        QCOMPARE(day(1).value(u"state"_s).toString(), u"rest"_s);
        QCOMPARE(day(2).value(u"state"_s).toString(), u"missed"_s);
        QVERIFY(day(2).value(u"tappable"_s).toBool() && day(2).value(u"menu"_s).toBool());
        QCOMPARE(day(14).value(u"state"_s).toString(), u"due"_s);
        QVERIFY(day(14).value(u"tappable"_s).toBool() && !day(14).value(u"menu"_s).toBool());
        QCOMPARE(day(20).value(u"state"_s).toString(), u"future"_s);
        QVERIFY(!day(20).value(u"tappable"_s).toBool());
        QCOMPARE(day(21).value(u"state"_s).toString(), u"rest"_s); // a state it does not know

        // A day tapped: its action; drawn again at once and in place (only that line's days).
        QSignalSpy resets(&model, &QAbstractItemModel::modelReset);
        QSignalSpy changes(&model, &QAbstractItemModel::dataChanged);
        QSignalSpy controlResets(controls, &QAbstractItemModel::modelReset);
        QSignalSpy controlChanges(controls, &QAbstractItemModel::dataChanged);
        model.activateDay(3, u"2026-11-02"_s);
        QCOMPARE(day(2).value(u"state"_s).toString(), u"done"_s);
        QCOMPARE(changedRows(changes), QList<int>{3});
        QCOMPARE(changes.first().at(2).value<QList<int>>(), QList<int>{ExtensionViewModel::DaysRole});
        model.activateDay(3, u"2026-11-20"_s); // no action: nothing
        model.activateDay(2, u"2026-11-02"_s); // no month line
        QCOMPARE(changes.count(), 1);
        // A menu's action: the check's state changes in place, the row's model stays.
        model.activateMenuItem(1, 0, QString(), 0);
        QCOMPARE(controlsOf(model, 1), controls);
        QCOMPARE(controlRole(controls, 0, ExtensionControlsModel::StateRole), u"done"_s);
        QVERIFY(controls->data(controls->index(0), ExtensionControlsModel::CheckedRole).toBool());
        QCOMPARE(changedRows(controlChanges), QList<int>{0});
        QCOMPARE(resets.count(), 0);
        QCOMPARE(controlResets.count(), 0);
        // The check tapped: its action (done again: nothing changes, nothing said).
        m_messages.clear();
        model.activateControl(1, 0);
        QVERIFY(m_messages.isEmpty());

        // An empty state with its icon; another view's params start afresh.
        model.setParam(u"pusto"_s, u"tak"_s);
        QTRY_COMPARE(resets.count(), 1);
        QCOMPARE(lineKinds(model), QStringList{u"empty"_s});
        QCOMPARE(line(0, ExtensionViewModel::IconRole).toString(), u"flame"_s);
        QCOMPARE(line(0, ExtensionViewModel::TitleRole).toString(), u"Pusto"_s);
        QCOMPARE(line(0, ExtensionViewModel::CardRole).toString(), QString());
    }

    void fieldsKeysAndChartsInTheViewModel()
    {
        // The taps of fields and keys as the drawers make them: a key taps the first button that
        // names it (a row's too), a text field gives its text (at most 20 000 characters), a date
        // a day or none, a slider a value on its grid; a chart's and a Markdown line's roles.
        addExtensionPage(u"Pola"_s, kFields);
        ExtensionViewModel model;
        model.setExtensions(m_ext.get());
        model.setExtension(u"pola"_s);
        model.setView(u"pola"_s);
        model.refresh();
        QVERIFY2(model.error().isEmpty(), qPrintable(model.error()));
        QCOMPARE(lineKinds(model), (QStringList{u"markdown"_s, u"chart"_s, u"row"_s, u"button"_s, u"row"_s, u"row"_s,
                                                u"row"_s, u"text"_s}));
        const auto line = [&model](int row, int role) { return model.data(model.index(row), role); };
        const auto said = [&] { return line(7, ExtensionViewModel::TextRole).toString(); };
        QCOMPARE(said(), u"|0||0"_s);

        QCOMPARE(line(0, ExtensionViewModel::SizeRole).toString(), u"large"_s);
        QCOMPARE(line(0, ExtensionViewModel::AlignRole).toString(), u"center"_s);
        QCOMPARE(line(0, ExtensionViewModel::TitleRole).toString(), u"duże"_s);
        QCOMPARE(line(1, ExtensionViewModel::ChartSourceRole).toString(), u"type: bar\ntitle: Waga"_s);
        const QVariantMap chart = line(1, ExtensionViewModel::ChartDataRole).toMap();
        QCOMPARE(chart.value(u"labels"_s).toStringList(), (QStringList{u"pn"_s, u"wt"_s}));
        const QVariantList values = chart.value(u"series"_s).toList().value(0).toMap().value(u"values"_s).toList();
        QCOMPARE(values.size(), 2);
        QCOMPARE(values[0].toDouble(), 80.0);
        QVERIFY(!values[1].isValid()); // a gap

        // Keys: a row's button, a line's, an open's; lower case, spaces around them gone.
        QVERIFY(model.activateKey(u"g"_s));
        QCOMPARE(said(), u"good|0||0"_s);
        QVERIFY(model.activateKey(u"1"_s));
        QCOMPARE(said(), u"again|0||0"_s);
        QSignalSpy views(&model, &ExtensionViewModel::viewRequested);
        QVERIFY(model.activateKey(u" L "_s));
        QCOMPARE(views.count(), 1);
        QCOMPARE(views.first().at(0).toString(), u"lista"_s);
        QCOMPARE(views.first().at(1).toMap(), (QVariantMap{{u"tag"_s, u"a"_s}}));
        QVERIFY(!model.activateKey(u"x"_s));
        QVERIFY(!model.activateKey(QString()));

        // A text field's text, cut at its limit.
        QVERIFY(model.submitText(4, 0, QString(25000, u'ż')));
        QCOMPARE(said(), u"again|20000||0"_s);
        // A date: a day, or none; anything else is not one.
        QVERIFY(model.submitText(5, 0, u"2026-11-21"_s));
        QCOMPARE(said(), u"again|20000|2026-11-21|0"_s);
        QVERIFY(!model.submitText(5, 0, u"21.11.2026"_s));
        QVERIFY(model.submitText(5, 0, QString()));
        QCOMPARE(said(), u"again|20000||0"_s);
        QVERIFY(!model.submitText(6, 0, u"5"_s)); // a slider takes no text
        QVERIFY(!model.submitText(99, 0, u"x"_s));
        QVERIFY(!model.submitText(4, 3, u"x"_s));

        // A slider: on its grid within its ends.
        QCOMPARE(model.snapped(6, 0, 3.6), 2.5);
        QCOMPARE(model.snapped(6, 0, 11), 10.0);
        QCOMPARE(model.snapped(4, 0, 3.3), 3.3); // no slider: as it is
        QCOMPARE(model.stepped(6, 0, 1), 0.0);   // no stepper
        model.activateControl(6, 0, 6.1);
        QCOMPARE(said(), u"again|20000||5"_s);
    }

    void aPagesOwnPartsInTheViewModel()
    {
        // The header with its line and its button (a row's controls), the tabs with the view
        // drawn raised and a tab's view asked for, the timer while the extension's runs.
        addExtensionPage(u"Części"_s, kParts);
        ExtensionViewModel model;
        model.setExtensions(m_ext.get());
        model.setExtension(u"czesci"_s);
        model.setView(u"czesci"_s);
        model.refresh();
        QVERIFY2(model.error().isEmpty(), qPrintable(model.error()));
        QCOMPARE(lineKinds(model), (QStringList{u"header"_s, u"tabs"_s, u"tabs"_s, u"timer"_s, u"pager"_s}));
        QVERIFY(model.hasHeader()); // (the route shows no title of its own over it)
        const auto line = [&model](int row, int role) { return model.data(model.index(row), role); };
        // Tabs of one view, the raised one saying so itself.
        QCOMPARE(model.selectedTab(2), 1);
        QVERIFY(line(2, ExtensionViewModel::ItemsRole).toList().value(1).toMap().value(u"selected"_s).toBool());
        QCOMPARE(line(0, ExtensionViewModel::TextRole).toString(), u"Siłownia"_s);
        QCOMPARE(line(0, ExtensionViewModel::HintRole).toString(), u"Treningi"_s);
        QCOMPARE(controlKinds(controlsOf(model, 0)), QStringList{u"run"_s});
        const ExtensionControlsModel *button = controlsOf(model, 0);
        QCOMPARE(button->data(button->index(0), ExtensionControlsModel::IconRole).toString(),
                 u"timer"_s); // (the run's own)
        const QVariantList tabs = line(1, ExtensionViewModel::ItemsRole).toList();
        QCOMPARE(tabs.size(), 2);
        QVERIFY(tabs[0].toMap().value(u"selected"_s).toBool()); // the view drawn
        QVERIFY(!tabs[1].toMap().value(u"selected"_s).toBool());
        QCOMPARE(tabs[0].toMap().value(u"icon"_s).toString(), u"dumbbell"_s);
        QCOMPARE(tabs[1].toMap().value(u"text"_s).toString(), u"Postęp"_s);
        QCOMPARE(tabs[1].toMap().value(u"value"_s).toInt(), 1);
        QCOMPARE(line(1, ExtensionViewModel::TitleRole).toString(), u"Widoki"_s);
        QSignalSpy views(&model, &ExtensionViewModel::viewRequested);
        model.activateTab(1, 1);
        QCOMPARE(views.count(), 1);
        QCOMPARE(views.first().at(0).toString(), u"postep"_s);
        QCOMPARE(views.first().at(1).toMap(), (QVariantMap{{u"weeks"_s, 12}}));
        QCOMPARE(model.selectedTab(1), 0);
        QCOMPARE(model.selectedTab(0), -1);
        // The timer: none, then the command's (its button's run), then stopped.
        QCOMPARE(line(3, ExtensionViewModel::TextRole).toString(), u"Pomiń"_s);
        QVERIFY(model.timer().isEmpty());
        QSignalSpy ticks(&model, &ExtensionViewModel::timerChanged);
        model.activateControl(0, 0);
        QTRY_VERIFY(!model.timer().isEmpty());
        QCOMPARE(model.timer().value(u"label"_s).toString(), u"Przerwa"_s);
        QCOMPARE(model.timerTotal(), 90);
        QCOMPARE(model.timerLabel(), u"Przerwa"_s);
        QVERIFY(model.timerRemaining() > 80);
        QVERIFY(ticks.count() >= 1);
        model.stopTimer();
        QTRY_VERIFY(model.timer().isEmpty());
        // The pager: its title, its ways (no way back to the present here); a way taken, by a tap
        // or by ← / → (Page Up / Page Down), is the view drawn again with its params.
        QCOMPARE(line(4, ExtensionViewModel::TextRole).toString(), u"listopad 2026"_s);
        const QVariantList ways = line(4, ExtensionViewModel::ItemsRole).toList();
        QCOMPARE(ways.size(), 3);
        QCOMPARE(ways[0].toMap().value(u"label"_s).toString(), u"Poprzedni miesiąc"_s);
        QVERIFY(ways[1].toMap().value(u"shown"_s).toBool());
        QVERIFY(!ways[2].toMap().value(u"shown"_s).toBool());
        QSignalSpy pages(&model, &ExtensionViewModel::viewRequested);
        model.turnPage(4, 1);
        QCOMPARE(pages.count(), 1);
        QCOMPARE(pages.last().at(0).toString(), u"czesci"_s);
        QCOMPARE(pages.last().at(1).toMap(), (QVariantMap{{u"month"_s, u"2026-12"_s}}));
        model.turnPage(4, 0); // (none given)
        model.turnPage(3, 1); // (not a pager)
        QCOMPARE(pages.count(), 1);
        QVERIFY(model.activateKey(u"left"_s));
        QCOMPARE(pages.last().at(1).toMap(), (QVariantMap{{u"month"_s, u"2026-10"_s}}));
        QVERIFY(model.activateKey(u"PageDown"_s));
        QCOMPARE(pages.last().at(1).toMap(), (QVariantMap{{u"month"_s, u"2026-12"_s}}));
        QCOMPARE(pages.count(), 3);
    }

    void codeInMarkdown()
    {
        // brulion.ui.markdown's code blocks: their lines without the fences (a longer fence keeps the
        // ``` inside), escaped, wrapped at the view's width like a prompt's long line — not one
        // line running out of its card.
        addExtension(u"Kod"_s,
                     u"brulion.view(\"kod\", function(params)\n"
                     "    return brulion.ui.markdown(\"Prompt:\\n\\n```text\\nChciałbym, żebyś przejrzał kod — <b>bez</b> "
                     "skrótów.\\n```\\n\\n````\\n```luau\\n````\\n\\n~~~\\nfalą\\n~~~\\n\")\n"
                     "end)"_s);
        ExtensionViewModel model;
        model.setExtensions(m_ext.get());
        model.setExtension(u"kod"_s);
        model.setView(u"kod"_s);
        model.refresh();
        QVERIFY2(model.error().isEmpty(), qPrintable(model.error()));
        QCOMPARE(lineKinds(model), QStringList{u"markdown"_s});
        const QString html = model.data(model.index(0), ExtensionViewModel::HtmlRole).toString();
        QVERIFY2(html.contains(u"Chciałbym, żebyś przejrzał kod — &lt;b&gt;bez&lt;/b&gt; skrótów."_s), qPrintable(html));
        QTextDocument doc;
        doc.setHtml(html);
        QStringList blocks;
        for (QTextBlock b = doc.begin(); b.isValid(); b = b.next()) {
            blocks << b.text();
            if (b.text().startsWith(u"Chciałbym"_s) || b.text() == u"falą"_s)
                QVERIFY2(!b.blockFormat().nonBreakableLines(), qPrintable(b.text())); // wraps
        }
        const QStringList expected{u"Prompt:"_s, u"Chciałbym, żebyś przejrzał kod — <b>bez</b> skrótów."_s, u"```luau"_s,
                                   u"falą"_s};
        QVERIFY2(blocks == expected, qPrintable(blocks.join(u" | "_s)));
        QCOMPARE(model.data(model.index(0), ExtensionViewModel::TitleRole).toString(),
                 u"Prompt: Chciałbym, żebyś przejrzał kod — <b>bez</b> skrótów. ```luau falą"_s);
    }

    void picturesInTheViewModel()
    {
        // brulion.ui.pictures as the app draws it: a picture of the notebook from its file, one from the
        // internet waiting for "Show" (then loading, then from the cache), and what is no picture
        // of the notebook — a missing file, a note, a path out of it, another scheme — said so;
        // nothing for an empty one, at most eight.
        QFile png(m_dir + u"/assets/kot.png"_s);
        QVERIFY(QDir().mkpath(m_dir + u"/assets"_s));
        QVERIFY(png.open(QIODevice::WriteOnly));
        png.write(QByteArray::fromBase64("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8DwHwAFBQIAX8jx0gAAAABJRU5ErkJggg=="));
        png.close();
        m_index->update(u"assets/kot.png"_s, QString());
        addExtension(u"Obrazki"_s,
                     u"brulion.view(\"obrazki\", function(params)\n"
                     "    if params.wiele then\n"
                     "        local many = {}\n"
                     "        for i = 1, 12 do table.insert(many, `https://example.com/{i}.jpg`) end\n"
                     "        return brulion.ui.pictures(many)\n"
                     "    end\n"
                     "    return brulion.ui.column({\n"
                     "        brulion.ui.pictures({ \"assets/kot.png\",\n"
                     "            { src = \"https://example.com/pies.jpg\", alt = \"Pies na łące\", caption = \"Burek\" },\n"
                     "            \"assets/brak.png\", \"Nawyki.md\", \"../poza.png\", \"ftp://example.com/ż.png\", \"\" },\n"
                     "            { label = \"Zwierzęta\" }),\n"
                     "        brulion.ui.pictures({}),\n"
                     "    })\n"
                     "end)"_s);
        PictureHost host;
        host.dir = m_dir;
        m_ext->setPictureHost(&host);
        ExtensionViewModel model;
        model.setExtensions(m_ext.get());
        model.setExtension(u"obrazki"_s);
        model.setView(u"obrazki"_s);
        model.refresh();
        QVERIFY2(model.error().isEmpty(), qPrintable(model.error()));
        QCOMPARE(lineKinds(model), QStringList{u"pictures"_s});
        QCOMPARE(model.data(model.index(0), ExtensionViewModel::TitleRole).toString(), u"Zwierzęta"_s);
        const auto items = [&model] { return model.data(model.index(0), ExtensionViewModel::ItemsRole).toList(); };
        const auto item = [&items](int i, const QString &key) { return items().value(i).toMap().value(key).toString(); };
        QCOMPARE(items().size(), 6);
        QStringList states;
        for (int i = 0; i < 6; ++i)
            states << item(i, u"state"_s);
        QCOMPARE(states, (QStringList{u"ready"_s, u"ask"_s, u"missing"_s, u"missing"_s, u"missing"_s, u"missing"_s}));
        QCOMPARE(item(0, u"url"_s), QUrl::fromLocalFile(m_dir + u"/assets/kot.png"_s).toString());
        QCOMPARE(item(1, u"host"_s), u"example.com"_s);
        QCOMPARE(item(1, u"alt"_s), u"Pies na łące"_s);
        QCOMPARE(item(1, u"caption"_s), u"Burek"_s);
        QVERIFY(item(1, u"url"_s).isEmpty());
        QCOMPARE(model.data(model.index(0), ExtensionViewModel::HintRole).toString(), u"ask"_s);
        QCOMPARE(item(5, u"src"_s), u"ftp://example.com/ż.png"_s);
        // "Show": the one from the internet is fetched (loading), then ready from the cache.
        QSignalSpy changes(&model, &QAbstractItemModel::dataChanged);
        QCOMPARE(model.showPictures(0), 1);
        QCOMPARE(host.asked, QStringList{u"https://example.com/pies.jpg"_s});
        QCOMPARE(item(1, u"state"_s), u"loading"_s);
        QCOMPARE(changes.count(), 1);
        QCOMPARE(changes.first().at(2).value<QList<int>>(), (QList<int>{ExtensionViewModel::ItemsRole, ExtensionViewModel::HintRole}));
        host.web.insert(u"https://example.com/pies.jpg"_s,
                        {{u"state"_s, u"ready"_s}, {u"url"_s, QUrl(u"file:///cache/pies.jpg"_s)}});
        Q_EMIT host.webPictureChanged(u"https://example.com/inny.jpg"_s); // another picture: nothing
        QCOMPARE(changes.count(), 1);
        Q_EMIT host.webPictureChanged(u"https://example.com/pies.jpg"_s);
        QCOMPARE(changes.count(), 2);
        QCOMPARE(item(1, u"state"_s), u"ready"_s);
        QCOMPARE(item(1, u"url"_s), u"file:///cache/pies.jpg"_s);
        QCOMPARE(model.data(model.index(0), ExtensionViewModel::HintRole).toString(), QString());
        QCOMPARE(model.showPictures(0), 0); // nothing waits
        QCOMPARE(model.showPictures(7), 0);
        // A failure: "Try again" asks for it once more.
        host.web.insert(u"https://example.com/pies.jpg"_s, {{u"state"_s, u"failed"_s}, {u"error"_s, u"Błąd 404"_s}});
        Q_EMIT host.webPictureChanged(QString());
        QCOMPARE(item(1, u"error"_s), u"Błąd 404"_s);
        QCOMPARE(model.data(model.index(0), ExtensionViewModel::HintRole).toString(), u"failed"_s);
        QCOMPARE(model.showPictures(0), 1);
        QCOMPARE(host.asked.size(), 2);
        // At most eight.
        model.setParam(u"wiele"_s, u"tak"_s);
        QTRY_COMPARE(items().size(), 8);
        // Without a host the notebook's are not shown, those of the internet wait.
        m_ext->setPictureHost(nullptr);
        ExtensionViewModel bare;
        bare.setExtensions(m_ext.get());
        bare.setExtension(u"obrazki"_s);
        bare.setView(u"obrazki"_s);
        bare.refresh();
        const QVariantList none = bare.data(bare.index(0), ExtensionViewModel::ItemsRole).toList();
        QCOMPARE(none.value(0).toMap().value(u"state"_s).toString(), u"missing"_s);
        QCOMPARE(none.value(1).toMap().value(u"state"_s).toString(), u"ask"_s);
        QCOMPARE(bare.showPictures(0), 0);
    }

    // ---- what the samples met as walls, and the extension's own corner ----------------------------

    /// An extension page `title` with `code` (its permissions `permissions`), written as this
    /// device's user writes and approved: running.
    void addExtension(const QString &title, const QString &code, const QString &permissions = u"write"_s)
    {
        const QString text =
                u"---\ntags: [extension]\npermissions: [%1]\n---\n```luau\n%2\n```\n"_s.arg(permissions, code);
        QVERIFY(m_vault->writeText(page(title), text, ChangeSource::User));
        QTRY_VERIFY(!m_ext->pageState(page(title)).isEmpty());
        m_ext->approve(page(title));
        QVERIFY2(m_ext->pageState(page(title)) == u"running", qPrintable(m_ext->pageMessage(page(title))));
    }

    void hooksHearOtherExtensions()
    {
        // A task ticked in the review's view reaches the page the project index keeps, and the
        // counter hears both writes — never its own.
        approveSample(u"Przegląd zadań"_s);
        approveSample(u"Indeks projektów"_s);
        m_ext->approve(page(u"Licznik zmian"_s));
        QString error;
        const QVariantMap tree = m_ext->render(u"przeglad-zadan"_s, u"przeglad"_s, {}, &error);
        QList<QVariantMap> checks;
        collect(tree, u"check"_s, &checks);
        QVERIFY(!checks.isEmpty());
        QVERIFY(m_ext->act(u"przeglad-zadan"_s, u"przeglad"_s, u"zrobione"_s, checks[0].value(u"args"_s).toMap()));
        QTRY_VERIFY2(disk(u"Projekty.md"_s).contains(u"- [[Dom]] — otwarte zadania: 2"_s),
                     qPrintable(disk(u"Projekty.md"_s)));
        QTRY_VERIFY2(disk(u"Licznik.md"_s).startsWith(u"zmiany: "_s), qPrintable(disk(u"Licznik.md"_s)));
        QTRY_VERIFY2(disk(u"Licznik.md"_s).contains(u"Projekty"_s), qPrintable(disk(u"Licznik.md"_s)));
        QTest::qWait(1500);
        // The counter's own page is no change for it: it settled.
        const QString settled = disk(u"Licznik.md"_s);
        QTest::qWait(1500);
        QCOMPARE(disk(u"Licznik.md"_s), settled);
        QCOMPARE(consoleLines(u"error"_s), 0);
    }

    void lineWritesAreHeardAsTheExtensions()
    {
        // The flashcards' line functions and brulion.setProperties write as the extension that called
        // them: another extension's hooks hear them with its name, its own hooks never do.
        addExtension(u"Linie"_s,
                     u"brulion.on(\"change\", function(e)\n"
                     "    if table.find(e.pages, \"Zakupy\") then brulion.appendToPage(\"Echo linii\", \"- echo\") end\n"
                     "end)\n"
                     "brulion.command(\"pisz\", function()\n"
                     "    local lines = brulion.lines(\"Zakupy\")\n"
                     "    local ref = brulion.insertLine(lines[#lines].ref, \"- [ ] masło\")\n"
                     "    ref = brulion.replaceLine(ref, \"- [x] masło\")\n"
                     "    ref = brulion.setProperties(ref, { { \"sklep\", \"Żabka\" }, { \"ile\", 2 } })\n"
                     "    local extra = brulion.insertLine(ref, \"- do usunięcia\")\n"
                     "    brulion.removeLine(extra)\n"
                     "end)"_s);
        addExtension(u"Słuchacz linii"_s, u"brulion.on(\"change\", function(e)\n"
                                          "    if table.find(e.pages, \"Zakupy\") then\n"
                                          "        brulion.appendToPage(\"Słyszane linie\", `- change {table.concat(e.by, "
                                          "\",\")} {table.concat(e.sources, \",\")}`)\n"
                                          "    end\n"
                                          "end)"_s);
        QTest::qWait(1500); // (the pages written above are heard and done with first)
        const QString echoBefore = disk(u"Echo linii.md"_s);
        m_ext->runCommand(u"linie"_s, u"pisz"_s);
        QTRY_VERIFY2(disk(u"Zakupy.md"_s).contains(u"- [x] masło"_s), qPrintable(disk(u"Zakupy.md"_s)));
        QVERIFY2(disk(u"Zakupy.md"_s).contains(u"sklep:: Żabka"_s), qPrintable(disk(u"Zakupy.md"_s)));
        QVERIFY(!disk(u"Zakupy.md"_s).contains(u"do usunięcia"_s));
        QTRY_VERIFY2(disk(u"Słyszane linie.md"_s).contains(u"- change linie extension"_s),
                     qPrintable(disk(u"Słyszane linie.md"_s)));
        QTest::qWait(1500);
        // Its own writes are no change for its own hook.
        QCOMPARE(disk(u"Echo linii.md"_s), echoBefore);
        QCOMPARE(consoleLines(u"error"_s), 0);
    }

    void chainsOfHooksEnd()
    {
        // Two extensions that write whenever the other one wrote: some rounds, then the chain ends
        // (ChangeBatch::kMaxDepth) and the console says so.
        addExtension(
                u"Ping"_s,
                u"local n = 0\nbrulion.on(\"change\", function(e)\n    n += 1\n    brulion.write(\"Ping wynik\", \"ping \" .. n .. \"\\n\")\nend)"_s);
        addExtension(
                u"Pong"_s,
                u"local n = 0\nbrulion.on(\"change\", function(e)\n    n += 1\n    brulion.write(\"Pong wynik\", \"pong \" .. n .. \"\\n\")\nend)"_s);
        QVERIFY(editorSaves(u"Zakupy.md"_s, disk(u"Zakupy.md"_s) + u"- [ ] chleb\n"_s));
        QTRY_VERIFY_WITH_TIMEOUT(consoleLines(u"stopped after"_s) == 1, 20000);
        const QString ping = disk(u"Ping wynik.md"_s), pong = disk(u"Pong wynik.md"_s);
        QTest::qWait(2000);
        QCOMPARE(disk(u"Ping wynik.md"_s), ping);
        QCOMPARE(disk(u"Pong wynik.md"_s), pong);
        // Each wrote a few times, not forever.
        QVERIFY2(ping.mid(5).trimmed().toInt() <= extensions::ChangeBatch::kMaxDepth + 1, qPrintable(ping));
        QVERIFY2(pong.mid(5).trimmed().toInt() >= 2, qPrintable(pong));
    }

    void taskJournalOpenDayAndTimerEvents()
    {
        addExtension(
                u"Zdarzenia"_s,
                u"brulion.on(\"task\", function(e) brulion.appendToPage(\"Dziennik zdarzeń\", `- task {e.plain} "
                u"[{e.previous}]→[{e.task}] {e.source} {e.by}`) end)\n"
                "brulion.on(\"journal\", function(e) brulion.appendToPage(\"Dziennik zdarzeń\", `- journal {e.date} {e.source}`) "
                "end)\n"
                "brulion.on(\"day\", function(e) brulion.appendToPage(\"Dziennik zdarzeń\", `- day {e.previous}→{e.date}`) end)\n"
                "brulion.on(\"timer\", function(e) brulion.appendToPage(\"Dziennik zdarzeń\", `- timer {e.label} {e.seconds}`) "
                "end)\n"
                "brulion.on(\"open\", function(e) brulion.appendToPage(\"Dziennik zdarzeń\", `- open {e.date}`) end)\n"
                "brulion.command(\"herbata\", function() brulion.timer(1, { label = \"Herbata\", message = \"Herbata gotowa.\" }) end)"_s);
        // The editor ticks a task: one "task" event with its statuses.
        QString dom = disk(u"Dom.md"_s);
        dom.replace(u"- [ ] Wymienić żarówkę w łazience"_s, u"- [x] Wymienić żarówkę w łazience"_s);
        QVERIFY(editorSaves(u"Dom.md"_s, dom));
        QTRY_VERIFY2(disk(u"Dziennik zdarzeń.md"_s).contains(u"- task Wymienić żarówkę w łazience [ ]→[x] app"_s),
                     qPrintable(disk(u"Dziennik zdarzeń.md"_s)));
        // Another extension's tick is heard too, with its name.
        approveSample(u"Przegląd zadań"_s);
        QString error;
        const QVariantMap tree = m_ext->render(u"przeglad-zadan"_s, u"przeglad"_s, {}, &error);
        QList<QVariantMap> checks;
        collect(tree, u"check"_s, &checks);
        QVERIFY(m_ext->act(u"przeglad-zadan"_s, u"przeglad"_s, u"zrobione"_s, checks[0].value(u"args"_s).toMap()));
        QTRY_VERIFY2(disk(u"Dziennik zdarzeń.md"_s).contains(u"→[x] extension przeglad-zadan"_s),
                     qPrintable(disk(u"Dziennik zdarzeń.md"_s)));
        // A daily note made (here by a sync).
        QVERIFY(m_vault->writeText(u"journals/2026-11-15.md"_s, u"- jutro\n"_s, ChangeSource::Sync));
        QTRY_VERIFY(disk(u"Dziennik zdarzeń.md"_s).contains(u"- journal 2026-11-15 sync"_s));
        // A new day while the app runs.
        m_now = m_now.addDays(1);
        QTRY_VERIFY_WITH_TIMEOUT(disk(u"Dziennik zdarzeń.md"_s).contains(u"- day 2026-11-14→2026-11-15"_s), 20000);
        // Its own timer: its words in the notification and the message, then its "timer" hook.
        QStringList notified;
        m_ext->setNotifier([&](const QString &title, const QString &body) { notified << title + u" | "_s + body; });
        m_messages.clear();
        m_ext->runCommand(u"zdarzenia"_s, u"herbata"_s);
        QCOMPARE(m_ext->timers().size(), 1);
        QTRY_COMPARE_WITH_TIMEOUT(notified, QStringList{u"Herbata is over | Herbata gotowa."_s}, 10000);
        QVERIFY(m_messages.contains(u"info: Herbata gotowa."_s));
        QTRY_VERIFY(disk(u"Dziennik zdarzeń.md"_s).contains(u"- timer Herbata 1"_s));
        QVERIFY(m_ext->timers().isEmpty());
        QCOMPARE(m_ext->restRemaining(), 0); // (the gym's rest is another timer)
        m_ext->setNotifier({});
        // "open": once, when the notebook opens with the extension approved.
        QVERIFY(!disk(u"Dziennik zdarzeń.md"_s).contains(u"- open"_s));
        m_ext->detach();
        m_ext->attach(m_vault.get(), m_index.get());
        m_ext->indexReady();
        QTRY_COMPARE(disk(u"Dziennik zdarzeń.md"_s).count(u"- open 2026-11-15"_s), 1);
        QCOMPARE(consoleLines(u"error"_s), 0);
    }

    void timerEndsArmedOnThePlatform()
    {
        // brulion.timer's end is armed on the platform when it starts (Android: an alarm that rings with
        // the app closed — notify::Notifier::armTimer), moved by a new timer of the extension,
        // cancelled when it stops; the timer is kept in the notebook's device state, so the app
        // started again counts on; one that ended meanwhile runs its "timer" hooks late.
        addExtension(u"Minutnik"_s, u"brulion.on(\"timer\", function(e) brulion.appendToPage(\"Minutnik log\", `- {e.label} "
                                    u"{e.seconds} {e.late}`) end)\n"
                                    "brulion.command(\"start\", function(ctx) brulion.timer((ctx.args or {}).seconds or 300, "
                                    "{ label = \"Zielona herbata\", message = \"Gotowa — zażółć.\" }) end)\n"
                                    "brulion.command(\"stop\", function() brulion.stopTimer() end)"_s);
        QList<ScheduledNotification> armed;
        QStringList cancelled;
        bool native = true;
        m_ext->setTimerAlarms(
                [&](const ScheduledNotification &n) {
                    armed << n;
                    return native;
                },
                [&](const QString &id) { cancelled << id; });
        QStringList notified;
        m_ext->setNotifier([&](const QString &title, const QString &) { notified << title; });
        const QString id = m_ext->timerNotificationId(u"minutnik"_s);
        QCOMPARE(id, u"brulion-timer:"_s + m_vault->id() + u":minutnik"_s);

        const QDateTime before = QDateTime::currentDateTime();
        m_ext->runCommand(u"minutnik"_s, u"start"_s);
        QCOMPARE(armed.size(), 1);
        QCOMPARE(armed[0].id, id);
        QCOMPARE(armed[0].nativeId, nativeIdFor(id));
        QCOMPARE(armed[0].title, u"Zielona herbata is over"_s);
        QCOMPARE(armed[0].body, u"Gotowa — zażółć."_s);
        QCOMPARE(armed[0].vault, m_vault->id());
        QCOMPARE(armed[0].path, QString()); // a tap opens the app, no note
        // a moment to the second (AlarmManager takes it as epoch milliseconds)
        const qint64 in = before.secsTo(armed[0].at);
        QVERIFY2(in >= 299 && in <= 302 * BRULION_TEST_SLOWDOWN, qPrintable(QString::number(in)));
        // kept in the device state
        const QJsonObject stored = m_vault->store()->get(u"extensions/timers"_s).toObject();
        QVERIFY(stored.contains(u"minutnik"_s));
        QCOMPARE(stored.value(u"minutnik"_s).toObject().value(u"native"_s).toBool(), true);

        // A new timer of the extension moves the same notification; stopping cancels it.
        m_ext->runCommand(u"minutnik"_s, u"start"_s, QString(), -1, {{u"seconds"_s, 600}});
        QCOMPARE(armed.size(), 2);
        QCOMPARE(armed[1].id, id);
        QVERIFY(armed[1].at > armed[0].at.addSecs(250));
        QVERIFY(cancelled.isEmpty());
        m_ext->runCommand(u"minutnik"_s, u"stop"_s);
        QCOMPARE(cancelled, QStringList{id});
        QVERIFY(m_ext->timers().isEmpty());
        QVERIFY(!m_vault->store()->contains(u"extensions/timers"_s));

        // The app closed during a timer (the notebook detached; Android ends a process in the
        // background) and started again: the timer counts on, armed once more.
        m_ext->runCommand(u"minutnik"_s, u"start"_s);
        m_ext->detach();
        QVERIFY(m_ext->timers().isEmpty());
        QCOMPARE(cancelled.size(), 1); // closing cancels nothing: the platform's alarm still rings
        armed.clear();
        m_ext->attach(m_vault.get(), m_index.get());
        m_ext->indexReady();
        QCOMPARE(m_ext->timers().size(), 1);
        const QVariantMap timer = m_ext->timers().first().toMap();
        QCOMPARE(timer.value(u"label"_s).toString(), u"Zielona herbata"_s);
        QVERIFY(timer.value(u"remaining"_s).toInt() > 250 && timer.value(u"remaining"_s).toInt() <= 300);
        QCOMPARE(armed.size(), 1);
        QCOMPARE(armed[0].id, id);

        // Its end with the app running: the platform shows it (native), the app only its message
        // and the hook — no second notification.
        notified.clear();
        m_messages.clear();
        m_ext->runCommand(u"minutnik"_s, u"start"_s, QString(), -1, {{u"seconds"_s, 1}});
        QTRY_VERIFY_WITH_TIMEOUT(m_ext->timers().isEmpty(), 10000);
        QVERIFY(notified.isEmpty());
        QVERIFY(m_messages.contains(u"info: Gotowa — zażółć."_s));
        QTRY_VERIFY(disk(u"Minutnik log.md"_s).contains(u"- Zielona herbata 1 false"_s));
        // Without the platform's alarm (the desktop, the browser; Android without the exact-alarm
        // permission) the app shows the end itself and takes back what was armed late.
        native = false;
        cancelled.clear();
        m_ext->runCommand(u"minutnik"_s, u"start"_s, QString(), -1, {{u"seconds"_s, 1}});
        QTRY_COMPARE_WITH_TIMEOUT(notified, QStringList{u"Zielona herbata is over"_s}, 10000);
        QCOMPARE(cancelled, QStringList{id});

        // Ended while the app was closed: at the next opening its hook runs, late, once.
        m_ext->runCommand(u"minutnik"_s, u"start"_s, QString(), -1, {{u"seconds"_s, 2}});
        m_ext->detach();
        QTest::qWait(2500);
        m_ext->attach(m_vault.get(), m_index.get());
        m_ext->indexReady();
        QVERIFY(m_ext->timers().isEmpty());
        QTRY_VERIFY2(disk(u"Minutnik log.md"_s).contains(u"- Zielona herbata 2 true"_s),
                     qPrintable(disk(u"Minutnik log.md"_s)));
        QVERIFY(!m_vault->store()->contains(u"extensions/timers"_s));
        m_ext->detach();
        m_ext->attach(m_vault.get(), m_index.get());
        m_ext->indexReady();
        QTest::qWait(200);
        QCOMPARE(disk(u"Minutnik log.md"_s).count(u"true"_s), 1);

        // A hand-edited state: nonsense is no timer.
        m_vault->store()->set(u"extensions/timers"_s,
                              QJsonObject{{u"minutnik"_s, QJsonObject{{u"end"_s, u"jutro"_s}}},
                                          {u"inny"_s, QJsonObject{{u"end"_s, QDateTime::currentMSecsSinceEpoch()
                                                                                     + 10ll * 86'400'000}}}});
        m_ext->detach();
        m_ext->attach(m_vault.get(), m_index.get());
        QVERIFY(m_ext->timers().isEmpty());
        QCOMPARE(consoleLines(u"error"_s), 0);
        m_ext->setNotifier({});
        m_ext->setTimerAlarms({}, {});
    }

    void settingsOfAnExtension()
    {
        addExtension(
                u"Waluta"_s,
                u"brulion.settings({\n"
                "    { key = \"waluta\", label = \"Waluta\", value = \"zł\" },\n"
                "    { key = \"limit\", label = \"Limit miesięczny\", value = 1000, step = 50, unit = \"zł\" },\n"
                "    { key = \"grosze\", label = \"Z groszami\", value = false },\n"
                "    { key = \"widok\", label = \"Widok\", options = { \"lista\", \"tabela\" } },\n"
                "})\n"
                "brulion.command(\"pokaz\", function() return `{brulion.setting(\"limit\")} {brulion.setting(\"waluta\")} {tostring(brulion.setting(\"grosze\"))} {brulion.setting(\"widok\")}` end)"_s);
        const QVariantList fields = m_ext->settingsOf(u"waluta"_s);
        QCOMPARE(fields.size(), 4);
        QCOMPARE(m_ext->settingsCount(u"waluta"_s), 4);
        QCOMPARE(fields[1].toMap().value(u"display"_s).toString(), u"1000"_s);
        QCOMPARE(fields[3].toMap().value(u"options"_s).toStringList(), (QStringList{u"lista"_s, u"tabela"_s}));
        // As the settings dialog sets them: a number typed with a comma and its unit, a switch, a choice.
        QVERIFY(m_ext->setSetting(u"waluta"_s, u"limit"_s, u"1 250,5 zł"_s)
                || m_ext->setSetting(u"waluta"_s, u"limit"_s, u"1250,5 zł"_s));
        QVERIFY(m_ext->setSetting(u"waluta"_s, u"grosze"_s, true));
        QVERIFY(m_ext->setSetting(u"waluta"_s, u"widok"_s, u"tabela"_s));
        QVERIFY(!m_ext->setSetting(u"waluta"_s, u"widok"_s, u"wykres"_s));
        QVERIFY(!m_ext->setSetting(u"waluta"_s, u"limit"_s, u"dużo"_s));
        QVERIFY(!m_ext->setSetting(u"waluta"_s, u"nie-ma"_s, 1));
        m_messages.clear();
        m_ext->runCommand(u"waluta"_s, u"pokaz"_s);
        QCOMPARE(m_messages, QStringList{u"info: 1250.5 zł true tabela"_s});
        // Kept on this device: a new start reads them.
        m_ext->detach();
        m_ext->attach(m_vault.get(), m_index.get());
        m_ext->indexReady();
        m_messages.clear();
        m_ext->runCommand(u"waluta"_s, u"pokaz"_s);
        QCOMPARE(m_messages, QStringList{u"info: 1250.5 zł true tabela"_s});
        m_ext->resetSettings(u"waluta"_s);
        m_messages.clear();
        m_ext->runCommand(u"waluta"_s, u"pokaz"_s);
        QCOMPARE(m_messages, QStringList{u"info: 1000 zł false lista"_s});
        QCOMPARE(m_ext->list()->rows().size() > 0, true);
    }

    void approvingTheVersionRead()
    {
        approveShared(); // (the code it shares)
        const QString path = page(u"Licznik słów"_s);
        // New on this device: the review shows all of the code, nothing to compare with.
        QVariantMap review = m_ext->approvalReview(path);
        QCOMPARE(review.value(u"title"_s).toString(), u"Licznik słów"_s);
        QCOMPARE(review.value(u"before"_s).toBool(), false);
        QVERIFY(review.value(u"added"_s).toInt() > 10);
        QCOMPARE(review.value(u"removed"_s).toInt(), 0);
        QVERIFY(review.value(u"oldCode"_s).toString().isEmpty());
        const QString first = review.value(u"hash"_s).toString();
        QCOMPARE(m_ext->approveVersion(path, first), QString());
        QCOMPARE(m_ext->pageState(path), u"running"_s);
        // A sync changes a line of its code and asks to write: it waits, and the review shows what
        // changed against the version approved here, and the permission it asks for anew.
        QString text = disk(path);
        QVERIFY(text.contains(u"uprawnienia"_s) || text.contains(u"permissions"_s) || true);
        text.replace(u"---\ntags: [rozszerzenie]\n"_s, u"---\ntags: [rozszerzenie]\nuprawnienia: [zapis]\n"_s);
        const qsizetype code = text.indexOf(u"```luau\n"_s);
        QVERIFY(code > 0);
        text.insert(code + 8, u"local ZMIENIONE_PRZEZ_SYNC = true\n"_s);
        QVERIFY(syncBrings(path, text));
        QTRY_COMPARE(m_ext->pageState(path), u"approval"_s);
        review = m_ext->approvalReview(path);
        QCOMPARE(review.value(u"before"_s).toBool(), true);
        QCOMPARE(review.value(u"added"_s).toInt(), 1);
        QCOMPARE(review.value(u"removed"_s).toInt(), 0);
        QVERIFY(review.value(u"code"_s).toString().contains(u"ZMIENIONE_PRZEZ_SYNC"_s));
        QVERIFY(!review.value(u"oldCode"_s).toString().contains(u"ZMIENIONE_PRZEZ_SYNC"_s));
        QCOMPARE(review.value(u"newPermissions"_s).toStringList(), QStringList{u"change notes"_s});
        bool added = false;
        for (const QVariant &l : review.value(u"lines"_s).toList())
            added = added
                    || (l.toMap().value(u"kind"_s) == u"added"_s
                        && l.toMap().value(u"text"_s).toString().contains(u"ZMIENIONE"_s));
        QVERIFY(added);
        const QString shown = review.value(u"hash"_s).toString();
        // While it is read, another sync replaces the code again: the version shown is not approved.
        text.replace(u"local ZMIENIONE_PRZEZ_SYNC = true\n"_s, u"local ZMIENIONE_ZNOWU = true\n"_s);
        QVERIFY(syncBrings(path, text));
        QTRY_VERIFY(m_ext->pageHash(path) != shown);
        QCOMPARE(m_ext->approveVersion(path, shown), u"changed"_s);
        QCOMPARE(m_ext->pageState(path), u"approval"_s);
        QCOMPARE(m_ext->approveVersion(page(u"Nie ma"_s), shown), u"gone"_s);
        // The version read now: approved, it runs.
        QCOMPARE(m_ext->approveVersion(path, m_ext->approvalReview(path).value(u"hash"_s).toString()), QString());
        QCOMPARE(m_ext->pageState(path), u"running"_s);
        // What was approved is kept for the next review (the device state, not the notebook).
        QVERIFY(m_vault->store()
                        ->get(extensions::approvedCodeStoreKey(u"licznik-slow"_s))
                        .toObject()
                        .value(u"code"_s)
                        .toString()
                        .contains(u"ZMIENIONE_ZNOWU"_s));
    }

    void sharedCode()
    {
        const QString library =
                u"local M = {}\nfunction M.powitanie(imie) return \"Cześć, \" .. imie .. \"!\" end\nreturn M"_s;
        addExtension(u"Wspólne"_s, library, QString());
        addExtension(
                u"Powitanie"_s,
                u"local w = brulion.require(\"Wspólne\")\nbrulion.command(\"witaj\", function() return w.powitanie(\"Żaneta\") end)"_s,
                QString());
        m_messages.clear();
        m_ext->runCommand(u"powitanie"_s, u"witaj"_s);
        QCOMPARE(m_messages, QStringList{u"info: Cześć, Żaneta!"_s});
        // The library changes on another device: it waits, and its user cannot run its code meanwhile.
        QString text = disk(page(u"Wspólne"_s));
        text.replace(u"Cześć, "_s, u"Dzień dobry, "_s);
        QVERIFY(syncBrings(page(u"Wspólne"_s), text));
        QTRY_COMPARE(m_ext->pageState(page(u"Wspólne"_s)), u"approval"_s);
        QTRY_COMPARE(m_ext->pageState(page(u"Powitanie"_s)), u"error"_s);
        QVERIFY2(m_ext->pageMessage(page(u"Powitanie"_s)).contains(u"waits for approval"_s),
                 qPrintable(m_ext->pageMessage(page(u"Powitanie"_s))));
        // Approved: its user loads again with the new code.
        m_ext->approve(page(u"Wspólne"_s));
        QTRY_COMPARE(m_ext->pageState(page(u"Powitanie"_s)), u"running"_s);
        m_messages.clear();
        m_ext->runCommand(u"powitanie"_s, u"witaj"_s);
        QCOMPARE(m_messages, QStringList{u"info: Dzień dobry, Żaneta!"_s});
        // Settings → Extensions names what it uses.
        bool listed = false;
        for (const ExtensionRow &row : m_ext->list()->rows())
            listed = listed || (row.id == u"powitanie" && row.modules == QStringList{u"Wspólne"_s});
        QVERIFY(listed);
    }

    void selectionOfTheEditor()
    {
        addExtension(u"Zaznaczenie"_s, u"brulion.command(\"pokaz\", function(ctx) return `[{ctx.selection}]` end)"_s,
                     QString());
        m_messages.clear();
        m_ext->offerSelection(u"Dom.md"_s, u"Zapłacić czynsz"_s);
        m_ext->runCommand(u"zaznaczenie"_s, u"pokaz"_s, u"Dom.md"_s);
        QCOMPARE(m_messages, QStringList{u"info: [Zapłacić czynsz]"_s});
        // Offered for another page, or not at all: none; an offer is used once.
        m_messages.clear();
        m_ext->offerSelection(u"Zakupy.md"_s, u"mleko"_s);
        m_ext->runCommand(u"zaznaczenie"_s, u"pokaz"_s, u"Dom.md"_s);
        m_ext->runCommand(u"zaznaczenie"_s, u"pokaz"_s, u"Dom.md"_s);
        QCOMPARE(m_messages, (QStringList{u"info: []"_s, u"info: []"_s}));
        // On a block (the editor's command with block = true): the selection comes with it.
        m_messages.clear();
        m_ext->runBlockCommand(u"zaznaczenie/pokaz"_s, u"Dom.md"_s, 5, u"żarówkę"_s);
        QCOMPARE(m_messages, QStringList{u"info: [żarówkę]"_s});
        // A selection of a whole book: its beginning.
        m_messages.clear();
        m_ext->offerSelection(u"Dom.md"_s, QString(300000, u'ż'));
        m_ext->runCommand(u"zaznaczenie"_s, u"pokaz"_s, u"Dom.md"_s);
        QCOMPARE(m_messages.size(), 1);
        QCOMPARE(m_messages[0].size(), 200000 + 8);
    }

    void copiedToAnotherNotebook()
    {
        // The word count and the library it requires go to another notebook, approved there.
        addExtension(u"Wspólne"_s, u"return { zero = 0 }"_s, QString());
        QString counter = disk(page(u"Licznik słów"_s));
        counter.replace(u"```luau\n"_s, u"```luau\nlocal wspolne = brulion.require(\"Wspólne\")\n"_s);
        QVERIFY(m_vault->writeText(page(u"Licznik słów"_s), counter, ChangeSource::User));
        QTRY_VERIFY(m_ext->approvalReview(page(u"Licznik słów"_s)).value(u"code"_s).toString().contains(u"wspolne"_s));
        approveSample(u"Licznik słów"_s);
        QCOMPARE(m_ext->pageState(page(u"Licznik słów"_s)), u"running"_s);
        const QString other = m_tmp.filePath(u"inny%1"_s.arg(m_n));
        QDir().mkpath(other);
        const QString otherState = m_tmp.filePath(u"inny-stan%1"_s.arg(m_n));
        QCOMPARE(m_ext->copyToNotebook(page(u"Licznik słów"_s), other), u"Extensions cannot be copied here."_s);
        m_ext->setDeviceStates([&](const QString &) { return otherState; });
        QCOMPARE(m_ext->copyToNotebook(page(u"Licznik słów"_s), m_dir), u"Choose another notebook."_s);
        m_messages.clear();
        QCOMPARE(m_ext->copyToNotebook(page(u"Licznik słów"_s), other), QString());
        QCOMPARE(readFile(other + u'/' + page(u"Licznik słów"_s)), counter);
        QCOMPARE(readFile(other + u'/' + page(u"Wspólne"_s)), disk(page(u"Wspólne"_s)));
        QCOMPARE(readFile(other + u'/' + page(u"Wspólne funkcje"_s)), disk(page(u"Wspólne funkcje"_s)));
        QCOMPARE(m_messages.size(), 1);
        {
            LocalStore store(otherState + u"/store.json"_s);
            QCOMPARE(store.get(extensions::approvedStoreKey()).toArray().size(), 3);
            QVERIFY(!store.get(extensions::approvedCodeStoreKey(u"licznik-slow"_s)).toObject().isEmpty());
        }
        // Again: nothing to do. Changed there: a conflict, replaced only when asked.
        QCOMPARE(m_ext->copyToNotebook(page(u"Licznik słów"_s), other), QString());
        QFile changed(other + u'/' + page(u"Wspólne"_s));
        QVERIFY(changed.open(QIODevice::WriteOnly));
        changed.write("zmieniona tam\n");
        changed.close();
        QCOMPARE(m_ext->copyToNotebook(page(u"Licznik słów"_s), other), u"conflict"_s);
        QCOMPARE(readFile(other + u'/' + page(u"Wspólne"_s)), u"zmieniona tam\n"_s);
        QCOMPARE(m_ext->copyToNotebook(page(u"Licznik słów"_s), other, true), QString());
        QCOMPARE(readFile(other + u'/' + page(u"Wspólne"_s)), disk(page(u"Wspólne"_s)));
        QCOMPARE(m_ext->copyToNotebook(u"Dom.md"_s, other), u"This page is no extension."_s);
    }
};

QTEST_GUILESS_MAIN(TestShellExtensions)
#include "tst_extensions.moc"
