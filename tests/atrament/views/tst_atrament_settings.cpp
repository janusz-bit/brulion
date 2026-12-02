// Settings drawn by Atrament (docs/ATRAMENT.md "The views in Atrament (M3)", step 9;
// views/atrament/settingsview.h): one group of setting rows from the look's map — the rows parsed
// where they enter, each kind's control and what it asks, a row's text beside or above its control
// by the room it leaves, the hairlines between rows, Tab between the controls, the height told to
// the host, what screen readers are told.
#include "pageicons.h"
#include "settingsview.h"
#include "text/fonts.h"
#include "textmeasure.h"
#include "ui/testplatform.h"

#include <QTest>

#include <memory>

using namespace brulion;
using namespace brulion::views::atr;
using namespace Qt::StringLiterals;
namespace at = brulion::atrament;

namespace {

std::shared_ptr<at::FontCollection> loadFonts()
{
    static std::shared_ptr<at::FontCollection> fonts = [] {
        auto f = std::make_shared<at::FontCollection>();
        const std::string dir = BRULION_SOURCE_DIR "/assets/fonts/";
        for (const char *file : {"ui/BrulionInter-Regular.ttf", "ui/BrulionInter-Bold.ttf"})
            f->addFontFile(dir + file);
        f->setFallbackFamilies({u"Brulion Inter"});
        return f;
    }();
    return fonts;
}

QString str(std::u16string_view s)
{
    return QString(reinterpret_cast<const QChar *>(s.data()), qsizetype(s.size()));
}

QVariantMap option(const QVariant &value, const QString &text)
{
    return {{u"value"_s, value}, {u"text"_s, text}};
}

// A group as SettingsView.qml's "General" and "Appearance" have them (Polish words).
QVariantList generalRows()
{
    return {QVariantMap{{u"key"_s, u"language"_s},
                        {u"kind"_s, u"choice"_s},
                        {u"title"_s, u"Język"_s},
                        {u"description"_s, u"Język menu i komunikatów."_s},
                        {u"options"_s, QVariantList{option(u"en"_s, u"English"_s), option(u"pl"_s, u"Polski"_s)}},
                        {u"value"_s, u"pl"_s}},
            QVariantMap{{u"key"_s, u"motion"_s},
                        {u"kind"_s, u"switch"_s},
                        {u"title"_s, u"Ogranicz ruch"_s},
                        {u"description"_s, u"Wyłącz animacje."_s},
                        {u"on"_s, false}},
            QVariantMap{{u"key"_s, u"intro"_s},
                        {u"kind"_s, u"button"_s},
                        {u"title"_s, u"Wprowadzenie"_s},
                        {u"description"_s, u"Język, wygląd i uprawnienia, krok po kroku."_s},
                        {u"text"_s, u"Uruchom wprowadzenie ponownie"_s},
                        {u"icon"_s, u"sparkles"_s}}};
}

QVariantMap generalLook()
{
    return {{u"heading"_s, u"Ogólne"_s},
            {u"rows"_s, generalRows()},
            {u"divider"_s, QColor(0x00, 0xa0, 0x00)},
            {u"card"_s, QColor(0xf0, 0xf0, 0xff)},
            {u"trackOff"_s, QColor(0x80, 0x80, 0x80)}};
}

struct Harness {
    std::shared_ptr<at::TestPlatform> platform = std::make_shared<at::TestPlatform>();
    at::App app{platform, loadFonts()};
    at::TestWindow &tw;
    at::Entity<SettingsView> view;
    QStringList actions;  // "action key=value …" (what a control asks)
    QStringList reveals;  // the `reveal`s asked (a row to show)
    QVariantMap lastArgs; // the last action's, its pointer's place (x, y) too
    QList<float> heights; // told

    explicit Harness(const QVariantMap &look = generalLook(), at::Size size = {640, 480})
        : tw(platform->newWindow(size, 1))
    {
        view = app.newEntity<SettingsView>(nullptr);
        view.update(app, [this](SettingsView &v, at::Context<SettingsView> &) {
            v.onAction = [this](const QString &action, const QVariantMap &args) {
                // (The pointer's place and an extra's row apart: lastArgs.)
                QStringList parts{action};
                for (auto it = args.cbegin(); it != args.cend(); ++it)
                    if (action == u"reveal" || (it.key() != u"x" && it.key() != u"y" && it.key() != u"row"))
                        parts.append(it.key() + u'=' + it.value().toString());
                (action == u"reveal" ? reveals : actions).append(parts.join(u' '));
                lastArgs = args;
            };
            v.onContentHeight = [this](float h) { heights.append(h); };
        });
        setLook(look);
        app.openWindow(tw, view);
        window().setAccessibilityEnabled(true);
        tw.settle();
    }
    at::Window &window() { return *app.windows().front(); }
    void setLook(const QVariantMap &map)
    {
        view.update(app, [&map](SettingsView &v, at::Context<SettingsView> &cx) {
            v.setLook(SettingsLook::fromMap(map), cx);
        });
        if (!app.windows().empty())
            tw.settle();
    }
    const at::AccessibilityNode *node(at::Role role, std::u16string_view name)
    {
        for (const at::AccessibilityNode *n : window().accessibilityTree().nodes())
            if (n->role == role && n->name.find(name) != std::u16string_view::npos)
                return n;
        return nullptr;
    }
    QString dump() { return str(window().accessibilityTree().dump()); }
    at::Rect part(int row, SettingsView::Part part)
    {
        const std::optional<at::Rect> r = view.read(app).partBounds(row, part);
        return r.value_or(at::Rect{});
    }
    // The quads of `c` (the hairlines, the card).
    QList<at::Rect> quads(at::Color c)
    {
        QList<at::Rect> out;
        for (const at::Primitive &p : tw.lastScene()->primitives())
            if (const auto *q = std::get_if<at::Quad>(&p); q && q->background.color == c)
                out.append(q->bounds);
        return out;
    }
    int quadsIn(at::Color c, at::Rect r)
    {
        int n = 0;
        for (const at::Rect &q : quads(c))
            n += r.contains(q.center()) ? 1 : 0;
        return n;
    }
    // The card's surface: a quad of `c` across the window (a button's surface is its colour too).
    bool cardDrawn(at::Color c)
    {
        for (const at::Rect &q : quads(c))
            if (q.width() > window().viewportSize().width * 0.8f)
                return true;
        return false;
    }
};

const SettingRow &rowOf(const SettingsLook &look, int i)
{
    return look.rows.at(std::size_t(i));
}

} // namespace

class TestAtramentSettings : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void initTestCase() { editor::atr::setPageIconFolder(QStringLiteral(BRULION_SOURCE_DIR "/assets/icons")); }
    void rowsParsed();
    void choiceValueAmongNone();
    void unknownKindIsAHeading();
    void drawnForScreenReaders();
    void choiceAsksTheOptionsValue();
    void switchRowToggles();
    void buttonAsks();
    void controlBesideTheTextWhenItFits();
    void controlBelowTheTextWhenNarrow();
    void compactKeepsFortyPercentForTheText();
    void hairlinesBetweenRows();
    void tabMovesBetweenTheControls();
    void revealRowFocusesItsControl();
    void heightTold();
    void tabSkipsHeadingsAndOtherKeysAreNotTheGroups();
    void partsOfTheLastFrame();
    void noteAndHeading();
    void ghostButtonKeepsItsWidth();
    void choiceIcons();
    void swatchesPerLine_data();
    void swatchesPerLine();
    void swatchesRow();
    void swatchesWrapEvenly();
    void buttonRowWithoutTitle();
    void swatchesSelectionAndMarks();
    void extraIconButton();
    void tabAsksToRevealItsRow();
    void checksRow();
    void aDeviceRowWithItsDangerButton();
    void orderRow();
    void slotsRow();
    void optionsAsParts();
    void fieldEditedAndTold();
    void fieldFollowsTheHostWhileNotEdited();
    void fieldError();
    void clickMovesBetweenFields();
    void extrasAfterTheControl();
    void badgeRow();
    void switchWithAnIcon();
    void disabledChoiceAsksNothing();
    void buttonVariants();
    void extraVariants();
    void disabledSwitchAsksNothing();
    void disabledButtonAsksNothing();
    void wordsRowsHaveHairlines();
    void progressBelowTheRow();
    void busyRowSpins();
    void wordsRowWithExtras();
    void dangerWords();
    void keyCaps();
    void multilineField();
    void passwordField();
    void bandAsTallAsTheTheme();
    void tappedRowLeavesNoRingNorShade();
};

// The rows as they come in: each kind's control and its values.
void TestAtramentSettings::rowsParsed()
{
    const SettingsLook look = SettingsLook::fromMap(generalLook());
    QCOMPARE(look.heading, u"Ogólne"_s);
    QCOMPARE(int(look.rows.size()), 3);
    QCOMPARE(rowOf(look, 0).key, u"language"_s);
    QCOMPARE(rowOf(look, 0).title, u"Język"_s);
    QCOMPARE(rowOf(look, 0).description, u"Język menu i komunikatów."_s);
    const auto *choice = std::get_if<SettingChoice>(&rowOf(look, 0).control);
    QVERIFY(choice);
    QCOMPARE(int(choice->options.size()), 2);
    QCOMPARE(str(choice->options[1]), u"Polski"_s);
    QCOMPARE(choice->values, (QVariantList{u"en"_s, u"pl"_s}));
    QCOMPARE(choice->selected, 1);
    const auto *sw = std::get_if<SettingSwitch>(&rowOf(look, 1).control);
    QVERIFY(sw && !sw->on);
    const auto *button = std::get_if<SettingButton>(&rowOf(look, 2).control);
    QVERIFY(button);
    QCOMPARE(button->text, u"Uruchom wprowadzenie ponownie"_s);
    QCOMPARE(button->icon, u"sparkles"_s);
    QCOMPARE(button->variant, ButtonVariant::Secondary);
}

// A value no option has: none selected (BSegmented's currentValue matching nothing). Numbers match
// numbers (the interface size's 1.0 and 1).
void TestAtramentSettings::choiceValueAmongNone()
{
    QVariantMap row{{u"kind"_s, u"choice"_s},
                    {u"options"_s, QVariantList{option(0.9, u"Mały"_s), option(1.0, u"Zwykły"_s)}},
                    {u"value"_s, 1.3}};
    QCOMPARE(std::get<SettingChoice>(SettingRow::fromMap(row).control).selected, -1);
    row[u"value"_s] = 1;
    QCOMPARE(std::get<SettingChoice>(SettingRow::fromMap(row).control).selected, 1);
}

// A kind not among the known ones (or none): a heading row, titling the rows after it.
void TestAtramentSettings::unknownKindIsAHeading()
{
    for (const QString &kind : {u""_s, u"slajder"_s}) {
        const SettingRow row = SettingRow::fromMap({{u"kind"_s, kind}, {u"title"_s, u"Zaawansowane"_s}});
        QVERIFY(std::holds_alternative<SettingHeading>(row.control));
        QCOMPARE(row.title, u"Zaawansowane"_s);
    }
}

// The group's heading, each row's control named by its title (the switch with its description).
void TestAtramentSettings::drawnForScreenReaders()
{
    Harness h;
    QVERIFY2(h.node(at::Role::Heading, u"Ogólne"), qPrintable(h.dump()));
    const at::AccessibilityNode *list = h.node(at::Role::TabList, u"Język");
    QVERIFY2(list, qPrintable(h.dump()));
    const at::AccessibilityNode *polish = h.node(at::Role::Tab, u"Polski");
    QVERIFY(polish && polish->states.selected);
    QVERIFY(!h.node(at::Role::Tab, u"English")->states.selected);
    const at::AccessibilityNode *sw = h.node(at::Role::Switch, u"Ogranicz ruch");
    QVERIFY(sw);
    QCOMPARE(str(sw->description), u"Wyłącz animacje."_s);
    const at::AccessibilityNode *button = h.node(at::Role::Button, u"Uruchom wprowadzenie");
    QVERIFY2(button, qPrintable(h.dump()));
    QCOMPARE(str(button->description), u"Język, wygląd i uprawnienia, krok po kroku."_s);
}

