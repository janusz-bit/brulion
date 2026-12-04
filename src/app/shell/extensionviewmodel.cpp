#include "extensionviewmodel.h"
#include "dates/languages.h"

#include "workspaceextensions.h"

#include "index/vaultindex.h"
#include "markdown/blockdocument.h"
#include "markdown/inlinerenderer.h"
#include "markdown/macros.h"
#include "util/paths.h"

#include <QColor>
#include <QDate>
#include <QRegularExpression>
#include <QTextDocumentFragment>

#include <algorithm>
#include <type_traits>
#include <cmath>
#include <optional>
#include <utility>

using namespace Qt::StringLiterals;
using namespace std::chrono_literals;

namespace brulion::shell {

namespace {

/// Renderer colours from QML (BlockEditor.rendererPalette's keys); missing keys keep the defaults.
markdown::Palette paletteOf(const QVariantMap &map)
{
    markdown::Palette p;
    const auto get = [&map](const QString &key, const QString &fallback) {
        const QVariant v = map.value(key);
        if (!v.isValid())
            return fallback;
        const QColor c = v.value<QColor>();
        return c.isValid() ? c.name(QColor::HexArgb) : v.toString();
    };
    p.link = get(u"link"_s, p.link);
    p.unresolved = get(u"unresolved"_s, p.unresolved);
    p.muted = get(u"muted"_s, p.muted);
    p.codeBackground = get(u"codeBackground"_s, p.codeBackground);
    p.highlightBackground = get(u"highlightBackground"_s, p.highlightBackground);
    const auto chip = [&get](const QString &name, markdown::ChipColors &c) {
        c.foreground = get(name + u"Fg"_s, c.foreground);
        c.background = get(name + u"Bg"_s, c.background);
    };
    chip(u"tag"_s, p.tag);
    chip(u"due"_s, p.due);
    chip(u"overdue"_s, p.overdue);
    chip(u"scheduled"_s, p.scheduled);
    chip(u"reminder"_s, p.reminder);
    chip(u"alarm"_s, p.alarm);
    chip(u"recurrence"_s, p.recurrence);
    chip(u"done"_s, p.done);
    chip(u"neutral"_s, p.neutral);
    return p;
}

} // namespace

QList<ExtensionViewModel::MarkdownBlock> ExtensionViewModel::markdownBlocks(const QString &markdown,
                                                                            const markdown::RenderContext &context)
{
    const markdown::BlockDocument doc(markdown);
    const markdown::InlineRenderer renderer(context);
    QList<MarkdownBlock> out;
    for (int i = 0; i < doc.count(); ++i) {
        if (std::optional<MarkdownBlock> block = markdownBlock(doc.at(i), renderer))
            out << std::move(*block);
    }
    if (!out.isEmpty())
        out.last().below = 0; // (no room after the last)
    return out;
}

// One block of a note's Markdown as a view shows it (none: it shows nothing): code, a table, HTML
// or front matter as their text (code without its fences), a rule, else its words — a heading in
// bold, a list item after its bullet or number —; indented by its depth, room after it (10 after a
// blank line, 2 after a list item, else 6).
std::optional<ExtensionViewModel::MarkdownBlock>
ExtensionViewModel::markdownBlock(const markdown::BlockEntry &b, const markdown::InlineRenderer &renderer)
{
    static const QRegularExpression ordered(u"^\\s*(\\d{1,9}[.)])"_s);
    const int indent = b.depth * 18;
    const int below = b.trailing.contains(u'\n') ? 10 : b.kind == BlockKind::ListItem ? 2 : 6;
    if (b.kind == BlockKind::Code || b.kind == BlockKind::Table || b.kind == BlockKind::Html
        || b.kind == BlockKind::Frontmatter)
        return MarkdownBlock{MarkdownBlock::Preformatted,
                             b.kind == BlockKind::Code ? markdown::fencedCode(b.body) : b.body, indent, below};
    if (b.kind == BlockKind::Rule)
        return MarkdownBlock{MarkdownBlock::Rule, {}, 0, 0};
    QString html = renderer.renderBlock(b.body, b.kind);
    if (b.kind == BlockKind::Heading)
        html = u"<b>"_s + html + u"</b>"_s;
    if (b.kind == BlockKind::ListItem && !b.taskStatus) {
        const auto number = ordered.match(b.prefix);
        html = (number.hasMatch() ? number.captured(1) + u"&nbsp;"_s : u"•&nbsp;"_s) + html;
    }
    if (html.isEmpty())
        return std::nullopt;
    return MarkdownBlock{MarkdownBlock::Words, html, indent, below};
}

QString ExtensionViewModel::markdownHtml(const QList<MarkdownBlock> &blocks)
{
    // One paragraph each — indented by their depth, code and tables as preformatted text wrapped at
    // the line's width, never wider than the view (escaped: InlineRenderer's HTML, never the
    // text's own).
    QString out;
    for (const MarkdownBlock &b : blocks) {
        switch (b.kind) {
        case MarkdownBlock::Preformatted:
            out += u"<pre style=\"white-space:pre-wrap; margin-top:0px; margin-bottom:%1px; margin-left:%2px;\">%3</pre>"_s
                           .arg(b.below)
                           .arg(b.indent)
                           .arg(b.html.toHtmlEscaped());
            break;
        case MarkdownBlock::Rule: out += u"<hr/>"_s; break;
        case MarkdownBlock::Words:
            out += u"<p style=\"margin-top:0px; margin-bottom:%1px; margin-left:%2px;\">%3</p>"_s.arg(b.below)
                           .arg(b.indent)
                           .arg(b.html);
            break;
        }
    }
    return out;
}

namespace {

namespace vt = extensions::ui;

/// A day of a month line as QML reads it: { date, day, state, tappable, menu }.
QVariantList daysFor(const vt::Month &month)
{
    QVariantList out;
    out.reserve(month.days.size());
    for (const vt::Day &d : month.days)
        out << QVariantMap{{u"date"_s, d.date},
                           {u"day"_s, d.day},
                           {u"state"_s, vt::dayStateName(d.state)},
                           {u"tappable"_s, d.action.has_value()},
                           {u"menu"_s, !d.menu.isEmpty()}};
    return out;
}

/// A chart line's data as ChartView reads it.
QVariantMap chartDataFor(const vt::Chart &chart)
{
    QVariantList series;
    for (const vt::Series &s : chart.series) {
        QVariantList values;
        for (const std::optional<double> &v : s.values)
            values << (v ? QVariant(*v) : QVariant());
        series << QVariantMap{{u"name"_s, s.name}, {u"values"_s, values}};
    }
    return {{u"ok"_s, true}, {u"labels"_s, chart.labels}, {u"labelsName"_s, QString()}, {u"series"_s, series}};
}

/// A chart line's source as ChartView reads it ("type: bar\ntitle: …").
QString chartSourceFor(const vt::Chart &chart)
{
    return u"type: "_s + (chart.kind == vt::ChartKind::Bar ? u"bar"_s : u"line"_s)
           + (chart.title.isEmpty() ? QString() : u"\ntitle: "_s + chart.title);
}

QVariantList statsFor(const vt::Stats &stats)
{
    QVariantList out;
    for (const vt::Stat &s : stats.items)
        out << QVariantMap{{u"label"_s, s.label}, {u"value"_s, s.value}, {u"tone"_s, vt::toneName(s.tone)}};
    return out;
}

QVariantList heatCellsFor(const vt::HeatmapRow &row)
{
    QVariantList out;
    for (const vt::HeatCell &c : row.cells)
        out << QVariantMap{{u"level"_s, QString::number(c.level)}, {u"text"_s, c.text}};
    return out;
}

/// A member of a line's or a control's kind, read by `get` (a generic lambda whose return type
/// names the member, so a kind without it is none: `fallback`).
template<class Variant, class Get, class T>
T memberOr(const Variant &v, Get get, T fallback)
{
    return std::visit(
            [&](const auto &kind) -> T {
                if constexpr (std::is_invocable_v<Get, decltype(kind)>)
                    return get(kind);
                else
                    return fallback;
            },
            v);
}

/// A member that is a number (an input's `value` is its text: none).
template<class M>
using NumberMember = std::enable_if_t<std::is_same_v<M, double>, double>;

/// The raised tab of tabs drawn in the view `view`: one that says it is, else the one of the view
/// the tabs name (none named: `view`); −1 none.
int raisedTab(const vt::Tabs &tabs, const QString &view)
{
    const auto own = std::find_if(tabs.items.cbegin(), tabs.items.cend(), [](const vt::Tab &t) { return t.selected; });
    if (own != tabs.items.cend())
        return int(own - tabs.items.cbegin());
    const QString selected = tabs.selected.isEmpty() ? view : tabs.selected;
    const auto named = std::find_if(tabs.items.cbegin(), tabs.items.cend(),
                                    [&selected](const vt::Tab &t) { return t.target.view == selected; });
    return named != tabs.items.cend() ? int(named - tabs.items.cbegin()) : -1;
}

/// A tabs line's tabs as QML reads them (BSegmented's model): { value — its index —, text, view,
/// icon, selected }.
QVariantList tabsFor(const vt::Tabs &tabs, int selected)
{
    QVariantList out;
    for (qsizetype i = 0; i < tabs.items.size(); ++i) {
        const vt::Tab &t = tabs.items[i];
        out << QVariantMap{{u"value"_s, int(i)},
                           {u"text"_s, t.label},
                           {u"view"_s, t.target.view},
                           {u"icon"_s, t.icon},
                           {u"selected"_s, i == selected}};
    }
    return out;
}

/// A pager's way: −1 the previous, 1 the next, 0 back to the present (none: not given).
const vt::PagerStep *pagerStep(const vt::Pager &p, int step)
{
    const std::optional<vt::PagerStep> &s = step < 0 ? p.previous : step > 0 ? p.next : p.reset;
    return s ? &*s : nullptr;
}

/// A pager's ways in their order — the previous, the next, the present —: { label, shown } each.
QVariantList pagerStepsFor(const vt::Pager &p)
{
    QVariantList out;
    for (const int step : {-1, 1, 0}) {
        const vt::PagerStep *s = pagerStep(p, step);
        out << QVariantMap{{u"label"_s, s ? s->label : QString()}, {u"shown"_s, s != nullptr}};
    }
    return out;
}

/// The way a key takes a pager: ← and Page Up the previous, → and Page Down the next (0: none).
int pagerTurnOf(const QString &key)
{
    static const QHash<QString, int> kTurns{{u"left"_s, -1}, {u"pageup"_s, -1}, {u"right"_s, 1}, {u"pagedown"_s, 1}};
    return kTurns.value(key);
}

/// A button's or an open's look; none for the other kinds.
template<class Variant>
const vt::ButtonLook *lookOf(const Variant &v)
{
    return memberOr(v, [](const auto &k) -> decltype(&k.look) { return &k.look; },
                    static_cast<const vt::ButtonLook *>(nullptr));
}

/// An icon: a text's or an empty state's own, a button's.
template<class Variant>
QString iconOf(const Variant &v)
{
    const vt::ButtonLook *look = lookOf(v);
    return memberOr(v, [](const auto &k) -> decltype(QString(k.icon)) { return k.icon; },
                    look ? look->icon : QString());
}

/// A tone: a text's, a progress bar's own, a button's.
template<class Variant>
vt::Tone toneOf(const Variant &v)
{
    const vt::ButtonLook *look = lookOf(v);
    return memberOr(v, [](const auto &k) -> decltype(vt::Tone(k.tone)) { return k.tone; },
                    look ? look->tone : vt::Tone::None);
}

template<class Variant>
bool mutedOf(const Variant &v)
{
    return memberOr(v, [](const auto &k) -> decltype(bool(k.muted)) { return k.muted; }, false);
}

/// A line's words (lineText): a heading's, a text's, an empty state's sentence, the Markdown, a
/// link's label or page, a button's, an open's, a run's or a menu's label.
QString lineText(const vt::LineContent &content)
{
    if (const auto *h = std::get_if<vt::Header>(&content))
        return h->title;
    if (const auto *p = std::get_if<vt::Pager>(&content))
        return p->title;
    if (const auto *t = std::get_if<vt::Timer>(&content))
        return t->stop;
    if (const auto *l = std::get_if<vt::Link>(&content))
        return l->label.isEmpty() ? l->target.page : l->label;
    if (std::holds_alternative<vt::Button>(content) || std::holds_alternative<vt::Open>(content)
        || std::holds_alternative<vt::Run>(content) || std::holds_alternative<vt::MenuButton>(content))
        return memberOr(content, [](const auto &k) -> decltype(QString(k.label)) { return k.label; }, QString());
    return memberOr(content, [](const auto &k) -> decltype(QString(k.text)) { return k.text; }, QString());
}

/// A line's title (lineTitle): an empty state's, a month's, a chart's, a heat map's or a pictures
/// line's label, a heat map row's.
QString lineTitle(const vt::LineContent &content)
{
    if (const auto *e = std::get_if<vt::Empty>(&content))
        return e->title;
    if (const auto *m = std::get_if<vt::Month>(&content))
        return m->label;
    if (const auto *c = std::get_if<vt::Chart>(&content))
        return c->title;
    if (const auto *h = std::get_if<vt::HeatmapHead>(&content))
        return h->label;
    if (const auto *r = std::get_if<vt::HeatmapRow>(&content))
        return r->label;
    if (const auto *p = std::get_if<vt::Pictures>(&content))
        return p->label;
    if (const auto *t = std::get_if<vt::Tabs>(&content))
        return t->label;
    return {};
}

QStringList lineCells(const vt::LineContent &content)
{
    if (const auto *h = std::get_if<vt::TableHead>(&content))
        return h->cells;
    if (const auto *r = std::get_if<vt::TableRow>(&content))
        return r->cells;
    if (const auto *h = std::get_if<vt::HeatmapHead>(&content))
        return h->columns;
    return {};
}

/// The controls a line has: a row's, a header's button.
QList<vt::Control> controlsOf(const vt::LineContent &content)
{
    if (const auto *row = std::get_if<vt::Row>(&content))
        return row->controls;
    if (const auto *header = std::get_if<vt::Header>(&content); header && header->button)
        return {*header->button};
    return {};
}
bool hasControls(const vt::LineContent &content)
{
    const auto *header = std::get_if<vt::Header>(&content);
    return std::holds_alternative<vt::Row>(content) || (header && header->button);
}

/// A markdown line's size, a heat map line's "note" (its rows have notes), else "".
QString lineSize(const vt::LineContent &content)
{
    if (const auto *m = std::get_if<vt::Markdown>(&content))
        return m->size == vt::TextSize::Large ? u"large"_s : m->size == vt::TextSize::Small ? u"small"_s : QString();
    if (const auto *h = std::get_if<vt::HeatmapHead>(&content))
        return h->notes ? u"note"_s : QString();
    if (const auto *r = std::get_if<vt::HeatmapRow>(&content))
        return r->notes ? u"note"_s : QString();
    return {};
}

/// A control's label as its node gives it (controlLabel: a check's, a menu's, a field's name).
QString controlLabel(const vt::Control &c)
{
    return memberOr(c, [](const auto &k) -> decltype(QString(k.label)) { return k.label; }, QString());
}

/// A control's number (controlValue): a stepper's, a slider's, a progress bar's (within its max).
double controlValue(const vt::Control &c)
{
    return memberOr(c, [](const auto &k) -> NumberMember<decltype(k.value)> { return k.value; }, 0.0);
}

QString controlUnit(const vt::Control &c)
{
    return memberOr(c, [](const auto &k) -> decltype(QString(k.unit)) { return k.unit; }, QString());
}

/// A control's maximum (controlMax): a progress bar's, a slider's; 10 for the others (a slider's
/// default, never read for them).
double controlMax(const vt::Control &c)
{
    return memberOr(c, [](const auto &k) -> NumberMember<decltype(k.max)> { return k.max; }, 10.0);
}

double controlStep(const vt::Control &c)
{
    return memberOr(c, [](const auto &k) -> NumberMember<decltype(k.step)> { return k.step; }, 1.0);
}

/// The kinds of a list of controls, in order (the same kinds: a change in place).
bool sameKindsAs(const QList<vt::Control> &a, const QList<vt::Control> &b)
{
    return a.size() == b.size()
           && std::equal(a.cbegin(), a.cend(), b.cbegin(),
                         [](const vt::Control &x, const vt::Control &y) { return x.index() == y.index(); });
}

} // namespace

// ---- ExtensionControlsModel --------------------------------------------------------------------

ExtensionControlsModel::ExtensionControlsModel(QList<vt::Control> controls, bool comma, QObject *parent)
    : QAbstractListModel(parent), m_controls(std::move(controls)), m_comma(comma)
{
}

int ExtensionControlsModel::rowCount(const QModelIndex &parent) const { return parent.isValid() ? 0 : int(m_controls.size()); }

QVariant ExtensionControlsModel::data(const QModelIndex &index, int role) const
{
    if (!index.isValid() || index.row() >= m_controls.size())
        return {};
    return value(index.row(), role);
}

QVariant ExtensionControlsModel::value(int row, int role) const
{
    const vt::Control &c = m_controls[row];
    const vt::ButtonLook *look = lookOf(c);
    switch (role) {
    case TypeRole: return vt::kindName(c);
    case TextRole: return vt::shownText(c);
    case PageRole: {
        const auto *link = std::get_if<vt::Link>(&c);
        return link ? link->target.page : QString();
    }
    case CheckedRole: {
        if (const auto *toggle = std::get_if<vt::Toggle>(&c))
            return toggle->on;
        const auto *check = std::get_if<vt::Check>(&c);
        return check && check->state == vt::CheckState::Done;
    }
    case ValueRole: return controlValue(c);
    case StepRole: return controlStep(c);
    case MinRole: {
        const auto *slider = std::get_if<vt::Slider>(&c);
        return slider ? slider->min : 0.0;
    }
    case MaxRole: return controlMax(c);
    case PlaceholderRole: {
        const auto *input = std::get_if<vt::Input>(&c);
        return input ? input->placeholder : QString();
    }
    case MultilineRole: {
        const auto *input = std::get_if<vt::Input>(&c);
        return input && input->multiline;
    }
    case SubmitRole: {
        const auto *input = std::get_if<vt::Input>(&c);
        return input ? input->submit : QString();
    }
    case KeepRole: {
        const auto *input = std::get_if<vt::Input>(&c);
        return input && input->keep;
    }
    case UnitRole: return controlUnit(c);
    case IndexRole: return row;
    case MutedRole: return mutedOf(c);
    case StateRole: {
        const auto *check = std::get_if<vt::Check>(&c);
        return check ? vt::checkStateName(check->state) : QString();
    }
    case LabelRole: return controlLabel(c);
    case IconRole: return iconOf(c);
    case ToneRole: return vt::toneName(toneOf(c));
    case HasMenuRole: return !vt::menuOf(c).isEmpty();
    case KeyRole: return vt::keyOf(c);
    case PrimaryRole: return look && look->primary;
    case HintRole: return look ? look->hint : QString();
    case StyledRole: {
        const auto *open = std::get_if<vt::Open>(&c);
        return open && open->styled;
    }
    case NumberRole: return vt::formatNumber(controlValue(c), m_comma);
    case DisplayRole: {
        const QString unit = controlUnit(c);
        const QString number = vt::formatNumber(controlValue(c), m_comma);
        return unit.isEmpty() ? number : number + u' ' + unit;
    }
    }
    return {};
}

QHash<int, QByteArray> ExtensionControlsModel::roleNames() const
{
    return {{TypeRole, "controlType"},
            {TextRole, "controlText"},
            {PageRole, "controlPage"},
            {CheckedRole, "controlChecked"},
            {ValueRole, "controlValue"},
            {StepRole, "controlStep"},
            {UnitRole, "controlUnit"},
            {IndexRole, "controlIndex"},
            {MutedRole, "controlMuted"},
            {DisplayRole, "controlDisplay"},
            {NumberRole, "controlNumber"},
            {StateRole, "controlState"},
            {LabelRole, "controlLabel"},
            {IconRole, "controlIcon"},
            {ToneRole, "controlTone"},
            {HasMenuRole, "controlHasMenu"},
            {KeyRole, "controlKey"},
            {PrimaryRole, "controlPrimary"},
            {HintRole, "controlHint"},
            {StyledRole, "controlStyled"},
            {PlaceholderRole, "controlPlaceholder"},
            {MultilineRole, "controlMultiline"},
            {SubmitRole, "controlSubmit"},
            {KeepRole, "controlKeep"},
            {MinRole, "controlMin"},
            {MaxRole, "controlMax"}};
}

bool ExtensionControlsModel::sameKinds(const QList<vt::Control> &controls) const
{
    return sameKindsAs(m_controls, controls);
}

void ExtensionControlsModel::update(QList<vt::Control> controls, bool comma)
{
    if (!sameKinds(controls)) {
        beginResetModel();
        m_controls = std::move(controls);
        m_comma = comma;
        endResetModel();
        return;
    }
    const QList<int> roles = roleNames().keys();
    QList<QVariantList> before;
    before.reserve(m_controls.size());
    for (int i = 0; i < m_controls.size(); ++i) {
        QVariantList values;
        for (const int role : roles)
            values << value(i, role);
        before << values;
    }
    m_controls = std::move(controls);
    m_comma = comma;
    for (int i = 0; i < m_controls.size(); ++i) {
        QList<int> changed;
        for (qsizetype r = 0; r < roles.size(); ++r) {
            if (value(i, roles[r]) != before[i][r])
                changed << roles[r];
        }
        if (!changed.isEmpty())
            Q_EMIT dataChanged(index(i), index(i), changed);
    }
}

// ---- ExtensionViewModel ------------------------------------------------------------------------

ExtensionViewModel::ExtensionViewModel(QObject *parent) : QAbstractListModel(parent)
{
    m_refreshTimer.setSingleShot(true);
    m_refreshTimer.setInterval(30ms); // coalesces the index's changes of one write
    connect(&m_refreshTimer, &QTimer::timeout, this, &ExtensionViewModel::refresh);
}

int ExtensionViewModel::rowCount(const QModelIndex &parent) const { return parent.isValid() ? 0 : int(m_lines.size()); }

QVariant ExtensionViewModel::data(const QModelIndex &index, int role) const
{
    if (!index.isValid() || index.row() >= m_lines.size())
        return {};
    return roleOf(m_lines[index.row()], role);
}

QVariant ExtensionViewModel::roleOf(const Line &l, int role) const
{
    const vt::LineContent &content = l.view.content;
    const vt::ButtonLook *look = lookOf(content);
    switch (role) {
    case TypeRole: return vt::kindName(content);
    case TextRole: return lineText(content);
    case TitleRole: return std::holds_alternative<vt::Markdown>(content) ? l.plain : lineTitle(content);
    case MutedRole: return mutedOf(content);
    case PageRole: {
        const auto *link = std::get_if<vt::Link>(&content);
        return link ? link->target.page : QString();
    }
    case CellsRole: return lineCells(content);
    case ChartDataRole: {
        const auto *chart = std::get_if<vt::Chart>(&content);
        return chart ? chartDataFor(*chart) : QVariantMap();
    }
    case ChartSourceRole: {
        const auto *chart = std::get_if<vt::Chart>(&content);
        return chart ? chartSourceFor(*chart) : QString();
    }
    case ControlsRole: return QVariant::fromValue(static_cast<QObject *>(l.controls));
    case HasControlsRole: return l.controls != nullptr;
    case IconRole: return iconOf(content);
    case ToneRole: return vt::toneName(toneOf(content));
    case CardRole: return vt::cardPartName(l.view.card);
    case MonthRole: {
        const auto *month = std::get_if<vt::Month>(&content);
        return month ? month->month : QString();
    }
    case DaysRole: {
        const auto *month = std::get_if<vt::Month>(&content);
        return month ? daysFor(*month) : QVariantList();
    }
    case HtmlRole: return l.html;
    case SizeRole: return lineSize(content);
    case AlignRole: {
        const auto *md = std::get_if<vt::Markdown>(&content);
        return md && md->center ? u"center"_s : QString();
    }
    case ItemsRole: {
        if (const auto *stats = std::get_if<vt::Stats>(&content))
            return statsFor(*stats);
        if (const auto *row = std::get_if<vt::HeatmapRow>(&content))
            return heatCellsFor(*row);
        if (const auto *tabs = std::get_if<vt::Tabs>(&content))
            return tabsFor(*tabs, raisedTab(*tabs, m_view));
        if (const auto *pager = std::get_if<vt::Pager>(&content))
            return pagerStepsFor(*pager);
        const auto *pictures = std::get_if<vt::Pictures>(&content);
        if (!pictures)
            return QVariantList();
        QVariantList out;
        for (qsizetype i = 0; i < pictures->items.size(); ++i) {
            const vt::Picture &p = pictures->items[i];
            const PictureShown shown = l.pictures.value(i);
            out << QVariantMap{{u"src"_s, p.src},     {u"alt"_s, p.alt},     {u"caption"_s, p.caption},
                               {u"web"_s, p.web},     {u"host"_s, p.host},   {u"state"_s, shown.state},
                               {u"url"_s, shown.url}, {u"error"_s, shown.error}};
        }
        return out;
    }
    case KeyRole: return vt::keyOf(content);
    case PrimaryRole: return look && look->primary;
    case HintRole: {
        if (const auto *row = std::get_if<vt::HeatmapRow>(&content))
            return row->note;
        if (const auto *header = std::get_if<vt::Header>(&content))
            return header->text;
        if (std::holds_alternative<vt::Pictures>(content))
            return l.waiting;
        return look ? look->hint : QString();
    }
    case StyledRole: {
        const auto *open = std::get_if<vt::Open>(&content);
        return open && open->styled;
    }
    case BareRole: {
        const auto *row = std::get_if<vt::Row>(&content);
        return row && row->bare;
    }
    }
    return {};
}

QHash<int, QByteArray> ExtensionViewModel::roleNames() const
{
    return {{TypeRole, "lineType"},           {TextRole, "lineText"},
            {TitleRole, "lineTitle"},         {MutedRole, "lineMuted"},
            {PageRole, "linePage"},           {CellsRole, "lineCells"},
            {ChartDataRole, "lineChartData"}, {ChartSourceRole, "lineChartSource"},
            {ControlsRole, "lineControls"},   {HasControlsRole, "lineHasControls"},
            {IconRole, "lineIcon"},           {ToneRole, "lineTone"},
            {CardRole, "lineCard"},           {MonthRole, "lineMonth"},
            {DaysRole, "lineDays"},           {HtmlRole, "lineHtml"},
            {SizeRole, "lineSize"},           {AlignRole, "lineAlign"},
            {ItemsRole, "lineItems"},         {KeyRole, "lineKey"},
            {PrimaryRole, "linePrimary"},     {HintRole, "lineHint"},
            {StyledRole, "lineStyled"},       {BareRole, "lineBare"}};
}

WorkspaceExtensions *ExtensionViewModel::extensions() const
{
    return m_extensions;
}

void ExtensionViewModel::setExtensions(WorkspaceExtensions *extensions)
{
    if (m_extensions == extensions)
        return;
    if (m_extensions)
        disconnect(m_extensions, nullptr, this, nullptr);
    m_extensions = extensions;
    if (m_extensions) {
        connect(m_extensions, &WorkspaceExtensions::changed, this, &ExtensionViewModel::scheduleRefresh);
        connect(m_extensions, &WorkspaceExtensions::questionChanged, this, &ExtensionViewModel::scheduleRefresh);
        connect(m_extensions, &WorkspaceExtensions::timersChanged, this, &ExtensionViewModel::timerTicked);
    }
    if (m_pictureHost)
        disconnect(m_pictureHost, nullptr, this, nullptr);
    m_pictureHost = m_extensions ? m_extensions->pictureHost() : nullptr;
    if (m_pictureHost)
        connect(m_pictureHost, &EditorHost::webPictureChanged, this, &ExtensionViewModel::webPictureChanged);
    Q_EMIT extensionsChanged();
    scheduleRefresh();
}

void ExtensionViewModel::setExtension(const QString &extension)
{
    if (m_extension == extension)
        return;
    m_extension = extension;
    Q_EMIT extensionChanged();
    scheduleRefresh();
}

void ExtensionViewModel::setView(const QString &view)
{
    if (m_view == view)
        return;
    m_view = view;
    Q_EMIT viewChanged();
    scheduleRefresh();
}

void ExtensionViewModel::setParams(const QVariantMap &params)
{
    if (m_params == params)
        return;
    m_params = params;
    Q_EMIT paramsChanged();
    scheduleRefresh();
}

void ExtensionViewModel::scheduleRefresh() { m_refreshTimer.start(); }

void ExtensionViewModel::setPalette(const QVariantMap &palette)
{
    if (m_palette == palette)
        return;
    m_palette = palette;
    Q_EMIT paletteChanged();
    scheduleRefresh();
}

void ExtensionViewModel::setSource(const QString &source)
{
    if (m_source == source)
        return;
    m_source = source;
    const markdown::ViewBlock block = markdown::parseViewBlock(source);
    m_sourceProblem = block.problem;
    Q_EMIT sourceChanged();
    setExtension(block.extension);
    setView(block.view);
    setParams(block.params);
}

void ExtensionViewModel::setNotePath(const QString &path)
{
    if (m_notePath == path)
        return;
    m_notePath = path;
    Q_EMIT notePathChanged();
    scheduleRefresh();
}

void ExtensionViewModel::setLive(bool live)
{
    if (m_live == live)
        return;
    m_live = live;
    Q_EMIT liveChanged();
    if (m_live && m_stale)
        scheduleRefresh();
}

void ExtensionViewModel::setParamKey(const QString &key)
{
    if (m_paramKey == key)
        return;
    m_paramKey = key;
    Q_EMIT paramsChanged();
}

void ExtensionViewModel::setParamValue(const QString &value)
{
    if (!m_paramKey.isEmpty())
        setParam(m_paramKey, value);
}

void ExtensionViewModel::setParam(const QString &key, const QString &value)
{
    QVariantMap params = m_params;
    if (value.isEmpty())
        params.remove(key);
    else
        params.insert(key, value);
    setParams(params);
}

void ExtensionViewModel::setRouteParams(const QVariantMap &route)
{
    QVariantMap params = route;
    for (const QString &key : {u"view"_s, u"extension"_s, u"name"_s, u"title"_s})
        params.remove(key);
    setParams(params);
}

QVariantMap ExtensionViewModel::routeFor(const QString &view, const QVariantMap &params) const
{
    QVariantMap route = params;
    route.insert(u"view"_s, u"extension"_s);
    route.insert(u"extension"_s, m_extension);
    route.insert(u"name"_s, view);
    route.insert(u"title"_s, m_extensions ? m_extensions->viewTitle(m_extension, view) : view);
    return route;
}

QVariantMap ExtensionViewModel::tabRoute(const QString &routeView, const QString &view, const QVariantMap &params) const
{
    QVariantMap route;
    for (auto it = params.cbegin(); it != params.cend(); ++it) {
        const QString value = it.value().toString();
        if (!value.isEmpty())
            route.insert(it.key(), value);
    }
    route.insert(u"view"_s, routeView);
    route.insert(u"tab"_s, view);
    return route;
}

void ExtensionViewModel::refresh() { render(true); }

bool ExtensionViewModel::readyToDraw()
{
    if (m_updating) {
        scheduleRefresh(); // asked while the lines change (a delegate's handler): once they are done
        return false;
    }
    m_refreshTimer.stop();
    if (!m_live) {
        m_stale = true; // drawn when it is live again
        return false;
    }
    m_stale = false;
    return !m_extensions || !m_extensions->isWaiting(); // else after the question (questionChanged)
}

QString ExtensionViewModel::whyNothing(const QVariantMap &root) const
{
    // The extension waits for approval here, is off, unknown, failed — or there is a drawing.
    if (!root.isEmpty() || !m_extensions || m_extension.isEmpty())
        return {};
    const QString state = m_extensions->macroExtension(m_extension).value(u"state"_s).toString();
    return state == u"running" ? QString() : state;
}

void ExtensionViewModel::render(bool reshape)
{
    if (!readyToDraw())
        return;
    QString error;
    const QVariantMap root = m_extensions && !m_extension.isEmpty() && !m_view.isEmpty()
                                     ? m_extensions->render(m_extension, m_view, renderParams(), &error)
                                     : QVariantMap();
    m_extensionState = whyNothing(root);
    QList<Line> lines = linesOf(root);
    // The same view drawn again, its lines of the same kinds: changed in place. Another view (or
    // params: another exercise) starts afresh, at its top.
    const bool inPlace = sameShape(lines, reshape);
    if (!inPlace && !reshape) {
        scheduleRefresh();
        return;
    }
    const bool comma = m_extensions && dates::decimalComma(dates::uiLocaleOr(m_extensions->language()));
    m_updating = true;
    if (inPlace)
        changeInPlace(std::move(lines), comma);
    else
        replaceLines(std::move(lines), comma);
    m_updating = false;
    m_error = error;
    ++m_revision;
    Q_EMIT renderedChanged();
}

void ExtensionViewModel::setPlace(const QString &place)
{
    if (m_place == place)
        return;
    m_place = place;
    Q_EMIT placeChanged();
    scheduleRefresh();
}

QVariantMap ExtensionViewModel::renderParams() const
{
    // Where it is drawn, and a block's or a panel's note, join the params (its own keys win).
    QVariantMap params = m_params;
    if (!m_place.isEmpty() && !params.contains(u"shown"_s))
        params.insert(u"shown"_s, m_place);
    if (!m_extensions || m_notePath.isEmpty())
        return params;
    const QVariantMap note = m_extensions->noteParams(m_notePath);
    for (auto it = note.cbegin(); it != note.cend(); ++it) {
        if (!params.contains(it.key()))
            params.insert(it.key(), it.value());
    }
    return params;
}

markdown::RenderContext ExtensionViewModel::markdownContext() const
{
    // Links resolved in the notebook, its journal's titles, the theme's colours.
    const dates::UiLocale locale = dates::uiLocaleOr(m_extensions ? m_extensions->language() : QString());
    markdown::RenderContext context;
    const VaultIndex *index = m_extensions ? m_extensions->index() : nullptr;
    if (index) {
        context.resolvePage = [index](const QString &target) -> std::optional<QString> { return index->resolveLink(target); };
        context.linkTitle = markdown::journalLinkTitle(index->config(), locale, m_extensions->today());
    }
    context.today = m_extensions ? m_extensions->today() : QDate::currentDate();
    context.locale = locale;
    context.palette = paletteOf(m_palette);
    return context;
}

QList<ExtensionViewModel::Line> ExtensionViewModel::linesOf(const QVariantMap &root) const
{
    QList<Line> lines;
    std::optional<markdown::RenderContext> context;
    for (vt::Line &view : vt::parseView(root)) {
        Line l;
        l.view = std::move(view);
        if (const auto *md = std::get_if<vt::Markdown>(&l.view.content)) {
            if (!context)
                context = markdownContext();
            l.blocks = markdownBlocks(md->text, *context);
            l.html = markdownHtml(l.blocks);
            l.plain = QTextDocumentFragment::fromHtml(l.html).toPlainText().simplified(); // for screen readers
        } else if (const auto *pictures = std::get_if<vt::Pictures>(&l.view.content)) {
            l.pictures = resolvePictures(pictures->items);
            l.waiting = picturesWaiting(pictures->items, l.pictures);
        }
        lines << std::move(l);
    }
    return lines;
}

bool ExtensionViewModel::sameShape(const QList<Line> &lines, bool reshape) const
{
    if (!m_shown || m_shownExtension != m_extension || m_shownView != m_view || m_shownParams != m_params
        || lines.size() != m_lines.size())
        return false;
    for (qsizetype i = 0; i < lines.size(); ++i) {
        if (!sameKindAs(m_lines[i], lines[i], reshape))
            return false;
    }
    return true;
}

bool ExtensionViewModel::sameKindAs(const Line &shown, const Line &next, bool reshape)
{
    if (shown.view.content.index() != next.view.content.index())
        return false;
    // Without a reset a row keeps its controls' kinds too (its delegates stay).
    return reshape || !shown.controls || shown.controls->sameKinds(controlsOf(next.view.content));
}

void ExtensionViewModel::changeInPlace(QList<Line> lines, bool comma)
{
    for (qsizetype i = 0; i < lines.size(); ++i) {
        Line &next = lines[i];
        const QList<int> roles = changedRoles(m_lines[i], next);
        next.controls = m_lines[i].controls;
        if (next.controls) // a reset when its kinds changed
            next.controls->update(controlsOf(next.view.content), comma);
        m_lines[i] = std::move(next);
        if (!roles.isEmpty())
            Q_EMIT dataChanged(index(int(i)), index(int(i)), roles);
    }
}

void ExtensionViewModel::replaceLines(QList<Line> lines, bool comma)
{
    beginResetModel();
    for (const Line &l : std::as_const(m_lines)) {
        if (l.controls)
            l.controls->deleteLater();
    }
    m_lines = std::move(lines);
    for (Line &l : m_lines) {
        if (hasControls(l.view.content))
            l.controls = new ExtensionControlsModel(controlsOf(l.view.content), comma, this);
    }
    m_shown = true;
    m_shownExtension = m_extension;
    m_shownView = m_view;
    m_shownParams = m_params;
    endResetModel();
}

const vt::Control *ExtensionViewModel::controlAt(int row, int control) const
{
    if (row < 0 || row >= m_lines.size() || !m_lines[row].controls || !m_lines[row].controls->contains(control))
        return nullptr;
    return &m_lines[row].controls->control(control);
}

QList<ExtensionViewModel::PictureShown> ExtensionViewModel::resolvePictures(const QList<vt::Picture> &items) const
{
    const VaultIndex *index = m_extensions ? m_extensions->index() : nullptr;
    QList<PictureShown> out;
    out.reserve(items.size());
    for (const vt::Picture &item : items) {
        // As a note's picture from the internet: from the cache, fetched once it may be.
        const QVariantMap shown = !item.web       ? notebookPicture(item.src, index)
                                  : m_pictureHost ? m_pictureHost->webPicture(item.src)
                                                  : QVariantMap{{u"state"_s, u"ask"_s}};
        out << PictureShown{shown.value(u"state"_s).toString(), shown.value(u"url"_s).toUrl().toString(),
                            shown.value(u"error"_s).toString()};
    }
    return out;
}

QVariantMap ExtensionViewModel::notebookPicture(const QString &src, const VaultIndex *index) const
{
    // Only a picture file the index knows, as brulion.attachments() names it (never a path out of the
    // notebook, a hidden folder, a note).
    const VaultPath path = paths::normalize(src);
    const QUrl url = m_pictureHost && index && paths::isPicturePath(path) && index->contains(path)
                             ? m_pictureHost->assetUrl(path)
                             : QUrl();
    return url.isEmpty() ? QVariantMap{{u"state"_s, u"missing"_s}} : QVariantMap{{u"state"_s, u"ready"_s}, {u"url"_s, url}};
}

QStringList ExtensionViewModel::waitingPictures(const vt::Pictures &pictures, const QList<PictureShown> &shown)
{
    QStringList urls;
    for (qsizetype i = 0; i < pictures.items.size(); ++i) {
        const QString state = shown.value(i).state;
        if (pictures.items[i].web && (state == u"ask" || state == u"failed"))
            urls << pictures.items[i].src;
    }
    return urls;
}

QString ExtensionViewModel::picturesWaiting(const QList<vt::Picture> &items, const QList<PictureShown> &shown)
{
    bool failed = false;
    for (qsizetype i = 0; i < items.size(); ++i) {
        if (!items[i].web)
            continue;
        const QString state = shown.value(i).state;
        if (state == u"ask")
            return u"ask"_s;
        failed = failed || state == u"failed";
    }
    return failed ? u"failed"_s : QString();
}

const vt::Pictures *ExtensionViewModel::picturesAt(int row) const
{
    return row >= 0 && row < m_lines.size() ? std::get_if<vt::Pictures>(&m_lines[row].view.content) : nullptr;
}

void ExtensionViewModel::webPictureChanged(const QString &url)
{
    if (m_updating)
        return;
    for (qsizetype i = 0; i < m_lines.size(); ++i) {
        Line &l = m_lines[i];
        const vt::Pictures *pictures = picturesAt(int(i));
        if (!pictures)
            continue;
        const bool names = url.isEmpty() || std::any_of(pictures->items.cbegin(), pictures->items.cend(),
                                                         [&url](const vt::Picture &p) { return p.src == url; });
        if (!names)
            continue;
        QList<PictureShown> shown = resolvePictures(pictures->items);
        if (shown == l.pictures)
            continue;
        l.pictures = std::move(shown);
        const QString waiting = picturesWaiting(pictures->items, l.pictures);
        QList<int> roles{ItemsRole};
        if (waiting != l.waiting) {
            l.waiting = waiting;
            roles << HintRole;
        }
        Q_EMIT dataChanged(index(int(i)), index(int(i)), roles);
    }
}

int ExtensionViewModel::showPictures(int row)
{
    const vt::Pictures *pictures = picturesAt(row);
    if (!pictures || !m_pictureHost)
        return 0;
    // The addresses first: the host may tell of a change at once (webPictureChanged() replaces
    // the line's states).
    const QStringList urls = waitingPictures(*pictures, m_lines[row].pictures);
    for (const QString &url : urls) {
        if (m_pictureHost)
            m_pictureHost->loadWebPicture(url);
    }
    if (!urls.isEmpty())
        webPictureChanged(QString()); // "loading" now
    return int(urls.size());
}

QList<int> ExtensionViewModel::changedRoles(const Line &before, const Line &after) const
{
    QList<int> roles;
    for (int role = TypeRole; role <= BareRole; ++role) {
        if (role == ControlsRole || role == HasControlsRole)
            continue; // the row's model stays
        if (roleOf(before, role) != roleOf(after, role))
            roles << role;
    }
    return roles;
}

// ---- Menus and taps ----------------------------------------------------------------------------

vt::Menu ExtensionViewModel::menuItems(int row, int control, const QString &date) const
{
    if (row < 0 || row >= m_lines.size())
        return {};
    const Line &l = m_lines[row];
    if (control >= 0) {
        const vt::Control *c = controlAt(row, control);
        return c ? vt::menuOf(*c) : vt::Menu();
    }
    if (!date.isEmpty()) {
        const auto *month = std::get_if<vt::Month>(&l.view.content);
        if (!month)
            return {};
        const auto day = std::find_if(month->days.cbegin(), month->days.cend(),
                                      [&date](const vt::Day &d) { return d.date == date; });
        return day != month->days.cend() ? day->menu : vt::Menu();
    }
    const auto *menu = std::get_if<vt::MenuButton>(&l.view.content);
    return menu ? menu->items : vt::Menu();
}

QStringList ExtensionViewModel::menuLabels(int row, int control, const QString &date) const
{
    QStringList out;
    for (const vt::MenuItem &item : menuItems(row, control, date))
        out << item.label;
    return out;
}

QStringList ExtensionViewModel::menuIcons(int row, int control, const QString &date) const
{
    QStringList out;
    for (const vt::MenuItem &item : menuItems(row, control, date))
        out << vt::menuIcon(item);
    return out;
}

void ExtensionViewModel::activateMenuItem(int row, int control, const QString &date, int item)
{
    if (m_updating)
        return;
    const vt::Menu menu = menuItems(row, control, date);
    if (item >= 0 && item < menu.size())
        go(menu[item].target);
}

void ExtensionViewModel::activateTab(int row, const QVariant &tab)
{
    if (m_updating || row < 0 || row >= m_lines.size())
        return;
    bool ok = false;
    const int index = tab.toInt(&ok);
    if (!ok)
        return;
    const auto *tabs = std::get_if<vt::Tabs>(&m_lines[row].view.content);
    if (tabs && index >= 0 && index < tabs->items.size())
        go(tabs->items[index].target);
}

QVariantMap ExtensionViewModel::timer() const
{
    if (!m_extensions)
        return {};
    for (const QVariant &t : m_extensions->timers()) {
        const QVariantMap map = t.toMap();
        if (map.value(u"extension"_s).toString() == m_extension)
            return map;
    }
    return {};
}

void ExtensionViewModel::turnPage(int row, int step)
{
    const auto *pager = !m_updating && row >= 0 && row < m_lines.size()
                                ? std::get_if<vt::Pager>(&m_lines[row].view.content)
                                : nullptr;
    if (const vt::PagerStep *s = pager ? pagerStep(*pager, step) : nullptr)
        go(s->target);
}

int ExtensionViewModel::selectedTab(int row) const
{
    const auto *tabs = row >= 0 && row < m_lines.size() ? std::get_if<vt::Tabs>(&m_lines[row].view.content) : nullptr;
    if (!tabs)
        return -1;
    return raisedTab(*tabs, m_view);
}

void ExtensionViewModel::stopTimer()
{
    if (m_extensions && !m_extension.isEmpty())
        m_extensions->stopTimer(m_extension);
}

void ExtensionViewModel::timerTicked()
{
    // The timer lines change with the timer (the time left, gone at its end): drawn again.
    for (qsizetype i = 0; i < m_lines.size(); ++i) {
        if (std::holds_alternative<vt::Timer>(m_lines[i].view.content))
            Q_EMIT dataChanged(index(int(i)), index(int(i)), {TextRole});
    }
    Q_EMIT timerChanged();
}

void ExtensionViewModel::activateDay(int row, const QString &date)
{
    if (m_updating || row < 0 || row >= m_lines.size())
        return;
    const auto *month = std::get_if<vt::Month>(&m_lines[row].view.content);
    if (!month)
        return;
    const auto day = std::find_if(month->days.cbegin(), month->days.cend(),
                                  [&date](const vt::Day &d) { return d.date == date; });
    if (day == month->days.cend() || !day->action)
        return;
    const vt::ViewAction action = *day->action; // drawing again replaces the lines
    runAction(action.name, action.args);
}

bool ExtensionViewModel::activateKey(const QString &key)
{
    const QString wanted = key.trimmed().toLower();
    if (m_updating || wanted.isEmpty())
        return false;
    const int turn = pagerTurnOf(wanted);
    for (const Line &l : std::as_const(m_lines)) {
        if (const std::optional<bool> done = keyOn(l, wanted, turn))
            return *done;
    }
    return false;
}

// What the key `wanted` does on the line `l` (none: it is not the line's): a pager's way (`turn`,
// ← → Page Up Page Down), a control's or the line's own button.
std::optional<bool> ExtensionViewModel::keyOn(const Line &l, const QString &wanted, int turn)
{
    if (const auto *pager = std::get_if<vt::Pager>(&l.view.content); pager && turn != 0) {
        const vt::PagerStep *s = pagerStep(*pager, turn);
        return s ? std::optional(go(s->target)) : std::nullopt;
    }
    if (l.controls) {
        for (int c = 0; c < l.controls->rowCount(); ++c) {
            if (vt::keyOf(l.controls->control(c)) == wanted)
                return runControl(l.controls->control(c), 0);
        }
        return std::nullopt;
    }
    if (vt::keyOf(l.view.content) != wanted)
        return std::nullopt;
    const std::optional<vt::Target> target = vt::targetOf(l.view.content);
    return target && go(*target);
}

void ExtensionViewModel::activate(int row)
{
    if (m_updating || row < 0 || row >= m_lines.size())
        return;
    if (const std::optional<vt::Target> target = vt::targetOf(m_lines[row].view.content))
        go(*target);
}

void ExtensionViewModel::activateControl(int row, int control, double value)
{
    if (const vt::Control *c = m_updating ? nullptr : controlAt(row, control))
        runControl(*c, value);
}

double ExtensionViewModel::stepped(int row, int control, int direction) const
{
    const vt::Control *c = controlAt(row, control);
    const auto *stepper = c ? std::get_if<vt::Stepper>(c) : nullptr;
    return stepper ? vt::stepNumber(stepper->value, stepper->step, direction) : 0;
}

bool ExtensionViewModel::enterValue(int row, int control, const QString &text)
{
    const vt::Control *at = m_updating ? nullptr : controlAt(row, control);
    const auto *found = at ? std::get_if<vt::Stepper>(at) : nullptr;
    if (!found)
        return false;
    const vt::Stepper stepper = *found; // its action draws the view again
    const vt::Control c = stepper;
    const std::optional<double> value = vt::parseNumber(text, stepper.unit);
    // The number shown, typed again ("82,50" for 82,5; a field left as it was): nothing to write.
    if (!value || vt::formatNumber(*value, false) == vt::formatNumber(stepper.value, false))
        return false;
    return runControl(c, *value);
}

bool ExtensionViewModel::submitText(int row, int control, const QString &text)
{
    const vt::Control *c = m_updating ? nullptr : controlAt(row, control);
    if (!c)
        return false;
    vt::ViewAction action;
    if (const auto *date = std::get_if<vt::DateField>(c)) {
        // A day, or "" for none (a date's "Clear").
        if (!text.isEmpty() && !QDate::fromString(text, Qt::ISODate).isValid())
            return false;
        action = date->action;
        action.args.insert(u"value"_s, text);
    } else if (const auto *input = std::get_if<vt::Input>(c)) {
        action = input->action;
        action.args.insert(u"value"_s, text.left(vt::kMaxInput));
    } else {
        return false;
    }
    return runAction(action.name, action.args);
}

double ExtensionViewModel::snapped(int row, int control, double value) const
{
    const vt::Control *c = controlAt(row, control);
    const auto *slider = c ? std::get_if<vt::Slider>(c) : nullptr;
    return slider ? vt::snapped(*slider, value) : value;
}

QString ExtensionViewModel::formatNumber(double value) const
{
    return vt::formatNumber(value, m_extensions && dates::decimalComma(dates::uiLocaleOr(m_extensions->language())));
}

bool ExtensionViewModel::runControl(const vt::Control &control, double value)
{
    // A field's action gets what was chosen as `value`.
    vt::ViewAction action;
    if (const auto *stepper = std::get_if<vt::Stepper>(&control)) {
        action = stepper->action;
        action.args.insert(u"value"_s, value);
    } else if (const auto *slider = std::get_if<vt::Slider>(&control)) {
        action = slider->action;
        action.args.insert(u"value"_s, vt::snapped(*slider, value));
    } else if (const auto *toggle = std::get_if<vt::Toggle>(&control)) {
        action = toggle->action;
        action.args.insert(u"value"_s, value != 0);
    } else {
        const std::optional<vt::Target> target = vt::targetOf(control);
        return target && go(*target);
    }
    return runAction(action.name, action.args);
}

bool ExtensionViewModel::go(const vt::Target &target)
{
    if (const auto *action = std::get_if<vt::ViewAction>(&target))
        return runAction(action->name, action->args);
    if (const auto *open = std::get_if<vt::OpenView>(&target)) {
        Q_EMIT viewRequested(open->view.isEmpty() ? m_view : open->view, open->params);
    } else if (const auto *run = std::get_if<vt::RunCommand>(&target)) {
        if (!m_extensions)
            return false;
        m_extensions->runCommand(m_extension, run->command);
    } else if (const auto *page = std::get_if<vt::OpenPage>(&target)) {
        Q_EMIT pageRequested(page->page, page->line);
    } else if (const auto *journal = std::get_if<vt::OpenJournal>(&target)) {
        Q_EMIT journalRequested(journal->date);
    }
    return true;
}

bool ExtensionViewModel::runAction(const QString &action, const QVariantMap &args)
{
    if (!m_extensions || action.isEmpty())
        return false;
    m_extensions->act(m_extension, m_view, action, args);
    // Drawn again at once, in place: the next tap acts on the lines as they are now — a number
    // typed into a stepper is written when its field loses the focus to the button pressed
    // next ("+ set"), whose action then reads the line with it. Lines of other kinds wait for
    // the timer: a reset would take away the delegate whose handler called this.
    render(false);
    return true;
}

} // namespace brulion::shell
#include "moc_extensionviewmodel.cpp"
