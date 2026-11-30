// ChatTranscriptView — the AI chat's messages drawn by Atrament (docs/ATRAMENT.md "The views in
// Atrament (M3)", step 11): ChatView.qml's `chatMessages` rows — a day's header above its first
// message, the "not sent" rule, a reported or hidden answer's line, a sub-conversation's header,
// the bubble with the message's blocks (chatblocks.h: paragraphs, headings, list items, quotes,
// code, rules, tables), the time under it — as a measured list over a ChatMessageModel's roles
// (`sender`, `markdown`, `messageHtml`, `line`, `time`, `day`, `sent`, `firstSent`, `flag`,
// `revealed`, `wakeFrom`, `wakeName`, `number`: any model with them is one — the tests'
// QStandardItemModel). The user's bubbles on the right on the accent, the AI's on the left framed,
// each as wide as its text (at most 82 % / 92 % of the row, 720 px); a message not sent faded. A
// message's blocks are parsed once, again only when its `markdown` or its rendering is another one
// (rows matched by `number`), with the model's RenderContext when it is a ChatMessageModel (links
// resolved in the notebook), else a plain one. The list starts at its end and stays there while
// messages come (the anchor kept once one scrolls up).
//
// The view does nothing itself; it asks through `onAction(action, args)`:
//
//   "link"   {href, row}      a click on a link of a message (a task's box is no link here)
//   "menu"   {row, number, line, mine, flag, selected, x, y}
//                             a right click on a bubble, a touch's long press: the message's menu
//   "reveal" {row, revealed}  Show / Fold on a reported or hidden answer's line
//   "open"   {path}           a click on a sub-conversation's header
//   "picture" {path}          a click on a message's picture (its vault path)
//
// A drag over a message's text selects it (within the message, across its blocks); Ctrl+C copies
// it, Esc and a click clear it; the menu's args carry it as `selected`.
//
// showRow(row) puts a message in the middle (a search's match); `foundLine` in the look frames the
// message at that line of the page in the accent. For screen readers a list of messages, each a
// group named by who wrote it and when ("You 10:00"), its blocks' text, links and tables inside.
#pragma once

#include "chatblocks.h"
#include "lookmap.h"
#include "modelrows.h"
#include "partrecorder.h"
#include "renderedspans.h"
#include "ui/atrament.h"

#include <QAbstractItemModel>
#include <QList>
#include <QPointer>
#include <QString>
#include <QStringList>
#include <QUrl>
#include <QVariantMap>

#include <array>
#include <functional>
#include <map>
#include <memory>
#include <optional>
#include <string>
#include <unordered_map>
#include <utility>
#include <vector>

namespace brulion::markdown {
struct RenderContext;
}
namespace brulion::editor::atr {
class PictureCache;
}

namespace brulion::views::atr {

// A place in a message's text: a block's index among its blocks (chatblocks.h) and a UTF-16 offset
// in that block's text.
struct ChatTextPlace {
    int block = 0;
    int offset = 0;
    auto operator<=>(const ChatTextPlace &) const = default;
};

// A selection inside one message (its row; −1: none) between two places, either way round.
struct ChatSelection {
    int row = -1;
    ChatTextPlace anchor, focus;
    bool active() const { return row >= 0 && anchor != focus; }
    // The selected part of block `block` (its text `length` long) of message `inRow`; none: nothing
    // of it is selected.
    std::optional<atrament::Range> rangeIn(int inRow, int block, int length) const;
};

// The text of `blocks` between two places, either way round: paragraphs', headings', items' and
// quotes' rendered text and code's lines (a table or a rule adds nothing), no-break spaces as
// spaces, blocks joined by new lines. Pure (the view's copy, the tests').
QString chatSelectedText(const std::vector<ChatBlock> &blocks, ChatTextPlace a, ChatTextPlace b);

// ChatView.qml's look: the theme's tokens (its `theme` map: lookmap.h ThemeTokens), the chat's
// colour roles (Theme's), and its own sizes by name with today's values — the design names them by
// these keys; no size is a number in the view's code (docs/ATRAMENT.md "Looks from the theme's
// tokens").
struct ChatLook {
    ThemeTokens tokens;
    editor::atr::PagePalette page;                          // the messages' text (its families the tokens')
    atrament::Color background = atrament::rgb(0xffffff);   // Theme.bg
    atrament::Color muted = atrament::rgb(0x6e7781);        // Theme.fgMuted: a flagged line, list markers
    atrament::Color faint = atrament::rgb(0x8c959f);        // Theme.fgFaint: the day, the time
    atrament::Color accent = atrament::rgb(0x3b5bdb);       // Theme.accent: a search's match framed
    atrament::Color mine = atrament::rgba(0x3b5bdb1f);      // Theme.accentBg: the user's bubbles
    atrament::Color theirs = atrament::rgb(0xffffff);       // Theme.bgElevated: the AI's
    atrament::Color borderSubtle = atrament::rgb(0xeaeef2); // Theme.borderSubtle: the AI's frame, a table's lines
    atrament::Color border = atrament::rgb(0xd0d7de);       // Theme.border: the "not sent" rule, a quote's bar
    atrament::Color sunken = atrament::rgb(0xf0f2f4);       // Theme.bgSunken: code, a table's header
    atrament::Color hover = atrament::rgba(0x8c959f1f);     // Theme.bgHover: Show / Fold under the pointer
    atrament::Color selection = atrament::rgba(0x3b5bdb59); // Theme.selection: selected text's ground
    // The chat's own sizes (ChatView's today).
    float lineHeightFactor = 1.45f;               // a message's lines: textBase × this
    float mineShare = 0.82f, theirsShare = 0.92f; // of the row a bubble takes at most
    float bubbleMaxWidth = 720;
    float minTextWidth = 24;                              // a bubble's text at least (an empty message's)
    float picturesMaxWidth = 280;                         // a message's pictures together
    float pictureMaxShape = 0.75f;                        // a picture's height at most this of its width
    float workLogMaxWidth = 640;                          // an answer's work log at most
    float notSentMaxWidth = 560;                          // the "not sent" rule's words
    float blockGap = 2;                                   // between blocks no blank line parts
    float listGap = 6, listIndent = 18, markerWidth = 14; // a list item's marker column, a level's indent
    float quoteIndent = 0; // a quote's text in from the bubble's (ChatView's shows it as a paragraph)
    float codePaddingY = 6, codeLineFactor = 1.45f, cellPaddingY = 4;
    float hairline = 1;                                              // rules, a table's lines, a bubble's frame
    float foundFrame = 2;                                            // a search's match's frame
    float smallButtonPaddingY = 2;                                   // Show / Fold
    float notSentOpacity = 0.6f;                                     // a message not sent
    std::array<float, 6> headingScales{1.4f, 1.25f, 1.12f, 1, 1, 1}; // a heading's size by its level
    QString notSent;      // the words between the "not sent" rule's lines (the QML's: a plural, who answers)
    int foundLine = -1;   // a search's match: the message at this line of the page framed (−1: none)
    QString conversation; // its page: another one is shown from its end