// A click on another option asks for its value; the keys too once it has the focus; the option
// shown asks nothing.
void TestAtramentSettings::choiceAsksTheOptionsValue()
{
    Harness h;
    h.tw.simulateClick(h.node(at::Role::Tab, u"Polski")->bounds.center());
    QVERIFY(h.actions.isEmpty());
    const at::Rect english = h.node(at::Role::Tab, u"English")->bounds;
    h.tw.simulateClick(english.center());
    QCOMPARE(h.actions, (QStringList{u"choose key=language value=en"_s}));
    // (With the pointer's place: a menu of the host's — the sounds' — may open there.)
    QVERIFY(std::abs(h.lastArgs.value(u"x"_s).toFloat() - english.center().x) < 1);
    QVERIFY(std::abs(h.lastArgs.value(u"y"_s).toFloat() - english.center().y) < 1);
    // (The host gives the new value; the view draws it.)
    QVariantMap look = generalLook();
    QVariantList rows = generalRows();
    QVariantMap language = rows[0].toMap();
    language[u"value"_s] = u"en"_s;
    rows[0] = language;
    look[u"rows"_s] = rows;
    h.setLook(look);
    QVERIFY(h.node(at::Role::Tab, u"English")->states.selected);
    h.tw.simulateKeystrokes(u"right");
    QCOMPARE(h.actions.last(), u"choose key=language value=pl"_s);
}

void TestAtramentSettings::switchRowToggles()
{
    Harness h;
    const at::Rect text = h.part(1, SettingsView::Part::Text);
    QVERIFY(text.height() > 0);
    h.tw.simulateClick({text.left() + 4, text.bottom() - 4}); // (the description: the row is the switch)
    QCOMPARE(h.actions, (QStringList{u"toggle key=motion on=true"_s}));
    h.tw.simulateKeystrokes(u"space");
    QCOMPARE(h.actions.size(), 2);
}

void TestAtramentSettings::buttonAsks()
{
    Harness h;
    h.tw.simulateClick(h.node(at::Role::Button, u"Uruchom wprowadzenie")->bounds.center());
    QCOMPARE(h.actions, (QStringList{u"click key=intro"_s}));
    h.tw.simulateKeystrokes(u"enter");
    QCOMPARE(h.actions, (QStringList{u"click key=intro"_s, u"click key=intro"_s}));
}

// With the room for it the control is at the row's end, centred on the text.
void TestAtramentSettings::controlBesideTheTextWhenItFits()
{
    Harness h;
    const at::Rect text = h.part(0, SettingsView::Part::Text);
    const at::Rect control = h.part(0, SettingsView::Part::Control);
    const at::Rect row = h.part(0, SettingsView::Part::Row);
    QVERIFY(control.left() >= text.right());
    QVERIFY(std::abs(control.right() - row.right()) < 1);
    QVERIFY(std::abs(control.center().y - text.center().y) < 1);
}

// A control that would leave the text under 180 px goes below it and takes the row's width.
void TestAtramentSettings::controlBelowTheTextWhenNarrow()
{
    Harness h(generalLook(), {300, 600});
    const at::Rect text = h.part(0, SettingsView::Part::Text);
    const at::Rect control = h.part(0, SettingsView::Part::Control);
    const at::Rect row = h.part(0, SettingsView::Part::Row);
    QVERIFY2(control.top() >= text.bottom(), qPrintable(u"%1 %2"_s.arg(control.top()).arg(text.bottom())));
    QVERIFY(std::abs(control.left() - row.left()) < 1);
    QVERIFY(std::abs(control.width() - row.width()) < 1);
    // (The segments share it.)
    const at::Rect english = h.node(at::Role::Tab, u"English")->bounds;
    QVERIFY(english.width() > control.width() / 2 - 8);
    // The switch keeps its track beside its text: at the row's end, on its middle.
    const at::Rect switchRow = h.part(1, SettingsView::Part::Row);
    bool track = false;
    for (const at::Rect &q : h.quads(at::rgb(0x808080)))
        track = track
                || (std::abs(q.right() - switchRow.right()) < 1 && std::abs(q.center().y - switchRow.center().y) < 1);
    QVERIFY(track);
}

// Compact (Theme.compact): the text keeps 40 % of the row beside the control (not 180 px), on a
// flat card (no surface).
void TestAtramentSettings::compactKeepsFortyPercentForTheText()
{
    QVariantMap look = generalLook();
    QVariantList rows = generalRows();
    QVariantMap language = rows[0].toMap();
    language[u"options"_s] = QVariantList{option(u"graphite"_s, u"Grafit"_s), option(u"ink"_s, u"Atrament"_s),
                                          option(u"slate"_s, u"Niebieskoszary"_s), option(u"black"_s, u"Czarny"_s)};
    rows[0] = language;
    look[u"rows"_s] = rows;
    // (A width where the two rules differ: the card's 20-px padding and border aside, 180 px of
    // text, the 16-px gap and the choice fit beside each other; 40 % of the flat row do not.)
    const float choice = Harness(look, {1000, 600}).part(0, SettingsView::Part::Control).width();
    const float fits = choice + 196 + 42, tooNarrow = (choice + 16) / 0.6f;
    QVERIFY2(fits + 8 < tooNarrow, qPrintable(u"%1 %2"_s.arg(fits).arg(tooNarrow)));
    const at::Size size{std::round((fits + tooNarrow) / 2), 600};
    {
        Harness wide(look, size);
        QVERIFY(wide.part(0, SettingsView::Part::Control).top() < wide.part(0, SettingsView::Part::Text).bottom());
        QVERIFY(wide.cardDrawn(at::rgb(0xf0f0ff)));
    }
    look[u"compact"_s] = true;
    Harness compact(look, size);
    QVERIFY(compact.part(0, SettingsView::Part::Control).top() >= compact.part(0, SettingsView::Part::Text).bottom());
    QVERIFY(!compact.cardDrawn(at::rgb(0xf0f0ff)));
}

// A hairline between two rows, halfway; none below a heading row, none after the last.
void TestAtramentSettings::hairlinesBetweenRows()
{
    QVariantMap look = generalLook();
    QVariantList rows = generalRows();
    rows.insert(1, QVariantMap{{u"title"_s, u"Ruch"_s}});
    look[u"rows"_s] = rows;
    Harness h(look);
    const QList<at::Rect> lines = h.quads(at::Color(0, 0xa0 / 255.0f, 0, 1));
    QCOMPARE(lines.size(), 2); // (language | heading, the switch | the button)
    for (const at::Rect &l : lines)
        QVERIFY(l.height() <= 1.01f);
    const float between = (h.part(0, SettingsView::Part::Row).bottom() + h.part(1, SettingsView::Part::Row).top()) / 2;
    QVERIFY(std::abs(lines[0].center().y - between) < 1);
}

// Tab: the next control (from none: the first), Shift+Tab the one before; past the last the key
// is not the view's.
void TestAtramentSettings::tabMovesBetweenTheControls()
{
    Harness h;
    QVERIFY(h.tw.simulateKeystrokes(u"tab"));
    QCOMPARE(h.view.read(h.app).currentRow(), 0);
    h.tw.simulateKeystrokes(u"left");
    QCOMPARE(h.actions, (QStringList{u"choose key=language value=en"_s}));
    h.tw.simulateKeystrokes(u"tab");
    QCOMPARE(h.view.read(h.app).currentRow(), 1);
    h.tw.simulateKeystrokes(u"tab space");
    QCOMPARE(h.actions.last(), u"click key=intro"_s);
    QVERIFY(!h.tw.simulateKeystrokes(u"tab"));
    QCOMPARE(h.view.read(h.app).currentRow(), 2);
    h.tw.simulateKeystrokes(u"shift-tab space");
    QCOMPARE(h.actions.last(), u"toggle key=motion on=true"_s);
}

// The host's viewRevealRow: that row's control has the keys (a row out of range: nothing).
void TestAtramentSettings::revealRowFocusesItsControl()
{
    Harness h;
    auto reveal = [&h](int row) {
        h.view.update(h.app, [row](SettingsView &v, at::Context<SettingsView> &cx) { v.revealRow(row, cx); });
        h.tw.settle();
    };
    reveal(7);
    reveal(3); // (one past the last)
    reveal(-1);
    QCOMPARE(h.view.read(h.app).currentRow(), -1);
    reveal(1);
    QCOMPARE(h.view.read(h.app).currentRow(), 1);
    h.tw.simulateKeystrokes(u"space");
    QCOMPARE(h.actions, (QStringList{u"toggle key=motion on=true"_s}));
    reveal(0);
    QCOMPARE(h.view.read(h.app).currentRow(), 0);
}

// The group's height is told (the host's item is as tall); more rows: taller, told again; the
// same frame again tells nothing.
void TestAtramentSettings::heightTold()
{
    Harness h;
    QVERIFY(!h.heights.isEmpty());
    const float first = h.heights.last();
    QVERIFY(first > h.part(2, SettingsView::Part::Row).bottom() - 1);
    QVERIFY(first < 480);
    const int told = int(h.heights.size());
    h.view.update(h.app, [](SettingsView &, at::Context<SettingsView> &cx) { cx.notify(); });
    h.tw.settle();
    QCOMPARE(int(h.heights.size()), told);
    QVariantMap look = generalLook();
    QVariantList rows = generalRows();
    rows.append(rows[1]);
    look[u"rows"_s] = rows;
    h.setLook(look);
    QVERIFY(h.heights.last() > first + 20);
}

// Tab from none past a heading row to the first control; keys other than Tab are not the group's
// (nothing focused, asked or held).
void TestAtramentSettings::tabSkipsHeadingsAndOtherKeysAreNotTheGroups()
{
    QVariantMap look = generalLook();
    QVariantList rows = generalRows();
    rows.prepend(QVariantMap{{u"title"_s, u"Na początek"_s}});
    look[u"rows"_s] = rows;
    Harness h(look);
    for (const char16_t *key : {u"down", u"x", u"enter"})
        QVERIFY(!h.tw.simulateKeystrokes(key));
    QCOMPARE(h.view.read(h.app).currentRow(), -1);
    QVERIFY(h.actions.isEmpty());
    QVERIFY(h.tw.simulateKeystrokes(u"tab"));
    QCOMPARE(h.view.read(h.app).currentRow(), 1);
    QVERIFY(!h.tw.simulateKeystrokes(u"shift-tab")); // (only a heading before it)
    QCOMPARE(h.view.read(h.app).currentRow(), 1);
}

// The parts are the last frame's: a flat card moves the rows to the window's edge; the parts' names.
void TestAtramentSettings::partsOfTheLastFrame()
{
    Harness h;
    QVERIFY(h.part(0, SettingsView::Part::Row).left() > 10);
    QVariantMap look = generalLook();
    look[u"compact"_s] = true;
    h.setLook(look);
    QVERIFY(std::abs(h.part(0, SettingsView::Part::Row).left()) < 1);
    QCOMPARE(SettingsView::partNamed(u"text"_s), SettingsView::Part::Text);
    QCOMPARE(SettingsView::partNamed(u"control"_s), SettingsView::Part::Control);
    QCOMPARE(SettingsView::partNamed(u"row"_s), SettingsView::Part::Row);
}

