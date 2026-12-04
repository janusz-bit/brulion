#include "viewtree.h"

#include "webpicture/webpicture.h"

#include <QDate>
#include <QHash>
#include <QUrl>

#include <algorithm>
#include <array>
#include <cmath>
#include <type_traits>

using namespace Qt::StringLiterals;

namespace brulion::extensions::ui {

namespace {

// Each enum's words in its order: one table read both ways.
constexpr std::array<QStringView, 6> kTones{u"", u"success", u"danger", u"accent", u"warning", u"info"};
constexpr std::array<QStringView, 5> kCardParts{u"", u"first", u"middle", u"last", u"only"};
constexpr std::array<QStringView, 3> kCheckStates{u"open", u"done", u"skipped"};
constexpr std::array<QStringView, 7> kDayStates{u"rest", u"outside", u"future", u"due", u"done", u"skipped", u"missed"};

template<class E, std::size_t N>
QString wordOf(E value, const std::array<QStringView, N> &words)
{
    const auto i = std::size_t(value);
    return i < N ? words[i].toString() : QString();
}

/// The enum value whose word `word` is (an empty word is none of them); `fallback` for any other.
template<class E, std::size_t N>
E namedIn(const QString &word, const std::array<QStringView, N> &words, E fallback)
{
    if (word.isEmpty())
        return fallback;
    const auto it = std::find(words.cbegin(), words.cend(), QStringView(word));
    return it != words.cend() ? E(it - words.cbegin()) : fallback;
}

QString textAt(const QVariantMap &node, const QString &key) { return node.value(key).toString(); }

/// A number of a node, `fallback` when it has none (or it is not finite).
double numberOf(const QVariantMap &node, const QString &key, double fallback)
{
    bool ok = false;
    const double v = node.value(key).toDouble(&ok);
    return ok && std::isfinite(v) ? v : fallback;
}

/// A step: the node's when above 0, else 1.
double stepOf(const QVariantMap &node)
{
    const double step = numberOf(node, u"step"_s, 1);
    return step > 0 ? step : 1;
}

/// A list from the script: a sequence, or a table with holes (nil values) as numbered keys, those
/// in order.
QVariantList itemsOfList(const QVariant &value)
{
    if (value.metaType().id() == QMetaType::QVariantList)
        return value.toList();
    const QVariantMap map = value.toMap();
    QList<int> keys;
    for (auto it = map.cbegin(); it != map.cend(); ++it) {
        bool ok = false;
        const int key = it.key().toInt(&ok);
        if (ok && key >= 1)
            keys << key;
    }
    std::sort(keys.begin(), keys.end());
    QVariantList out;
    for (const int key : std::as_const(keys))
        out << map.value(QString::number(key));
    return out;
}

/// A list of `size` values from the script: a sequence, or a table with holes as numbered keys.
QVariantList listOf(const QVariant &value, int size)
{
    if (value.metaType().id() == QMetaType::QVariantList)
        return value.toList();
    QVariantList out;
    const QVariantMap map = value.toMap();
    for (int i = 1; i <= size; ++i)
        out << map.value(QString::number(i));
    return out;
}

ViewAction actionOf(const QVariantMap &node) { return {textAt(node, u"action"_s), node.value(u"args"_s).toMap()}; }

QString keyNamed(const QVariantMap &node) { return textAt(node, u"key"_s).trimmed().toLower(); }

ButtonLook lookOf(const QVariantMap &node)
{
    return {textAt(node, u"icon"_s), keyNamed(node), textAt(node, u"hint"_s), toneNamed(textAt(node, u"tone"_s)),
            node.value(u"primary"_s).toBool()};
}

/// A page's line as a node writes it, from 1 (none or below 1: -1, the page's top).
int lineOf(const QVariantMap &node)
{
    const int line = node.value(u"line"_s).toInt();
    return line > 0 ? line - 1 : -1;
}

/// An item of a menu that can be chosen: a label and a target — the view's action first, then
/// another view, a page, a day's journal.
std::optional<MenuItem> menuItemOf(const QVariantMap &item)
{
    const QString label = textAt(item, u"label"_s);
    if (label.isEmpty())
        return std::nullopt;
    const QString icon = textAt(item, u"icon"_s);
    if (!textAt(item, u"action"_s).isEmpty())
        return MenuItem{label, icon, actionOf(item)};
    if (!textAt(item, u"view"_s).isEmpty())
        return MenuItem{label, icon, OpenView{textAt(item, u"view"_s), item.value(u"params"_s).toMap()}};
    if (!textAt(item, u"page"_s).isEmpty())
        return MenuItem{label, icon, OpenPage{textAt(item, u"page"_s), lineOf(item)}};
    const QDate day = QDate::fromString(textAt(item, u"journal"_s), Qt::ISODate);
    if (day.isValid())
        return MenuItem{label, icon, OpenJournal{day.toString(Qt::ISODate)}};
    return std::nullopt;
}

Menu menuNamed(const QVariant &value)
{
    Menu out;
    for (const QVariant &v : itemsOfList(value)) {
        if (std::optional<MenuItem> item = menuItemOf(v.toMap()))
            out << std::move(*item);
    }
    return out;
}

/// A select's options as { label, value } (texts, or tables with a label and a value).
QList<SelectOption> optionsOf(const QVariantMap &node)
{
    QList<SelectOption> out;
    for (const QVariant &v : node.value(u"options"_s).toList()) {
        if (out.size() >= kMaxOptions)
            break;
        if (v.metaType().id() == QMetaType::QVariantMap) {
            const QVariantMap option = v.toMap();
            const QVariant value = option.contains(u"value"_s) ? option.value(u"value"_s) : option.value(u"label"_s);
            const QString label = option.value(u"label"_s, value).toString();
            if (!label.isEmpty())
                out.append({label, value});
        } else if (!v.toString().isEmpty()) {
            out.append({v.toString(), v});
        }
    }
    return out;
}

Text textNode(const QVariantMap &node)
{
    return {textAt(node, u"text"_s), textAt(node, u"icon"_s), toneNamed(textAt(node, u"tone"_s)),
            node.value(u"muted"_s).toBool()};
}

Link linkNode(const QVariantMap &node) { return {textAt(node, u"label"_s), {textAt(node, u"page"_s), lineOf(node)}}; }

Open openNode(const QVariantMap &node)
{
    return {textAt(node, u"label"_s), {textAt(node, u"view"_s), node.value(u"params"_s).toMap()}, lookOf(node),
            node.value(u"button"_s).toBool()};
}

CheckState checkStateOf(const QVariantMap &node)
{
    // brulion.ui.check writes its state; a node without one is done when it is checked.
    const CheckState fallback = node.value(u"checked"_s).toBool() ? CheckState::Done : CheckState::Open;
    return namedIn(textAt(node, u"state"_s), kCheckStates, fallback);
}

Select selectNode(const QVariantMap &node)
{
    Select s{optionsOf(node), -1, textAt(node, u"label"_s), actionOf(node)};
    const QString value = textAt(node, u"value"_s);
    for (qsizetype i = 0; i < s.options.size() && s.selected < 0; ++i) {
        if (s.options[i].value.toString() == value)
            s.selected = int(i);
    }
    return s;
}

Slider sliderNode(const QVariantMap &node)
{
    const double min = numberOf(node, u"min"_s, 0);
    return {numberOf(node, u"value"_s, 0), min, std::max(numberOf(node, u"max"_s, 10), min), stepOf(node),
            textAt(node, u"unit"_s), textAt(node, u"label"_s), actionOf(node)};
}

Progress progressNode(const QVariantMap &node)
{
    const double max = numberOf(node, u"max"_s, 1);
    Progress p{0, max > 0 ? max : 1, textAt(node, u"label"_s), toneNamed(textAt(node, u"tone"_s))};
    p.value = std::clamp(numberOf(node, u"value"_s, 0), 0.0, p.max);
    return p;
}

using ControlReader = Control (*)(const QVariantMap &node);

/// What a node of each kind a row shows is, by its type.
const QHash<QString, ControlReader> &controlReaders()
{
    static const QHash<QString, ControlReader> kReaders{
            {u"check"_s,
             [](const QVariantMap &n) -> Control {
                 return Check{checkStateOf(n), textAt(n, u"label"_s), actionOf(n), menuNamed(n.value(u"menu"_s))};
             }},
            {u"stepper"_s,
             [](const QVariantMap &n) -> Control {
                 return Stepper{numberOf(n, u"value"_s, 0), stepOf(n), textAt(n, u"unit"_s), actionOf(n)};
             }},
            {u"text"_s, [](const QVariantMap &n) -> Control { return textNode(n); }},
            {u"link"_s, [](const QVariantMap &n) -> Control { return linkNode(n); }},
            {u"button"_s,
             [](const QVariantMap &n) -> Control { return Button{textAt(n, u"label"_s), actionOf(n), lookOf(n)}; }},
            {u"open"_s, [](const QVariantMap &n) -> Control { return openNode(n); }},
            {u"run"_s,
             [](const QVariantMap &n) -> Control {
                 return Run{textAt(n, u"label"_s), {textAt(n, u"command"_s)}, textAt(n, u"icon"_s)};
             }},
            {u"menu"_s,
             [](const QVariantMap &n) -> Control {
                 return MenuButton{textAt(n, u"label"_s), menuNamed(n.value(u"items"_s))};
             }},
            {u"input"_s,
             [](const QVariantMap &n) -> Control {
                 return Input{textAt(n, u"value"_s),        textAt(n, u"placeholder"_s),  textAt(n, u"label"_s),
                              textAt(n, u"submit"_s),       n.value(u"multiline"_s).toBool(), n.value(u"keep"_s).toBool(),
                              actionOf(n)};
             }},
            {u"select"_s, [](const QVariantMap &n) -> Control { return selectNode(n); }},
            {u"slider"_s, [](const QVariantMap &n) -> Control { return sliderNode(n); }},
            {u"date"_s,
             [](const QVariantMap &n) -> Control {
                 return DateField{textAt(n, u"value"_s), textAt(n, u"label"_s), actionOf(n)};
             }},
            {u"toggle"_s,
             [](const QVariantMap &n) -> Control {
                 return Toggle{n.value(u"on"_s).toBool(), textAt(n, u"label"_s), actionOf(n)};
             }},
            {u"progress"_s, [](const QVariantMap &n) -> Control { return progressNode(n); }},
    };
    return kReaders;
}

/// A node as a control of a row (none: no kind a row shows).
std::optional<Control> controlOf(const QVariantMap &node)
{
    const ControlReader read = controlReaders().value(textAt(node, u"type"_s));
    return read ? std::optional<Control>(read(node)) : std::nullopt;
}

/// A control of a kind a line shows as well (a text, a link, a button …) as that line.
std::optional<LineContent> asLine(Control control)
{
    return std::visit(
            [](auto &&c) -> std::optional<LineContent> {
                if constexpr (std::is_constructible_v<LineContent, decltype(c)>)
                    return LineContent(std::forward<decltype(c)>(c));
                else
                    return std::nullopt;
            },
            std::move(control));
}

bool isLoneControl(const QString &type)
{
    return type == u"input" || type == u"select" || type == u"slider" || type == u"date" || type == u"toggle"
           || type == u"progress";
}

/// A row's controls: its children, a row's or a column's inside it giving theirs.
Row rowNode(const QVariantMap &node)
{
    Row row;
    const auto add = [&row](const QVariant &child) {
        if (row.controls.size() >= kMaxControls)
            return;
        if (std::optional<Control> c = controlOf(child.toMap()))
            row.controls << std::move(*c);
    };
    for (const QVariant &c : node.value(u"children"_s).toList()) {
        const QVariantMap map = c.toMap();
        const QString inner = textAt(map, u"type"_s);
        if (inner == u"row" || inner == u"column") {
            for (const QVariant &child : map.value(u"children"_s).toList())
                add(child);
        } else {
            add(c);
        }
    }
    return row;
}

std::optional<Month> monthNode(const QVariantMap &node)
{
    const QDate first = QDate::fromString(textAt(node, u"month"_s) + u"-01"_s, Qt::ISODate);
    if (!first.isValid())
        return std::nullopt; // no month to draw
    Month m{first.toString(u"yyyy-MM"_s), textAt(node, u"label"_s), {}};
    const QVariantMap days = node.value(u"days"_s).toMap();
    m.days.reserve(first.daysInMonth());
    for (int d = 1; d <= first.daysInMonth(); ++d) {
        const QString date = QDate(first.year(), first.month(), d).toString(Qt::ISODate);
        const QVariantMap day = days.value(date).toMap();
        Day out{date, d, namedIn(textAt(day, u"state"_s), kDayStates, DayState::Rest), std::nullopt,
                menuNamed(day.value(u"menu"_s))};
        if (!textAt(day, u"action"_s).isEmpty())
            out.action = actionOf(day);
        m.days << std::move(out);
    }
    return m;
}

Chart chartNode(const QVariantMap &node)
{
    Chart c{textAt(node, u"kind"_s) == u"bar" ? ChartKind::Bar : ChartKind::Line, textAt(node, u"title"_s),
            node.value(u"labels"_s).toStringList(), {}};
    for (const QVariant &s : node.value(u"series"_s).toList()) {
        const QVariantMap map = s.toMap();
        Series series{textAt(map, u"name"_s), {}};
        for (const QVariant &v : listOf(map.value(u"values"_s), int(c.labels.size())))
            series.values << (v.isValid() && !v.isNull() ? std::optional<double>(v.toDouble()) : std::nullopt);
        while (series.values.size() < c.labels.size())
            series.values << std::nullopt;
        c.series << std::move(series);
    }
    return c;
}

std::optional<Pictures> picturesNode(const QVariantMap &node)
{
    Pictures p{textAt(node, u"label"_s), {}};
    for (const QVariant &v : itemsOfList(node.value(u"items"_s))) {
        const QVariantMap item = v.metaType().id() == QMetaType::QVariantMap ? v.toMap()
                                                                             : QVariantMap{{u"src"_s, v.toString()}};
        const QString src = textAt(item, u"src"_s).trimmed();
        if (src.isEmpty())
            continue;
        const bool web = webpicture::isWebUrl(src);
        p.items << Picture{src, textAt(item, u"alt"_s), textAt(item, u"caption"_s), web,
                           web ? webpicture::webUrl(src).host() : QString()};
        if (p.items.size() >= kMaxPictures)
            break;
    }
    if (p.items.isEmpty())
        return std::nullopt;
    return p;
}

std::optional<Stats> statsNode(const QVariantMap &node)
{
    Stats s;
    for (const QVariant &v : itemsOfList(node.value(u"items"_s))) {
        const QVariantMap item = v.toMap();
        const QVariant value = item.value(u"value"_s);
        QString shown = value.toString();
        if (value.metaType().id() == QMetaType::Double || value.metaType().id() == QMetaType::Float)
            shown = formatNumber(value.toDouble(), false);
        if (textAt(item, u"label"_s).isEmpty() && shown.isEmpty())
            continue;
        s.items << Stat{textAt(item, u"label"_s), shown, toneNamed(textAt(item, u"tone"_s))};
        if (s.items.size() >= kMaxStats)
            break;
    }
    if (s.items.isEmpty())
        return std::nullopt;
    return s;
}

Markdown markdownNode(const QVariantMap &node)
{
    const QString size = textAt(node, u"size"_s);
    return {textAt(node, u"text"_s),
            size == u"large"   ? TextSize::Large
            : size == u"small" ? TextSize::Small
                               : TextSize::Normal,
            textAt(node, u"align"_s) == u"center", node.value(u"muted"_s).toBool()};
}

/// A heat map row's numbers (0: none) and what each cell says, as the script wrote them.
struct HeatValues {
    QString label, note;
    QList<double> values;
    QStringList texts;
    double largest() const { return values.isEmpty() ? 0 : *std::max_element(values.cbegin(), values.cend()); }
};

/// The rows of a heat map of `columns` columns, at most `room` of them: a value that is no number
/// above 0 is none; a cell's text is its own, else its number.
QList<HeatValues> heatValuesOf(const QVariantMap &node, int columns, int room)
{
    QList<HeatValues> rows;
    for (const QVariant &r : itemsOfList(node.value(u"rows"_s))) {
        if (rows.size() >= room - 1) // the head's line too
            break;
        const QVariantMap map = r.toMap();
        HeatValues row{textAt(map, u"label"_s), textAt(map, u"note"_s), {}, {}};
        const QVariantList values = listOf(map.value(u"values"_s), columns);
        const QVariantList texts = listOf(map.value(u"texts"_s), columns);
        for (int i = 0; i < columns; ++i) {
            bool ok = false;
            const double d = values.value(i).toDouble(&ok);
            const double value = ok && std::isfinite(d) && d > 0 ? d : 0;
            row.values << value;
            const QString text = texts.value(i).toString();
            row.texts << (text.isEmpty() && value > 0 ? formatNumber(value, false) : text);
        }
        rows << row;
    }
    return rows;
}

/// A cell's level: 0 (nothing) … 4 (the most) of `top`.
int heatLevel(double value, double top)
{
    return value > 0 && top > 0 ? std::clamp(1 + int(std::floor(3.999 * value / top)), 1, 4) : 0;
}

/// A header: its title and line, its button when it is a button, a run or an open.
Header headerNode(const QVariantMap &node)
{
    Header h{textAt(node, u"title"_s), textAt(node, u"text"_s), std::nullopt};
    const QVariantMap button = node.value(u"button"_s).toMap();
    const QString kind = textAt(button, u"type"_s);
    if (kind == u"button" || kind == u"run" || kind == u"open")
        h.button = controlOf(button);
    return h;
}

/// Tabs: each a label and a view (none without either), at most kMaxTabs.
std::optional<Tabs> tabsNode(const QVariantMap &node)
{
    Tabs tabs{{}, textAt(node, u"selected"_s), textAt(node, u"label"_s)};
    for (const QVariant &v : itemsOfList(node.value(u"items"_s))) {
        const QVariantMap item = v.toMap();
        if (textAt(item, u"label"_s).isEmpty() || textAt(item, u"view"_s).isEmpty())
            continue;
        tabs.items << Tab{textAt(item, u"label"_s),
                          textAt(item, u"icon"_s),
                          {textAt(item, u"view"_s), item.value(u"params"_s).toMap()},
                          item.value(u"selected"_s).toBool()};
        if (tabs.items.size() >= kMaxTabs)
            break;
    }
    if (tabs.items.isEmpty())
        return std::nullopt;
    return tabs;
}

/// One way of a pager (none: not given, or without params).
std::optional<PagerStep> pagerStep(const QVariant &value)
{
    const QVariantMap step = value.toMap();
    if (!step.contains(u"params"_s))
        return std::nullopt;
    return PagerStep{textAt(step, u"label"_s), {textAt(step, u"view"_s), step.value(u"params"_s).toMap()}};
}

Pager pagerNode(const QVariantMap &node)
{
    return {textAt(node, u"title"_s), pagerStep(node.value(u"previous"_s)), pagerStep(node.value(u"next"_s)),
            pagerStep(node.value(u"reset"_s))};
}

/// What a lines list is being parsed into: the lines so far, cut at kMaxLines.
class Lines {
public:
    QList<Line> out;
    bool full() const { return out.size() >= kMaxLines; }
    void add(LineContent content)
    {
        if (!full())
            out << Line{std::move(content), CardPart::None};
    }

