// The typed tree of a view (extensions/viewtree.h, docs/EXTENSIONS.md "Views drawn by Atrament"):
// views written with brulion.ui as extensions write them, rendered by the engine, parsed into lines and
// controls of their own kinds — what both drawers read.
#include "extensions/engine.h"
#include "extensions/host.h"
#include "extensions/viewtree.h"

#include "testtiming.h"

#include <QTest>

#include <cmath>
#include <limits>

using namespace Qt::StringLiterals;
using namespace brulion::extensions;
namespace vt = brulion::extensions::ui;

namespace {

// A notebook with nothing in it: the views here read nothing.
class EmptyHost : public Host
{
public:
    QStringList pages(const QString &) override { return {}; }
    std::optional<QString> read(const QString &) override { return std::nullopt; }
    QVariantMap page(const QString &) override { return {}; }
    QVariantList blocks(const BlockQuery &) override { return {}; }
    QVariantList search(const QString &, int) override { return {}; }
    QVariantMap query(const QString &, int, QString *) override { return {}; }
    QString write(const QString &, const QString &, const QString &) override { return {}; }
    QString appendToJournal(const QString &, const QString &, const QString &) override { return {}; }
    QString replaceBlock(const QString &, const QString &, const QString &, const std::optional<QString> &,
                         QString *) override
    {
        return {};
    }
    QString today() override { return u"2026-11-30"_s; }
    QString language() override { return u"pl"_s; }
    QString uiLanguage() override { return u"pl"_s; }
    void timer(const QString &, int, const QString &) override { }
    void log(const QString &, const QString &) override { }
};

const Limits kRoomy{brulion::test::kRoomyMs, 32ll << 20};

QStringList kinds(const QList<vt::Line> &lines)
{
    QStringList out;
    for (const vt::Line &l : lines)
        out << vt::kindName(l.content);
    return out;
}

QStringList kinds(const vt::Row &row)
{
    QStringList out;
    for (const vt::Control &c : row.controls)
        out << vt::kindName(c);
    return out;
}

template<class T>
const T &as(const vt::Line &line)
{
    const T *t = std::get_if<T>(&line.content);
    if (!t)
        qFatal("line of kind %s", qPrintable(vt::kindName(line.content)));
    return *t;
}

template<class T>
const T &as(const vt::Control &control)
{
    const T *t = std::get_if<T>(&control);
    if (!t)
        qFatal("control of kind %s", qPrintable(vt::kindName(control)));
    return *t;
}

} // namespace

class TestExtensionsViewTree : public QObject
{
    Q_OBJECT

    EmptyHost host;
    std::unique_ptr<Engine> engine;

    // The lines of a view whose render function returns `expression` (Luau, `params` in scope).
    QList<vt::Line> view(const QString &expression, const QVariantMap &params = {})
    {
        const QString source = u"brulion.view(\"v\", function(params)\n    return "_s + expression + u"\nend, {})\n"_s;
        const Result loaded = engine->load({u"t"_s, source, {}, {}, {}});
        if (!loaded.ok()) {
            qWarning().noquote() << loaded.error;
            return {};
        }
        const Result r = engine->render(u"t"_s, u"v"_s, params);
        if (!r.ok())
            qWarning().noquote() << r.error;
        return vt::parseView(r.value.toMap());
    }

private Q_SLOTS:
    void init()
    {
        engine = std::make_unique<Engine>();
        QString error;
        QVERIFY2(engine->start(&host, kRoomy, &error), qPrintable(error));
    }
    void cleanup() { engine.reset(); }