// The group's note under its heading (a level-2 heading); a row without a description is one line.
void TestAtramentSettings::noteAndHeading()
{
    QVariantMap look = generalLook();
    look[u"note"_s] = u"Dotyczy tylko tego urządzenia."_s;
    QVariantList rows = generalRows();
    rows.append(QVariantMap{{u"title"_s, u"Zaawansowane"_s}});
    look[u"rows"_s] = rows;
    Harness h(look);
    const at::AccessibilityNode *heading = h.node(at::Role::Heading, u"Ogólne");
    QVERIFY(heading);
    QCOMPARE(heading->level, 2);
    const at::AccessibilityNode *note = h.node(at::Role::Text, u"Dotyczy tylko");
    QVERIFY2(note, qPrintable(h.dump()));
    QVERIFY(note->bounds.top() >= heading->bounds.bottom());
    const at::Rect plain = h.part(3, SettingsView::Part::Text), described = h.part(0, SettingsView::Part::Text);
    QVERIFY2(plain.height() < described.height() - 8,
             qPrintable(u"%1 %2"_s.arg(plain.height()).arg(described.height())));
}

// A ghost button keeps its width below the text (a framed one fills the row) and has no frame.
void TestAtramentSettings::ghostButtonKeepsItsWidth()
{
    QVariantMap look = generalLook();
    QVariantList rows = generalRows();
    QVariantMap intro = rows[2].toMap();
    intro[u"variant"_s] = u"ghost"_s;
    rows[2] = intro;
    look[u"rows"_s] = rows;
    Harness h(look, {300, 600});
    const at::Rect row = h.part(2, SettingsView::Part::Row), button = h.node(at::Role::Button, u"Uruchom")->bounds;
    QVERIFY2(button.width() < row.width() - 20, qPrintable(u"%1 %2"_s.arg(button.width()).arg(row.width())));
    // (Its control's place too: the button's, not the line's.)
    QVERIFY(h.part(2, SettingsView::Part::Control).width() < row.width() - 20);
    QCOMPARE(h.quadsIn(at::rgb(0xf0f0ff), button), 0);
    Harness framed(generalLook(), {300, 600});
    const at::Rect framedButton = framed.node(at::Role::Button, u"Uruchom")->bounds;
    QVERIFY(std::abs(framedButton.width() - framed.part(2, SettingsView::Part::Row).width()) < 1);
    QVERIFY(framed.quadsIn(at::rgb(0xf0f0ff), framedButton) > 0);
}

// A choice's options with icons (Theme's System / Light / Dark): parsed, drawn before the words.
void TestAtramentSettings::choiceIcons()
{
    QVariantMap theme{
            {u"key"_s, u"theme"_s},
            {u"kind"_s, u"choice"_s},
            {u"title"_s, u"Motyw"_s},
            {u"options"_s,
             QVariantList{QVariantMap{{u"value"_s, u"light"_s}, {u"text"_s, u"Jasny"_s}, {u"icon"_s, u"sun"_s}},
                          QVariantMap{{u"value"_s, u"dark"_s}, {u"text"_s, u"Ciemny"_s}, {u"icon"_s, u"moon"_s}},
                          option(u"system"_s, u"System"_s)}},
            {u"value"_s, u"dark"_s}};
    const SettingChoice choice = std::get<SettingChoice>(SettingRow::fromMap(theme).control);
    QCOMPARE(choice.icons, (std::vector<QString>{u"sun"_s, u"moon"_s, QString()}));
    Harness withIcons({{u"rows"_s, QVariantList{theme}}});
    theme[u"options"_s] = QVariantList{option(u"light"_s, u"Jasny"_s), option(u"dark"_s, u"Ciemny"_s),
                                       option(u"system"_s, u"System"_s)};
    Harness plain({{u"rows"_s, QVariantList{theme}}});
    const float iconWidth = withIcons.node(at::Role::Tab, u"Jasny")->bounds.width()
                            - plain.node(at::Role::Tab, u"Jasny")->bounds.width();
    QVERIFY2(iconWidth > 10, qPrintable(QString::number(iconWidth)));
    QVERIFY(std::abs(withIcons.node(at::Role::Tab, u"System")->bounds.width()
                     - plain.node(at::Role::Tab, u"System")->bounds.width())
            < 1);
}

void TestAtramentSettings::swatchesPerLine_data()
{
    QTest::addColumn<int>("count");
    QTest::addColumn<float>("room");
    QTest::addColumn<int>("perLine");
    QTest::newRow("all on one line") << 8 << 400.0f << 8;
    QTest::newRow("4 + 4, not 7 + 1") << 8 << 250.0f << 4;
    QTest::newRow("3 + 3 + 2") << 8 << 120.0f << 3;
    QTest::newRow("narrower than one") << 3 << 10.0f << 1;
    QTest::newRow("none") << 0 << 300.0f << 0;
    QTest::newRow("one") << 1 << 300.0f << 1;
}

// ShellSettingRow.evenWrapWidth's rule: one line when the room holds them, else lines of the same
// count (the last one shorter by the rest).
void TestAtramentSettings::swatchesPerLine()
{
    QFETCH(int, count);
    QFETCH(float, room);
    QFETCH(int, perLine);
    QCOMPARE(views::atr::swatchesPerLine(count, 34, room), perLine);
}

static QVariantMap accentRow(const QString &value)
{
    QVariantList options;
    const std::pair<const char *, int> presets[] = {{"coral", 0xe8590c},   {"blue", 0x1c7ed6}, {"green", 0x2f9e44},
                                                    {"violet", 0x7048e8},  {"teal", 0x0c8599}, {"red", 0xe03131},
                                                    {"graphite", 0x495057}};
    for (const auto &[name, colour] : presets)
        options.append(QVariantMap{{u"value"_s, QString::fromLatin1(name)},
                                   {u"colour"_s, QColor::fromRgb(QRgb(colour))},
                                   {u"label"_s, QString::fromLatin1(name)}});
    options.append(QVariantMap{{u"value"_s, u"custom"_s}, {u"label"_s, u"Własny…"_s}, {u"icon"_s, u"plus"_s}});
    return {{u"key"_s, u"accent"_s},          {u"kind"_s, u"swatches"_s},
            {u"title"_s, u"Kolor akcentu"_s}, {u"description"_s, u"Zaznacza dziś i bieżącą kartę."_s},
            {u"options"_s, options},          {u"value"_s, value}};
}

// The accent's swatches: a radio group named by the title, each a radio button named by its label,
// the selected one checked and ringed; a click asks for its value, ← / → for the one beside.
void TestAtramentSettings::swatchesRow()
{
    const SettingRow parsed = SettingRow::fromMap(accentRow(u"blue"_s));
    const auto *swatches = std::get_if<SettingSwatches>(&parsed.control);
    QVERIFY(swatches);
    QCOMPARE(int(swatches->options.size()), 8);
    QCOMPARE(swatches->selected, 1);
    QVERIFY(swatches->options[1].colour && *swatches->options[1].colour == at::rgb(0x1c7ed6));
    QVERIFY(!swatches->options[7].colour);
    QCOMPARE(swatches->options[7].icon, u"plus"_s);
    Harness h({{u"rows"_s, QVariantList{accentRow(u"blue"_s)}}, {u"text"_s, QColor(0x10, 0x10, 0x10)}}, {800, 400});
    QVERIFY2(h.node(at::Role::Group, u"Kolor akcentu"), qPrintable(h.dump()));
    const at::AccessibilityNode *blue = h.node(at::Role::RadioButton, u"blue");
    QVERIFY(blue && blue->states.checked);
    QVERIFY(!h.node(at::Role::RadioButton, u"teal")->states.checked);
    QVERIFY(h.node(at::Role::RadioButton, u"Własny"));
    // (Wide: beside the text, on one line — even where that leaves the text under 180 px.)
    QVERIFY(h.part(0, SettingsView::Part::Control).top() < h.part(0, SettingsView::Part::Text).bottom());
    {
        Harness narrow({{u"rows"_s, QVariantList{accentRow(u"blue"_s)}}}, {480, 400});
        const at::Rect control = narrow.part(0, SettingsView::Part::Control),
                       text = narrow.part(0, SettingsView::Part::Text);
        QVERIFY(control.top() < text.bottom());
        QVERIFY2(text.width() < 180, qPrintable(QString::number(text.width())));
        QVERIFY(std::abs(narrow.node(at::Role::RadioButton, u"coral")->bounds.center().y
                         - narrow.node(at::Role::RadioButton, u"Własny")->bounds.center().y)
                < 1);
    }
    // The ring: a quad framed in the text colour around the selected swatch only.
    int rings = 0;
    for (const at::Primitive &p : h.tw.lastScene()->primitives())
        if (const auto *q = std::get_if<at::Quad>(&p);
            q && q->borderColor == at::rgb(0x101010) && q->borderWidths.top >= 2)
            rings += blue->bounds.contains(q->bounds.center()) ? 1 : 100;
    QCOMPARE(rings, 1);
    h.tw.simulateClick(h.node(at::Role::RadioButton, u"teal")->bounds.center());
    QCOMPARE(h.actions.last(), u"choose key=accent value=teal"_s);
    h.tw.simulateKeystrokes(u"right");
    QCOMPARE(h.actions.last(), u"choose key=accent value=green"_s);
    h.tw.simulateKeystrokes(u"left");
    QCOMPARE(h.actions.last(), u"choose key=accent value=coral"_s);
}

// Narrow and compact: the swatches below the text, in even lines (4 + 4).
void TestAtramentSettings::swatchesWrapEvenly()
{
    Harness h({{u"rows"_s, QVariantList{accentRow(u"coral"_s)}}, {u"compact"_s, true}}, {250, 400});
    QVERIFY(h.part(0, SettingsView::Part::Control).top() >= h.part(0, SettingsView::Part::Text).bottom());
    const float firstLine = h.node(at::Role::RadioButton, u"coral")->bounds.center().y;
    int onFirst = 0;
    for (const char16_t *name : {u"coral", u"blue", u"green", u"violet", u"teal", u"red", u"graphite", u"Własny"})
        onFirst += std::abs(h.node(at::Role::RadioButton, name)->bounds.center().y - firstLine) < 1 ? 1 : 0;
    QCOMPARE(onFirst, 4);
}

// A ghost button without a title at the group's end ("Restore the default look…"): no text column,
// the button at the row's start.
void TestAtramentSettings::buttonRowWithoutTitle()
{
    QVariantList rows = generalRows();
    rows.append(QVariantMap{{u"key"_s, u"reset"_s},
                            {u"kind"_s, u"button"_s},
                            {u"text"_s, u"Przywróć domyślny wygląd…"_s},
                            {u"icon"_s, u"rotate-ccw"_s},
                            {u"variant"_s, u"ghost"_s}});
    Harness h({{u"rows"_s, rows}});
    const at::Rect row = h.part(3, SettingsView::Part::Row);
    const at::Rect button = h.node(at::Role::Button, u"Przywróć")->bounds;
    QVERIFY2(std::abs(button.left() - row.left()) < 1, qPrintable(u"%1 %2"_s.arg(button.left()).arg(row.left())));
    QVERIFY(!h.view.read(h.app).partBounds(3, SettingsView::Part::Text));
    h.tw.simulateClick(button.center());
    QCOMPARE(h.actions.last(), u"click key=reset"_s);
    // A framed one alone keeps its width too (the Web Clipper's "Connect again", its extras after
    // it).
    QVariantMap framed = rows.last().toMap();
    framed.remove(u"variant"_s);
    rows.last() = framed;
    Harness f({{u"rows"_s, rows}});
    const at::Rect framedButton = f.node(at::Role::Button, u"Przywróć")->bounds;
    QVERIFY2(framedButton.width() < f.part(3, SettingsView::Part::Row).width() / 2,
             qPrintable(QString::number(framedButton.width())));
}