    float lineHeight() const { return ThemeTokens::lineHeightPx(tokens.textBase, lineHeightFactor); }
    float sideMargin() const { return tokens.narrow ? tokens.space3 : tokens.space5; } // ChatView's list margins
    // From AtramentView.viewLook: `theme` (the tokens), the colours by name, the chat's sizes by
    // their names, text / muted / link / codeBackground the text's palette, notSent, foundLine,
    // conversation.
    static ChatLook fromMap(const QVariantMap &look);
};

class ChatTranscriptView {
public:
    using Look = ChatLook;
    // A drawn row's parts: the row, the bubble, its first link, the day, a flagged line's Show /
    // Fold, a sub-conversation's header, the time.
    enum class Part { Row, Bubble, Link, Day, Reveal, Wake, Time, Footer };
    static Part partNamed(const QString &name);

    ChatTranscriptView(atrament::Context<ChatTranscriptView> &cx, QAbstractItemModel *model);
    ~ChatTranscriptView();
    ChatTranscriptView(const ChatTranscriptView &) = delete;
    ChatTranscriptView &operator=(const ChatTranscriptView &) = delete;

    atrament::AnyElement render(atrament::Window &window, atrament::Context<ChatTranscriptView> &cx);
    void setLook(ChatLook look, atrament::Context<ChatTranscriptView> &cx);
    // The QML footer's height (AtramentView's `footer` item: ChatView's turn, live answer, cards):
    // room for it under the last message, its place the part "footer" of row −1.
    void setFooterHeight(float height, atrament::Context<ChatTranscriptView> &cx);
    const ChatLook &look() const { return m_look; }

    std::function<void(const QString &action, const QVariantMap &args)> onAction;