    template<class T>
    void addIf(std::optional<T> content)
    {
        if (content)
            add(std::move(*content));
    }

    void node(const QVariantMap &node, int depth);
    void table(const QVariantMap &node);
    void heatmap(const QVariantMap &node);

private:
    void card(const QVariantMap &node, int depth);
    void leaf(const QVariantMap &node);
};

void Lines::node(const QVariantMap &node, int depth)
{
    if (node.isEmpty() || depth > kMaxDepth || full())
        return;
    const QString type = textAt(node, u"type"_s);
    if (type == u"column") {
        for (const QVariant &child : node.value(u"children"_s).toList())
            this->node(child.toMap(), depth + 1);
    } else if (type == u"card") {
        card(node, depth);
    } else {
        leaf(node);
    }
}

void Lines::card(const QVariantMap &node, int depth)
{
    // Its lines stay lines of the list; each knows its part of the card (a card in a card goes on
    // as the outer one).
    const qsizetype start = out.size();
    for (const QVariant &child : node.value(u"children"_s).toList())
        this->node(child.toMap(), depth + 1);
    const qsizetype end = out.size();
    for (qsizetype i = start; i < end; ++i) {
        out[i].card = end - start == 1 ? CardPart::Only
                      : i == start     ? CardPart::First
                      : i == end - 1   ? CardPart::Last
                                       : CardPart::Middle;
    }
}

void Lines::table(const QVariantMap &node)
{
    add(TableHead{node.value(u"columns"_s).toStringList()});
    for (const QVariant &row : node.value(u"rows"_s).toList())
        add(TableRow{row.toStringList()});
}

void Lines::heatmap(const QVariantMap &node)
{
    // A head line (the columns, the label) and a line per row, each cell a level against its row's
    // largest value or the whole map's (scale "all"), and its text.
    const QStringList columns = node.value(u"columns"_s).toStringList().mid(0, kMaxHeatColumns);
    if (columns.isEmpty())
        return;
    const QList<HeatValues> rows = heatValuesOf(node, int(columns.size()), kMaxLines - int(out.size()));
    const bool notes = std::any_of(rows.cbegin(), rows.cend(), [](const HeatValues &r) { return !r.note.isEmpty(); });
    double largest = 0;
    for (const HeatValues &row : rows)
        largest = std::max(largest, row.largest());
    const bool perRow = textAt(node, u"scale"_s) != u"all";
    add(HeatmapHead{columns, textAt(node, u"label"_s), notes});
    for (const HeatValues &row : rows) {
        const double top = perRow ? row.largest() : largest;
        HeatmapRow line{row.label, row.note, {}, notes};
        for (qsizetype i = 0; i < row.values.size(); ++i)
            line.cells << HeatCell{heatLevel(row.values[i], top), row.texts.value(i)};
        add(std::move(line));
    }
}

using LineReader = void (*)(Lines &lines, const QVariantMap &node);

/// What a node of each kind of a line of its own makes (none, one or more lines), by its type.
const QHash<QString, LineReader> &lineReaders()
{
    static const QHash<QString, LineReader> kReaders{
            {u"heading"_s, [](Lines &l, const QVariantMap &n) { l.add(Heading{textAt(n, u"text"_s)}); }},
            {u"empty"_s,
             [](Lines &l, const QVariantMap &n) {
                 l.add(Empty{textAt(n, u"title"_s), textAt(n, u"text"_s), textAt(n, u"icon"_s)});
             }},
            {u"markdown"_s, [](Lines &l, const QVariantMap &n) { l.add(markdownNode(n)); }},
            {u"divider"_s, [](Lines &l, const QVariantMap &) { l.add(Divider{}); }},
            {u"row"_s, [](Lines &l, const QVariantMap &n) { l.add(rowNode(n)); }},
            {u"chart"_s, [](Lines &l, const QVariantMap &n) { l.add(chartNode(n)); }},
            {u"month"_s, [](Lines &l, const QVariantMap &n) { l.addIf(monthNode(n)); }},
            {u"pictures"_s, [](Lines &l, const QVariantMap &n) { l.addIf(picturesNode(n)); }},
            {u"stats"_s, [](Lines &l, const QVariantMap &n) { l.addIf(statsNode(n)); }},
            {u"table"_s, [](Lines &l, const QVariantMap &n) { l.table(n); }},
            {u"heatmap"_s, [](Lines &l, const QVariantMap &n) { l.heatmap(n); }},
            {u"header"_s, [](Lines &l, const QVariantMap &n) { l.add(headerNode(n)); }},
            {u"tabs"_s, [](Lines &l, const QVariantMap &n) { l.addIf(tabsNode(n)); }},
            {u"timer"_s, [](Lines &l, const QVariantMap &n) { l.add(Timer{textAt(n, u"stop"_s)}); }},
            {u"pager"_s, [](Lines &l, const QVariantMap &n) { l.add(pagerNode(n)); }},
    };
    return kReaders;
}

void Lines::leaf(const QVariantMap &node)
{
    const QString type = textAt(node, u"type"_s);
    if (const LineReader read = lineReaders().value(type)) {
        read(*this, node);
        return;
    }
    std::optional<Control> control = controlOf(node);
    if (!control)
        return; // any other kind is left out
    if (isLoneControl(type))
        add(Row{{std::move(*control)}, true}); // on a line of its own: a row of one control, no card
    else if (std::optional<LineContent> line = asLine(std::move(*control)))
        add(std::move(*line));
}

template<class... F>
struct Overloaded : F... {
    using F::operator()...;
};

} // namespace

Tone toneNamed(const QString &name) { return namedIn(name, kTones, Tone::None); }
QString toneName(Tone tone) { return wordOf(tone, kTones); }
QString cardPartName(CardPart part) { return wordOf(part, kCardParts); }
QString checkStateName(CheckState state) { return wordOf(state, kCheckStates); }
QString dayStateName(DayState state) { return wordOf(state, kDayStates); }

QString menuIcon(const MenuItem &item)
{
    if (!item.icon.isEmpty())
        return item.icon;
    if (std::holds_alternative<OpenJournal>(item.target))
        return u"book-open"_s;
    if (std::holds_alternative<OpenPage>(item.target))
        return u"file-text"_s;
    return {};
}

QList<Line> parseView(const QVariantMap &root)
{
    Lines lines;
    lines.node(root, 0);
    return std::move(lines.out);
}

namespace {

// Each kind's word in the order of its variant.
constexpr std::array kLineKinds{
        QStringView(u"heading"),     QStringView(u"text"),       QStringView(u"empty"),     QStringView(u"markdown"),
        QStringView(u"stats"),       QStringView(u"divider"),    QStringView(u"link"),      QStringView(u"button"),
        QStringView(u"open"),        QStringView(u"run"),        QStringView(u"menu"),      QStringView(u"row"),
        QStringView(u"month"),       QStringView(u"chart"),      QStringView(u"tableHead"), QStringView(u"tableRow"),
        QStringView(u"heatmapHead"), QStringView(u"heatmapRow"), QStringView(u"pictures"),  QStringView(u"header"),
        QStringView(u"tabs"),        QStringView(u"timer"),      QStringView(u"pager")};
static_assert(kLineKinds.size() == std::variant_size_v<LineContent>);
constexpr std::array kControlKinds{QStringView(u"check"),  QStringView(u"stepper"), QStringView(u"text"),
                                   QStringView(u"link"),   QStringView(u"button"),  QStringView(u"open"),
                                   QStringView(u"run"),    QStringView(u"menu"),    QStringView(u"input"),
                                   QStringView(u"select"), QStringView(u"slider"),  QStringView(u"date"),
                                   QStringView(u"toggle"), QStringView(u"progress")};
static_assert(kControlKinds.size() == std::variant_size_v<Control>);

} // namespace

QString kindName(const LineContent &content) { return kLineKinds[content.index()].toString(); }
QString kindName(const Control &control) { return kControlKinds[control.index()].toString(); }

namespace {

// The target of what a tap on a button-like thing does (none for an action without a name).
std::optional<Target> actionTarget(const ViewAction &action)
{
    if (action.name.isEmpty())
        return std::nullopt;
    return Target{action};
}

struct TapTarget {
    std::optional<Target> operator()(const Link &l) const { return Target{l.target}; }
    std::optional<Target> operator()(const Button &b) const { return actionTarget(b.action); }
    std::optional<Target> operator()(const Open &o) const { return Target{o.target}; }
    std::optional<Target> operator()(const Run &r) const { return Target{r.target}; }
    std::optional<Target> operator()(const Check &c) const { return actionTarget(c.action); }
    std::optional<Target> operator()(const Stepper &s) const { return actionTarget(s.action); }
    std::optional<Target> operator()(const Slider &s) const { return actionTarget(s.action); }
    std::optional<Target> operator()(const Toggle &t) const { return actionTarget(t.action); }
    template<class T>
    std::optional<Target> operator()(const T &) const
    {
        return std::nullopt;
    }
};

struct KeyOf {
    QString operator()(const Button &b) const { return b.look.key; }
    QString operator()(const Open &o) const { return o.look.key; }
    template<class T>
    QString operator()(const T &) const
    {
        return {};
    }
};

} // namespace

std::optional<Target> targetOf(const LineContent &content) { return std::visit(TapTarget{}, content); }
std::optional<Target> targetOf(const Control &control) { return std::visit(TapTarget{}, control); }
QString keyOf(const LineContent &content) { return std::visit(KeyOf{}, content); }
QString keyOf(const Control &control) { return std::visit(KeyOf{}, control); }

QString shownText(const Control &control)
{
    return std::visit(Overloaded{[](const Input &i) { return i.value; },
                                 [](const DateField &d) { return d.value; },
                                 [](const Select &s) { return s.selected >= 0 ? s.options[s.selected].label : QString(); },
                                 [](const Link &l) { return l.label.isEmpty() ? l.target.page : l.label; },
                                 [](const Button &b) { return b.label; },
                                 [](const Open &o) { return o.label; },
                                 [](const Run &r) { return r.label; },
                                 [](const MenuButton &m) { return m.label; },
                                 [](const Check &c) { return c.label; },
                                 [](const Text &t) { return t.text; },
                                 [](const auto &) { return QString(); }},
                      control);
}

Menu menuOf(const Control &control)
{
    if (const auto *check = std::get_if<Check>(&control))
        return check->menu;
    if (const auto *menu = std::get_if<MenuButton>(&control))
        return menu->items;
    const auto *select = std::get_if<Select>(&control);
    if (!select || select->action.name.isEmpty())
        return {};
    // A select's options are its menu: each calls the action with the option's value.
    Menu out;
    for (qsizetype i = 0; i < select->options.size(); ++i) {
        ViewAction action = select->action;
        action.args.insert(u"value"_s, select->options[i].value);
        out << MenuItem{select->options[i].label, i == select->selected ? u"check"_s : QString(), std::move(action)};
    }
    return out;
}

double snapped(const Slider &slider, double value)
{
    if (!std::isfinite(value))
        value = slider.min;
    const double onGrid =
            slider.min + std::round((std::clamp(value, slider.min, slider.max) - slider.min) / slider.step) * slider.step;
    return std::clamp(onGrid, slider.min, slider.max);
}

// ---- Numbers ------------------------------------------------------------------------------------

namespace {

QString withoutSpaces(QString text)
{
    text.removeIf([](QChar c) { return c.isSpace(); });
    return text;
}

/// ASCII digits with at most one '.' among them, at least one digit.
bool isDecimal(QStringView t)
{
    int digits = 0;
    int points = 0;
    for (const QChar c : t) {
        if (c == u'.')
            ++points;
        else if (c >= u'0' && c <= u'9')
            ++digits;
        else
            return false;
    }
    return digits > 0 && points <= 1;
}

} // namespace

QString formatNumber(double value, bool comma)
{
    if (!std::isfinite(value))
        return QString();
    QString s = QString::number(value, 'f', 2);
    while (s.contains(u'.') && (s.endsWith(u'0') || s.endsWith(u'.')))
        s.chop(1);
    if (s == u"-0")
        s = u"0"_s;
    return comma ? s.replace(u'.', u',') : s;
}

std::optional<double> parseNumber(const QString &text, const QString &unit)
{
    // Spaces go (a keyboard's "82, 5", a thousands' space), then the unit the field shows anyway.
    QString t = withoutSpaces(text);
    const QString u = withoutSpaces(unit);
    if (!u.isEmpty() && t.size() > u.size() && t.endsWith(u, Qt::CaseInsensitive))
        t.chop(u.size());
    // Digits and one decimal separator, nothing else: no sign (a stepper never goes below 0), no
    // exponent, no "inf" — what toDouble() would take as well.
    t.replace(u',', u'.');
    if (!isDecimal(t))
        return std::nullopt;
    if (t.startsWith(u'.'))
        t.prepend(u'0');
    if (t.endsWith(u'.'))
        t.chop(1);
    bool ok = false;
    const double value = t.toDouble(&ok);
    if (!ok || !std::isfinite(value))
        return std::nullopt;
    return value;
}

double stepNumber(double value, double step, int direction)
{
    if (!std::isfinite(step) || step <= 0)
        step = 1;
    if (!std::isfinite(value))
        value = 0;
    // The value's place on the step's grid; one on it — up to the rounding of binary fractions
    // (0,1 × 3) — is a whole number of steps, one between two grid values goes to the next of them.
    double steps = value / step;
    const double nearest = std::round(steps);
    if (std::abs(steps - nearest) < 1e-6)
        steps = nearest;
    const double next = direction < 0 ? (std::ceil(steps) - 1) * step : (std::floor(steps) + 1) * step;
    return std::max(0.0, next);
}

} // namespace brulion::extensions::ui