// The first swatch can be the selected one, a value none has selects none; the check only on the
// selected swatch, black on a light colour and white on a dark one; "Custom…"'s plus in the text
// colour; ← / → from none start at the first; a key with a modifier, or another key, asks nothing.
void TestAtramentSettings::swatchesSelectionAndMarks()
{
    QVariantMap row = accentRow(u"coral"_s);
    QVariantList options = row.value(u"options"_s).toList();
    QVariantMap light = options[1].toMap();
    light[u"value"_s] = u"lemon"_s;
    light[u"label"_s] = u"lemon"_s;
    light[u"colour"_s] = QColor(0xff, 0xe0, 0x66);
    options[1] = light;
    row[u"options"_s] = options;
    QCOMPARE(std::get<SettingSwatches>(SettingRow::fromMap(row).control).selected, 0);
    auto marks = [](Harness &h, std::u16string_view name) {
        QList<at::Color> out;
        const at::Rect r = h.node(at::Role::RadioButton, name)->bounds;
        for (const at::Primitive &p : h.tw.lastScene()->primitives())
            if (const auto *path = std::get_if<at::PathPrimitive>(&p); path && r.contains(path->bounds.center()))
                out.append(path->color);
        return out;
    };
    const QVariantMap colours{{u"text"_s, QColor(0x10, 0x10, 0x10)}};
    {
        QVariantMap look = colours;
        look[u"rows"_s] = QVariantList{row};
        Harness h(look, {800, 300});
        QVERIFY(!marks(h, u"coral").isEmpty());
        QVERIFY(marks(h, u"coral").contains(at::rgb(0xffffff))); // (on the dark coral)
        QVERIFY(marks(h, u"green").isEmpty());
        QVERIFY(marks(h, u"Własny").contains(at::rgb(0x101010)));
    }
    row[u"value"_s] = u"lemon"_s;
    {
        QVariantMap look = colours;
        look[u"rows"_s] = QVariantList{row};
        Harness h(look, {800, 300});
        QVERIFY(marks(h, u"lemon").contains(at::rgb(0x000000)));
        QVERIFY(marks(h, u"coral").isEmpty());
    }
    row[u"value"_s] = u"none of them"_s;
    QVariantMap look = colours;
    look[u"rows"_s] = QVariantList{row};
    Harness h(look, {800, 300});
    for (const char16_t *name : {u"coral", u"lemon", u"green"})
        QVERIFY(!h.node(at::Role::RadioButton, name)->states.checked);
    QVERIFY(h.tw.simulateKeystrokes(u"tab"));
    h.tw.simulateKeystrokes(u"shift-right");
    QVERIFY(h.actions.isEmpty());
    h.tw.simulateKeystrokes(u"x");
    QVERIFY(h.actions.isEmpty());
    h.tw.simulateKeystrokes(u"right");
    QCOMPARE(h.actions, (QStringList{u"choose key=accent value=lemon"_s}));
}

// A row's extra icon button after its control (the editor's font: "Choose another font" beside the
// choice): an icon-only button named by its label, its click asks `click` {key: its own}.
void TestAtramentSettings::extraIconButton()
{
    QVariantMap font{{u"key"_s, u"editorFont"_s},
                     {u"kind"_s, u"choice"_s},
                     {u"title"_s, u"Czcionka"_s},
                     {u"options"_s, QVariantList{option(u"sans"_s, u"Bezszeryfowa"_s), option(u"serif"_s, u"Szeryfowa"_s),
                                                 option(u"other"_s, u"Inna…"_s)}},
                     {u"value"_s, u"other"_s},
                     {u"extra"_s, QVariantMap{{u"key"_s, u"editorFontPick"_s}, {u"icon"_s, u"pencil"_s},
                                             {u"label"_s, u"Wybierz inną czcionkę"_s}}}};
    const SettingRow parsed = SettingRow::fromMap(font);
    QCOMPARE(int(parsed.extras.size()), 1);
    QCOMPARE(parsed.extras[0].key, u"editorFontPick"_s);
    QVERIFY(SettingRow::fromMap(generalRows()[0].toMap()).extras.empty());
    Harness h({{u"rows"_s, QVariantList{font}}}, {800, 300});
    const at::AccessibilityNode *pick = h.node(at::Role::Button, u"Wybierz inną czcionkę");
    QVERIFY2(pick, qPrintable(h.dump()));
    const at::Rect choice = h.node(at::Role::TabList, u"Czcionka")->bounds;
    QVERIFY(pick->bounds.left() >= choice.right());
    QVERIFY(pick->bounds.width() < 48);
    h.tw.simulateClick(pick->bounds.center());
    QVERIFY(h.lastArgs.contains(u"x"_s) && h.lastArgs.contains(u"y"_s));
    QVERIFY2(h.actions.size() == 1 && h.actions.last() == u"click key=editorFontPick"_s,
             qPrintable(h.actions.join(u'|')));
}

// Tab (or the host's revealRow) to a control asks the host to show its row (`reveal` {top, bottom}
// in the group: the page around it scrolls); a click does not (the row is where the pointer is).
void TestAtramentSettings::tabAsksToRevealItsRow()
{
    Harness h;
    h.tw.simulateKeystrokes(u"tab tab");
    QCOMPARE(h.reveals.size(), 2);
    const at::Rect row = h.part(1, SettingsView::Part::Row);
    QCOMPARE(h.reveals.last(), u"reveal bottom=%1 top=%2"_s.arg(QString::number(double(row.bottom()), 'g', 12),
                                                                QString::number(double(row.top()), 'g', 12)));
    h.tw.simulateClick(h.node(at::Role::Tab, u"English")->bounds.center());
    QCOMPARE(h.reveals.size(), 2); // (a click: the row is where the pointer is)
    QVERIFY(h.actions.last().startsWith(u"choose"_s));
}

static QVariantMap item(const QString &value, const QString &text, const QString &icon = {})
{
    return {{u"value"_s, value}, {u"text"_s, text}, {u"icon"_s, icon}};
}

// The sidebar's entries as check boxes under the row's words, two columns (compact one); a click
// asks to show or hide that one.
// Settings → AI → Devices: a device's row — its scopes as check boxes, Unpair after them, a
// destructive button (the error's words on its tint); the check boxes' values and the button's key
// name the device.
void TestAtramentSettings::aDeviceRowWithItsDangerButton()
{
    const QVariantMap row{
            {u"key"_s, u"deviceScopes"_s},
            {u"kind"_s, u"checks"_s},
            {u"title"_s, u"Pixel Jadwigi"_s},
            {u"description"_s, u"Telefon · Uśpiony"_s},
            {u"options"_s, QVariantList{item(u"see dev_7"_s, u"Widzi wątki"_s), item(u"steer dev_7"_s, u"Steruje nimi"_s),
                                        item(u"start dev_7"_s, u"Zaczyna wątki"_s)}},
            {u"checked"_s, QStringList{u"see dev_7"_s}},
            {u"extras"_s, QVariantList{QVariantMap{{u"key"_s, u"deviceUnpair:dev_7"_s}, {u"text"_s, u"Odparuj"_s},
                                                   {u"variant"_s, u"danger"_s}}}},
            {u"icon"_s, u"smartphone"_s},
            {u"dot"_s, QColor(0x10, 0xc0, 0x40)},
            {u"inline"_s, true}};
    QCOMPARE(buttonVariantNamed(u"danger"_s), ButtonVariant::Danger);
    QVariantMap look{{u"rows"_s, QVariantList{row}},
                     {u"danger"_s, QColor(0xc0, 0x10, 0x10)},
                     {u"dangerBg"_s, QColor(0xff, 0xe0, 0xe0)},
                     {u"checkFill"_s, QColor(0x20, 0x24, 0x30)}};
    Harness h(look, {640, 400});
    // Its connection's dot before its words; a checked box in the look's fill (the new look's ink).
    QVERIFY(h.quadsIn(at::rgb(0x10c040), h.part(0, SettingsView::Part::Text)) > 0);
    QVERIFY(h.quadsIn(at::rgb(0x202430), h.node(at::Role::CheckBox, u"Widzi wątki")->bounds) > 0);
    QCOMPARE(h.quadsIn(at::rgb(0x202430), h.node(at::Role::CheckBox, u"Steruje nimi")->bounds), 0);
    // In one line on a computer; on a phone a column, the rows touching.
    const at::Rect see = h.node(at::Role::CheckBox, u"Widzi wątki")->bounds;
    const at::Rect start = h.node(at::Role::CheckBox, u"Zaczyna wątki")->bounds;
    QVERIFY2(std::abs(see.top() - start.top()) < 1, qPrintable(h.dump()));
    look[u"compact"_s] = true;
    Harness phone(look, {360, 600});
    const at::Rect pSee = phone.node(at::Role::CheckBox, u"Widzi wątki")->bounds;
    const at::Rect pSteer = phone.node(at::Role::CheckBox, u"Steruje nimi")->bounds;
    QVERIFY2(std::abs(pSteer.top() - pSee.bottom()) < 1, qPrintable(phone.dump()));
    const at::AccessibilityNode *unpair = h.node(at::Role::Button, u"Odparuj");
    QVERIFY2(unpair, qPrintable(h.dump()));
    QVERIFY(h.quadsIn(at::rgb(0xffe0e0), unpair->bounds) > 0); // (its tint)
    QVERIFY(h.node(at::Role::CheckBox, u"Widzi wątki")->states.checked);
    QVERIFY(!h.node(at::Role::CheckBox, u"Steruje nimi")->states.checked);
    h.tw.simulateClick(h.node(at::Role::CheckBox, u"Steruje nimi")->bounds.center());
    QCOMPARE(h.actions.last(), u"toggle key=deviceScopes on=true value=steer dev_7"_s);
    h.tw.simulateClick(unpair->bounds.center());
    QCOMPARE(h.actions.last(), u"click key=deviceUnpair:dev_7"_s);
}

void TestAtramentSettings::checksRow()
{
    const QVariantMap row{
            {u"key"_s, u"sidebar"_s},
            {u"kind"_s, u"checks"_s},
            {u"title"_s, u"Pasek boczny"_s},
            {u"description"_s, u"Wpisy i sekcje paska bocznego."_s},
            {u"options"_s, QVariantList{item(u"journals"_s, u"Dziennik"_s), item(u"calendar"_s, u"Kalendarz"_s),
                                        item(u"tasks"_s, u"Zadania"_s)}},
            {u"checked"_s, QStringList{u"journals"_s, u"tasks"_s}}};
    const auto checks = std::get<SettingChecks>(SettingRow::fromMap(row).control);
    QCOMPARE(int(checks.options.size()), 3);
    QVERIFY(checks.options[0].checked && !checks.options[1].checked && checks.options[2].checked);
    // (Or the hidden ones given: all but those checked.)
    QVariantMap byHidden = row;
    byHidden.remove(u"checked"_s);
    byHidden[u"unchecked"_s] = QStringList{u"calendar"_s};
    const auto hidden = std::get<SettingChecks>(SettingRow::fromMap(byHidden).control);
    QVERIFY(hidden.options[0].checked && !hidden.options[1].checked && hidden.options[2].checked);
    Harness h({{u"rows"_s, QVariantList{row}}}, {640, 400});
    const at::AccessibilityNode *journals = h.node(at::Role::CheckBox, u"Dziennik");
    const at::AccessibilityNode *calendar = h.node(at::Role::CheckBox, u"Kalendarz");
    const at::AccessibilityNode *tasks = h.node(at::Role::CheckBox, u"Zadania");
    QVERIFY2(journals && calendar && tasks, qPrintable(h.dump()));
    QVERIFY(journals->states.checked && !calendar->states.checked);
    // Under the words; two columns: the second beside the first, the third below.
    QVERIFY(journals->bounds.top() >= h.part(0, SettingsView::Part::Text).bottom());
    QVERIFY(std::abs(calendar->bounds.top() - journals->bounds.top()) < 1
            && calendar->bounds.left() > journals->bounds.right() - 1);
    QVERIFY(tasks->bounds.top() >= journals->bounds.bottom() - 1);
    h.tw.simulateClick(calendar->bounds.center());
    QCOMPARE(h.actions.last(), u"toggle key=sidebar on=true value=calendar"_s);
    h.tw.simulateClick(journals->bounds.center());
    QCOMPARE(h.actions.last(), u"toggle key=sidebar on=false value=journals"_s);
    QVariantMap look{{u"rows"_s, QVariantList{row}}, {u"compact"_s, true}};
    Harness compact(look, {640, 400});
    QVERIFY(compact.node(at::Role::CheckBox, u"Kalendarz")->bounds.top()
            >= compact.node(at::Role::CheckBox, u"Dziennik")->bounds.bottom() - 1);
}

