#include "chattranscript.h"

#include "chat/chat.h"
#include "chatmodels.h"
#include "lookmap.h"
#include "markdown/inlinerenderer.h"
#include "pageicons.h"
#include "picturecache.h"

#include <QCoreApplication>
#include <QSet>

#include <algorithm>
#include <array>
#include <cmath>
#include <limits>
#include <utility>

using namespace Qt::StringLiterals;
namespace at = brulion::atrament;
using brulion::content::ChatMessageModel;
using brulion::editor::atr::u16View;

namespace brulion::views::atr {

namespace {

const std::vector<ChatBlock> kNoBlocks;

// ChatView.qml's words (its translations; not lupdate's).
QString chatWords(const char *text)
{
    return QCoreApplication::translate("ChatView", text);
}

at::Div aligned(at::Div &&cell, calc::TableAlign align)
{
    if (align == calc::TableAlign::Center)
        return std::move(cell).textCenter();
    if (align == calc::TableAlign::Right)
        return std::move(cell).textRight();
    return std::move(cell);
}

constexpr ColorField<ChatLook> kColors[] = {{"background", &ChatLook::background},
                                            {"muted", &ChatLook::muted},
                                            {"faint", &ChatLook::faint},
                                            {"accent", &ChatLook::accent},
                                            {"mine", &ChatLook::mine},
                                            {"theirs", &ChatLook::theirs},
                                            {"borderSubtle", &ChatLook::borderSubtle},
                                            {"border", &ChatLook::border},
                                            {"sunken", &ChatLook::sunken},
                                            {"hover", &ChatLook::hover},
                                            {"selection", &ChatLook::selection}};
constexpr SizeField<ChatLook> kSizes[] = {{"lineHeightFactor", &ChatLook::lineHeightFactor},
                                          {"mineShare", &ChatLook::mineShare},
                                          {"theirsShare", &ChatLook::theirsShare},
                                          {"bubbleMaxWidth", &ChatLook::bubbleMaxWidth},
                                          {"minTextWidth", &ChatLook::minTextWidth},
                                          {"picturesMaxWidth", &ChatLook::picturesMaxWidth},
                                          {"pictureMaxShape", &ChatLook::pictureMaxShape},
                                          {"workLogMaxWidth", &ChatLook::workLogMaxWidth},
                                          {"notSentMaxWidth", &ChatLook::notSentMaxWidth},
                                          {"blockGap", &ChatLook::blockGap},
                                          {"listGap", &ChatLook::listGap},
                                          {"listIndent", &ChatLook::listIndent},
                                          {"markerWidth", &ChatLook::markerWidth},
                                          {"quoteBar", &ChatLook::quoteBar},
                                          {"quoteIndent", &ChatLook::quoteIndent},
                                          {"codePaddingY", &ChatLook::codePaddingY},
                                          {"codeLineFactor", &ChatLook::codeLineFactor},
                                          {"cellPaddingY", &ChatLook::cellPaddingY},
                                          {"hairline", &ChatLook::hairline},
                                          {"foundFrame", &ChatLook::foundFrame},
                                          {"smallButtonPaddingY", &ChatLook::smallButtonPaddingY},
                                          {"notSentOpacity", &ChatLook::notSentOpacity}};

// The look's inputs beyond its colours and sizes: the text's palette and fonts, the words, the state.
ChatLook withState(ChatLook look, const QVariantMap &map)
{
    look.page.text = colorAt(map, u"text"_s, look.page.text);
    look.page.muted = colorAt(map, u"muted"_s, look.page.muted);
    look.page.link = colorAt(map, u"link"_s, look.page.link);
    look.page.codeBackground = colorAt(map, u"codeBackground"_s, look.page.codeBackground);
    look.tokens = ThemeTokens::fromMap(map.value(u"theme"_s).toMap());
    if (!look.tokens.fontEditor.empty())
        look.page.bodyFamily = look.tokens.fontEditor;
    if (!look.tokens.fontMono.empty())
        look.page.codeFamily = look.tokens.fontMono;
    look.notSent = map.value(u"notSent"_s).toString();
    look.conversation = map.value(u"conversation"_s).toString();
    look.foundLine = map.value(u"foundLine"_s, -1).toInt();
    return look;
}

} // namespace

std::optional<at::Range> ChatSelection::rangeIn(int inRow, int block, int length) const
{
    if (!active() || inRow != row)
        return std::nullopt;
    const auto [from, to] = std::minmax(anchor, focus);
    if (block < from.block || block > to.block)
        return std::nullopt;
    const int start = block == from.block ? std::clamp(from.offset, 0, length) : 0;
    const int end = block == to.block ? std::clamp(to.offset, 0, length) : length;
    if (start >= end)
        return std::nullopt;
    return at::Range{start, end};
}

namespace {

// What a block says as text (a table or a rule: none).
std::optional<QString> blockText(const ChatBlock &b)
{
    if (b.kind == ChatBlockKind::Table || b.kind == ChatBlockKind::Rule)
        return std::nullopt;
    return b.kind == ChatBlockKind::Code ? b.code : b.text.text;
}

} // namespace

QString chatSelectedText(const std::vector<ChatBlock> &blocks, ChatTextPlace a, ChatTextPlace b)
{
    const ChatSelection selection{0, a, b};
    QStringList parts;
    for (int i = std::min(a, b).block; i <= std::max(a, b).block && i < int(blocks.size()); ++i) {
        const std::optional<QString> text = blockText(blocks[std::size_t(i)]);
        if (!text)
            continue;
        if (const std::optional<at::Range> r = selection.rangeIn(0, i, int(text->size())))
            parts.append(text->mid(r->start, r->end - r->start));
    }
    return parts.join(u'\n').replace(QChar(0x00A0), u' ');
}

ChatLook ChatLook::fromMap(const QVariantMap &look)
{
    return withState(lookFields(look, kColors, kSizes), look);
}

ChatTranscriptView::ChatTranscriptView(at::Context<ChatTranscriptView> &cx, QAbstractItemModel *model)
    : m_id(cx.entityId())
    , m_model(model)
    , m_rows(80)
    , m_focus(cx.newFocusHandle())
    , m_pictures(editor::atr::PictureCache::shared())
{
    m_rows.followFor(model, cx, [](ChatTranscriptView &v) { v.rowsWent(); });
    // A picture decoded (its shape read): the messages drawn again.
    at::App *app = &cx.app();
    const at::EntityId self = cx.entityId();
    m_pictureListener = m_pictures->subscribe([app, self] {
        app->updateEntity<ChatTranscriptView>(
                self, [](ChatTranscriptView &, at::Context<ChatTranscriptView> &c) { c.notify(); });
    });
}

ChatTranscriptView::~ChatTranscriptView()
{
    m_pictures->unsubscribe(m_pictureListener);
}

ChatTranscriptView::Part ChatTranscriptView::partNamed(const QString &name)
{
    return partByName(name,
                      {{u"bubble"_s, Part::Bubble},
                       {u"link"_s, Part::Link},
                       {u"day"_s, Part::Day},
                       {u"reveal"_s, Part::Reveal},
                       {u"wake"_s, Part::Wake},
                       {u"time"_s, Part::Time},
                       {u"footer"_s, Part::Footer}},
                      Part::Row);
}

void ChatTranscriptView::setLook(ChatLook look, at::Context<ChatTranscriptView> &cx)
{
    if (look.conversation != m_look.conversation) {
        m_opened = false; // (another conversation: shown at its end)
        m_parsed.clear();
        m_partSizes.clear();
        m_selection = {};
    }
    m_rows.restyle(m_look, std::move(look), cx);
}

void ChatTranscriptView::showRow(int row, at::Context<ChatTranscriptView> &cx)
{
    if (m_rows.show(row, at::ListPosition::Center))
        cx.notify();
}

void ChatTranscriptView::revealRow(int row, at::Context<ChatTranscriptView> &cx)
{
    if (m_rows.reveal(row))
        cx.notify();
}

std::optional<at::Rect> ChatTranscriptView::partBounds(int row, Part part) const
{
    if (part != Part::Link)
        return m_parts.bounds(row, part);
    const auto it = m_links.find(row);
    const at::TextLayout *layout = it != m_links.end() ? it->second.layout.layout() : nullptr;
    const std::vector<at::Rect> rects = layout ? layout->selectionRects(it->second.range) : std::vector<at::Rect>{};
    if (rects.empty())
        return std::nullopt;
    const at::Point origin = it->second.layout.bounds().origin;
    return at::Rect{{rects.front().left() + origin.x, rects.front().top() + origin.y}, rects.front().size};
}

// Rows went: the blocks of messages no longer there are forgotten.
void ChatTranscriptView::rowsWent()
{
    QSet<int> numbers;
    // (Told by the model's signals: it is there.)
    for (int r = 0; r < m_model->rowCount(); ++r)
        numbers.insert(m_model->index(r, 0).data(ChatMessageModel::NumberRole).toInt());
    std::erase_if(m_parsed, [&numbers](const auto &entry) { return !numbers.contains(entry.first); });
    std::erase_if(m_partSizes, [&numbers](const auto &entry) { return !numbers.contains(entry.first.first); });
    if (m_selection.row >= m_model->rowCount())
        m_selection = {}; // (its message went)
}

ChatTranscriptView::Message ChatTranscriptView::messageAt(int row) const
{
    const QModelIndex i = m_model->index(row, 0);
    Message m;
    m.mine = i.data(ChatMessageModel::RoleRole).toString() == u"user";
    m.markdown = i.data(ChatMessageModel::TextRole).toString();
    m.html = i.data(ChatMessageModel::HtmlRole).toString();
    m.time = i.data(ChatMessageModel::TimeRole).toString();
    m.day = i.data(ChatMessageModel::DayRole).toString();
    m.flag = i.data(ChatMessageModel::FlagRole).toString();
    m.wakeFrom = i.data(ChatMessageModel::WakeFromRole).toString();
    m.wakeName = i.data(ChatMessageModel::WakeNameRole).toString();
    m.line = i.data(ChatMessageModel::LineRole).toInt();
    m.number = i.data(ChatMessageModel::NumberRole).toInt();
    m.sent = i.data(ChatMessageModel::SentRole).toBool();
    m.firstSent = i.data(ChatMessageModel::FirstSentRole).toBool();
    m.revealed = i.data(ChatMessageModel::RevealedRole).toBool();
    m.drawings = !i.data(ChatMessageModel::SegmentsRole).toList().isEmpty();
    m.pictures = i.data(ChatMessageModel::PicturesRole).value<QList<QUrl>>();
    m.picturePaths = i.data(ChatMessageModel::PicturePathsRole).toStringList();
    return m;
}

markdown::RenderContext ChatTranscriptView::context() const
{
    if (const auto *chat = qobject_cast<const ChatMessageModel *>(m_model.data()))
        return chat->messageContext();
    return {};
}

// The message's blocks: parsed when it is new, or its Markdown or its rendering another one (the
// pictures are shown apart: the text is the rest).
const std::vector<ChatBlock> &ChatTranscriptView::blocksOf(const Message &m)
{
    const auto [it, added] = m_parsed.try_emplace(m.number);
    Parsed &p = it->second;
    if (added || p.markdown != m.markdown || p.html != m.html) {
        p.markdown = m.markdown;
        p.html = m.html;
        p.blocks = chatBlocks(chat::withoutPictures(m.markdown), context());
        ++m_parses;
    }
    return p.blocks;
}

at::AnyElement ChatTranscriptView::render(at::Window &window, at::Context<ChatTranscriptView> &)
{
    m_parts.clear();
    // (The pictures the last two frames drew stay held: the cache evicts none of them.)
    m_heldBefore = std::exchange(m_held, {});
    m_rowWidth = std::max(0.0f, window.viewportSize().width - 2 * m_look.sideMargin());
    m_links.clear();
    m_texts.clear();
    m_hosted.clear();
    // (Its rows may come later — the model reads the page after it opened: the end kept for them.)
    if (!m_opened) {
        m_rows.list().scrollToEnd();
        m_opened = true;
    }
    ChatTranscriptView *self = this;
    const at::EntityId id = m_id;
    const float edge = m_look.tokens.space3;
    const float lastGap = m_look.tokens.space3 - m_look.tokens.space2;
    return at::div()
            .id(u"chat")
            .sizeFull()
            .flexCol()
            .bg(m_look.background)
            // (The day, the time, the captions in the UI's font, as ChatView's BText; the bubbles
            // set the editor's.)
            .when(!m_look.tokens.fontUi.empty(),
                  [this](at::Div &&d) { return std::move(d).fontFamily(m_look.tokens.fontUi); })
            .trackFocus(m_focus)
            .onKeyDown([id](const at::KeyDownEvent &e, at::Window &w, at::App &a) {
                a.updateEntity<ChatTranscriptView>(id, [&](ChatTranscriptView &v, at::Context<ChatTranscriptView> &c) {
                    if (v.keyDown(e, a, c))
                        w.stopPropagation();
                });
            })
            // The pressed mouse moving over the messages: the selection follows it; released, a
            // press that did not move clears it.
            .onMouseMove([id](const at::MouseMoveEvent &e, at::Window &, at::App &a) {
                if (e.pointer != at::PointerKind::Mouse || e.pressedButton != at::MouseButton::Left)
                    return;
                a.updateEntity<ChatTranscriptView>(
                        id, [&](ChatTranscriptView &v, at::Context<ChatTranscriptView> &c) { v.drag(e.position, c); });
            })
            .onMouseUp(at::MouseButton::Left,
                       [id](const at::MouseUpEvent &, at::Window &, at::App &a) {
                           a.updateEntity<ChatTranscriptView>(
                                   id, [](ChatTranscriptView &v, at::Context<ChatTranscriptView> &c) { v.release(c); });
                       })
            .child(at::list(u"messages", m_rows.heights(),
                            [self](std::size_t row, at::Window &, at::App &) -> at::AnyElement {
                                return self->renderRow(row);
                            })
                           .trackScroll(m_rows.list())
                           .header([edge](at::Window &, at::App &) -> at::AnyElement { return at::div().h(edge); })
                           .footer([self, lastGap](at::Window &, at::App &) -> at::AnyElement {
                               return self->footer(lastGap);
                           })
                           .ariaLabel(u"Messages")
                           .flex1());
}

// Under the last message: the room the QML footer takes (AtramentView puts it on the part, as wide
// as a message's row), then the list's last gap.
at::AnyElement ChatTranscriptView::footer(float lastGap)
{
    return at::div()
            .flexCol()
            .px(m_look.sideMargin())
            .child(at::div().relative().h(m_footerHeight).child(m_parts.tracker(-1, Part::Footer, false)))
            .child(at::div().h(std::max(0.0f, lastGap)));
}

// A part of a message still QML: a box of the size its item told, recorded where the frame laid it
// out (AtramentView puts the item there); for screen readers none (the item's nodes are Qt Quick's).
at::AnyElement ChatTranscriptView::hostedBox(int row, int number, const QString &part, float width)
{
    ChatTranscriptView *self = this;
    return at::div()
            .relative()
            .w(std::max(0.0f, width))
            .h(partSize(number, part).height)
            .ariaHidden()
            .child(at::canvas({})
                           .onPrepaint([self, row, number, part](at::Rect b, at::Window &, at::App &) {
                               self->m_hosted.push_back({row, number, part, b});
                           })
                           .absolute()
                           .inset(0));
}

at::Size ChatTranscriptView::partSize(int number, const QString &part) const
{
    const auto it = m_partSizes.find({number, part});
    return it != m_partSizes.end() ? it->second : at::Size{};
}

void ChatTranscriptView::setPartSize(int number, const QString &part, at::Size size,
                                     at::Context<ChatTranscriptView> &cx)
{
    m_partSizes[{number, part}] = size;
    cx.notify();
}

void ChatTranscriptView::setFooterHeight(float height, at::Context<ChatTranscriptView> &cx)
{
    m_footerHeight = height; // (told when it changes: AtramentView's heightChanged)
    cx.notify();
}

// A message's row (ChatView.qml's delegate): its day, the "not sent" rule, a flagged answer's line,
// a sub-conversation's header, the bubble (not while folded), the time.
at::AnyElement ChatTranscriptView::renderRow(std::size_t index)
{
    const int row = int(index);
    const Message m = messageAt(row);
    m_linkTracked = false;
    const bool folded = !m.flag.isEmpty() && !m.revealed;
    at::Div column =
            at::div().flexCol().gap(m_look.tokens.space1).px(m_look.sideMargin()).pb(m_look.tokens.space2).relative();
    if (!m.day.isEmpty())
        std::move(column).child(dayHeader(row, m));
    if (m.firstSent)
        std::move(column).child(notSentRule());
    if (!m.flag.isEmpty())
        std::move(column).child(flaggedLine(row, m));
    if (!m.wakeFrom.isEmpty())
        std::move(column).child(wakeHeader(row, m));
    // (An AI message's work log, ChatActivity, above its bubble: hosted, as tall as its item.)
    if (!m.mine)
        std::move(column).child(hostedBox(row, m.number, u"worklog"_s, std::min(m_rowWidth, m_look.workLogMaxWidth)));
    if (!folded)
        std::move(column).child(bubble(row, m));
    if (!m.time.isEmpty())
        std::move(column).child(timeLine(row, m));
    return std::move(column).child(m_parts.tracker(row, Part::Row, true));
}

// The day, above its first message: centred, faint, semibold.
at::AnyElement ChatTranscriptView::dayHeader(int row, const Message &m)
{
    return at::div()
            .relative()
            .flexCol() // (the text as wide as the row: centred in it)
            .pt(row > 0 ? m_look.tokens.space2 : 0)
            .pb(m_look.tokens.space1)
            .textCenter()
            .textSize(m_look.tokens.textXs)
            .fontSemibold()
            .textColor(m_look.faint)
            .role(at::Role::Heading)
            .child(at::text(u16View(m.day)))
            .child(m_parts.tracker(row, Part::Day, false));
}

// The model does not get the messages above: the look's words between two lines.
at::AnyElement ChatTranscriptView::notSentRule() const
{
    const auto line = [this] { return at::div().flex1().h(m_look.hairline).bg(m_look.border); };
    return at::div()
            .flexRow()
            .itemsCenter()
            .gap(m_look.tokens.space2)
            .textSize(m_look.tokens.textXs)
            .textColor(m_look.muted)
            .child(line())
            .child(at::div()
                           .flexCol()
                           .maxW(m_look.notSentMaxWidth)
                           .textCenter()
                           .child(at::text(u16View(m_look.notSent))))
            .child(line());
}

// An icon and its words in the caption's size, muted.
at::AnyElement ChatTranscriptView::caption(const QString &icon, const QString &words) const
{
    return at::div()
            .flexRow()
            .itemsCenter()
            .gap(m_look.tokens.space1)
            .textSize(m_look.tokens.textXs)
            .textColor(m_look.muted)
            .child(editor::atr::iconElement(icon, m_look.tokens.iconSizeSm, m_look.muted))
            .child(at::text(u16View(words)));
}

// An answer the user reported or hid: a line in its place, Show opens it (Fold folds it again).
at::AnyElement ChatTranscriptView::flaggedLine(int row, const Message &m)
{
    const ChatTranscriptView *self = this;
    const bool reported = m.flag == u"reported";
    const bool revealed = m.revealed;
    const QString button = revealed ? chatWords("Fold") : chatWords("Show");
    const at::Color hover = m_look.hover;
    return at::div()
            .flexRow()
            .itemsCenter()
            .gap(m_look.tokens.space2)
            .pl(m_look.tokens.space3)
            .child(caption(reported ? u"flag"_s : u"eye-off"_s,
                           reported ? chatWords("Reported response") : chatWords("Hidden response")))
            .child(at::div()
                           .id(u"reveal")
                           .relative()
                           .role(at::Role::Button)
                           .px(m_look.tokens.space2)
                           .py(m_look.smallButtonPaddingY)
                           .rounded(m_look.tokens.radiusSm)
                           .textSize(m_look.tokens.textXs)
                           .fontMedium()
                           .textColor(m_look.page.text)
                           .cursorPointer()
                           .hover([hover](at::Style &s) { s.background = at::Background::solid(hover); })
                           .onClick([self, row, revealed](const at::ClickEvent &, at::Window &, at::App &) {
                               self->act(u"reveal"_s, {{u"row"_s, row}, {u"revealed"_s, !revealed}});
                           })
                           .child(at::text(u16View(button)))
                           .child(m_parts.tracker(row, Part::Reveal, false)));
}

// A sub-conversation's end woke the conversation: its name on the right, a click opens it.
at::AnyElement ChatTranscriptView::wakeHeader(int row, const Message &m)
{
    const ChatTranscriptView *self = this;
    const QString path = m.wakeFrom;
    return at::div().flexRow().justifyEnd().child(
            at::div()
                    .relative()
                    .role(at::Role::Link)
                    .fontSemibold()
                    .cursorPointer()
                    .onClick([self, path](const at::ClickEvent &, at::Window &, at::App &) {
                        self->act(u"open"_s, {{u"path"_s, path}});
                    })
                    .child(caption(u"corner-down-left"_s, chatWords("From a sub-conversation: %1").arg(m.wakeName)))
                    .child(m_parts.tracker(row, Part::Wake, false)));
}

// The bubble: the user's on the right on the accent, the AI's on the left framed (a search's match:
// the accent's frame), as wide as its text; not sent: faded. A right click (a touch's long press)
// asks for the message's menu.
at::AnyElement ChatTranscriptView::bubble(int row, const Message &m)
{
    at::Div body = withHandlers(bubbleFrame(m), row, m);
    if (!m.pictures.isEmpty())
        std::move(body).child(pictures(m));
    // (A message with drawings: its content ChatSegments', hosted, as wide as it is.)
    if (m.drawings) {
        const float widest = bubbleMax(m.mine) - 2 * m_look.tokens.space3;
        std::move(body).child(
                hostedBox(row, m.number, u"drawings"_s, std::min(partSize(m.number, u"drawings"_s).width, widest)));
    }
    const std::vector<ChatBlock> &blocks = m.drawings ? kNoBlocks : blocksOf(m);
    for (std::size_t i = 0; i < blocks.size(); ++i) {
        const float above = i == 0                 ? (m.pictures.isEmpty() ? 0 : m_look.tokens.space2)
                            : blocks[i - 1].spaced ? m_look.tokens.space2
                                                   : m_look.blockGap;
        std::move(body).child(at::div().flexCol().mt(above).child(block(row, int(i), blocks[i])));
    }
    return at::div()
            .flexRow()
            .when(m.mine, [](at::Div &&d) { return std::move(d).justifyEnd(); })
            .child(at::div()
                           .relative()
                           .flexCol()
                           .minW0()
                           .maxW(bubbleMax(m.mine))
                           .child(std::move(body))
                           .child(m_parts.tracker(row, Part::Bubble, false)));
}

// The bubble's ground, frame and text, named for screen readers by who wrote it and when; as wide as
// its text and its padding (ChatView's: the frame inside the box).
at::Div ChatTranscriptView::bubbleFrame(const Message &m) const
{
    const bool found = m_look.foundLine >= 0 && m.line == m_look.foundLine;
    const at::Color frame = found ? m_look.accent : m.mine ? at::Color{} : m_look.borderSubtle;
    const QString who = (m.mine ? chatWords("You") : chatWords("AI")) + (m.time.isEmpty() ? QString() : u' ' + m.time);
    return at::div()
            .relative()
            .flexCol()
            .minW(m_look.minTextWidth
                  + 2 * m_look.tokens.space3) // (ChatView's: 24 px of text at least, and the padding)
            .rounded(m_look.tokens.radiusXl)
            .bg(m.mine ? m_look.mine : m_look.theirs)
            // (The frame drawn over its edge, as ChatView's Rectangle's border: it takes no room.)
            .child(at::div()
                           .absolute()
                           .inset(0)
                           .rounded(m_look.tokens.radiusXl)
                           .border(found ? m_look.foundFrame : m_look.hairline)
                           .borderColor(frame))
            .px(m_look.tokens.space3)
            .py(m_look.tokens.space2 + 1)
            .opacity(m.sent ? 1 : m_look.notSentOpacity)
            .textSize(m_look.tokens.textBase)
            .lineHeight(m_look.lineHeight())
            .textColor(m_look.page.text)
            .fontFamily(m_look.page.bodyFamily)
            .cursorText()
            .role(at::Role::Group)
            .ariaLabel(u16View(who));
}

// A press of the mouse on the bubble begins a selection of its text; a right click (a touch's long
// press) asks for the message's menu with what it shows.
at::Div ChatTranscriptView::withHandlers(at::Div &&bubble, int row, const Message &m) const
{
    const ChatTranscriptView *self = this;
    const QString selected = m_selection.row == row ? selectedText() : QString();
    const QVariantMap menu{{u"row"_s, row},     {u"number"_s, m.number}, {u"line"_s, m.line},
                           {u"mine"_s, m.mine}, {u"flag"_s, m.flag},     {u"selected"_s, selected}};
    const at::EntityId id = m_id;
    std::move(bubble).onMouseDown(
            at::MouseButton::Left, [id, row](const at::MouseDownEvent &e, at::Window &w, at::App &a) {
                if (e.pointer != at::PointerKind::Mouse)
                    return;
                a.updateEntity<ChatTranscriptView>(id, [&](ChatTranscriptView &v, at::Context<ChatTranscriptView> &) {
                    v.press(row, e.position, w);
                });
            });
    // (On the button's release, as ChatView's TapHandler: a menu opened on the press would take
    // the release as a click on its item there.)
    std::move(bubble).onMouseUp(at::MouseButton::Right,
                                [self, menu](const at::MouseUpEvent &e, at::Window &w, at::App &) {
                                    self->act(u"menu"_s, withPointer(menu, e.position));
                                    w.stopPropagation();
                                });
    if (m_look.tokens.touch)
        std::move(bubble).onLongPress(
                [self, menu](at::Point p, at::Window &, at::App &) { self->act(u"menu"_s, withPointer(menu, p)); });
    return std::move(bubble);
}

// A message's pictures above its text (ChatView's Flow): one as wide as the bubble allows (280 px at
// most), several two to a line.
at::AnyElement ChatTranscriptView::pictures(const Message &m)
{
    const float width = std::min(bubbleMax(m.mine) - 2 * m_look.tokens.space3, m_look.picturesMaxWidth);
    const float each = m.pictures.size() == 1 ? width : (width - m_look.tokens.space1) / 2;
    at::Div flow = at::div().flexRow().flexWrap().gap(m_look.tokens.space1).w(width);
    for (qsizetype i = 0; i < m.pictures.size(); ++i)
        std::move(flow).child(picture(m.picturePaths.value(i), m.pictures.at(i), each));
    return std::move(flow);
}

// A picture `width` px wide, as tall as its shape allows up to ¾ of its width (¾ until its shape is
// read), cropped to fill; the sunken ground while it is decoded. A click asks to open it.
at::AnyElement ChatTranscriptView::picture(const QString &path, const QUrl &url, float width)
{
    const ChatTranscriptView *self = this;
    ChatTranscriptView *held = this;
    const QString key = path.isEmpty() ? url.toString() : path;
    const QSize natural = m_pictures->peek(key).natural;
    const float shape = natural.isEmpty() ? m_look.pictureMaxShape : float(natural.height()) / float(natural.width());
    const at::Color ground = m_look.sunken;
    return at::div()
            .w(width)
            .h(width * std::min(shape, m_look.pictureMaxShape))
            .role(at::Role::Image)
            .ariaLabel(u16View(chatWords("Picture %1").arg(path)))
            .cursorPointer()
            .onClick([self, path](const at::ClickEvent &, at::Window &, at::App &) {
                self->act(u"picture"_s, {{u"path"_s, path}});
            })
            .child(at::canvas([held, key, url, ground](at::Rect b, at::Window &w, at::App &) {
                       const editor::atr::PictureCache::Result p = held->m_pictures->picture(
                               key, url, editor::atr::PictureCache::sideFor(b.width(), b.height(), w.scaleFactor()));
                       if (!p.image) {
                           w.paintQuad(b, at::Background::solid(ground), {}, {}, {});
                           return;
                       }
                       held->m_held.push_back(p.image);
                       w.pushContentMask(b);
                       w.paintPicture(at::Img::fitRect({float(p.image->width), float(p.image->height)}, b,
                                                       at::ObjectFit::Cover),
                                      {}, p.image);
                       w.popContentMask();
                   }).sizeFull());
}

// When it was written: under the bubble, on its side.
at::AnyElement ChatTranscriptView::timeLine(int row, const Message &m)
{
    return at::div()
            .relative()
            .flexCol()
            .role(at::Role::Text)
            .when(m.mine, [this](at::Div &&d) { return std::move(d).textRight().pr(m_look.tokens.space3); })
            .when(!m.mine, [this](at::Div &&d) { return std::move(d).pl(m_look.tokens.space3); })
            .textSize(m_look.tokens.textXs)
            .textColor(m_look.faint)
            .child(at::text(u16View(m.time)))
            .child(m_parts.tracker(row, Part::Time, false));
}

at::AnyElement ChatTranscriptView::block(int row, int index, const ChatBlock &b)
{
    switch (b.kind) {
    case ChatBlockKind::Heading: {
        const float scale = headingScale(b.level);
        return at::div()
                .textSize(m_look.tokens.textBase * scale)
                .lineHeight(m_look.lineHeight() * scale)
                .fontSemibold()
                .role(at::Role::Heading)
                .child(richText(row, index, b.text));
    }
    case ChatBlockKind::ListItem: return listItem(row, index, b);
    case ChatBlockKind::Quote: return quote(row, index, b);
    case ChatBlockKind::Code: return codeBlock(row, index, b);
    case ChatBlockKind::Rule: return at::div().h(m_look.hairline).my(m_look.tokens.space1).bg(m_look.border);
    case ChatBlockKind::Table: return table(row, b.table);
    case ChatBlockKind::Paragraph: break;
    }
    return richText(row, index, b.text);
}

// A list item: in by its depth, its bullet or number in a column of its own (a task: its box in the
// text instead), its text beside it.
at::AnyElement ChatTranscriptView::listItem(int row, int index, const ChatBlock &b)
{
    at::Div item = at::div().flexRow().gap(m_look.listGap).pl(float(b.depth) * m_look.listIndent);
    if (!b.marker.isEmpty())
        std::move(item).child(
                at::div().minW(m_look.markerWidth).textColor(m_look.muted).child(at::text(u16View(b.marker))));
    return std::move(item).child(at::div().flex1().minW0().child(richText(row, index, b.text)));
}

// A quote (a callout too): a bar on its left, its text muted.
at::AnyElement ChatTranscriptView::quote(int row, int index, const ChatBlock &b)
{
    return at::div()
            .borderL(m_look.quoteBar)
            .borderColor(m_look.border)
            .pl(m_look.quoteIndent)
            .textColor(m_look.muted)
            .child(richText(row, index, b.text));
}

// A text of a message: its runs as the editor draws them, its links asking to be followed (a
// task's box is no link here); the row's first link kept (a self-test clicks there).
at::AnyElement ChatTranscriptView::richText(int row, int index, const markdown::RenderedText &rt)
{
    const ChatTranscriptView *self = this;
    std::vector<at::TextSpan> spans = editor::atr::renderedSpans(rt, m_look.page);
    const std::vector<at::TextSpan> selected = selectionSpans(row, index, int(rt.text.size()));
    spans.insert(spans.end(), selected.begin(), selected.end());
    at::Text text = at::text(u16View(rt.text)).spans(spans);
    // (One handle a text: the block's when it is selectable; the first link's place shares it.)
    at::TextLayoutHandle layout;
    bool tracked = false;
    if (index >= 0) {
        DrawnText &drawn = m_texts[{row, index}];
        drawn.length = int(rt.text.size());
        layout = drawn.layout;
        tracked = true;
    }
    for (const editor::atr::RenderedLink &l : editor::atr::renderedLinks(rt)) {
        if (l.href.startsWith(u"task:"))
            continue;
        const QString href = l.href;
        // (A click on a link is a click: the selection goes.)
        std::move(text).link(l.range, [self, href, row](const at::ClickEvent &, at::Window &, at::App &a) {
            a.updateEntity<ChatTranscriptView>(
                    self->m_id, [](ChatTranscriptView &v, at::Context<ChatTranscriptView> &c) { v.clearSelection(c); });
            self->act(u"link"_s, {{u"href"_s, href}, {u"row"_s, row}});
        });
        if (!m_linkTracked) {
            m_links[row] = {layout, l.range};
            tracked = true;
            m_linkTracked = true;
        }
    }
    if (tracked)
        std::move(text).trackLayout(layout);
    return std::move(text);
}

// The selected part of a block's text on the selection's ground (none: nothing selected there).
std::vector<at::TextSpan> ChatTranscriptView::selectionSpans(int row, int index, int length) const
{
    const std::optional<at::Range> r = m_selection.rangeIn(row, index, length);
    if (!r)
        return {};
    at::TextStyleRefinement ground;
    ground.background = at::TextBackground{m_look.selection};
    return {at::TextSpan{*r, ground}};
}

// A code block: its lines in the mono font on the sunken ground.
at::AnyElement ChatTranscriptView::codeBlock(int row, int index, const ChatBlock &b)
{
    DrawnText &drawn = m_texts[{row, index}];
    drawn.length = int(b.code.size());
    return at::div()
            .bg(m_look.sunken)
            .rounded(m_look.tokens.radiusSm)
            .px(m_look.tokens.space2)
            .py(m_look.codePaddingY)
            .fontFamily(m_look.page.codeFamily)
            .textSize(m_look.tokens.textSm)
            .lineHeight(m_look.tokens.textSm * m_look.codeLineFactor)
            .role(at::Role::Text)
            .child(at::text(u16View(b.code)).spans(selectionSpans(row, index, drawn.length)).trackLayout(drawn.layout));
}

// A table: its header on the sunken ground, its rows under hairlines; each column its share of the
// width (chatblocks.h's weights), its cells aligned as the delimiter row says.
at::AnyElement ChatTranscriptView::table(int row, const ChatTable &t)
{
    const auto cellOf = [this, &t, row](std::size_t c, const markdown::RenderedText &text, at::Role role) {
        return aligned(at::div()
                               .flexCol()
                               .flexBasis(at::Length::px(0))
                               .flexGrow(float(t.weights[c]))
                               .minW0()
                               .px(m_look.tokens.space2)
                               .py(m_look.cellPaddingY)
                               .when(c > 0,
                                     [this](at::Div &&d) {
                                         return std::move(d).borderL(m_look.hairline).borderColor(m_look.borderSubtle);
                                     })
                               .role(role),
                       t.aligns[c])
                .child(richText(row, -1, text));
    };
    at::Div grid = at::div()
                           .flexCol()
                           .border(m_look.hairline)
                           .borderColor(m_look.borderSubtle)
                           .rounded(m_look.tokens.radiusSm)
                           .overflowHidden()
                           .textSize(m_look.tokens.textSm)
                           .lineHeight(m_look.tokens.textSm * m_look.codeLineFactor)
                           .role(at::Role::Table);
    at::Div header = at::div().flexRow().bg(m_look.sunken).fontSemibold().role(at::Role::Row);
    for (std::size_t c = 0; c < t.header.size(); ++c)
        std::move(header).child(cellOf(c, t.header[c], at::Role::ColumnHeader));
    std::move(grid).child(std::move(header));
    for (const std::vector<markdown::RenderedText> &cells : t.rows) {
        at::Div line =
                at::div().flexRow().borderT(m_look.hairline).borderColor(m_look.borderSubtle).role(at::Role::Row);
        for (std::size_t c = 0; c < cells.size(); ++c)
            std::move(line).child(cellOf(c, cells[c], at::Role::Cell));
        std::move(grid).child(std::move(line));
    }
    return std::move(grid);
}

QString ChatTranscriptView::selectedText() const
{
    if (!m_selection.active() || !m_model || m_selection.row >= m_model->rowCount())
        return {};
    const auto parsed = m_parsed.find(messageAt(m_selection.row).number);
    return parsed == m_parsed.end() ? QString()
                                    : chatSelectedText(parsed->second.blocks, m_selection.anchor, m_selection.focus);
}

ChatTextPlace ChatTranscriptView::placeAt(int row, at::Point at) const
{
    ChatTextPlace best;
    float nearest = std::numeric_limits<float>::max();
    for (auto it = m_texts.lower_bound({row, 0}); it != m_texts.end() && it->first.first == row; ++it) {
        const at::Rect b = it->second.layout.bounds();
        const float distance = at.y < b.top() ? b.top() - at.y : at.y > b.bottom() ? at.y - b.bottom() : 0;
        if (distance >= nearest)
            continue;
        nearest = distance;
        const int offset = at.y < b.top()      ? 0
                           : at.y > b.bottom() ? it->second.length
                                               : it->second.layout.offsetAt(at).value_or(0);
        best = {it->first.second, offset};
    }
    return best;
}

// A press on a message's text: the selection's anchor there (the view takes the keyboard).
void ChatTranscriptView::press(int row, at::Point at, at::Window &window)
{
    m_press = {row, placeAt(row, at), at, false};
    m_focus.focus(window);
}

// The pressed mouse moved: past the slop, the selection from the press to the pointer.
void ChatTranscriptView::drag(at::Point at, at::Context<ChatTranscriptView> &cx)
{
    constexpr float kSlop = 4;
    if (m_press.row < 0
        || (!m_press.moved && std::abs(at.x - m_press.at.x) < kSlop && std::abs(at.y - m_press.at.y) < kSlop))
        return;
    m_press.moved = true;
    m_selection = {m_press.row, m_press.place, placeAt(m_press.row, at)};
    cx.notify();
}

// Released: a press that did not move is a click — the selection goes.
void ChatTranscriptView::release(at::Context<ChatTranscriptView> &cx)
{
    const bool click = m_press.row >= 0 && !m_press.moved;
    m_press.row = -1;
    if (click)
        clearSelection(cx);
}

void ChatTranscriptView::clearSelection(at::Context<ChatTranscriptView> &cx)
{
    if (m_selection.row < 0)
        return;
    m_selection = {};
    cx.notify();
}

// Ctrl+C copies the selection, Esc clears it.
bool ChatTranscriptView::keyDown(const at::KeyDownEvent &e, at::App &app, at::Context<ChatTranscriptView> &cx)
{
    if (!m_selection.active())
        return false;
    const at::Keystroke &k = e.keystroke;
    if ((k.modifiers.control || k.modifiers.platform) && k.key == u"c") {
        app.writeToClipboard(u16View(selectedText()));
        return true;
    }
    if (k.key != u"escape")
        return false;
    clearSelection(cx);
    return true;
}

// How much of the row a bubble takes at most (ChatView's maxWidth): its share of the row, at most
// the bubble's maximum.
float ChatTranscriptView::bubbleMax(bool mine) const
{
    return std::min(m_rowWidth * (mine ? m_look.mineShare : m_look.theirsShare), m_look.bubbleMaxWidth);
}

// A heading's size and line height by its level, over the text's.
float ChatTranscriptView::headingScale(int level) const
{
    return m_look.headingScales[std::size_t(std::clamp(level, 1, 6) - 1)];
}

void ChatTranscriptView::act(const QString &action, const QVariantMap &args) const
{
    if (onAction)
        onAction(action, args);
}

} // namespace brulion::views::atr
