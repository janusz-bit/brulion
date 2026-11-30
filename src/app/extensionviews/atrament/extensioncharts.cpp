// ExtensionPageView's tables, charts, heat maps and months (docs/ATRAMENT.md "Extension views (stream
// 8)", step 4), as ShellExtensionView draws them: a table's head and rows in their columns' shares, a
// chart laid out by the core (chart::layoutChart) and painted as the editor's charts are
// (DiagramElement), a heat map's cells tinted by their level, a month's days in their weeks.
#include "extensionpageview.h"

#include "chart/chart.h"
#include "diagrampaint.h"

#include <QCoreApplication>
#include <QDate>

#include <algorithm>
#include <array>
#include <cmath>
#include <limits>

using namespace Qt::StringLiterals;
namespace at = brulion::atrament;
namespace vt = brulion::extensions::ui;
using brulion::editor::atr::u16View;

namespace brulion::extensionviews::atr {

namespace {

QString tr(const char *text)
{
    return QCoreApplication::translate("ShellExtensionView", text);
}

QString hexOf(at::Color c)
{
    const auto channel = [](float v) { return int(std::lround(std::clamp(v, 0.0f, 1.0f) * 255)); };
    return u"#%1%2%3"_s.arg(channel(c.r), 2, 16, u'0').arg(channel(c.g), 2, 16, u'0').arg(channel(c.b), 2, 16, u'0');
}

constexpr float kColumnGap = 8;

} // namespace

// ---- Tables -------------------------------------------------------------------------------------

// A table's line: its cells in their columns — the second the widest (37 % of what the gaps leave),
// the others 21 %, from the third on right-aligned; each one line, cut with "…". The head in the
// captions' size and colour over a hairline, a row in the small size.
at::AnyElement ExtensionPageView::tableLine(const QStringList &cells, bool head, bool inCard) const
{
    const float room = std::max(0.0f, lineWidth(inCard) - 3 * kColumnGap);
    at::Div line = at::div()
                           .wFull()
                           .flexRow()
                           .gap(kColumnGap)
                           .textSize(m_look.smallSize)
                           .textColor(head ? m_look.muted : m_look.fg)
                           .role(at::Role::Row)
                           .when(head, [this](at::Div &&d) {
                               return std::move(d).pb(4).borderB(1).borderColor(m_look.cardBorder);
                           });
    for (qsizetype i = 0; i < cells.size(); ++i) {
        std::move(line).child(at::div()
                                      .w(std::floor(room * (i == 1 ? 0.37f : 0.21f)))
                                      .flexShrink(1)
                                      .minW0()
                                      .whitespaceNowrap()
                                      .lineClamp(1)
                                      .role(head ? at::Role::ColumnHeader : at::Role::Cell)
                                      .when(i >= 2, [](at::Div &&d) { return std::move(d).textRight(); })
                                      .child(at::text(u16View(cells[i]))));
    }
    return line;
}

at::AnyElement ExtensionPageView::lineOf(int, bool inCard, const vt::TableHead &h)
{
    return tableLine(h.cells, true, inCard);
}
at::AnyElement ExtensionPageView::lineOf(int, bool inCard, const vt::TableRow &r)
{
    return tableLine(r.cells, false, inCard);
}

// ---- Charts -------------------------------------------------------------------------------------

// A chart node as the core's chart: its kind and title, its labels, its series (a gap: NaN).
std::pair<chart::Spec, chart::Data> ExtensionPageView::chartOf(const vt::Chart &c)
{
    chart::Spec spec;
    spec.type = c.kind == vt::ChartKind::Bar ? chart::Type::Bar : chart::Type::Line;
    spec.title = c.title;
    chart::Data data;
    data.labels = c.labels;
    for (const vt::Series &s : c.series) {
        chart::Series series{s.name, {}};
        for (const std::optional<double> &v : s.values)
            series.values << v.value_or(std::numeric_limits<double>::quiet_NaN());
        data.series << series;
    }
    return {spec, data};
}

// The charts' palette from the look (ChartView's: the sunken surface, the text, border, accent).
std::shared_ptr<const editor::atr::DiagramColors> ExtensionPageView::chartColors() const
{
    diagram::ThemeColors t;
    t.background = hexOf(m_look.sunken);
    t.text = hexOf(m_look.fg);
    t.mutedText = hexOf(m_look.muted);
    t.border = hexOf(m_look.border);
    t.accent = hexOf(m_look.accent);
    t.dark = m_look.dark;
    return std::make_shared<const editor::atr::DiagramColors>(
            editor::atr::DiagramColors::from(diagram::themedPalette(t)));
}

// The chart's scene at `width` (the line's when it is not known yet), kept for a few widths.
std::shared_ptr<const diagram::Scene> ExtensionPageView::chartScene(ChartScenes &scenes, const ChartLayout &layout,
                                                                    float width)
{
    const float w = std::round(width > 0 ? width : layout.lineWidth > 0 ? layout.lineWidth : 640);
    if (const auto it = scenes.byWidth.find(w); it != scenes.byWidth.end())
        return it->second;
    chart::LayoutOptions options;
    options.width = w;
    options.metrics = editor::atr::atramentMetrics(*layout.app, layout.family, layout.fontSize);
    options.locale = layout.locale;
    auto scene = std::make_shared<const diagram::Scene>(chart::layoutChart(scenes.spec, scenes.data, options));
    if (scenes.byWidth.size() > 4)
        scenes.byWidth.clear();
    scenes.byWidth.emplace(w, scene);
    return scene;
}

// A chart as the notes' charts are drawn (ChartView's look: the theme's sunken surface, its text,
// border and accent), laid out at the line's width — kept while its numbers and that width stay.
at::AnyElement ExtensionPageView::lineOf(int row, bool inCard, const vt::Chart &c)
{
    const auto [spec, data] = chartOf(c);
    if (!m_chartColors)
        m_chartColors = chartColors();
    // (The axis' numbers as the view's: a decimal comma where the model writes one.)
    const calc::CalcLocale locale =
            formatNumber(0.5).contains(u',') ? calc::CalcLocale::Polish : calc::CalcLocale::English;
    const std::u16string family = m_look.uiFamily.empty() ? std::u16string(u"Brulion Inter") : m_look.uiFamily;
    ChartScenes &kept = m_charts[row];
    if (kept.spec.type != spec.type || kept.spec.title != spec.title || !(kept.data == data)) {
        kept = ChartScenes{spec, data, {}};
    }
    ChartScenes *scenes = &kept;
    // (Laid out at the line's width — as ChartView is —, whatever width a first layout asks with.)
    const ChartLayout layout{m_app, family, m_look.smallSize, locale, lineWidth(inCard)};
    editor::atr::DiagramElement::SceneAt sceneAt = [scenes, layout](float width) {
        return chartScene(*scenes, layout, width);
    };
    return at::div()
            .wFull()
            .pb(8)
            .role(at::Role::Image)
            .ariaLabel(u16View(chart::typeName(spec.type)))
            .ariaDescription(u16View(chart::describeChart(spec, data, locale)))
            .child(at::AnyElement(editor::atr::DiagramElement(std::move(sceneAt), m_chartColors, family)));
}

// ---- Heat maps ----------------------------------------------------------------------------------

// The columns of a heat map at the line's width (ShellExtensionView's HeatLine): its label's
// share, the cells' step, the note's column.
ExtensionPageView::HeatColumns ExtensionPageView::heatColumns(int columns, bool notes, bool inCard) const
{
    const float width = lineWidth(inCard);
    HeatColumns c;
    c.label = std::min(std::round(width * (m_look.touch ? 0.36f : 0.3f)), 168.0f);
    c.note = notes ? std::min(std::round(width * 0.18f), 88.0f) : 0;
    const float grid = std::max(0.0f, width - c.label - kColumnGap - (notes ? c.note + kColumnGap : 0));
    const float cell = m_look.touch ? 26 : 22;
    c.step = std::max(5.0f, std::min(cell + 3, std::floor(grid / float(std::max(columns, 1)))));
    return c;
}

// The head: the columns' names over their cells, every so many when they are narrow (counted back
// from the last, which is always named).
at::AnyElement ExtensionPageView::lineOf(int, bool inCard, const vt::HeatmapHead &h)
{
    const HeatColumns c = heatColumns(int(h.columns.size()), h.notes, inCard);
    const int every = int(std::ceil(34 / c.step));
    at::Div names = at::div().relative().flexRow();
    const int last = int(h.columns.size()) - 1;
    for (int i = 0; i <= last; ++i) {
        const bool named = (last - i) % every == 0;
        std::move(names).child(at::div().w(c.step).flexCol().itemsCenter().child(
                named ? at::AnyElement(at::div().whitespaceNowrap().child(at::text(u16View(h.columns[i]))))
                      : at::AnyElement{}));
    }
    return at::div()
            .wFull()
            .flexRow()
            .itemsEnd()
            .gap(kColumnGap)
            .h(m_look.captionSize + 12)
            .textSize(m_look.smallSize)
            .textColor(m_look.muted)
            .role(at::Role::Text)
            .ariaLabel(u16View(h.label))
            .child(at::div().w(c.label).minW0().lineClamp(1).ariaHidden().child(at::text(u16View(h.label))))
            .child(std::move(names).ariaHidden());
}

// The heat cell whose words show in the host's tooltip: the one under the pointer, else the one
// tapped (HeatLine's tip) — told to the host when it changes ("tip": its words over the cell, ""
// none).
std::pair<int, int> ExtensionPageView::heatTip() const
{
    return m_heatHovered.first >= 0 ? m_heatHovered : m_heatTapped;
}

void ExtensionPageView::hoverHeat(int row, int column, bool on, at::Context<ExtensionPageView> &cx)
{
    const std::pair<int, int> cell{row, column};
    if (on)
        m_heatHovered = cell;
    else if (m_heatHovered == cell)
        m_heatHovered = {-1, -1};
    tellHeatTip(cx);
}

void ExtensionPageView::tapHeat(int row, int column, at::Context<ExtensionPageView> &cx)
{
    const std::pair<int, int> cell{row, column};
    m_heatTapped = m_heatTapped == cell ? std::pair{-1, -1} : cell;
    tellHeatTip(cx);
}

void ExtensionPageView::tellHeatTip(at::Context<ExtensionPageView> &cx)
{
    const std::pair<int, int> tip = heatTip();
    if (tip == m_heatTold)
        return;
    m_heatTold = tip;
    cx.notify(); // (its cell framed)
    const vt::Line *line = m_model && tip.first >= 0 ? m_model->typedLine(tip.first) : nullptr;
    const auto *heat = line ? std::get_if<vt::HeatmapRow>(&line->content) : nullptr;
    const std::optional<at::Rect> bounds = heat ? partBounds(tip.first, tip.second) : std::nullopt;
    if (!onAction)
        return;
    if (!bounds || tip.second >= heat->cells.size()) {
        onAction(u"tip"_s, {{u"text"_s, QString()}});
        return;
    }
    onAction(u"tip"_s, {{u"text"_s, heat->cells[tip.second].text},
                        {u"x"_s, bounds->left()},
                        {u"y"_s, bounds->top()},
                        {u"width"_s, bounds->width()},
                        {u"height"_s, bounds->height()}});
}

// A row: its label, a cell per column tinted by its level (the accent at 22, 45, 70, 100 %; none:
// the sunken surface with a hairline; the tooltip's in the text's colour), its note after them.
at::AnyElement ExtensionPageView::lineOf(int row, bool inCard, const vt::HeatmapRow &r)
{
    const HeatColumns c = heatColumns(int(r.cells.size()), r.notes, inCard);
    const float cell = c.step - 3;
    static constexpr std::array<float, 5> kShares{0, 0.22f, 0.45f, 0.7f, 1};
    const at::EntityId id = m_id;
    const std::pair<int, int> tip = heatTip();
    at::Div cells = at::div().flexRow().gap(3);
    for (int column = 0; column < int(r.cells.size()); ++column) {
        const vt::HeatCell &h = r.cells[column];
        const bool empty = h.level <= 0;
        const bool tipped = tip == std::pair{row, column};
        std::move(cells).child(
                at::div()
                        .relative()
                        .size(cell)
                        .rounded(std::min(4.0f, cell / 4))
                        .bg(empty ? m_look.sunken
                                  : m_look.accent.fadedBy(kShares[std::size_t(std::clamp(h.level, 0, 4))]))
                        .when(empty || tipped,
                              [&](at::Div &&d) {
                                  return std::move(d).border(1).borderColor(tipped ? m_look.fg : m_look.cardBorder);
                              })
                        .role(at::Role::Cell)
                        .ariaLabel(u16View(h.text))
                        .onHover([id, row, column](bool on, at::Window &, at::App &a) {
                            a.updateEntity<ExtensionPageView>(
                                    id, [&](ExtensionPageView &v, at::Context<ExtensionPageView> &cx) {
                                        v.hoverHeat(row, column, on, cx);
                                    });
                        })
                        .onClick([id, row, column](const at::ClickEvent &, at::Window &w, at::App &a) {
                            a.updateEntity<ExtensionPageView>(
                                    id, [&](ExtensionPageView &v, at::Context<ExtensionPageView> &cx) {
                                        v.tapHeat(row, column, cx);
                                    });
                            w.stopPropagation();
                        })
                        .child(tracker(row, column)));
    }
    const QString name = r.note.isEmpty() ? r.label : r.label + u": "_s + r.note;
    return at::div()
            .wFull()
            .flexRow()
            .itemsCenter()
            .gap(kColumnGap)
            .pb(3)
            .role(at::Role::Row)
            .ariaLabel(u16View(name))
            .child(at::div()
                           .w(c.label)
                           .minW0()
                           .lineClamp(1)
                           .textSize(m_look.smallSize)
                           .ariaHidden()
                           .child(at::text(u16View(r.label))))
            .child(std::move(cells))
            .when(r.notes, [&](at::Div &&d) {
                return std::move(d).child(at::div()
                                                  .w(c.note)
                                                  .textSize(m_look.smallSize)
                                                  .textColor(m_look.muted)
                                                  .whitespaceNowrap()
                                                  .ariaHidden()
                                                  .child(at::text(u16View(r.note))));
            });
}

// ---- Months -------------------------------------------------------------------------------------

namespace {

// A day's state as a screen reader is told it (ShellExtensionView.dayStateLabel), in the order of
// vt::DayState.
constexpr std::array kDayWords{QT_TRANSLATE_NOOP("ShellExtensionView", "nothing due"),
                               QT_TRANSLATE_NOOP("ShellExtensionView", "before the start"),
                               QT_TRANSLATE_NOOP("ShellExtensionView", "future"),
                               QT_TRANSLATE_NOOP("ShellExtensionView", "due"),
                               QT_TRANSLATE_NOOP("ShellExtensionView", "done"),
                               QT_TRANSLATE_NOOP("ShellExtensionView", "skipped"),
                               QT_TRANSLATE_NOOP("ShellExtensionView", "missed")};

} // namespace

// A day's tint and its number's colour by its state (ShellExtensionView's month): done, missed and
// skipped tinted; the number in their colour, plain when due or today, faint ahead or before.
ExtensionPageView::DayInk ExtensionPageView::dayInk(vt::DayState state, bool today) const
{
    using S = vt::DayState;
    using C = at::Color ExtensionPageLook::*;
    // In the order of vt::DayState: rest, outside, future, due, done, skipped, missed.
    static constexpr std::array<std::pair<C, C>, 7> kInks{
            {{nullptr, &ExtensionPageLook::muted},
             {nullptr, &ExtensionPageLook::faint},
             {nullptr, &ExtensionPageLook::faint},
             {nullptr, &ExtensionPageLook::fg},
             {&ExtensionPageLook::successBg, &ExtensionPageLook::successText},
             {&ExtensionPageLook::skippedBg, &ExtensionPageLook::muted},
             {&ExtensionPageLook::dangerBg, &ExtensionPageLook::dangerText}}};
    const auto [fill, number] = kInks[std::size_t(state)];
    const bool plain = today && state != S::Done && state != S::Missed;
    return {fill ? m_look.*fill : at::transparent(), plain ? m_look.fg : m_look.*number};
}

// A day's cell: its tint (done, missed, skipped), its ring (today 2 px, due 1 px), its number (struck
// out when skipped, faint in the future); a tap its action, a right-click or a long press its menu.
at::AnyElement ExtensionPageView::dayCell(int row, const vt::Day &d, float side) const
{
    using S = vt::DayState;
    const bool today = d.date == m_look.today;
    const DayInk ink = dayInk(d.state, today);
    const float ring = today ? 2 : d.state == S::Due ? 1 : 0;
    const ExtensionPageView *self = this;
    const QString date = d.date;
    const bool tappable = d.action.has_value();
    return at::div()
            .size(side)
            .rounded(m_look.smallRadius)
            .bg(ink.fill)
            .when(ring > 0, [&](at::Div &&x) { return std::move(x).border(ring).borderColor(m_look.accent); })
            .flexCol()
            .itemsCenter()
            .justifyCenter()
            .textSize(m_look.captionSize)
            .textColor(ink.number)
            .when(d.state == S::Skipped, [](at::Div &&x) { return std::move(x).lineThrough(); })
            .role(tappable ? at::Role::Button : at::Role::Cell)
            .ariaLabel(u16View(date + u": "_s + tr(kDayWords[std::size_t(d.state)])))
            .when(tappable,
                  [self, row, date](at::Div &&x) {
                      return std::move(x).cursorPointer().onClick(
                              [self, row, date](const at::ClickEvent &, at::Window &w, at::App &) {
                                  if (self->m_model)
                                      self->m_model->activateDay(row, date);
                                  w.stopPropagation();
                              });
                  })
            .when(!d.menu.isEmpty(),
                  [self, row, date](at::Div &&x) {
                      return std::move(x)
                              .onMouseDown(at::MouseButton::Right,
                                           [self, row, date](const at::MouseDownEvent &e, at::Window &w, at::App &) {
                                               self->askMenu(row, -1, date, e.position);
                                               w.stopPropagation();
                                           })
                              .onLongPress([self, row, date](at::Point p, at::Window &, at::App &) {
                                  self->askMenu(row, -1, date, p);
                              });
                  })
            .child(at::text(u16View(QString::number(d.day))));
}

// A month: its label, the weekdays' short names from the notebook's first day, a cell per day in
// its week (26 px, 34 on touch screens, 4 apart).
at::AnyElement ExtensionPageView::lineOf(int row, bool, const vt::Month &m)
{
    const float side = m_look.touch ? 34 : 26;
    const float gap = 4;
    const int first = QDate::fromString(m.month + u"-01"_s, Qt::ISODate).dayOfWeek(); // 1 Monday … 7 Sunday
    const int offset = (first - m_look.weekStart + 7) % 7;
    at::Div heads = at::div().flexRow().gap(gap).textSize(m_look.captionSize).textColor(m_look.muted).ariaHidden();
    for (int i = 0; i < 7; ++i)
        std::move(heads).child(
                at::div().w(side).flexCol().itemsCenter().child(at::text(u16View(m_look.weekdays.value(i)))));
    // (Each week a row of the table for a screen reader.)
    at::Div weeks = at::div().flexCol().gap(gap);
    at::Div week = at::div().flexRow().gap(gap).role(at::Role::Row);
    int slot = 0;
    for (; slot < offset; ++slot)
        std::move(week).child(at::div().size(side));
    for (const vt::Day &d : m.days) {
        std::move(week).child(dayCell(row, d, side));
        if (++slot % 7 == 0) {
            std::move(weeks).child(std::move(week));
            week = at::div().flexRow().gap(gap).role(at::Role::Row);
        }
    }
    if (slot % 7 != 0)
        std::move(weeks).child(std::move(week));
    const QString name = m.label.isEmpty() ? m.month : m.label;
    return at::div()
            .flexCol()
            .gap(gap)
            .role(at::Role::Table)
            .ariaLabel(u16View(name))
            .child(caption(m.label))
            .child(std::move(heads))
            .child(std::move(weeks));
}

} // namespace brulion::extensionviews::atr