// The sidebar's sections in their order: each its number and name, ↑ and ↓ (none at the ends);
// a press asks to move it.
void TestAtramentSettings::orderRow()
{
    const QVariantMap row{{u"key"_s, u"sections"_s},
                          {u"kind"_s, u"order"_s},
                          {u"title"_s, u"Kolejność sekcji"_s},
                          {u"items"_s, QVariantList{item(u"favorites"_s, u"Ulubione"_s, u"star"_s),
                                                    item(u"recent"_s, u"Ostatnie"_s, u"clock"_s),
                                                    item(u"folders"_s, u"Foldery"_s, u"folder"_s)}}};
    QCOMPARE(int(std::get<SettingOrder>(SettingRow::fromMap(row).control).items.size()), 3);
    Harness h({{u"rows"_s, QVariantList{row}}}, {640, 400});
    QVERIFY2(h.node(at::Role::ListItem, u"1. Ulubione"), qPrintable(h.dump()));
    QVERIFY(h.node(at::Role::ListItem, u"3. Foldery"));
    const at::AccessibilityNode *firstUp = h.node(at::Role::Button, u"Move Ulubione up");
    const at::AccessibilityNode *lastDown = h.node(at::Role::Button, u"Move Foldery down");
    QVERIFY(firstUp && firstUp->states.disabled);
    QVERIFY(lastDown && lastDown->states.disabled);
    h.tw.simulateClick(firstUp->bounds.center());
    QVERIFY(h.actions.isEmpty());
    h.tw.simulateClick(h.node(at::Role::Button, u"Move Ostatnie up")->bounds.center());
    QCOMPARE(h.actions.last(), u"move by=-1 key=sections value=recent"_s);
    h.tw.simulateClick(h.node(at::Role::Button, u"Move Ostatnie down")->bounds.center());
    QCOMPARE(h.actions.last(), u"move by=1 key=sections value=recent"_s);
}

// The bottom navigation's five buttons in equal columns (compact three); a click asks for the slot's
// menu at the pointer.
void TestAtramentSettings::slotsRow()
{
    QVariantList items;
    const char16_t *names[] = {u"Dziennik", u"Kalendarz", u"Zadania", u"Szukaj", u"Menu"};
    for (int i = 0; i < 5; ++i)
        items.append(item(QString::number(i), QString::fromUtf16(names[i]), u"calendar"_s));
    const QVariantMap row{{u"key"_s, u"bottomNav"_s},
                          {u"kind"_s, u"slots"_s},
                          {u"title"_s, u"Dolna nawigacja"_s},
                          {u"items"_s, items}};
    Harness h({{u"rows"_s, QVariantList{row}}}, {800, 400});
    const at::AccessibilityNode *first = h.node(at::Role::Button, u"Button 1: Dziennik");
    const at::AccessibilityNode *fifth = h.node(at::Role::Button, u"Button 5: Menu");
    QVERIFY2(first && fifth, qPrintable(h.dump()));
    QVERIFY(std::abs(first->bounds.top() - fifth->bounds.top()) < 1);
    QVERIFY(std::abs(first->bounds.width() - fifth->bounds.width()) < 1);
    // One line for five in five columns (no empty line after it); the buttons framed, as BButton.
    QVERIFY(std::abs(h.part(0, SettingsView::Part::Control).height() - first->bounds.height()) < 1);
    QVERIFY(h.quadsIn(at::rgb(0xffffff), first->bounds) > 0);
    h.tw.simulateClick(fifth->bounds.center());
    QVERIFY2(h.actions.last() == u"slot index=4 key=bottomNav"_s, qPrintable(h.actions.last()));
    QVERIFY(std::abs(h.lastArgs.value(u"x"_s).toFloat() - fifth->bounds.center().x) < 1);
    QVariantMap look{{u"rows"_s, QVariantList{row}}, {u"compact"_s, true}};
    Harness compact(look, {400, 400});
    const at::Rect a = compact.node(at::Role::Button, u"Button 1: Dziennik")->bounds,
                   d = compact.node(at::Role::Button, u"Button 4: Szukaj")->bounds;
    QVERIFY(d.top() >= a.bottom() - 1); // (three a line)
    QVERIFY(std::abs(d.width() - a.width()) < 1);
}

// A check box's and a slot's place as a part of its row ("option <index>"), at any width: a
// self-test clicks there on a phone (one column of checks, three slots a line) as on the desktop.
void TestAtramentSettings::optionsAsParts()
{
    QCOMPARE(SettingsView::partNamed(u"option 2"_s), (SettingsView::Part{SettingsView::Part::Option, 2}));
    QCOMPARE(SettingsView::partNamed(u"control"_s), SettingsView::Part{SettingsView::Part::Control});
    const QVariantMap checks{
            {u"key"_s, u"sidebar"_s},
            {u"kind"_s, u"checks"_s},
            {u"title"_s, u"Pasek boczny"_s},
            {u"options"_s, QVariantList{item(u"journals"_s, u"Dziennik"_s), item(u"calendar"_s, u"Kalendarz"_s),
                                        item(u"tasks"_s, u"Zadania"_s)}}};
    QVariantList items;
    for (const char16_t *name : {u"Dziennik", u"Kalendarz", u"Zadania", u"Szukaj", u"Menu"})
        items.append(item(QString::fromUtf16(name), QString::fromUtf16(name), u"calendar"_s));
    const QVariantMap slots{{u"key"_s, u"bottomNav"_s},
                            {u"kind"_s, u"slots"_s},
                            {u"title"_s, u"Dolna nawigacja"_s},
                            {u"items"_s, items}};
    for (bool compact : {false, true}) {
        Harness h({{u"rows"_s, QVariantList{checks, slots}}, {u"compact"_s, compact}},
                  {compact ? 400.0f : 800.0f, 600});
        const at::AccessibilityNode *calendar = h.node(at::Role::CheckBox, u"Kalendarz");
        const at::AccessibilityNode *third = h.node(at::Role::Button, u"Button 3: Zadania");
        QVERIFY2(calendar && third, qPrintable(h.dump()));
        QVERIFY(h.part(0, {SettingsView::Part::Option, 1}).contains(calendar->bounds.center()));
        QVERIFY(h.part(1, {SettingsView::Part::Option, 2}).contains(third->bounds.center()));
        h.tw.simulateClick(h.part(1, {SettingsView::Part::Option, 2}).center());
        QVERIFY2(h.actions.last() == u"slot index=2 key=bottomNav"_s, qPrintable(h.actions.last()));
    }
}

static QVariantMap fieldRow(const QString &text, const QString &error = {})
{
    return {{u"key"_s, u"journalsFolder"_s},
            {u"kind"_s, u"field"_s},
            {u"title"_s, u"Folder dziennika"_s},
            {u"text"_s, text},
            {u"icon"_s, u"folder"_s},
            {u"placeholder"_s, u"(główny)"_s},
            {u"error"_s, error}};
}

// A text field: a click gives it the keys; Enter tells what was typed (`edit`), as does the focus
// going elsewhere (Tab); a text equal to the host's tells nothing; Esc puts the host's text back.
void TestAtramentSettings::fieldEditedAndTold()
{
    const QVariantMap row = fieldRow(u"journals"_s);
    const SettingRow parsed = SettingRow::fromMap(row);
    const auto *field = std::get_if<SettingField>(&parsed.control);
    QVERIFY(field);
    QCOMPARE(field->text, u"journals"_s);
    QCOMPARE(field->placeholder, u"(główny)"_s);
    QVariantList rows{row, generalRows()[1]};
    Harness h({{u"rows"_s, rows}}, {640, 400});
    const at::AccessibilityNode *input = h.node(at::Role::TextInput, u"Folder dziennika");
    QVERIFY2(input, qPrintable(h.dump()));
    QCOMPARE(str(input->description), u"(główny)"_s); // (the placeholder)
    QVERIFY(h.view.read(h.app).fieldText(-1).empty() && h.view.read(h.app).fieldText(2).empty());
    // (Esc on a row that is no field is not the group's.)
    h.tw.simulateClick(h.node(at::Role::Switch, u"Ogranicz ruch")->bounds.center());
    QVERIFY(!h.tw.simulateKeystrokes(u"escape"));
    h.actions.clear();
    input = h.node(at::Role::TextInput, u"Folder dziennika"); // (the tree of the last frame)
    h.tw.simulateClick(input->bounds.center());
    h.tw.simulateKeystrokes(u"end");
    h.tw.simulateTyping(u"/2026");
    QVERIFY(h.actions.isEmpty()); // (nothing told while typing)
    h.tw.simulateKeystrokes(u"enter");
    QCOMPARE(h.actions, (QStringList{u"edit key=journalsFolder text=journals/2026"_s}));
    // (The host keeps it: the same text given back tells nothing more.)
    rows[0] = fieldRow(u"journals/2026"_s);
    h.setLook({{u"rows"_s, rows}});
    h.tw.simulateTyping(u"x");
    QVERIFY(h.tw.simulateKeystrokes(u"escape")); // (the field's: held)
    QCOMPARE(str(h.view.read(h.app).fieldText(0)), u"journals/2026"_s);
    h.tw.simulateTyping(u"/zażółć");
    h.tw.simulateKeystrokes(u"tab"); // (the focus elsewhere: told)
    QCOMPARE(h.actions.last(), u"edit key=journalsFolder text=journals/2026/zażółć"_s);
    QCOMPARE(h.actions.size(), 2);
}

// The host's text is put into the field while it is not being edited (a change from another
// device), never while it is.
void TestAtramentSettings::fieldFollowsTheHostWhileNotEdited()
{
    Harness h({{u"rows"_s, QVariantList{fieldRow(u"journals"_s)}}}, {640, 300});
    h.setLook({{u"rows"_s, QVariantList{fieldRow(u"dziennik"_s)}}});
    QCOMPARE(str(h.view.read(h.app).fieldText(0)), u"dziennik"_s);
    h.tw.simulateClick(h.node(at::Role::TextInput, u"Folder dziennika")->bounds.center());
    h.tw.simulateTyping(u"!");
    h.setLook({{u"rows"_s, QVariantList{fieldRow(u"inny"_s)}}});
    QVERIFY(str(h.view.read(h.app).fieldText(0)).endsWith(u"!"_s));
    QVERIFY(h.actions.isEmpty());
}

// The host's error: the field framed in the danger colour, its words below it.
void TestAtramentSettings::fieldError()
{
    QVariantMap look{{u"rows"_s, QVariantList{fieldRow(u"../x"_s, u"Tej wartości nie można użyć."_s)}},
                     {u"danger"_s, QColor(0xd0, 0x10, 0x10)}};
    Harness h(look, {640, 300});
    QVERIFY2(h.node(at::Role::Text, u"Tej wartości nie można użyć."), qPrintable(h.dump()));
    bool framed = false;
    for (const at::Primitive &p : h.tw.lastScene()->primitives())
        if (const auto *q = std::get_if<at::Quad>(&p);
            q && q->borderColor == at::rgb(0xd01010) && q->borderWidths.top > 0)
            framed = true;
    QVERIFY(framed);
    const at::Rect input = h.node(at::Role::TextInput, u"Folder dziennika")->bounds;
    QVERIFY(h.node(at::Role::Text, u"Tej wartości")->bounds.top() >= input.bottom() - 1);
}