    void showRow(int row, atrament::Context<ChatTranscriptView> &cx);
    void revealRow(int row, atrament::Context<ChatTranscriptView> &cx);
    int currentRow() const { return -1; }
    std::optional<atrament::Rect> partBounds(int row, Part part) const;
    // The rows the last frame drew; how often a message's blocks were parsed (a test's: a row's
    // time changed parses nothing again).
    int drawnRows() const { return m_parts.rows(); }
    // A part of a message still QML (docs/ATRAMENT.md step 11): its row and number, its kind
    // ("worklog": every AI message's, above its bubble; "drawings": the bubble's content when the
    // message has the model's `segments`), where the last frame laid it out. AtramentView puts an
    // item of its `delegate` there and tells its size back.
    struct HostedPart {
        int row = -1;
        int number = 0;
        QString part;
        atrament::Rect bounds;
    };
    const std::vector<HostedPart> &hostedParts() const { return m_hosted; }
    // The item's size of a message's part (the drawings' width: their natural one); 0: no room.
    void setPartSize(int number, const QString &part, atrament::Size size, atrament::Context<ChatTranscriptView> &cx);
    // The selected text (chatSelectedText of the selected message; "" none).
    QString selectedText() const;
    int parses() const { return m_parses; }

private:
    // A message's roles, read where the row is drawn.
    struct Message {
        bool mine = false;
        QString markdown, html, time, day, flag, wakeFrom, wakeName;
        int line = -1, number = 0;
        bool sent = true, firstSent = false, revealed = false;
        QList<QUrl> pictures;     // shown above the text
        QStringList picturePaths; // theirs in the notebook (a click opens one)
        bool drawings = false;    // the model's segments: its content is ChatSegments'
    };
    // A message's blocks, kept by its number while its Markdown and rendering stay.
    struct Parsed {
        QString markdown, html;
        std::vector<ChatBlock> blocks;
    };
    // The first link a row drew: where its text was laid out and the link's range in it.
    struct DrawnLink {
        atrament::TextLayoutHandle layout;
        atrament::Range range;
    };
    // A text block the last frame laid out: where (its handle) and how long its text is.
    struct DrawnText {
        atrament::TextLayoutHandle layout;
        int length = 0;
    };
    // A press of the mouse on a message's text: its row (−1: none), where, whether it moved.
    struct Press {
        int row = -1;
        ChatTextPlace place;
        atrament::Point at;
        bool moved = false;
    };
    Message messageAt(int row) const;
    const std::vector<ChatBlock> &blocksOf(const Message &m);
    atrament::AnyElement renderRow(std::size_t row);
    atrament::AnyElement footer(float lastGap);
    atrament::AnyElement hostedBox(int row, int number, const QString &part, float width);
    float bubbleMax(bool mine) const;
    float headingScale(int level) const;
    atrament::Size partSize(int number, const QString &part) const;
    atrament::AnyElement dayHeader(int row, const Message &m);
    atrament::AnyElement notSentRule() const;
    atrament::AnyElement flaggedLine(int row, const Message &m);
    atrament::AnyElement wakeHeader(int row, const Message &m);
    atrament::AnyElement bubble(int row, const Message &m);
    atrament::Div bubbleFrame(const Message &m) const;
    atrament::Div withHandlers(atrament::Div &&bubble, int row, const Message &m) const;
    atrament::AnyElement timeLine(int row, const Message &m);
    atrament::AnyElement pictures(const Message &m);
    atrament::AnyElement picture(const QString &path, const QUrl &url, float width);
    atrament::AnyElement block(int row, int index, const ChatBlock &b);
    atrament::AnyElement listItem(int row, int index, const ChatBlock &b);
    atrament::AnyElement quote(int row, int index, const ChatBlock &b);
    // A block's text (`index` its place among the message's blocks; −1: not selectable, a cell's).
    atrament::AnyElement richText(int row, int index, const markdown::RenderedText &text);
    atrament::AnyElement codeBlock(int row, int index, const ChatBlock &b);
    std::vector<atrament::TextSpan> selectionSpans(int row, int index, int length) const;
    // Where a point of message `row` falls in its text: the block under it (else the nearest by y)
    // and the offset there (above a block: its start, below: its end).
    ChatTextPlace placeAt(int row, atrament::Point at) const;
    void press(int row, atrament::Point at, atrament::Window &window);
    void drag(atrament::Point at, atrament::Context<ChatTranscriptView> &cx);
    void release(atrament::Context<ChatTranscriptView> &cx);
    void clearSelection(atrament::Context<ChatTranscriptView> &cx);
    bool keyDown(const atrament::KeyDownEvent &e, atrament::App &app, atrament::Context<ChatTranscriptView> &cx);
    atrament::AnyElement table(int row, const ChatTable &t);
    atrament::AnyElement caption(const QString &icon, const QString &words) const;
    markdown::RenderContext context() const;
    void act(const QString &action, const QVariantMap &args) const;
    void rowsWent();

    atrament::EntityId m_id;
    QPointer<QAbstractItemModel> m_model;
    ChatLook m_look;
    ModelRows m_rows;
    bool m_opened = false; // shown at its end once it had rows
    float m_rowWidth = 0;  // the last frame's: a message's row inside the side margins
    float m_footerHeight = 0;
    std::map<std::pair<int, QString>, atrament::Size> m_partSizes; // by number and part, as told
    std::vector<HostedPart> m_hosted;                              // the last frame's
    int m_parses = 0;
    std::unordered_map<int, Parsed> m_parsed;
    std::unordered_map<int, DrawnLink> m_links; // by row, the last frame's
    std::map<std::pair<int, int>, DrawnText> m_texts; // by row and block, the last frame's
    ChatSelection m_selection;
    Press m_press;
    atrament::FocusHandle m_focus;
    bool m_linkTracked = false;                 // the row being drawn has its first link's
    PartRecorder<Part> m_parts;
    // The pictures' decoder (the editor's, shared), its listener, the pictures the last two frames drew.
    std::shared_ptr<editor::atr::PictureCache> m_pictures;
    int m_pictureListener = 0;
    std::vector<std::shared_ptr<const atrament::ImageData>> m_held, m_heldBefore;
};

} // namespace brulion::views::atr
