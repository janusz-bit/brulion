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

// A JetBrains Mono letter's advance in ems (every one of them: 600 of 1000 units) — a label's width
// without laying it out, to leave out a label with no room left of its tick.
constexpr float kMonoAdvance = 0.6f;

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

} // namespace

at::Color PageView::MarginLook::tickColor(std::u16string_view kind) const
{
    if (kind == u"overdue")
        return overdue;
    if (kind == u"agent")
        return agent;
    if (kind == u"conflict")
        return conflict;
    return reminder;
}

at::Color PageView::MarginLook::labelColor(std::u16string_view kind) const
{
    if (kind == u"overdue")
        return overdueText;
    if (kind == u"agent")
        return agentText;
    if (kind == u"conflict")
        return conflictText;
    return reminderText;
}

void PageView::setMarginLook(const MarginLook &look, at::Context<PageView> &cx)
{
    m_marginLook = look;
    if (!look.shown) {
        m_tickKinds.clear();
        m_tickLandings.clear();
    }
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
    const float x = l.ruleX(m_metrics.contentX, m_metrics.gutter);
    return at::AnyElement(
            at::div().absolute().left(x - l.ruleWidth / 2).top(0).bottom(0).w(l.ruleWidth).bg(l.rule).ariaHidden());
}

void PageView::addMarginParts(at::Div &line, std::size_t row, const QModelIndex &index, float firstLine, bool edited)
{
    const MarginLook &l = m_marginLook;
    if (!l.shown)
        return;
    const quint64 uid = index.data(BlockListModel::UidRole).toString().toULongLong();
    const QVariantList ticks = index.data(BlockListModel::MarginTicksRole).toList();
    const QString kind = ticks.isEmpty() ? QString() : tickText(ticks.first(), QStringLiteral("kind"));
    // A tick lands when its row gains a state it had not shown (not when the row is first drawn).
    const auto now = std::chrono::steady_clock::now();
    if (const auto known = m_tickKinds.find(uid); known != m_tickKinds.end()) {
        if (known->second != kind && !kind.isEmpty() && l.duration > 0)
            m_tickLandings[uid] = now;
    }
    m_tickKinds[uid] = kind;
    float landed = 1;
    if (const auto landing = m_tickLandings.find(uid); landing != m_tickLandings.end()) {
        const float t = std::chrono::duration<float, std::milli>(now - landing->second).count() / float(l.duration);
        if (t >= 1 || kind.isEmpty())
            m_tickLandings.erase(landing);
        else
            landed = easeOut(t);
    }
    const float x = l.ruleX(m_metrics.contentX, m_metrics.gutter);
    if (!kind.isEmpty()) {
        const std::u16string_view k = u16View(kind);
        if (!edited) // (the edited row shows its dot instead)
            std::move(line).child(at::div()
                                          .absolute()
                                          .left(x - l.tickWidth / 2 - l.slide * (1 - landed))
                                          .top(std::round(firstLine - l.tickHeight / 2))
                                          .w(l.tickWidth)
                                          .h(l.tickHeight)
                                          .rounded(std::min(l.tickRadius, l.tickHeight / 2))
                                          .bg(l.tickColor(k))
                                          .opacity(landed)
                                          .ariaHidden());
        // The label, right-aligned left of the tick (the desktop's), when it has the room.
        const QString label = tickText(ticks.first(), QStringLiteral("label"));
        const float labelRight = x - l.tickWidth / 2 - l.labelGap;
        const float labelHeight = std::ceil(l.labelSize * 1.4f);
        const bool labelShown = l.labels && !label.isEmpty() && float(label.size()) * l.labelSize * kMonoAdvance <= labelRight;
        if (labelShown)
            std::move(line).child(at::div()
                                          .absolute()
                                          .left(0)
                                          .top(std::round(firstLine - labelHeight / 2))
                                          .w(labelRight)
                                          .h(labelHeight)
                                          .flexRow()
                                          .itemsCenter()
                                          .justifyEnd()
                                          .overflowHidden()
                                          .whitespaceNowrap()
                                          .textSize(l.labelSize)
                                          .lineHeight(labelHeight)
                                          .fontFamily(l.labelFamily.empty() ? m_palette.codeFamily : l.labelFamily)
                                          .textColor(l.labelColor(k))
                                          .opacity(landed)
                                          .ariaHidden()
                                          .child(at::text(u16View(label))));
        // What a click (a tap) opens, a finger held names: the tick, with its label; a button for
        // screen readers named by every state of the block. (Left of the text column: the row's own
        // click keeps the text.)
        const QString names = marginTickNames(ticks);
        const float tickLeft = x - std::max(l.target, l.tickWidth) / 2;
        const float left = std::max(0.0f, labelShown ? std::min(tickLeft, labelRight - float(label.size()) * l.labelSize * kMonoAdvance - 2) : tickLeft);
        const float right = std::min(tickLeft + std::max(l.target, l.tickWidth), m_metrics.contentX);
        const at::EntityId self = m_selfId;
        const QString link = tickText(ticks.first(), QStringLiteral("link"));
        std::move(line).child(at::div()
                                      .id(u"marginTick")
                                      .absolute()
                                      .left(left)
                                      .top(std::round(firstLine - l.target / 2))
                                      .w(std::max(0.0f, right - left))
                                      .h(l.target)
                                      .cursorPointer()
                                      .role(at::Role::Button)
                                      .ariaLabel(u16View(names))
                                      .onClick([self, row, kind, link](const at::ClickEvent &click, at::Window &,
                                                                        at::App &a) {
                                          a.updateEntity<PageView>(self, [&](PageView &v, at::Context<PageView> &) {
                                              if (v.onMarginTick)
                                                  v.onMarginTick(int(row), kind, link, false, click.up.position);
                                          });
                                      })
                                      .onLongPress([self, row, kind, link](at::Point p, at::Window &, at::App &a) {
                                          a.updateEntity<PageView>(self, [&](PageView &v, at::Context<PageView> &) {
                                              if (v.onMarginTick)
                                                  v.onMarginTick(int(row), kind, link, true, p);
                                          });
                                      }));
        if (landed < 1)
            // The landing goes on in the next frame.
            std::move(line).child(at::canvas([](at::Rect, at::Window &w, at::App &) { w.refresh(); }).absolute().size(0));
    }
    if (edited) {
        // The edited row: the coral dot, ringed in the page's colour over the rule.
        const float size = l.dotSize + 2 * l.dotRing;
        std::move(line).child(at::div()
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
                                      .child(at::div().size(l.dotSize).rounded(l.dotSize / 2).bg(l.edit)));
    }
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
    if (index.data(BlockListModel::KindRole).toString() == u"listItem" && index.data(BlockListModel::HasChildrenRole).toBool()
        && !index.data(BlockListModel::CollapsedRole).toBool())
        std::move(line).child(at::div()
                                      .absolute()
                                      .left(lineAt(depth))
                                      .top(std::round(firstLine + o.station / 2))
                                      .bottom(0)
                                      .w(o.lineWidth)
                                      .bg(colour)
                                      .ariaHidden());
}

std::optional<at::Point> PageView::marginTickPoint(int row) const
{
    const at::TextLayoutHandle *t = rowText(row);
    if (!t || !m_marginLook.shown || m_model->index(row, 0).data(BlockListModel::MarginTicksRole).toList().isEmpty())
        return std::nullopt;
    // On the rule, level with the row's first line (addMarginParts()).
    return at::Point{m_marginLook.ruleX(m_metrics.contentX, m_metrics.gutter), t->bounds().top() + m_metrics.lineHeight / 2};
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