// A click into a second field after Enter in the first: the second has the keys.
void TestAtramentSettings::clickMovesBetweenFields()
{
    QVariantMap second = fieldRow(u"yyyy-MM-dd"_s);
    second[u"key"_s] = u"journalFileFormat"_s;
    second[u"title"_s] = u"Nazwy plików"_s;
    Harness h({{u"rows"_s, QVariantList{fieldRow(u"journals"_s), second}}}, {640, 400});
    h.tw.simulateClick(h.node(at::Role::TextInput, u"Folder dziennika")->bounds.center());
    h.tw.simulateTyping(u"x");
    h.tw.simulateKeystrokes(u"enter");
    QCOMPARE(h.view.read(h.app).currentRow(), 0);
    h.tw.simulateClick(h.node(at::Role::TextInput, u"Nazwy plików")->bounds.center());
    QCOMPARE(h.view.read(h.app).currentRow(), 1);
    h.tw.simulateKeystrokes(u"ctrl-a");
    h.tw.simulateTyping(u"x");
    h.tw.simulateKeystrokes(u"enter");
    QCOMPARE(h.actions.last(), u"edit key=journalFileFormat text=x"_s);
}

// A row's extras: buttons after its control — a framed one with words, an icon-only one; a click
// asks with the pointer's place (a menu opens there).
void TestAtramentSettings::extrasAfterTheControl()
{
    QVariantMap sound{
            {u"key"_s, u"reminderSound"_s},
            {u"kind"_s, u"choice"_s},
            {u"title"_s, u"Dźwięk przypomnienia"_s},
            {u"options"_s, QVariantList{option(u"default"_s, u"Domyślny"_s), option(u"silent"_s, u"Cisza"_s)}},
            {u"value"_s, u"default"_s},
            {u"extras"_s, QVariantList{QVariantMap{{u"key"_s, u"chooseRingtone"_s}, {u"text"_s, u"Wybierz dzwonek…"_s}},
                                       QVariantMap{{u"key"_s, u"playSample"_s},
                                                   {u"icon"_s, u"play"_s},
                                                   {u"label"_s, u"Odtwórz próbkę"_s}}}}};
    QCOMPARE(int(SettingRow::fromMap(sound).extras.size()), 2);
    const QVariantMap look{{u"rows"_s, QVariantList{sound}}, {u"card"_s, QColor(0xf0, 0xf0, 0xff)}};
    Harness h(look, {900, 300});
    const at::AccessibilityNode *choose = h.node(at::Role::Button, u"Wybierz dzwonek");
    const at::AccessibilityNode *play = h.node(at::Role::Button, u"Odtwórz próbkę");
    QVERIFY2(choose && play, qPrintable(h.dump()));
    QVERIFY(choose->bounds.left() >= h.node(at::Role::TabList, u"Dźwięk")->bounds.right());
    QVERIFY(play->bounds.width() < 48 && choose->bounds.width() > 60);
    // (8 px apart, as the QML row's buttons; the one with words framed on the card's colour.)
    QVERIFY2(std::abs(play->bounds.left() - choose->bounds.right() - 8) < 0.5,
             qPrintable(QString::number(play->bounds.left() - choose->bounds.right())));
    QVERIFY(h.quadsIn(at::rgb(0xf0f0ff), choose->bounds) > 0);
    QCOMPARE(h.view.read(h.app).drawnRows(), 1);
    // Below the words (a group too narrow for both, yet wider than the control) the buttons keep
    // their widths; the choice takes the rest.
    const float natural = play->bounds.right() - h.node(at::Role::TabList, u"Dźwięk")->bounds.left();
    Harness narrow(look, {natural + 120, 300});
    const at::AccessibilityNode *stacked = narrow.node(at::Role::Button, u"Wybierz dzwonek");
    QVERIFY(stacked && stacked->bounds.top() > narrow.node(at::Role::Text, u"Dźwięk")->bounds.bottom());
    QVERIFY2(std::abs(stacked->bounds.width() - choose->bounds.width()) < 1,
             qPrintable(u"%1 %2"_s.arg(stacked->bounds.width()).arg(choose->bounds.width())));
    h.tw.simulateClick(choose->bounds.center());
    QVERIFY2(h.actions.last() == u"click key=chooseRingtone"_s, qPrintable(h.actions.last()));
    QVERIFY(std::abs(h.lastArgs.value(u"y"_s).toFloat() - choose->bounds.center().y) < 1);
    h.tw.simulateClick(play->bounds.center());
    QCOMPARE(h.actions.last(), u"click key=playSample"_s);
}

// A badge (a permission's state): BBadge's pill in its tone at the row's end, the extras after it.
void TestAtramentSettings::badgeRow()
{
    QVariantMap row{
            {u"key"_s, u"notifications"_s},
            {u"kind"_s, u"badge"_s},
            {u"title"_s, u"Powiadomienia"_s},
            {u"text"_s, u"Brak zgody"_s},
            {u"tone"_s, u"warning"_s},
            {u"extras"_s, QVariantList{QVariantMap{{u"key"_s, u"allow:notifications"_s}, {u"text"_s, u"Zezwól"_s}}}}};
    const SettingRow parsed = SettingRow::fromMap(row);
    const auto *badge = std::get_if<SettingBadge>(&parsed.control);
    QVERIFY(badge && badge->text == u"Brak zgody"_s && badge->tone == u"warning"_s);
    Harness h({{u"rows"_s, QVariantList{row}}, {u"warningBg"_s, QColor(0xff, 0xee, 0xaa)}}, {900, 300});
    const at::AccessibilityNode *words = h.node(at::Role::Text, u"Brak zgody");
    QVERIFY2(words, qPrintable(h.dump()));
    const at::Rect around = at::Rect::fromLTRB(words->bounds.left() - 12, words->bounds.top() - 6,
                                               words->bounds.right() + 12, words->bounds.bottom() + 6);
    QVERIFY(h.quadsIn(at::rgb(0xffeeaa), around) > 0);
    // (BBadge's pill: 22 px tall, 8 px on each side of its words.)
    const QList<at::Rect> pills = h.quads(at::rgb(0xffeeaa));
    QCOMPARE(pills.size(), 1);
    QCOMPARE(pills.first().height(), 22.0f);
    QVERIFY2(std::abs(pills.first().width() - words->bounds.width() - 16) < 1,
             qPrintable(u"%1 %2"_s.arg(pills.first().width()).arg(words->bounds.width())));
    const at::AccessibilityNode *allow = h.node(at::Role::Button, u"Zezwól");
    QVERIFY(allow && allow->bounds.left() >= words->bounds.right());
    h.tw.simulateClick(allow->bounds.center());
    QVERIFY(h.actions.last().startsWith(u"click key=allow:notifications"_s));
}

// A switch row's icon before its words (BSwitch's iconName).
void TestAtramentSettings::switchWithAnIcon()
{
    QVariantMap row{{u"key"_s, u"remindersEnabled"_s},
                    {u"kind"_s, u"switch"_s},
                    {u"title"_s, u"Przypomnienia i alarmy"_s},
                    {u"icon"_s, u"bell"_s},
                    {u"on"_s, true}};
    Harness withIcon({{u"rows"_s, QVariantList{row}}}, {640, 300});
    row.remove(u"icon"_s);
    Harness plain({{u"rows"_s, QVariantList{row}}}, {640, 300});
    // (The words — their first glyph — moved right by the icon and its gap.)
    const auto wordsLeft = [](Harness &h) {
        float left = 1e9f;
        for (const at::Primitive &p : h.tw.lastScene()->primitives())
            if (const auto *g = std::get_if<at::MonochromeSprite>(&p))
                left = std::min(left, g->bounds.left());
        return left;
    };
    const float moved = wordsLeft(withIcon) - wordsLeft(plain);
    QVERIFY2(moved > 12, qPrintable(QString::number(moved)));
}

// A disabled choice (the background check while reminders are off): drawn, asking nothing.
void TestAtramentSettings::disabledChoiceAsksNothing()
{
    QVariantMap row{{u"key"_s, u"backgroundCheck"_s},
                    {u"kind"_s, u"choice"_s},
                    {u"title"_s, u"Sprawdzaj w tle"_s},
                    {u"options"_s, QVariantList{option(0, u"Wył."_s), option(15, u"15 min"_s)}},
                    {u"value"_s, 0},
                    {u"disabled"_s, true}};
    Harness h({{u"rows"_s, QVariantList{row}}}, {640, 300});
    const at::AccessibilityNode *fifteen = h.node(at::Role::Tab, u"15 min");
    QVERIFY(fifteen);
    QVERIFY(h.node(at::Role::TabList, u"Sprawdzaj")->states.disabled);
    h.tw.simulateClick(fifteen->bounds.center());
    QVERIFY(h.actions.isEmpty());
}

// A finger's tap on a switch row (a phone): it toggles, and once lifted the row is as before — no
// focus ring (the keyboard's, light blue) around it nor a hover or pressed shade left on it (a phone
// showed "Numery linii w blokach kodu" lit across its width after a tap). Tab still rings it.
void TestAtramentSettings::tappedRowLeavesNoRingNorShade()
{
    const at::Color ringColour = at::rgb(0x4aa3ff), hover = at::rgb(0x123456), pressed = at::rgb(0x234567);
    QVariantMap look = generalLook();
    look.insert(u"touch"_s, true);
    look.insert(u"focusRing"_s, QColor(u"#4aa3ff"_s));
    look.insert(u"hover"_s, QColor(u"#123456"_s));
    look.insert(u"pressed"_s, QColor(u"#234567"_s));
    Harness h(look, {412, 800});
    const at::Rect row = h.part(1, SettingsView::Part::Row);
    QVERIFY(row.width() > 0);
    QVERIFY(h.tw.simulateTap(row.center()));
    h.tw.settle();
    QCOMPARE(h.actions.value(0), u"toggle key=motion on=true"_s);
    const auto painted = [&h](at::Color c) {
        int n = 0;
        for (const at::Primitive &p : h.tw.lastScene()->primitives()) {
            if (const auto *q = std::get_if<at::Quad>(&p); q && q->background.color == c)
                ++n;
            if (const auto *sh = std::get_if<at::Shadow>(&p); sh && sh->color == c)
                ++n;
        }
        return n;
    };
    QCOMPARE(painted(ringColour), 0);
    QCOMPARE(painted(hover), 0);
    QCOMPARE(painted(pressed), 0);
    // The keys move the focus: the ring again.
    h.tw.simulateKeystrokes(u"tab");
    h.tw.settle();
    QVERIFY(painted(ringColour) > 0);
}

QTEST_GUILESS_MAIN(TestAtramentSettings)
#include "tst_atrament_settings.moc"

