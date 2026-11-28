// A database view's cards dragged by Atrament (docs/ATRAMENT.md "Database views", step (f)): a
// board's card to another column, a calendar's pill to another day — the ghost under the pointer,
// the target tinted, the drop asked of the view's ViewResultModel (moveRow / moveRowToDay) and told
// as a cell's edit. The model is held while a card is dragged, so its rows stay where they were.
#include "mediarows_p.h"

#include "blocklistmodel.h"
#include "pagecontroller.h"

#include <cmath>
#include <utility>

namespace brulion::editor::atr {

namespace at = brulion::atrament;
using namespace Qt::StringLiterals;

namespace {

// A press becomes a drag past this many px (the block drags' own).
constexpr float kCardDragThreshold = 4;

// The index of the first of `bounds` that holds `p`; −1: none.
int indexAt(const std::vector<std::optional<at::Rect>> &bounds, at::Point p)
{
    for (std::size_t i = 0; i < bounds.size(); ++i)
        if (bounds[i] && bounds[i]->contains(p))
            return int(i);
    return -1;
}

bool farFrom(at::Point a, at::Point b)
{
    return std::max(std::abs(a.x - b.x), std::abs(a.y - b.y)) >= kCardDragThreshold;
}

} // namespace

std::optional<at::Rect> PageView::databaseCardBounds(int row, int viewRow) const
{
    return viewPartBounds(row, ViewPart::Card, viewRow);
}

std::optional<at::Rect> PageView::databaseGroupBounds(int row, int group) const
{
    return viewPartBounds(row, ViewPart::Group, group);
}

std::optional<at::Rect> PageView::databaseDayBounds(int row, int day) const
{
    return viewPartBounds(row, ViewPart::Day, day);
}

std::optional<at::Rect> PageView::viewPartBounds(int row, ViewPart part, int i) const
{
    if (!m_media || !m_model)
        return std::nullopt;
    const auto it = m_media->views.find(m_model->uidAt(row));
    if (it == m_media->views.end())
        return std::nullopt;
    const Media::View &v = it->second;
    const std::vector<std::optional<at::Rect>> &bounds = part == ViewPart::Card    ? v.cards
                                                         : part == ViewPart::Group ? v.groups
                                                                                   : v.days;
    return i >= 0 && std::size_t(i) < bounds.size() ? bounds[std::size_t(i)] : std::nullopt;
}

std::optional<at::Point> PageView::databasePartPoint(int row, QStringView part, int index) const
{
    const ViewPart which = part == u"card" ? ViewPart::Card : part == u"group" ? ViewPart::Group : ViewPart::Day;
    return middleOf(viewPartBounds(row, which, index));
}

quint64 PageView::heldViewUid() const
{
    return m_viewDrag.moving ? m_viewDrag.uid : openViewUid();
}

at::Div PageView::pressedAsCard(at::Div &&d, at::EntityId self, std::size_t row, quint64 uid, int r, int from)
{
    return std::move(d)
            .onMouseDown(at::MouseButton::Left,
                         [self, row, uid, r, from](const at::MouseDownEvent &e, at::Window &, at::App &a) {
                             if (e.pointer != at::PointerKind::Mouse)
                                 return; // (a finger: its long press)
                             a.updateEntity<PageView>(self, [&](PageView &v, at::Context<PageView> &c) {
                                 v.pressCard(row, uid, r, from, e.position, c);
                             });
                         })
            .onLongPress([self, row, uid, r, from](at::Point p, at::Window &w, at::App &a) {
                a.updateEntity<PageView>(self, [&](PageView &v, at::Context<PageView> &c) {
                    v.longPressCard(row, uid, r, from, p, w, c);
                });
            });
}

// A press on a card (`from`: its board column; a calendar's pill: −1) — a drag once it moves.
void PageView::pressCard(std::size_t row, quint64 uid, int viewRow, int from, at::Point p, at::Context<PageView> &cx)
{
    ViewResultModel *model = viewModel(uid);
    if (!model || !model->movable() || m_controller->readOnly())
        return;
    m_viewDrag = {uid, viewRow, from, -1, p, p, false, at::PointerKind::Mouse};
    Q_UNUSED(row);
    cx.notify(); // (the layer that follows it from the next frame)
}

// A finger held on a card: its drag at once, the finger's moves the drag's.
void PageView::longPressCard(std::size_t row, quint64 uid, int viewRow, int from, at::Point p, at::Window &w,
                             at::Context<PageView> &cx)
{
    pressCard(row, uid, viewRow, from, p, cx);
    if (m_viewDrag.uid != uid)
        return;
    m_viewDrag.pointer = at::PointerKind::Touch;
    startCardDrag(cx);
    w.dragAfterLongPress();
}

void PageView::startCardDrag(at::Context<PageView> &cx)
{
    const ViewDragState pressed = m_viewDrag;
    endViewCells(cx);
    m_viewDrag = pressed;
    m_viewDrag.moving = true;
    viewModel(m_viewDrag.uid)->hold(m_viewHolder.get());
    cardDragMoved(m_viewDrag.at, cx);
}

void PageView::cardDragMoved(at::Point p, at::Context<PageView> &cx)
{
    ViewDragState &d = m_viewDrag;
    d.at = p;
    const Media::View &v = m_media->views[d.uid];
    d.target = indexAt(d.from >= 0 ? v.groups : v.days, p);
    if (d.from >= 0)
        followBoardEdge(cx);
    cx.notify();
}

// Near a board's left or right edge it scrolls sideways while the card stays there (the page's
// edge-scroll speed), the column under the card found again at each step.
void PageView::followBoardEdge(at::Context<PageView> &cx)
{
    const ViewDragState &d = m_viewDrag;
    const std::optional<at::Rect> frame = m_media->views[d.uid].frameBounds;
    const float speed = frame ? at::edgeScrollSpeed(d.at.x, frame->left(), frame->right()) : 0;
    at::App *app = &cx.app();
    const at::EntityId self = m_selfId;
    m_viewDragScroll.update(cx.app(), speed, [app, self](float dx) {
        app->updateEntity<PageView>(self, [dx](PageView &v, at::Context<PageView> &c) {
            Media::View &view = v.m_media->views[v.m_viewDrag.uid];
            view.boardScroll.setOffset({view.boardScroll.offset().x + dx, 0});
            v.cardDragMoved(v.m_viewDrag.at, c);
        });
    });
}

// The window's mouse events while a card is pressed (the page's drag layer, or the journal around:
// their capture, before what is under them).
bool PageView::followCardDrag(const at::PlatformInput &input, at::Context<PageView> &cx)
{
    if (!m_viewDrag.uid)
        return false;
    if (const auto *move = std::get_if<at::MouseMoveEvent>(&input))
        return followCardMove(*move, cx);
    const auto *up = std::get_if<at::MouseUpEvent>(&input);
    return up && followCardRelease(*up, cx);
}

// The dragging pointer's moves (a finger's after its long press): past the threshold a drag.
bool PageView::followCardMove(const at::MouseMoveEvent &move, at::Context<PageView> &cx)
{
    ViewDragState &d = m_viewDrag;
    if ((move.pointer == at::PointerKind::Mouse) != (d.pointer == at::PointerKind::Mouse))
        return false;
    if (d.pointer == at::PointerKind::Mouse && move.pressedButton != at::MouseButton::Left) {
        endCardDrag(false, cx); // (released where the window did not see it)
        return false;
    }
    if (!d.moving && !farFrom(move.position, d.start))
        return false;
    if (!d.moving)
        startCardDrag(cx);
    cardDragMoved(move.position, cx);
    return true;
}

// The release: a drag dropped where it is; without one, the card's click (not taken).
bool PageView::followCardRelease(const at::MouseUpEvent &up, at::Context<PageView> &cx)
{
    const bool moved = m_viewDrag.moving;
    if (moved)
        cardDragMoved(up.position, cx);
    endCardDrag(moved && !up.cancelled, cx);
    return moved;
}

bool PageView::dragTargets(quint64 uid, int target) const
{
    return m_viewDrag.moving && m_viewDrag.uid == uid && m_viewDrag.target == target;
}

// The drag ends: dropped on its target (`drop`: a column other than the card's own, a day), else
// nothing written; the model released.
void PageView::endCardDrag(bool drop, at::Context<PageView> &cx)
{
    const ViewDragState d = std::exchange(m_viewDrag, {});
    m_viewDragScroll.stop();
    cx.notify();
    if (!d.moving)
        return;
    ViewResultModel &model = *viewModel(d.uid); // (kept while dragged)
    model.release(m_viewHolder.get());
    if (!drop || d.target < 0 || d.target == d.from)
        return;
    const QVariantMap answer =
            d.from >= 0 ? model.moveRow(d.viewRow, d.from, d.target) : model.moveRowToDay(d.viewRow, d.target);
    if (onDatabaseEdited)
        onDatabaseEdited(m_model->rowOfUid(d.uid), answer);
}

// Esc while a card is dragged: it goes back, nothing written.
bool PageView::cardDragKey(const at::Keystroke &k, at::Context<PageView> &cx)
{
    if (!m_viewDrag.moving || k.toString() != u"escape")
        return false;
    endCardDrag(false, cx);
    return true;
}

// The dragged card's ghost in its view's frame, centred on the pointer (its frame where the last
// frame drew it); none while no card of this view moves.
std::optional<at::AnyElement> PageView::cardGhost(std::size_t row, quint64 uid)
{
    const ViewDragState &d = m_viewDrag;
    const std::optional<at::Rect> frame = m_media->views[uid].frameBounds;
    if (d.uid != uid || !d.moving || !frame)
        return std::nullopt;
    const bool board = d.from >= 0;
    const float width = board ? 240 : 120;
    return at::div()
            .absolute()
            .left(d.at.x - frame->left() - width / 2)
            .top(d.at.y - frame->top() - 12)
            .w(width)
            .opacity(0.85f)
            .child(board ? databaseCard(row, uid, d.viewRow, width, CardIn::Ghost)
                         : databasePill(row, uid, d.viewRow, true));
}

} // namespace brulion::editor::atr
