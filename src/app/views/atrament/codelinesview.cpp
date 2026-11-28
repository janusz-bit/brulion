#include "codelinesview.h"

#include "renderedspans.h"

#include <QAbstractItemModel>

#include <algorithm>
#include <cmath>

namespace brulion::views::atr {

namespace at = brulion::atrament;
using editor::atr::cssColor;
using editor::atr::u16View;
using namespace Qt::StringLiterals;

namespace {

constexpr ColorField<CodeLinesLook> kColors[] = {
        {"background", &CodeLinesLook::background}, {"text", &CodeLinesLook::text},
        {"faint", &CodeLinesLook::faint},           {"gutter", &CodeLinesLook::gutter},
        {"selection", &CodeLinesLook::selection},   {"mark", &CodeLinesLook::mark}};
constexpr SizeField<CodeLinesLook> kSizes[] = {{"textSize", &CodeLinesLook::textSize},
                                               {"lineHeight", &CodeLinesLook::lineHeight},
                                               {"charWidth", &CodeLinesLook::charWidth},
                                               {"padding", &CodeLinesLook::padding},
                                               {"barHeight", &CodeLinesLook::barHeight}};

} // namespace

CodeLinesLook CodeLinesLook::fromMap(const QVariantMap &look)
{
    CodeLinesLook t = lookFrom(look, kColors, kSizes);
    t.monoFamily = look.value(u"monoFamily"_s).toString().toStdU16String();
    t.selFrom = look.value(u"selFrom"_s).toInt();
    t.selTo = look.value(u"selTo"_s).toInt();
    t.marked = look.value(u"marked"_s).toInt();
    return t;
}

CodeLinesView::Part CodeLinesView::partNamed(const QString &name)
{
    return name == u"number" ? Part::Number : name == u"text" ? Part::Text : Part::Line;
}

CodeLinesView::CodeLinesView(at::Context<CodeLinesView> &cx, QAbstractItemModel *model)
    : m_model(model), m_id(cx.entityId())
{
    if (!model)
        return;
    // (Any change draws the lines in view again: they are read as they are drawn.)
    at::App *app = &cx.app();
    const at::EntityId id = cx.entityId();
    auto redraw = [app, id] {
        app->updateEntity<CodeLinesView>(id, [](CodeLinesView &, at::Context<CodeLinesView> &c) { c.notify(); });
    };
    auto roles = [this] {
        m_roles.clear();
        const QHash<int, QByteArray> names = m_model->roleNames();
        for (auto it = names.cbegin(); it != names.cend(); ++it)
            m_roles.insert(it.value(), it.key());
    };
    roles();
    m_connections = {QObject::connect(model, &QAbstractItemModel::rowsInserted, model, redraw),
                     QObject::connect(model, &QAbstractItemModel::rowsRemoved, model, redraw),
                     QObject::connect(model, &QAbstractItemModel::dataChanged, model, redraw),
                     QObject::connect(model, &QAbstractItemModel::layoutChanged, model, redraw),
                     QObject::connect(model, &QAbstractItemModel::modelReset, model, [roles, redraw] {
                         roles();
                         redraw();
                     })};
}

CodeLinesView::~CodeLinesView()
{
    for (const QMetaObject::Connection &c : m_connections)
        QObject::disconnect(c);
}

void CodeLinesView::setLook(CodeLinesLook look, at::Context<CodeLinesView> &cx)
{
    m_look = std::move(look);
    cx.notify();
}

int CodeLinesView::lineCount() const
{
    return m_model ? m_model->rowCount() : 0;
}

float CodeLinesView::gutterWidth() const
{
    const int digits = int(QString::number(std::max(9, lineCount())).size());
    return std::ceil(float(std::max(2, digits)) * m_look.charWidth) + 2 * m_look.padding;
}

float CodeLinesView::contentWidth() const
{
    const int columns = m_model ? m_model->property("maxColumns").toInt() : 0;
    return gutterWidth() + m_look.padding + std::ceil(float(columns + 2) * m_look.charWidth);
}

float CodeLinesView::clampX(float x) const
{
    return std::clamp(x, 0.0f, std::max(0.0f, contentWidth() - m_viewWidth));
}

void CodeLinesView::setScrollX(float x, at::Context<CodeLinesView> &cx)
{
    const float to = clampX(x);
    if (to == m_scrollX)
        return;
    m_scrollX = to;
    cx.notify();
}

void CodeLinesView::showRow(int row, at::Context<CodeLinesView> &cx)
{
    const bool in = row >= 0 && row < lineCount();
    // (A line shown is read from its start.)
    setScrollX(0, cx);
    const float viewHeight = m_scroll.state().viewport.height;
    m_pendingY = in ? float(row) * m_look.lineHeight - (viewHeight - m_look.lineHeight) / 2 : 0.0f;
    cx.notify();
}

void CodeLinesView::revealRow(int row, at::Context<CodeLinesView> &cx)
{
    if (row < 0 || row >= lineCount())
        return;
    m_pendingY = float(row) * m_look.lineHeight;
    cx.notify();
}

int CodeLinesView::currentRow() const
{
    return m_look.lineHeight > 0 ? int(m_scroll.offset().y / m_look.lineHeight + 0.5f) : 0;
}

at::AnyElement CodeLinesView::render(at::Window &window, at::Context<CodeLinesView> &cx)
{
    m_parts.clear();
    if (!m_focus)
        m_focus = cx.newFocusHandle();
    m_viewWidth = window.viewportSize().width;
    m_scrollX = clampX(m_scrollX);
    const at::EntityId id = cx.entityId();
    const std::u16string family = m_look.monoFamily;
    at::Div root = at::div()
                           .id(u"codefile")
                           .sizeFull()
                           .flexCol()
                           .bg(m_look.background)
                           .textColor(m_look.text)
                           .textSize(m_look.textSize)
                           .when(!family.empty(), [family](at::Div &&d) { return std::move(d).fontFamily(family); })
                           .trackFocus(m_focus)
                           .onKeyDown([id](const at::KeyDownEvent &e, at::Window &w, at::App &a) {
                               a.updateEntity<CodeLinesView>(id, [&](CodeLinesView &v, at::Context<CodeLinesView> &) {
                                   if (v.keyDown(e))
                                       w.stopPropagation();
                               });
                           })
                           .onScrollWheel([id](const at::ScrollWheelEvent &e, at::Window &, at::App &a) {
                               a.updateEntity<CodeLinesView>(
                                       id, [&](CodeLinesView &v, at::Context<CodeLinesView> &c) { v.wheel(e, c); });
                           })
                           .onMouseMove([id](const at::MouseMoveEvent &e, at::Window &, at::App &a) {
                               a.updateEntity<CodeLinesView>(
                                       id, [&](CodeLinesView &v, at::Context<CodeLinesView> &) { v.mouseMoved(e); });
                           })
                           .onMouseUp(at::MouseButton::Left, [id](const at::MouseUpEvent &, at::Window &, at::App &a) {
                               a.updateEntity<CodeLinesView>(id, [](CodeLinesView &v, at::Context<CodeLinesView> &) {
                                   v.m_dragging = false;
                               });
                           });
    std::move(root).child(linesArea());
    if (contentWidth() > m_viewWidth)
        std::move(root).child(bar());
    return std::move(root);
}

// The lines, and where they start (the drag's lines by height); a scroll asked for meanwhile.
at::AnyElement CodeLinesView::linesArea()
{
    CodeLinesView *self = this;
    return at::div()
            .relative()
            .flex1()
            .flexCol()
            .child(at::uniformList(u"lines", std::size_t(lineCount()),
                                   [self](std::size_t row, at::Window &, at::App &) -> at::AnyElement {
                                       return self->renderLine(row);
                                   })
                           .itemHeight(m_look.lineHeight)
                           .trackScroll(m_scroll)
                           .ariaLabel(u"Lines")
                           .flex1())
            .child(at::canvas({})
                           .onPrepaint([self](at::Rect b, at::Window &w, at::App &) { self->laidOut(b, w); })
                           .absolute()
                           .inset(0));
}

void CodeLinesView::laidOut(at::Rect lines, at::Window &window)
{
    m_listTop = lines.top();
    if (!m_pendingY)
        return;
    m_scroll.setOffset({0, std::max(0.0f, *m_pendingY)});
    m_pendingY.reset();
    window.refresh();
}

// The wheel sideways (Shift turns a vertical wheel's), the vertical one the list's own.
void CodeLinesView::wheel(const at::ScrollWheelEvent &e, at::Context<CodeLinesView> &cx)
{
    setScrollX(m_scrollX + (e.modifiers.shift && e.delta.x == 0 ? e.delta.y : e.delta.x), cx);
}

// A move with the button held goes on with a drag over the numbers; one without ends it.
void CodeLinesView::mouseMoved(const at::MouseMoveEvent &e)
{
    if (e.pressedButton != at::MouseButton::Left)
        m_dragging = false;
    else if (m_dragging)
        dragTo(e.position.y);
}

// The sideways bar under the lines: a scroller as wide as the lines, its offset theirs.
at::AnyElement CodeLinesView::bar()
{
    CodeLinesView *self = this;
    return at::div()
            .id(u"sideways")
            .relative()
            .wFull()
            .h(m_look.barHeight)
            .flexShrink0()
            .overflowXScroll()
            .trackScroll(m_barScroll)
            .child(at::div().w(contentWidth()).h(1).flexShrink0())
            .child(at::canvas({})
                           .onPrepaint([self](at::Rect, at::Window &w, at::App &) { self->syncBar(w); })
                           .absolute()
                           .size(0));
}

// (Laid out: the bar dragged since moves the lines; the wheel's or setScrollX's offset moves the
// bar.)
void CodeLinesView::syncBar(at::Window &window)
{
    const float barX = m_barScroll.offset().x;
    if (barX != m_barX) {
        m_barX = barX;
        if (clampX(barX) != m_scrollX) {
            m_scrollX = clampX(barX);
            window.refresh();
        }
    } else if (m_scrollX != barX) {
        m_barScroll.setOffset({m_scrollX, 0});
        m_barX = m_barScroll.offset().x;
        window.refresh();
    }
}

// A line: its gutter, its text, tinted when marked or selected; a click selects it (Shift: up to
// it), a right-click asks for its menu.
at::AnyElement CodeLinesView::renderLine(std::size_t row)
{
    const int r = int(row);
    const int line = r + 1;
    const QModelIndex index = m_model ? m_model->index(r, 0) : QModelIndex();
    const QString text = index.data(roleOf("text")).toString();
    const bool selected = m_look.selects(line);
    const bool marked = line == m_look.marked;
    const at::Color fill = selected ? m_look.selection : marked ? m_look.mark : at::transparent();
    const at::EntityId id = m_id;
    return at::div()
            .id(at::ElementId::number(row))
            .relative()
            .flexRow()
            .wFull()
            .h(m_look.lineHeight)
            .bg(fill)
            .role(at::Role::ListItem)
            .ariaLabel(u16View(QString::number(line) + u' ' + text))
            .onClick([id, line](const at::ClickEvent &click, at::Window &w, at::App &a) {
                a.updateEntity<CodeLinesView>(id, [&](CodeLinesView &v, at::Context<CodeLinesView> &) {
                    v.m_focus.focus(w);
                    v.act(u"select"_s, {{u"line"_s, line}, {u"extend"_s, click.up.modifiers.shift}});
                });
            })
            .onMouseDown(at::MouseButton::Right,
                         [id, line](const at::MouseDownEvent &e, at::Window &w, at::App &a) {
                             a.updateEntity<CodeLinesView>(id, [&](CodeLinesView &v, at::Context<CodeLinesView> &) {
                                 v.m_focus.focus(w);
                                 v.act(u"menu"_s, {{u"line"_s, line}, {u"x"_s, e.position.x}, {u"y"_s, e.position.y}});
                             });
                         })
            .child(lineText(r, index.data(roleOf("segments")).toList()))
            .child(gutter(r, line, selected || marked, selected ? m_look.selection : m_look.gutter))
            .child(tracker(r, Part::Line));
}

// The line's number at the view's left edge; a press on it selects the line (Shift: up to it) and a
// drag over the numbers the range.
at::AnyElement CodeLinesView::gutter(int row, int line, bool strong, at::Color fill)
{
    const at::EntityId id = m_id;
    return at::div()
            .absolute()
            .left(0)
            .top(0)
            .w(gutterWidth())
            .h(m_look.lineHeight)
            .bg(fill)
            .flexRow()
            .itemsCenter()
            .justifyEnd()
            .pr(m_look.padding)
            .textColor(strong ? m_look.text : m_look.faint)
            .cursorPointer()
            .onMouseDown(at::MouseButton::Left,
                         [id, line](const at::MouseDownEvent &e, at::Window &w, at::App &a) {
                             a.updateEntity<CodeLinesView>(id, [&](CodeLinesView &v, at::Context<CodeLinesView> &) {
                                 v.m_focus.focus(w);
                                 v.act(u"select"_s, {{u"line"_s, line}, {u"extend"_s, e.modifiers.shift}});
                                 v.m_dragging = true;
                                 v.m_dragLine = line;
                             });
                         })
            .child(at::text(u16View(QString::number(line))))
            .child(tracker(row, Part::Number));
}

// The line's text after the gutter, moved left by the sideways scroll, in its segments' colours (a
// match bold).
at::AnyElement CodeLinesView::lineText(int row, const QVariantList &segments)
{
    std::u16string text;
    std::vector<at::TextSpan> spans;
    for (const QVariant &s : segments) {
        const QVariantMap m = s.toMap();
        const std::u16string piece = m.value(u"text"_s).toString().toStdU16String();
        const QString colour = m.value(u"colour"_s).toString();
        const bool matched = m.value(u"matched"_s).toBool();
        if (!colour.isEmpty() || matched) {
            at::TextStyleRefinement style;
            if (!colour.isEmpty())
                style.color = cssColor(colour, m_look.text);
            if (matched)
                style.fontWeight = at::FontWeight{at::FontWeight::Bold};
            spans.push_back(at::TextSpan{at::Range{int(text.size()), int(text.size() + piece.size())}, style});
        }
        text += piece;
    }
    return at::div()
            .absolute()
            .top(0)
            .left(gutterWidth() + m_look.padding - m_scrollX)
            .h(m_look.lineHeight)
            .flexRow()
            .itemsCenter()
            .whitespaceNowrap()
            .child(at::text(text).spans(spans))
            .child(tracker(row, Part::Text));
}

// A drag over the numbers: the selection grown to the line under `y` (asked once per line).
void CodeLinesView::dragTo(float y)
{
    if (m_look.lineHeight <= 0)
        return;
    const int line = int(std::floor((y - m_listTop + m_scroll.offset().y) / m_look.lineHeight)) + 1;
    const int to = std::clamp(line, 1, std::max(1, lineCount()));
    if (to == m_dragLine)
        return;
    m_dragLine = to;
    act(u"select"_s, {{u"line"_s, to}, {u"extend"_s, true}});
}

bool CodeLinesView::keyDown(const at::KeyDownEvent &e)
{
    const at::Keystroke &k = e.keystroke;
    const bool ctrl = k.modifiers.control || k.modifiers.platform;
    const bool any = m_look.selectionFirst() > 0;
    if (k.key == u"escape" && any) {
        act(u"clear"_s, {});
        return true;
    }
    if (ctrl && k.key == u"c" && any) {
        act(u"copy"_s, {});
        return true;
    }
    if (ctrl && k.key == u"f") {
        act(u"find"_s, {});
        return true;
    }
    return false;
}

void CodeLinesView::act(const QString &action, const QVariantMap &args) const
{
    if (onAction)
        onAction(action, args);
}

} // namespace brulion::views::atr