// A button's variant (BButton's): "secondary" framed on the card (also any other word), "ghost"
// without a frame, "primary" on the accent with its own words' colour.
void TestAtramentSettings::buttonVariants()
{
    const auto variantOf = [](const QVariant &word) {
        QVariantMap row{{u"kind"_s, u"button"_s}, {u"text"_s, u"Połącz"_s}};
        if (word.isValid())
            row[u"variant"_s] = word;
        return std::get<SettingButton>(SettingRow::fromMap(row).control).variant;
    };
    QCOMPARE(variantOf({}), ButtonVariant::Secondary);
    QCOMPARE(variantOf(u"ghost"_s), ButtonVariant::Ghost);
    QCOMPARE(variantOf(u"primary"_s), ButtonVariant::Primary);
    QCOMPARE(variantOf(u"róż"_s), ButtonVariant::Secondary);
    const QVariantMap row{{u"key"_s, u"connect"_s},
                          {u"kind"_s, u"button"_s},
                          {u"title"_s, u"Przeglądarki"_s},
                          {u"text"_s, u"Połącz przeglądarki"_s},
                          {u"variant"_s, u"primary"_s}};
    Harness h({{u"rows"_s, QVariantList{row}},
               {u"card"_s, QColor(0xf0, 0xf0, 0xff)},
               {u"primary"_s, QColor(0x20, 0x40, 0xc0)},
               {u"onPrimary"_s, QColor(0xff, 0xff, 0xfe)}},
              {640, 300});
    const at::AccessibilityNode *button = h.node(at::Role::Button, u"Połącz");
    QVERIFY2(button, qPrintable(h.dump()));
    QVERIFY(h.quadsIn(at::rgb(0x2040c0), button->bounds) > 0);
    QCOMPARE(h.quadsIn(at::rgb(0xf0f0ff), button->bounds), 0);
    // (Its words in onPrimary.)
    int words = 0;
    for (const at::Primitive &p : h.tw.lastScene()->primitives())
        if (const auto *g = std::get_if<at::MonochromeSprite>(&p); g && button->bounds.contains(g->bounds.center()))
            words += g->color == at::rgb(0xfffffe) ? 1 : 0;
    QVERIFY(words > 0);
    h.tw.simulateClick(button->bounds.center());
    QCOMPARE(h.actions.last(), u"click key=connect"_s);
    // (With the pointer's place: a menu of the host's opens there — the default partner's.)
    QVERIFY(std::abs(h.lastArgs.value(u"x"_s).toFloat() - button->bounds.center().x) < 1);
    QVERIFY(std::abs(h.lastArgs.value(u"y"_s).toFloat() - button->bounds.center().y) < 1);
}

// An extra with words takes a variant too: "Disconnect" ghost (no frame), "Connect" primary.
void TestAtramentSettings::extraVariants()
{
    const QVariantMap row{{u"key"_s, u"clipper"_s},
                          {u"kind"_s, u"button"_s},
                          {u"text"_s, u"Połącz ponownie"_s},
                          {u"extras"_s, QVariantList{QVariantMap{{u"key"_s, u"disconnect"_s},
                                                                 {u"text"_s, u"Rozłącz"_s},
                                                                 {u"variant"_s, u"ghost"_s}},
                                                     QVariantMap{{u"key"_s, u"primaryOne"_s},
                                                                 {u"text"_s, u"Zainstaluj"_s},
                                                                 {u"variant"_s, u"primary"_s}}}}};
    const SettingRow parsed = SettingRow::fromMap(row);
    QCOMPARE(parsed.extras.at(0).button.variant, ButtonVariant::Ghost);
    QCOMPARE(parsed.extras.at(1).button.variant, ButtonVariant::Primary);
    Harness h({{u"rows"_s, QVariantList{row}},
               {u"card"_s, QColor(0xf0, 0xf0, 0xff)},
               {u"primary"_s, QColor(0x20, 0x40, 0xc0)},
               {u"buttonBorder"_s, QColor(0x99, 0x22, 0x11)}},
              {800, 300});
    const at::AccessibilityNode *again = h.node(at::Role::Button, u"Połącz ponownie");
    const at::AccessibilityNode *disconnect = h.node(at::Role::Button, u"Rozłącz");
    const at::AccessibilityNode *install = h.node(at::Role::Button, u"Zainstaluj");
    QVERIFY2(again && disconnect && install, qPrintable(h.dump()));
    QVERIFY(h.quadsIn(at::rgb(0xf0f0ff), again->bounds) > 0);
    QCOMPARE(h.quadsIn(at::rgb(0xf0f0ff), disconnect->bounds), 0);
    QVERIFY(h.quadsIn(at::rgb(0x2040c0), install->bounds) > 0);
    // (Only the secondary one framed: a 1-px line in buttonBorder around it.)
    const auto frames = [&h](at::Rect button) {
        int n = 0;
        for (const at::Primitive &p : h.tw.lastScene()->primitives())
            if (const auto *q = std::get_if<at::Quad>(&p); q && q->borderWidths.top >= 1
                                                           && q->borderColor == at::rgb(0x992211)
                                                           && button.contains(q->bounds.center()))
                ++n;
        return n;
    };
    QCOMPARE(frames(again->bounds), 1);
    QCOMPARE(frames(disconnect->bounds), 0);
    QCOMPARE(frames(install->bounds), 0);
    h.tw.simulateClick(disconnect->bounds.center());
    QCOMPARE(h.actions.last(), u"click key=disconnect"_s);
}

// A disabled switch (the tray's without a tray): drawn faded, its click asking nothing.
void TestAtramentSettings::disabledSwitchAsksNothing()
{
    QVariantMap row{{u"key"_s, u"closeToTray"_s},
                    {u"kind"_s, u"switch"_s},
                    {u"title"_s, u"Działaj w zasobniku"_s},
                    {u"description"_s, u"Nie znaleziono zasobnika."_s},
                    {u"on"_s, false},
                    {u"disabled"_s, true}};
    Harness h({{u"rows"_s, QVariantList{row}}}, {640, 300});
    const at::AccessibilityNode *sw = h.node(at::Role::Switch, u"Działaj");
    QVERIFY2(sw, qPrintable(h.dump()));
    QVERIFY(sw->states.disabled);
    h.tw.simulateClick(sw->bounds.center());
    QVERIFY(h.actions.isEmpty());
    h.tw.simulateKeystrokes(u"tab");
    h.tw.simulateKeystrokes(u"space");
    QVERIFY(h.actions.isEmpty());
    // (Enabled again it asks.)
    row[u"disabled"_s] = false;
    Harness on({{u"rows"_s, QVariantList{row}}}, {640, 300});
    on.tw.simulateClick(on.node(at::Role::Switch, u"Działaj")->bounds.center());
    QCOMPARE(on.actions.last(), u"toggle key=closeToTray on=true"_s);
}

// A disabled button ("Lock" with nothing unlocked): faded, its click and Enter asking nothing.
void TestAtramentSettings::disabledButtonAsksNothing()
{
    QVariantMap row{{u"key"_s, u"lockEncrypted"_s},
                    {u"kind"_s, u"button"_s},
                    {u"title"_s, u"Zablokuj zaszyfrowane notatki teraz"_s},
                    {u"text"_s, u"Zablokuj"_s},
                    {u"icon"_s, u"lock"_s},
                    {u"disabled"_s, true}};
    Harness h({{u"rows"_s, QVariantList{row}}}, {640, 300});
    const at::AccessibilityNode *button = h.node(at::Role::Button, u"Zablokuj");
    QVERIFY2(button, qPrintable(h.dump()));
    QVERIFY(button->states.disabled);
    h.tw.simulateClick(button->bounds.center());
    h.tw.simulateKeystrokes(u"tab");
    h.tw.simulateKeystrokes(u"enter");
    QVERIFY(h.actions.isEmpty());
    row[u"disabled"_s] = false;
    Harness on({{u"rows"_s, QVariantList{row}}}, {640, 300});
    on.tw.simulateClick(on.node(at::Role::Button, u"Zablokuj")->bounds.center());
    QCOMPARE(on.actions.last(), u"click key=lockEncrypted"_s);
}

// A row of words only ("text": the Web Clipper's browser not installed) has its hairline after it,
// as any row; a heading's (another kind) titles the rows after it, none.
void TestAtramentSettings::wordsRowsHaveHairlines()
{
    const auto words = [](const QString &kind, const QString &title) {
        return QVariantMap{
                {u"key"_s, title}, {u"kind"_s, kind}, {u"title"_s, title}, {u"description"_s, u"Nie zainstalowano"_s}};
    };
    QVERIFY(std::holds_alternative<SettingWords>(SettingRow::fromMap(words(u"text"_s, u"Firefox"_s)).control));
    Harness h({{u"rows"_s,
                QVariantList{words(u"text"_s, u"Firefox"_s), words(u"text"_s, u"Chromium"_s), generalRows().at(2)}},
               {u"divider"_s, QColor(0x00, 0xa0, 0x00)}},
              {640, 400});
    QCOMPARE(h.quads(at::Color(0, 0xa0 / 255.0f, 0, 1)).size(), 2);
    Harness heading({{u"rows"_s, QVariantList{words(u"other"_s, u"Nagłówek"_s), generalRows().at(2)}},
                     {u"divider"_s, QColor(0x00, 0xa0, 0x00)}},
                    {640, 400});
    QCOMPARE(heading.quads(at::Color(0, 0xa0 / 255.0f, 0, 1)).size(), 0);
}

// A row's progress (the model's download): a bar under the row as wide as it, its share filled in
// the accent; none without it.
void TestAtramentSettings::progressBelowTheRow()
{
    QVariantMap row{{u"key"_s, u"model"_s},         {u"kind"_s, u"button"_s},
                    {u"title"_s, u"Plik modelu"_s}, {u"description"_s, u"Pobieranie: 25 %"_s},
                    {u"text"_s, u"Zatrzymaj"_s},    {u"progress"_s, 0.25}};
    QCOMPARE(SettingRow::fromMap(row).progress, std::optional<float>(0.25f));
    const QVariantMap colours{{u"trackOn"_s, QColor(0x20, 0x40, 0xc0)}, {u"band"_s, QColor(0xe1, 0xe2, 0xe3)}};
    QVariantMap look = colours;
    look[u"rows"_s] = QVariantList{row};
    Harness h(look, {640, 300});
    const at::Rect r = h.part(0, SettingsView::Part::Row);
    const at::Rect stop = h.node(at::Role::Button, u"Zatrzymaj")->bounds;
    const QList<at::Rect> track = h.quads(at::rgb(0xe1e2e3)), fill = h.quads(at::rgb(0x2040c0));
    QCOMPARE(track.size(), 1);
    QCOMPARE(fill.size(), 1);
    QVERIFY(std::abs(track.first().width() - r.width()) < 1);
    QVERIFY(track.first().top() >= stop.bottom());
    QVERIFY2(std::abs(fill.first().width() - r.width() * 0.25f) < 1, qPrintable(QString::number(fill.first().width())));
    QCOMPARE(fill.first().left(), track.first().left());
    row.remove(u"progress"_s);
    look[u"rows"_s] = QVariantList{row};
    Harness none(look, {640, 300});
    QCOMPARE(none.quads(at::rgb(0xe1e2e3)).size(), 0);
}

// A busy row ("Reading notes by meaning"): BSpinner at its end, drawn again as it turns; not busy,
// none and no frames asked for.
void TestAtramentSettings::busyRowSpins()
{
    QVariantMap row{{u"key"_s, u"status"_s},
                    {u"kind"_s, u"text"_s},
                    {u"title"_s, u"W tym notatniku"_s},
                    {u"description"_s, u"Czytanie notatek: 3 z 10"_s},
                    {u"busy"_s, true}};
    QVERIFY(SettingRow::fromMap(row).busy);
    const auto spinnerPaths = [](Harness &h) {
        const at::Rect r = h.part(0, SettingsView::Part::Row);
        int n = 0;
        for (const at::Primitive &p : h.tw.lastScene()->primitives())
            if (const auto *path = std::get_if<at::PathPrimitive>(&p);
                path && path->bounds.left() > r.left() + r.width() / 2 && path->bounds.top() >= r.top()
                && path->bounds.bottom() <= r.bottom())
                ++n;
        return n;
    };
    Harness h({{u"rows"_s, QVariantList{row}}}, {640, 300});
    QCOMPARE(spinnerPaths(h), 2); // (the ring, the arc)
    const int frames = h.tw.framesPresented();
    h.tw.advance(std::chrono::milliseconds(200));
    QVERIFY2(h.tw.framesPresented() >= frames + 4, qPrintable(u"%1 → %2"_s.arg(frames).arg(h.tw.framesPresented())));
    row.remove(u"busy"_s);
    Harness idle({{u"rows"_s, QVariantList{row}}}, {640, 300});
    QCOMPARE(spinnerPaths(idle), 0);
    const int idleFrames = idle.tw.framesPresented();
    idle.tw.advance(std::chrono::milliseconds(200));
    QCOMPARE(idle.tw.framesPresented(), idleFrames);
}