    void columnsAndCardsAreLines()
    {
        // A column's children one under another, a column in a column going on as the outer one;
        // a card's lines stay lines, each with its part of the card; a nil is left out.
        const QList<vt::Line> lines = view(uR"(brulion.ui.column({
            brulion.ui.heading("Dziś"),
            brulion.ui.column({ brulion.ui.text("pierwsza"), brulion.ui.text("druga", true) }),
            brulion.ui.card({ brulion.ui.text("góra"), brulion.ui.divider(), brulion.ui.text("środek"), brulion.ui.text("dół") }),
            brulion.ui.card({ brulion.ui.text("sama") }),
            nil,
        }))"_s);
        QCOMPARE(kinds(lines), (QStringList{u"heading"_s, u"text"_s, u"text"_s, u"text"_s, u"divider"_s, u"text"_s,
                                            u"text"_s, u"text"_s}));
        QCOMPARE(as<vt::Heading>(lines[0]).text, u"Dziś"_s);
        QVERIFY(!as<vt::Text>(lines[1]).muted);
        QVERIFY(as<vt::Text>(lines[2]).muted);
        QList<vt::CardPart> parts;
        for (const vt::Line &l : lines)
            parts << l.card;
        QCOMPARE(parts, (QList<vt::CardPart>{vt::CardPart::None, vt::CardPart::None, vt::CardPart::None,
                                             vt::CardPart::First, vt::CardPart::Middle, vt::CardPart::Middle,
                                             vt::CardPart::Last, vt::CardPart::Only}));
    }

    void wordsWithTheirLooks()
    {
        const QList<vt::Line> lines = view(uR"({
            brulion.ui.text("Seria 5 dni", { icon = "flame", tone = "success" }),
            brulion.ui.text("nieznany ton", { tone = "purple" }),
            brulion.ui.empty("Nic", "Nie ma zadań.", "inbox"),
            brulion.ui.markdown("**Zażółć**", { size = "large", align = "center", muted = true }),
            brulion.ui.markdown("zwykły", { size = "huge" }),
        })"_s);
        QCOMPARE(kinds(lines), (QStringList{u"text"_s, u"text"_s, u"empty"_s, u"markdown"_s, u"markdown"_s}));
        const auto &text = as<vt::Text>(lines[0]);
        QCOMPARE(text.icon, u"flame"_s);
        QCOMPARE(text.tone, vt::Tone::Success);
        QCOMPARE(as<vt::Text>(lines[1]).tone, vt::Tone::None);
        const auto &empty = as<vt::Empty>(lines[2]);
        QCOMPARE(empty.title, u"Nic"_s);
        QCOMPARE(empty.text, u"Nie ma zadań."_s);
        QCOMPARE(empty.icon, u"inbox"_s);
        const auto &md = as<vt::Markdown>(lines[3]);
        QCOMPARE(md.text, u"**Zażółć**"_s);
        QCOMPARE(md.size, vt::TextSize::Large);
        QVERIFY(md.center);
        QVERIFY(md.muted);
        QCOMPARE(as<vt::Markdown>(lines[4]).size, vt::TextSize::Normal);
    }

    void buttonsAndTheirTargets()
    {
        const QList<vt::Line> lines = view(uR"({
            brulion.ui.button("Ocena", "grade", { card = 3 }, { key = " Space ", primary = true, tone = "danger", hint = "4 d", icon = "play" }),
            brulion.ui.button("Bez akcji"),
            brulion.ui.open("Lista", "lista", { tag = "książki" }),
            brulion.ui.open("Wróć", "", {}, { icon = "arrow-left", key = "escape" }),
            brulion.ui.run("Zacznij", "start", { icon = "plus" }),
            brulion.ui.link("Przysiad", "Siad", 12),
            brulion.ui.link("Bez linii"),
        })"_s);
        QCOMPARE(kinds(lines),
                 (QStringList{u"button"_s, u"button"_s, u"open"_s, u"open"_s, u"run"_s, u"link"_s, u"link"_s}));
        const auto &button = as<vt::Button>(lines[0]);
        QCOMPARE(button.label, u"Ocena"_s);
        QCOMPARE(button.action.name, u"grade"_s);
        QCOMPARE(button.action.args, (QVariantMap{{u"card"_s, 3}}));
        QCOMPARE(button.look.key, u"space"_s);
        QVERIFY(button.look.primary);
        QCOMPARE(button.look.tone, vt::Tone::Danger);
        QCOMPARE(button.look.hint, u"4 d"_s);
        QCOMPARE(button.look.icon, u"play"_s);
        QCOMPARE(vt::keyOf(lines[0].content), u"space"_s);
        QVERIFY(vt::targetOf(lines[0].content).has_value());
        // A button whose action has no name is drawn and does nothing.
        QVERIFY(!vt::targetOf(lines[1].content).has_value());

        const auto &open = as<vt::Open>(lines[2]);
        QCOMPARE(open.target.view, u"lista"_s);
        QCOMPARE(open.target.params, (QVariantMap{{u"tag"_s, u"książki"_s}}));
        QVERIFY(!open.styled);
        const auto &back = as<vt::Open>(lines[3]);
        QVERIFY(back.styled);
        QCOMPARE(back.target.view, QString());
        QCOMPARE(back.look.key, u"escape"_s);
        QCOMPARE(as<vt::Run>(lines[4]).icon, u"plus"_s); // (its own icon)
        const auto target = vt::targetOf(lines[4].content);
        QVERIFY(target && std::holds_alternative<vt::RunCommand>(*target));
        QCOMPARE(std::get<vt::RunCommand>(*target).command, u"start"_s);

        // A link's line is counted from 1 where it is written, from 0 where it is opened.
        const auto &link = as<vt::Link>(lines[5]);
        QCOMPARE(link.target.page, u"Przysiad"_s);
        QCOMPARE(link.label, u"Siad"_s);
        QCOMPARE(link.target.line, 11);
        QCOMPARE(as<vt::Link>(lines[6]).target.line, -1);
    }

    void menusKeepItemsWithATarget()
    {
        // An item is a view's action, another view, a page at its line or a day's journal — the
        // first of them it names; one without a label or a target is left out.
        const QList<vt::Line> lines = view(uR"(brulion.ui.menu({
            { label = "Usuń", action = "remove", args = { id = 7 }, icon = "trash" },
            { label = "Inny widok", view = "lista", params = { a = "b" } },
            { label = "Strona", page = "Zadania", line = 5 },
            { label = "Dzień", journal = "2026-11-03" },
            { label = "Zły dzień", journal = "2026-13-40" },
            { label = "Nic" },
            { action = "bez etykiety" },
            { label = "Akcja wygrywa", action = "first", page = "Druga" },
        }, "Więcej"))"_s);
        QCOMPARE(kinds(lines), (QStringList{u"menu"_s}));
        const auto &menu = as<vt::MenuButton>(lines[0]);
        QCOMPARE(menu.label, u"Więcej"_s);
        QStringList labels, icons;
        for (const vt::MenuItem &item : menu.items) {
            labels << item.label;
            icons << vt::menuIcon(item);
        }
        QCOMPARE(labels, (QStringList{u"Usuń"_s, u"Inny widok"_s, u"Strona"_s, u"Dzień"_s, u"Akcja wygrywa"_s}));
        QCOMPARE(icons, (QStringList{u"trash"_s, QString(), u"file-text"_s, u"book-open"_s, QString()}));
        QCOMPARE(std::get<vt::ViewAction>(menu.items[0].target).args, (QVariantMap{{u"id"_s, 7}}));
        QCOMPARE(std::get<vt::OpenView>(menu.items[1].target).params, (QVariantMap{{u"a"_s, u"b"_s}}));
        QCOMPARE(std::get<vt::OpenPage>(menu.items[2].target).line, 4);
        QCOMPARE(std::get<vt::OpenJournal>(menu.items[3].target).date, u"2026-11-03"_s);
        QCOMPARE(std::get<vt::ViewAction>(menu.items[4].target).name, u"first"_s);
    }

    void aRowsControls()
    {
        const QList<vt::Line> lines = view(uR"(brulion.ui.row({
            brulion.ui.check("skipped", "set", { ref = "a" }, { label = "Czytanie", menu = { { label = "Otwórz", page = "A" } } }),
            brulion.ui.check(true, "set"),
            brulion.ui.check(false, "set"),
            brulion.ui.stepper({ value = 82.5, step = 0, unit = "kg", action = "weight", args = { set = 1 } }),
            brulion.ui.text("× 5"),
            brulion.ui.heading("nie w rzędzie"),
            brulion.ui.row({ brulion.ui.link("Siad") }),
            brulion.ui.column({ brulion.ui.run("Start", "start") }),
            brulion.ui.menu({ { label = "A", action = "a" } }),
        }))"_s);
        QCOMPARE(kinds(lines), (QStringList{u"row"_s}));
        const auto &row = as<vt::Row>(lines[0]);
        QVERIFY(!row.bare);
        // A heading is no control; a row or a column inside gives its children to the row.
        QCOMPARE(kinds(row), (QStringList{u"check"_s, u"check"_s, u"check"_s, u"stepper"_s, u"text"_s, u"link"_s,
                                          u"run"_s, u"menu"_s}));
        const auto &skipped = as<vt::Check>(row.controls[0]);
        QCOMPARE(skipped.state, vt::CheckState::Skipped);
        QCOMPARE(skipped.label, u"Czytanie"_s);
        QCOMPARE(skipped.action.args, (QVariantMap{{u"ref"_s, u"a"_s}}));
        QCOMPARE(skipped.menu.size(), 1);
        QCOMPARE(vt::menuOf(row.controls[0]).size(), 1);
        QCOMPARE(as<vt::Check>(row.controls[1]).state, vt::CheckState::Done);
        QCOMPARE(as<vt::Check>(row.controls[2]).state, vt::CheckState::Open);
        const auto &stepper = as<vt::Stepper>(row.controls[3]);
        QCOMPARE(stepper.value, 82.5);
        QCOMPARE(stepper.step, 1.0); // a step of 0 is 1
        QCOMPARE(stepper.unit, u"kg"_s);
        QCOMPARE(vt::shownText(row.controls[4]), u"× 5"_s);
        QCOMPARE(vt::shownText(row.controls[5]), u"Siad"_s);
    }

    void aRowHoldsAtMostItsControls()
    {
        const QList<vt::Line> lines = view(uR"((function()
            local controls = {}
            for i = 1, 40 do table.insert(controls, brulion.ui.text(tostring(i))) end
            return brulion.ui.row(controls)
        end)())"_s);
        QCOMPARE(as<vt::Row>(lines.value(0)).controls.size(), vt::kMaxControls);
    }

    void fieldsOnLinesOfTheirOwn()
    {
        // An input, a select, a slider, a date, a toggle or a progress bar alone: a row of one
        // without a card.
        const QList<vt::Line> lines = view(uR"({
            brulion.ui.input({ value = "x", placeholder = "Co?", label = "Notatka", action = "note", multiline = true, submit = "Zapisz", keep = true }),
            brulion.ui.select({ options = { { label = "Słońce", value = "sun" }, "Deszcz", { value = 3 } }, value = "Deszcz", label = "Pogoda", action = "weather", args = { day = 1 } }),
            brulion.ui.slider({ value = 12, min = 2, max = 1, step = -1, unit = "°", label = "Ciepło", action = "level" }),
            brulion.ui.date({ value = "2026-11-21", label = "Dzień", action = "day" }),
            brulion.ui.toggle(true, "walked", nil, { label = "Spacer" }),
            brulion.ui.progress(12, 10, "12 z 10"),
            brulion.ui.progress({ value = -3, max = 0, label = "nic", tone = "warning" }),
        })"_s);
        QCOMPARE(kinds(lines), QStringList(7, u"row"_s));
        QStringList controls;
        for (const vt::Line &l : lines) {
            QVERIFY(as<vt::Row>(l).bare);
            controls << kinds(as<vt::Row>(l));
        }
        QCOMPARE(controls, (QStringList{u"input"_s, u"select"_s, u"slider"_s, u"date"_s, u"toggle"_s, u"progress"_s,
                                        u"progress"_s}));
        const auto &input = as<vt::Input>(as<vt::Row>(lines[0]).controls[0]);
        QCOMPARE(input.value, u"x"_s);
        QCOMPARE(input.placeholder, u"Co?"_s);
        QCOMPARE(input.submit, u"Zapisz"_s);
        QVERIFY(input.multiline);
        QVERIFY(input.keep);

        const vt::Control &selectControl = as<vt::Row>(lines[1]).controls[0];
        const auto &select = as<vt::Select>(selectControl);
        QCOMPARE(select.options.size(), 3);
        QCOMPARE(select.options[2].label, u"3"_s); // a value without a label shows the value
        QCOMPARE(select.selected, 1);
        QCOMPARE(vt::shownText(selectControl), u"Deszcz"_s);
        // Its options are its menu: each gives the action its value, the chosen one ticked.
        const vt::Menu options = vt::menuOf(selectControl);
        QCOMPARE(options.size(), 3);
        QCOMPARE(std::get<vt::ViewAction>(options[0].target).args,
                 (QVariantMap{{u"day"_s, 1}, {u"value"_s, u"sun"_s}}));
        QCOMPARE(options[1].icon, u"check"_s);

        // A slider's max is never below its min, its step never 0 or less.
        const auto &slider = as<vt::Slider>(as<vt::Row>(lines[2]).controls[0]);
        QCOMPARE(slider.min, 2.0);
        QCOMPARE(slider.max, 2.0);
        QCOMPARE(slider.step, 1.0);
        QCOMPARE(slider.value, 12.0);
        QCOMPARE(vt::snapped(slider, 12), 2.0);

        QCOMPARE(as<vt::DateField>(as<vt::Row>(lines[3]).controls[0]).value, u"2026-11-21"_s);
        QVERIFY(as<vt::Toggle>(as<vt::Row>(lines[4]).controls[0]).on);
        // A progress bar's value within 0 … its max, its max 1 when it has none above 0.
        const auto &full = as<vt::Progress>(as<vt::Row>(lines[5]).controls[0]);
        QCOMPARE(full.value, 10.0);
        QCOMPARE(full.max, 10.0);
        const auto &none = as<vt::Progress>(as<vt::Row>(lines[6]).controls[0]);
        QCOMPARE(none.value, 0.0);
        QCOMPARE(none.max, 1.0);
        QCOMPARE(none.tone, vt::Tone::Warning);
    }

    void snappedOntoTheGrid_data()
    {
        QTest::addColumn<double>("min");
        QTest::addColumn<double>("max");
        QTest::addColumn<double>("step");
        QTest::addColumn<double>("value");
        QTest::addColumn<double>("expected");
        QTest::newRow("on the grid") << 0.0 << 10.0 << 1.0 << 3.0 << 3.0;
        QTest::newRow("nearest step") << 0.0 << 10.0 << 2.5 << 3.6 << 2.5;
        QTest::newRow("from the min") << 1.0 << 5.0 << 2.0 << 2.2 << 3.0;
        QTest::newRow("below the min") << 1.0 << 5.0 << 1.0 << -4.0 << 1.0;
        QTest::newRow("above the max") << 1.0 << 5.0 << 1.0 << 9.0 << 5.0;
        QTest::newRow("the last step beyond the max") << 0.0 << 5.0 << 2.0 << 4.9 << 4.0;
        QTest::newRow("not a number") << 2.0 << 5.0 << 1.0 << qQNaN() << 2.0;
    }
    void snappedOntoTheGrid()
    {
        QFETCH(double, min);
        QFETCH(double, max);
        QFETCH(double, step);
        QFETCH(double, value);
        QFETCH(double, expected);
        vt::Slider s;
        s.min = min;
        s.max = max;
        s.step = step;
        QCOMPARE(vt::snapped(s, value), expected);
    }

    void aMonthsDays()
    {
        const QList<vt::Line> lines = view(uR"({
            brulion.ui.month({ month = "2026-02", label = "Luty", days = {
                ["2026-02-03"] = { state = "done", action = "toggle", args = { d = 3 }, menu = { { label = "Dziennik", journal = "2026-02-03" } } },
                ["2026-02-04"] = { state = "weird" },
                ["2026-02-05"] = { state = "skipped" },
            } }),
            brulion.ui.month({ month = "luty" }),
        })"_s);
        QCOMPARE(kinds(lines), (QStringList{u"month"_s})); // a month that names no month is left out
        const auto &month = as<vt::Month>(lines[0]);
        QCOMPARE(month.month, u"2026-02"_s);
        QCOMPARE(month.label, u"Luty"_s);
        QCOMPARE(month.days.size(), 28);
        QCOMPARE(month.days[0].date, u"2026-02-01"_s);
        QCOMPARE(month.days[0].state, vt::DayState::Rest);
        const vt::Day &third = month.days[2];
        QCOMPARE(third.state, vt::DayState::Done);
        QVERIFY(third.action);
        QCOMPARE(third.action->args, (QVariantMap{{u"d"_s, 3}}));
        QCOMPARE(third.menu.size(), 1);
        QCOMPARE(month.days[3].state, vt::DayState::Rest); // a state no one knows
        QVERIFY(!month.days[3].action);
        QCOMPARE(month.days[4].state, vt::DayState::Skipped);
    }

    void chartsAndTables()
    {
        const QList<vt::Line> lines = view(uR"({
            brulion.ui.chart({ kind = "bar", title = "Ciężar", labels = { "pn", "wt", "śr" }, series = { { name = "kg", values = { 80, nil, 82.5 } } } }),
            brulion.ui.chart({ labels = { "a", "b" }, series = { { name = "x", values = { 1 } } } }),
            brulion.ui.table({ "Ćwiczenie", "Seria", "kg" }, { { "Siad", 5, 100 }, { "Martwy", nil, 140 } }),
        })"_s);
        QCOMPARE(kinds(lines), (QStringList{u"chart"_s, u"chart"_s, u"tableHead"_s, u"tableRow"_s, u"tableRow"_s}));
        const auto &bar = as<vt::Chart>(lines[0]);
        QCOMPARE(bar.kind, vt::ChartKind::Bar);
        QCOMPARE(bar.title, u"Ciężar"_s);
        QCOMPARE(bar.labels, (QStringList{u"pn"_s, u"wt"_s, u"śr"_s}));
        QCOMPARE(bar.series.size(), 1);
        QCOMPARE(bar.series[0].values, (QList<std::optional<double>>{80.0, std::nullopt, 82.5}));
        // A series shorter than the labels has gaps after its values.
        const auto &line = as<vt::Chart>(lines[1]);
        QCOMPARE(line.kind, vt::ChartKind::Line);
        QCOMPARE(line.series[0].values, (QList<std::optional<double>>{1.0, std::nullopt}));
        QCOMPARE(as<vt::TableHead>(lines[2]).cells, (QStringList{u"Ćwiczenie"_s, u"Seria"_s, u"kg"_s}));
        QCOMPARE(as<vt::TableRow>(lines[3]).cells, (QStringList{u"Siad"_s, u"5"_s, u"100"_s}));
        QCOMPARE(as<vt::TableRow>(lines[4]).cells, (QStringList{u"Martwy"_s, QString(), u"140"_s}));
    }

    void aHeatmapsLevels()
    {
        // Each cell a level 0 … 4 against its row's largest value (or the map's: scale "all"),
        // its text its own or its number; a row's note keeps every line's column.
        const QList<vt::Line> rowScale = view(uR"(brulion.ui.heatmap({ columns = { "1", "2", "3", "4" }, label = "Objętość", rows = {
            { label = "Nogi", values = { 0, 25, 50, 100 }, note = "100" },
            { label = "Plecy", values = { 2, nil, 1, 0 }, texts = { "dwa" } },
        } }))"_s);
        QCOMPARE(kinds(rowScale), (QStringList{u"heatmapHead"_s, u"heatmapRow"_s, u"heatmapRow"_s}));
        const auto &head = as<vt::HeatmapHead>(rowScale[0]);
        QCOMPARE(head.columns.size(), 4);
        QCOMPARE(head.label, u"Objętość"_s);
        QVERIFY(head.notes);
        const auto levels = [](const vt::HeatmapRow &r) {
            QList<int> out;
            for (const vt::HeatCell &c : r.cells)
                out << c.level;
            return out;
        };
        const auto &legs = as<vt::HeatmapRow>(rowScale[1]);
        QCOMPARE(levels(legs), (QList<int>{0, 1, 2, 4}));
        QCOMPARE(legs.note, u"100"_s);
        QVERIFY(legs.notes);
        QCOMPARE(legs.cells[2].text, u"50"_s);
        QCOMPARE(legs.cells[0].text, QString());
        const auto &back = as<vt::HeatmapRow>(rowScale[2]);
        QCOMPARE(levels(back), (QList<int>{4, 0, 2, 0}));
        QCOMPARE(back.cells[0].text, u"dwa"_s);

        const QList<vt::Line> allScale = view(uR"(brulion.ui.heatmap({ columns = { "1", "2" }, scale = "all", rows = {
            { label = "a", values = { 100, 50 } }, { label = "b", values = { 10, 1 } },
        } }))"_s);
        QCOMPARE(levels(as<vt::HeatmapRow>(allScale[2])), (QList<int>{1, 1}));
        QVERIFY(!as<vt::HeatmapHead>(allScale[0]).notes);
        // A heat map without columns is left out.
        QVERIFY(view(u"brulion.ui.heatmap({ columns = {}, rows = { { label = \"a\", values = { 1 } } } })"_s).isEmpty());
    }

    void picturesAndStats()
    {
        // (A web address in a plain literal: moc reads one in a raw string as a comment.)
        const QString web = u"{ src = \" https://example.org/a.png \", alt = \"Pies\", caption = \"Burek\" }"_s;
        const QList<vt::Line> lines = view(u"{ brulion.ui.pictures({ \"assets/kot.jpg\", "_s + web + uR"(, { alt = "bez źródła" } }, { label = "Zwierzęta" }),
            brulion.ui.pictures({}),
            brulion.ui.stats({ { label = "Zrobione", value = 3, tone = "success" }, { label = "Średnio", value = 2.346 }, {}, { value = "dużo" } }),
            brulion.ui.stats({}),
        })"_s);
        QCOMPARE(kinds(lines), (QStringList{u"pictures"_s, u"stats"_s}));
        const auto &pictures = as<vt::Pictures>(lines[0]);
        QCOMPARE(pictures.label, u"Zwierzęta"_s);
        QCOMPARE(pictures.items.size(), 2);
        QCOMPARE(pictures.items[0].src, u"assets/kot.jpg"_s);
        QVERIFY(!pictures.items[0].web);
        QCOMPARE(pictures.items[1].src, u"https://example.org/a.png"_s);
        QVERIFY(pictures.items[1].web);
        QCOMPARE(pictures.items[1].host, u"example.org"_s);
        QCOMPARE(pictures.items[1].alt, u"Pies"_s);
        QCOMPARE(pictures.items[1].caption, u"Burek"_s);
        const auto &stats = as<vt::Stats>(lines[1]);
        QCOMPARE(stats.items.size(), 3);
        QCOMPARE(stats.items[0].value, u"3"_s);
        QCOMPARE(stats.items[0].tone, vt::Tone::Success);
        QCOMPARE(stats.items[1].value, u"2.35"_s); // a number with at most two decimals
        QCOMPARE(stats.items[2].label, QString());
        QCOMPARE(stats.items[2].value, u"dużo"_s);
    }

    void aPagesOwnParts()
    {
        // A header with its line and button (only a button, a run or an open), tabs of the
        // extension's views (none without a label or a view), the extension's timer.
        const QList<vt::Line> lines = view(uR"({
            brulion.ui.header("Siłownia", { text = "Treningi w dzienniku", button = brulion.ui.run("Zacznij trening", "start") }),
            brulion.ui.header("Bez przycisku", { button = brulion.ui.text("nie przycisk") }),
            brulion.ui.tabs({
                { label = "Dziś", view = "today", icon = "dumbbell" },
                { label = "Postęp", view = "progress", params = { weeks = 12 }, selected = true },
                { label = "Bez widoku" },
                { view = "bez-etykiety" },
            }, { selected = "progress", label = "Widoki siłowni" }),
            brulion.ui.tabs({}),
            brulion.ui.timer({ stop = "Pomiń" }),
            brulion.ui.timer(),
            brulion.ui.pager("listopad 2026", {
                previous = { label = "Poprzedni miesiąc", params = { month = "2026-10" } },
                next = { label = "Następny miesiąc", params = { month = "2026-12" } },
                reset = { label = "Ten miesiąc", params = {} },
            }),
            brulion.ui.pager("sam tytuł", { previous = { label = "bez params" } }),
        })"_s);
        QCOMPARE(kinds(lines),
                 (QStringList{u"header"_s, u"header"_s, u"tabs"_s, u"timer"_s, u"timer"_s, u"pager"_s, u"pager"_s}));
        const auto &pager = as<vt::Pager>(lines[5]);
        QCOMPARE(pager.title, u"listopad 2026"_s);
        QVERIFY(pager.previous && pager.next && pager.reset);
        QCOMPARE(pager.previous->label, u"Poprzedni miesiąc"_s);
        QCOMPARE(pager.next->target.params, (QVariantMap{{u"month"_s, u"2026-12"_s}}));
        QCOMPARE(pager.reset->target.params, QVariantMap());
        QVERIFY(!as<vt::Pager>(lines[6]).previous); // (a way without params is none)
        const auto &header = as<vt::Header>(lines[0]);
        QCOMPARE(header.title, u"Siłownia"_s);
        QCOMPARE(header.text, u"Treningi w dzienniku"_s);
        QVERIFY(header.button);
        QCOMPARE(vt::kindName(*header.button), u"run"_s);
        QVERIFY(!as<vt::Header>(lines[1]).button);
        const auto &tabs = as<vt::Tabs>(lines[2]);
        QCOMPARE(tabs.items.size(), 2);
        QCOMPARE(tabs.items[0].label, u"Dziś"_s);
        QCOMPARE(tabs.items[0].icon, u"dumbbell"_s);
        QCOMPARE(tabs.items[1].target.view, u"progress"_s);
        QCOMPARE(tabs.items[1].target.params, (QVariantMap{{u"weeks"_s, 12}}));
        QVERIFY(!tabs.items[0].selected);
        QVERIFY(tabs.items[1].selected); // (raised whatever view it opens)
        QCOMPARE(tabs.selected, u"progress"_s);
        QCOMPARE(tabs.label, u"Widoki siłowni"_s);
        QCOMPARE(as<vt::Timer>(lines[3]).stop, u"Pomiń"_s);
        QCOMPARE(as<vt::Timer>(lines[4]).stop, QString());
    }

    void atMostItsLines()
    {
        const QList<vt::Line> lines = view(uR"((function()
            local lines = {}
            for i = 1, 2500 do table.insert(lines, brulion.ui.text(tostring(i))) end
            return brulion.ui.column(lines)
        end)())"_s);
        QCOMPARE(lines.size(), vt::kMaxLines);
    }

    void unknownAndBrokenNodesAreLeftOut()
    {
        QVERIFY(vt::parseView({}).isEmpty());
        QVERIFY(vt::parseView({{u"type"_s, u"sparkles"_s}}).isEmpty());
        const QList<vt::Line> lines = vt::parseView(
                {{u"type"_s, u"column"_s},
                 {u"children"_s, QVariantList{QVariantMap{{u"type"_s, u"sparkles"_s}}, u"just text"_s,
                                              QVariantMap{{u"type"_s, u"heading"_s}, {u"text"_s, u"Został"_s}}}}});
        QCOMPARE(kinds(lines), (QStringList{u"heading"_s}));
        // Columns nested deeper than any view needs end the walk there.
        QVariantMap deep{{u"type"_s, u"heading"_s}, {u"text"_s, u"dno"_s}};
        for (int i = 0; i < vt::kMaxDepth + 5; ++i)
            deep = {{u"type"_s, u"column"_s}, {u"children"_s, QVariantList{deep}}};
        QVERIFY(vt::parseView(deep).isEmpty());
    }

    void numbers_data()
    {
        QTest::addColumn<double>("value");
        QTest::addColumn<bool>("comma");
        QTest::addColumn<QString>("shown");
        QTest::newRow("whole") << 82.0 << true << u"82"_s;
        QTest::newRow("comma") << 82.5 << true << u"82,5"_s;
        QTest::newRow("point") << 82.5 << false << u"82.5"_s;
        QTest::newRow("two decimals") << 2.346 << false << u"2.35"_s;
        QTest::newRow("minus zero") << -0.001 << false << u"0"_s;
        QTest::newRow("not finite") << qInf() << false << QString();
    }
    void numbers()
    {
        QFETCH(double, value);
        QFETCH(bool, comma);
        QFETCH(QString, shown);
        QCOMPARE(vt::formatNumber(value, comma), shown);
    }

    void typedNumbers_data()
    {
        QTest::addColumn<QString>("text");
        QTest::addColumn<QString>("unit");
        QTest::addColumn<double>("value"); // NaN: not a number to write

        const double no = std::numeric_limits<double>::quiet_NaN();
        QTest::newRow("comma") << u"82,5"_s << u"kg"_s << 82.5;
        QTest::newRow("point") << u"82.5"_s << u"kg"_s << 82.5;
        QTest::newRow("whole") << u"100"_s << u"kg"_s << 100.0;
        QTest::newRow("zero") << u"0"_s << QString() << 0.0;
        QTest::newRow("spaces around") << u"  12\t"_s << QString() << 12.0;
        QTest::newRow("thousands space") << u"1 000"_s << QString() << 1000.0;
        QTest::newRow("no whole part") << u",5"_s << u"kg"_s << 0.5;
        QTest::newRow("separator last") << u"100."_s << u"kg"_s << 100.0;
        QTest::newRow("with its unit") << u"82,5 kg"_s << u"kg"_s << 82.5;
        QTest::newRow("unit, no space, capitals") << u"82,5KG"_s << u"kg"_s << 82.5;
        QTest::newRow("empty") << QString() << u"kg"_s << no;
        QTest::newRow("only spaces") << u"   "_s << QString() << no;
        QTest::newRow("the unit alone") << u"kg"_s << u"kg"_s << no;
        QTest::newRow("another unit") << u"8 lb"_s << u"kg"_s << no;
        QTest::newRow("a unit where none is shown") << u"8 kg"_s << QString() << no;
        QTest::newRow("a word") << u"dużo"_s << QString() << no;
        QTest::newRow("minus") << u"-5"_s << u"kg"_s << no;
        QTest::newRow("plus") << u"+5"_s << u"kg"_s << no;
        QTest::newRow("exponent") << u"1e3"_s << QString() << no;
        QTest::newRow("inf") << u"inf"_s << QString() << no;
        QTest::newRow("nan") << u"nan"_s << QString() << no;
        QTest::newRow("two separators") << u"1,2.5"_s << QString() << no;
        QTest::newRow("a separator alone") << u","_s << QString() << no;
        QTest::newRow("fullwidth digit") << u"５"_s << QString() << no;
        QTest::newRow("Arabic-Indic digit") << u"٣"_s << QString() << no;
        QTest::newRow("too large") << QString(400, u'9') << QString() << no;
    }

    void typedNumbers()
    {
        // What a stepper's field (and a form's) takes as a number.
        QFETCH(QString, text);
        QFETCH(QString, unit);
        QFETCH(double, value);
        const std::optional<double> parsed = vt::parseNumber(text, unit);
        QCOMPARE(parsed.has_value(), !std::isnan(value));
        if (parsed)
            QCOMPARE(*parsed, value);
    }

    void stepsOntoTheGrid_data()
    {
        QTest::addColumn<double>("value");
        QTest::addColumn<double>("step");
        QTest::addColumn<int>("direction");
        QTest::addColumn<double>("expected");

        QTest::newRow("on the grid, up") << 30.0 << 2.5 << 1 << 32.5;
        QTest::newRow("on the grid, down") << 30.0 << 2.5 << -1 << 27.5;
        QTest::newRow("typed between, up") << 31.0 << 2.5 << 1 << 32.5;
        QTest::newRow("typed between, down: the grid value below") << 31.0 << 2.5 << -1 << 30.0;
        QTest::newRow("just under a grid value, down") << 32.4 << 2.5 << -1 << 30.0;
        QTest::newRow("lb") << 102.5 << 5.0 << -1 << 100.0;
        QTest::newRow("never below 0") << 0.0 << 2.5 << -1 << 0.0;
        QTest::newRow("from a fraction to 0") << 1.0 << 2.5 << -1 << 0.0;
        QTest::newRow("binary fractions on the grid") << 0.3 << 0.1 << 1 << 0.4;
        QTest::newRow("binary fractions, down") << 0.3 << 0.1 << -1 << 0.2;
        QTest::newRow("reps") << 8.0 << 1.0 << 1 << 9.0;
        QTest::newRow("step 0 is 1") << 7.0 << 0.0 << 1 << 8.0;
        QTest::newRow("negative step is 1") << 7.0 << -2.0 << -1 << 6.0;
        QTest::newRow("NaN value is 0") << std::numeric_limits<double>::quiet_NaN() << 1.0 << 1 << 1.0;
    }

    void stepsOntoTheGrid()
    {
        QFETCH(double, value);
        QFETCH(double, step);
        QFETCH(int, direction);
        QFETCH(double, expected);
        const double stepped = vt::stepNumber(value, step, direction);
        QVERIFY2(std::abs(stepped - expected) < 1e-9, qPrintable(QString::number(stepped, 'g', 17)));
    }
};

QTEST_GUILESS_MAIN(TestExtensionsViewTree)
#include "tst_extensions_viewtree.moc"
