// PageView's margin of the new look and its outline style "Linie" (DESIGN.md "The margin",
// "Outline style \"Linie\""; the QML editor's BlockPartMargin, BlockPartBullet and BlockDelegate's
// guide lines, the same values through the look): the rule of a page, a row's tick from
// BlockListModel's marginTicks (the most urgent of the block's states) with its label and its hit
// area — a button in the accessibility tree named by every state of the block —, the edited row's
// dot, Linie's guide lines and its bullets. Nothing of it unless its look turns it on, so the page
// of the old look is drawn as before.
#include "pageview.h"

#include "blocklistmodel.h"
#include "blockmargin.h"
#include "editorhost.h"

#include <QVariantMap>

#include <cmath>

namespace brulion::editor::atr {

namespace at = brulion::atrament;

namespace {

// A landing tick's frames: one each refresh of the display (60 a second), asked for with a timer on
// the platform's clock while it lands (as BSpinner's turns), none once it is in its place.
constexpr std::chrono::milliseconds kLandingStep{16};

// Exponential ease-out (Theme.easingEnter, Easing.OutQuint).
float easeOut(float t)
{
    const float u = 1 - std::clamp(t, 0.0f, 1.0f);
    return 1 - u * u * u * u * u;
}

QString tickText(const QVariant &tick, const QString &key)
{
    return tick.toMap().value(key).toString();
}

// The colour of a tick's kind (blockmargin.h's names; any other: a reminder's).
at::Color colorOfKind(std::u16string_view kind, at::Color reminder, at::Color overdue, at::Color agent,
                      at::Color conflict)
{
    if (kind == u"overdue")
        return overdue;
    if (kind == u"agent")
        return agent;
    if (kind == u"conflict")
        return conflict;
    return reminder;
}

} // namespace

at::Color PageView::MarginLook::tickColor(std::u16string_view kind) const
{
    return colorOfKind(kind, reminder, overdue, agent, conflict);
}

at::Color PageView::MarginLook::labelColor(std::u16string_view kind) const
{
    return colorOfKind(kind, reminderText, overdueText, agentText, conflictText);
}

void PageView::setMarginLook(const MarginLook &look, at::Context<PageView> &cx)
{
    m_marginLook = look;
    if (!look.shown)
        forgetTicks({});
    cx.notify();
}

void PageView::setOutlineLook(const OutlineLook &look, at::Context<PageView> &cx)
{
    m_outlineLook = look;
    cx.notify();
}

void PageView::setJournalToday(bool today, at::Context<PageView> &cx)
{
    if (today == m_journalToday)
        return;
    m_journalToday = today;
    cx.notify();
}

std::optional<at::AnyElement> PageView::marginRule() const
{
    const MarginLook &l = m_marginLook;
    if (!l.shown)
        return std::nullopt;
    const float x = marginRuleX();
    return at::AnyElement(
            at::div().absolute().left(x - l.ruleWidth / 2).top(0).bottom(0).w(l.ruleWidth).bg(l.rule).ariaHidden());
}

void PageView::forgetTicks(const QList<quint64> &uids)
{
    if (uids.isEmpty()) {
        m_margin.kinds.clear();
        m_margin.landings.clear();
        return;
    }
    for (const quint64 uid : uids) {
        m_margin.kinds.erase(uid);
        m_margin.landings.erase(uid);
    }
}

void PageView::forgetRows(const QModelIndex &parent, int first, int last)
{
    QList<quint64> uids;
    for (int row = first; m_model && !parent.isValid() && row <= last; ++row)
        uids.append(m_model->uidAt(row));
    if (!uids.isEmpty())
        forgetTicks(uids);
}

void PageView::wakeForLanding()
{
    // (One timer: a new one replaces the one asked for by an earlier frame. m_app: render()'s.)
    const at::EntityId self = m_selfId;
    m_margin.wake = m_app->setTimeout(kLandingStep, [self](at::App &a) {
        a.updateEntity<PageView>(self, [](PageView &, at::Context<PageView> &c) { c.notify(); });
    });
}

bool PageView::withoutMotion() const
{
    return m_reducedMotion || m_marginLook.duration <= 0;
}

bool PageView::tickGained(quint64 uid, const QString &kind)
{
    // A row gains a tick when it had shown another kind (none) — not when it is first drawn.
    const auto known = m_margin.kinds.find(uid);
    const bool gained = known != m_margin.kinds.end() && known->second != kind && !kind.isEmpty();
    m_margin.kinds[uid] = kind;
    return gained;
}

float PageView::tickLanded(quint64 uid, const QString &kind)
{
    const auto now = m_app->platform().now(); // (the rows are drawn in render(), which sets m_app)
    const bool still = withoutMotion(); // in its place at once
    if (tickGained(uid, kind) && !still)
        m_margin.landings[uid] = now;
    const auto landing = m_margin.landings.find(uid);
    if (landing == m_margin.landings.end())
        return 1;
    const float t = std::chrono::duration<float, std::milli>(now - landing->second).count() / m_marginLook.duration;
    if (t >= 1 || kind.isEmpty() || still) {
        m_margin.landings.erase(landing);
        return 1;
    }
    wakeForLanding();
    return easeOut(t);
}

void PageView::addMarginParts(at::Div &line, std::size_t row, const QModelIndex &index, float firstLine)
{
    const MarginLook &l = m_marginLook;
    if (!l.shown)
        return;
    const quint64 uid = index.data(BlockListModel::UidRole).toString().toULongLong();
    const bool edited = m_input && uid == m_editUid;
    const QVariantList ticks = index.data(BlockListModel::MarginTicksRole).toList();
    const QString kind = ticks.isEmpty() ? QString() : tickText(ticks.first(), QStringLiteral("kind"));
    const float landed = tickLanded(uid, kind);
    const float x = marginRuleX();
    if (!kind.isEmpty())
        addTick(line, row, ticks, x, firstLine, landed, edited);
    if (edited)
        std::move(line).child(editDot(x, firstLine));
}

void PageView::addTick(at::Div &line, std::size_t row, const QVariantList &ticks, float x, float firstLine,
                       float landed, bool edited) const
{
    const MarginLook &l = m_marginLook;
    const QString kind = tickText(ticks.first(), QStringLiteral("kind"));
    if (!edited) // (the edited row shows its dot instead)
        std::move(line).child(tickMark(x, firstLine, u16View(kind), landed));
    // The label, right-aligned left of the tick (the desktop's), when it has the room.
    const QString label = tickText(ticks.first(), QStringLiteral("label"));
    const float labelRight = x - l.tickWidth / 2 - l.labelGap;
    const float labelWidth = float(label.size()) * l.labelSize * l.labelAdvance;
    const bool labelShown = l.labels && !label.isEmpty() && labelWidth <= labelRight;
    if (labelShown)
        std::move(line).child(tickLabel(label, labelRight, firstLine, u16View(kind), landed));
    // The hit area: the tick with its label, left of the text column (the row's own click keeps the
    // text).
    const float tickLeft = x - std::max(l.target, l.tickWidth) / 2;
    const float left = labelShown ? std::min(tickLeft, labelRight - labelWidth - l.labelPad) : tickLeft;
    const float right = std::min(tickLeft + std::max(l.target, l.tickWidth), m_metrics.contentX);
    std::move(line).child(tickTarget(row, ticks, std::max(0.0f, left), right, firstLine));
}

at::AnyElement PageView::tickMark(float x, float firstLine, std::u16string_view kind, float landed) const
{
    const MarginLook &l = m_marginLook;
    return at::div()
            .absolute()
            .left(x - l.tickWidth / 2 - l.slide * (1 - landed))
            .top(std::round(firstLine - l.tickHeight / 2))
            .w(l.tickWidth)
            .h(l.tickHeight)
            .rounded(std::min(l.tickRadius, l.tickHeight / 2))
            .bg(l.tickColor(kind))
            .opacity(landed)
            .ariaHidden();
}

at::AnyElement PageView::tickLabel(const QString &label, float right, float firstLine, std::u16string_view kind,
                                   float landed) const
{
    const MarginLook &l = m_marginLook;
    return at::div()
            .absolute()
            .left(0)
            .top(std::round(firstLine - l.labelLineHeight / 2))
            .w(right)
            .h(l.labelLineHeight)
            .flexRow()
            .itemsCenter()
            .justifyEnd()
            .overflowHidden()
            .whitespaceNowrap()
            .textSize(l.labelSize)
            .lineHeight(l.labelLineHeight)
            .fontFamily(l.labelFamily.empty() ? m_palette.codeFamily : l.labelFamily)
            .textColor(l.labelColor(kind))
            .opacity(landed)
            .ariaHidden()
            .child(at::text(u16View(label)));
}

at::AnyElement PageView::tickTarget(std::size_t row, const QVariantList &ticks, float left, float right,
                                    float firstLine) const
{
    // What a click (a tap) opens, a finger held names: a button for screen readers named by every
    // state of the block.
    const MarginLook &l = m_marginLook;
    const at::EntityId self = m_selfId;
    const QString kind = tickText(ticks.first(), QStringLiteral("kind"));
    const QString link = tickText(ticks.first(), QStringLiteral("link"));
    const auto tell = [self, row, kind, link](at::App &a, bool named, at::Point p) {
        a.updateEntity<PageView>(self, [&](PageView &v, at::Context<PageView> &) {
            if (v.onMarginTick)
                v.onMarginTick(int(row), kind, link, named, p);
        });
    };
    return at::div()
            .id(u"marginTick")
            .absolute()
            .left(left)
            .top(std::round(firstLine - l.target / 2))
            .w(std::max(0.0f, right - left))
            .h(l.target)
            .cursorPointer()
            .role(at::Role::Button)
            .ariaLabel(u16View(marginTickNames(ticks)))
            .onClick([tell](const at::ClickEvent &click, at::Window &, at::App &a) {
                tell(a, false, click.up.position);
            })
            .onLongPress([tell](at::Point p, at::Window &, at::App &a) { tell(a, true, p); });
}

at::AnyElement PageView::editDot(float x, float firstLine) const
{
    // The edited row: the coral dot, ringed in the page's colour over the rule.
    const MarginLook &l = m_marginLook;
    const float size = l.dotSize + 2 * l.dotRing;
    return at::div()
            .absolute()
            .left(x - size / 2)
            .top(std::round(firstLine - size / 2))
            .size(size)
            .rounded(size / 2)
            .bg(l.ground)
            .flexRow()
            .itemsCenter()
            .justifyCenter()
            .ariaHidden()
            .child(at::div().size(l.dotSize).rounded(l.dotSize / 2).bg(l.edit));
}

void PageView::addOutlineLines(at::Div &line, const QModelIndex &index, float firstLine)
{
    const OutlineLook &o = m_outlineLook;
    const PageMetrics &m = m_metrics;
    if (!o.lines || m.documentMode)
        return;
    const at::Color colour = m_journalToday ? o.todayLine : o.line;
    const int depth = std::max(0, index.data(BlockListModel::DepthRole).toInt());
    // The centre of the marker column of level `level` (BlockDelegate.markerX), a line on it.
    const auto lineAt = [&](int level) {
        const float centre = m.contentX + m.gutter + float(level) * m.indentStep - m.bulletColumn / 2;
        return std::round(centre - (o.lineWidth - 1) / 2);
    };
    // One per ancestor level, over the row's whole height.
    for (int level = 0; level < depth; ++level)
        std::move(line).child(
                at::div().absolute().left(lineAt(level)).top(0).bottom(0).w(o.lineWidth).bg(colour).ariaHidden());
    // From under the station of a list item with (shown) children down to them.
    if (index.data(BlockListModel::KindRole).toString() == u"listItem"
        && index.data(BlockListModel::HasChildrenRole).toBool() && !index.data(BlockListModel::CollapsedRole).toBool())
        std::move(line).child(at::div()
                                      .absolute()
                                      .left(lineAt(depth))
                                      .top(std::round(firstLine + o.station / 2))
                                      .bottom(0)
                                      .w(o.lineWidth)
                                      .bg(colour)
                                      .ariaHidden());
}

float PageView::marginRuleX() const
{
    return m_marginLook.ruleX(m_metrics.contentX, m_metrics.gutter);
}

std::optional<at::Point> PageView::marginTickPoint(int row) const
{
    if (!m_marginLook.shown || m_model->marginTicksAt(row).isEmpty())
        return std::nullopt;
    // On the rule, level with the row's first line (addMarginParts()).
    const at::TextLayoutHandle *text = rowText(row);
    const float firstLine = firstLineCentreOf(m_model->index(row, 0)) - m_metrics.rowPad;
    return text ? std::optional(at::Point{marginRuleX(), text->bounds().top() + firstLine}) : std::nullopt;
}

float PageView::firstLineCentreOf(const QModelIndex &index) const
{
    const PageMetrics &m = m_metrics;
    if (index.data(BlockListModel::ViewRole).toString() != u"heading")
        return m.rowPad + m.lineHeight / 2;
    const int level = std::clamp(index.data(BlockListModel::HeadingLevelRole).toInt(), 0, 6);
    return m.rowPad + std::round(m.headingSizes[level] * 1.3f) / 2; // (renderRow's heading line)
}

at::AnyElement PageView::bulletDot(const QModelIndex &index) const
{
    if (m_outlineLook.lines && !m_metrics.documentMode)
        return linesBullet(index.data(BlockListModel::HasChildrenRole).toBool());
    return at::div().size(6).rounded(3).bg(m_palette.muted); // (the old look's dot)
}

at::AnyElement PageView::linesBullet(bool station) const
{
    const OutlineLook &o = m_outlineLook;
    return at::div()
            .w(o.ring)
            .h(station ? o.station : o.ring)
            .rounded(o.ring / 2)
            .border(o.ringStroke)
            .borderColor(m_journalToday ? o.todayLine : o.line)
            .bg(m_palette.background);
}

} // namespace brulion::editor::atr