// A row of words with extras (a saved backup: Restore, Delete): the buttons at its end, a disabled
// one faded and asking nothing.
void TestAtramentSettings::wordsRowWithExtras()
{
    const QVariantMap row{{u"key"_s, u"backup:0"_s},
                          {u"kind"_s, u"text"_s},
                          {u"title"_s, u"29 listopada 2026, 14:00"_s},
                          {u"description"_s, u"12 MB"_s},
                          {u"extras"_s, QVariantList{QVariantMap{{u"key"_s, u"restore:0"_s},
                                                                 {u"icon"_s, u"rotate-ccw"_s},
                                                                 {u"label"_s, u"Przywróć"_s}},
                                                     QVariantMap{{u"key"_s, u"delete:0"_s},
                                                                 {u"icon"_s, u"trash-2"_s},
                                                                 {u"label"_s, u"Usuń"_s},
                                                                 {u"disabled"_s, true}}}}};
    QVERIFY(SettingRow::fromMap(row).extras.at(1).disabled);
    Harness h({{u"rows"_s, QVariantList{row}}}, {640, 300});
    const at::AccessibilityNode *restore = h.node(at::Role::Button, u"Przywróć");
    const at::AccessibilityNode *remove = h.node(at::Role::Button, u"Usuń");
    QVERIFY2(restore && remove, qPrintable(h.dump()));
    const at::Rect r = h.part(0, SettingsView::Part::Row);
    QVERIFY(restore->bounds.left() > r.left() + r.width() / 2 && remove->bounds.left() >= restore->bounds.right());
    QVERIFY(remove->states.disabled);
    h.tw.simulateClick(remove->bounds.center());
    QVERIFY(h.actions.isEmpty());
    h.tw.simulateClick(restore->bounds.center());
    QCOMPARE(h.actions.last(), u"click key=restore:0"_s);
    // (With its row's key: the same extras on every row tell which one.)
    QCOMPARE(h.lastArgs.value(u"row"_s).toString(), u"backup:0"_s);
}

// A row of words in the danger tone (a backup that failed): its words in the error's colour.
void TestAtramentSettings::dangerWords()
{
    QVariantMap row{{u"key"_s, u"problem"_s},
                    {u"kind"_s, u"text"_s},
                    {u"title"_s, u"Kopia nie powiodła się"_s},
                    {u"tone"_s, u"danger"_s}};
    const SettingRow parsed = SettingRow::fromMap(row);
    const auto *words = std::get_if<SettingWords>(&parsed.control);
    QVERIFY(words && words->danger);
    const auto glyphsIn = [](Harness &h, at::Color c) {
        int n = 0;
        for (const at::Primitive &p : h.tw.lastScene()->primitives())
            if (const auto *g = std::get_if<at::MonochromeSprite>(&p); g && g->color == c)
                ++n;
        return n;
    };
    Harness h({{u"rows"_s, QVariantList{row}}, {u"danger"_s, QColor(0xc0, 0x10, 0x20)}}, {640, 300});
    QVERIFY(glyphsIn(h, at::rgb(0xc01020)) > 10);
    row.remove(u"tone"_s);
    Harness plain({{u"rows"_s, QVariantList{row}}, {u"danger"_s, QColor(0xc0, 0x10, 0x20)}}, {640, 300});
    QCOMPARE(glyphsIn(plain, at::rgb(0xc01020)), 0);
}

// A shortcut's keys (BKbd): a cap each at the row's end, framed on the card; none: the words for it.
void TestAtramentSettings::keyCaps()
{
    QVariantMap row{{u"key"_s, u"shortcut:palette"_s},
                    {u"kind"_s, u"keys"_s},
                    {u"title"_s, u"Paleta poleceń"_s},
                    {u"keys"_s, QStringList{u"Ctrl"_s, u"K"_s}},
                    {u"none"_s, u"Brak skrótu"_s}};
    const SettingRow parsed = SettingRow::fromMap(row);
    const auto *keys = std::get_if<SettingKeys>(&parsed.control);
    QVERIFY(keys && keys->keys == (std::vector<QString>{u"Ctrl"_s, u"K"_s}) && keys->none == u"Brak skrótu"_s);
    const QVariantMap colours{{u"card"_s, QColor(0xf0, 0xf0, 0xff)}, {u"buttonBorder"_s, QColor(0x99, 0x22, 0x11)}};
    QVariantMap look = colours;
    look[u"rows"_s] = QVariantList{row};
    Harness h(look, {640, 300});
    const at::Rect r = h.part(0, SettingsView::Part::Row);
    QList<at::Rect> caps;
    for (const at::Primitive &p : h.tw.lastScene()->primitives())
        if (const auto *q = std::get_if<at::Quad>(&p);
            q && q->background.color == at::rgb(0xf0f0ff) && q->borderColor == at::rgb(0x992211)
            && q->bounds.height() <= 20 && q->bounds.left() > r.left() + r.width() / 2) {
            caps.append(q->bounds);
            QCOMPARE(q->cornerRadii.topLeft, 5.0f); // (BKbd's radiusXs + 1)
        }
    QCOMPARE(caps.size(), 2);
    // (18 px tall, 3 px apart; "Ctrl" in the small words less 2, medium, and BKbd's sides.)
    QCOMPARE(caps.at(0).height(), 18.0f);
    const float ctrl = textmeasure::advanceOf(h.app, *h.platform, u"Ctrl", SettingsLook{}.smallSize - 2, true);
    QVERIFY2(std::abs(caps.at(0).width() - (ctrl + 2 * 5)) < 0.5f,
             qPrintable(QString::number(caps.at(0).width()) + u" / "_s + QString::number(ctrl)));
    QVERIFY2(std::abs(caps.at(1).left() - caps.at(0).right() - 3) < 0.01f,
             qPrintable(QString::number(caps.at(1).left() - caps.at(0).right())));
    const at::AccessibilityNode *named = h.node(at::Role::Text, u"Ctrl+K");
    QVERIFY2(named, qPrintable(h.dump()));
    QVERIFY(!h.node(at::Role::Text, u"Brak skrótu"));
    row[u"keys"_s] = QStringList{};
    look[u"rows"_s] = QVariantList{row};
    Harness none(look, {640, 300});
    QVERIFY(none.node(at::Role::Text, u"Brak skrótu"));
}

// A multi-line field (the cloze patterns): below the words, as wide as the row, taller; Enter breaks
// a line and tells nothing, the edit is told when the focus leaves it.
void TestAtramentSettings::multilineField()
{
    QVariantMap patterns = fieldRow(u"<<[123;;]answer[;;hint]>>"_s);
    patterns[u"key"_s] = u"clozePatterns"_s;
    patterns[u"title"_s] = u"Wzorce luk"_s;
    patterns[u"multiline"_s] = true;
    const SettingRow parsed = SettingRow::fromMap(patterns);
    QVERIFY(std::get<SettingField>(parsed.control).multiline);
    Harness h({{u"rows"_s, QVariantList{patterns, fieldRow(u"journals"_s)}}}, {640, 400});
    const at::AccessibilityNode *field = h.node(at::Role::TextInput, u"Wzorce luk");
    QVERIFY2(field, qPrintable(h.dump()));
    QVERIFY(field->states.multiline);
    const at::Rect row = h.part(0, SettingsView::Part::Row), words = h.part(0, SettingsView::Part::Text);
    const at::Rect control = h.part(0, SettingsView::Part::Control);
    QVERIFY2(control.top() >= words.bottom() && std::abs(control.width() - row.width()) < 1,
             qPrintable(u"%1 %2"_s.arg(control.width()).arg(row.width())));
    QVERIFY(control.height() >= 64);
    // (Its text 6 px below its frame's border — the frame its node's bounds —; a field of one line
    // as tall as a button and 6 px, 44 on a touch screen.)
    QVERIFY2(std::abs(field->textOrigin.y - control.top() - 7) < 0.5f,
             qPrintable(QString::number(field->textOrigin.y - control.top())));
    QCOMPARE(field->bounds.top(), control.top());
    const float buttonHeight = SettingsLook::fromMap({}).buttonHeight;
    QCOMPARE(h.part(1, SettingsView::Part::Control).height(), buttonHeight + 6);
    Harness touch({{u"rows"_s, QVariantList{fieldRow(u"journals"_s)}}, {u"touch"_s, true}}, {640, 400});
    QCOMPARE(touch.part(0, SettingsView::Part::Control).height(), 44.0f);
    h.tw.simulateClick(field->textOrigin + at::Point{4, 4});
    h.tw.simulateKeystrokes(u"ctrl-end");
    h.tw.simulateKeystrokes(u"enter");
    h.tw.simulateTyping(u"{{x}}");
    QVERIFY(h.actions.isEmpty());
    // (The focus elsewhere: the other field.)
    h.tw.simulateClick(h.node(at::Role::TextInput, u"Folder dziennika")->bounds.center());
    QCOMPARE(h.actions.last(), u"edit key=clozePatterns text=<<[123;;]answer[;;hint]>>\n{{x}}"_s);
}

// A password field (the AI's key): the framework's password input — a dot per character, never
// copied —, its edit told as any field's.
void TestAtramentSettings::passwordField()
{
    QVariantMap key = fieldRow(QString());
    key[u"key"_s] = u"aiKey"_s;
    key[u"title"_s] = u"Klucz API"_s;
    key[u"password"_s] = true;
    QVERIFY(std::get<SettingField>(SettingRow::fromMap(key).control).password);
    Harness h({{u"rows"_s, QVariantList{key}}}, {640, 300});
    const at::AccessibilityNode *field = h.node(at::Role::TextInput, u"Klucz API");
    QVERIFY2(field && field->states.password, qPrintable(h.dump()));
    h.tw.simulateClick(field->bounds.center());
    h.tw.simulateTyping(u"sk-ant");
    h.tw.simulateKeystrokes(u"enter");
    QCOMPARE(h.actions.last(), u"edit key=aiKey text=sk-ant"_s);
    // (Told once, the secret does not stay in the field.)
    QVERIFY(h.view.read(h.app).fieldText(0).empty());
    h.tw.simulateKeystrokes(u"enter");
    QCOMPARE(h.actions.size(), 1);
    // (Another field keeps what was typed until the host gives its text.)
    Harness plain({{u"rows"_s, QVariantList{fieldRow(QString())}}}, {640, 300});
    plain.tw.simulateClick(plain.node(at::Role::TextInput, u"Folder dziennika")->bounds.center());
    plain.tw.simulateTyping(u"x");
    plain.tw.simulateKeystrokes(u"enter");
    QCOMPARE(plain.view.read(plain.app).fieldText(0), std::u16string(u"x"));
}

// A choice's band as tall as BSegmented's (Theme.controlHeight: 34, dense 30, a finger's 44).
void TestAtramentSettings::bandAsTallAsTheTheme()
{
    const auto bandHeight = [](const QVariantMap &more) {
        QVariantMap look = generalLook();
        for (auto it = more.cbegin(); it != more.cend(); ++it)
            look[it.key()] = it.value();
        Harness h(look, {640, 400});
        return h.node(at::Role::TabList, u"Język")->bounds.height();
    };
    QCOMPARE(bandHeight({}), 34.0f);
    QCOMPARE(bandHeight({{u"controlHeight"_s, 30}}), 30.0f);
    QCOMPARE(bandHeight({{u"controlHeight"_s, 44}, {u"touch"_s, true}}), 44.0f);
    QCOMPARE(bandHeight({{u"touch"_s, true}}), 44.0f);
}
