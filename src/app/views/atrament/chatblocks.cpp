#include "chatblocks.h"

#include "markdown/blockdocument.h"
#include "markdown/inlinerenderer.h"

#include <QRegularExpression>
#include <QStringList>

#include <utility>

using namespace Qt::StringLiterals;

namespace brulion::views::atr {

namespace {

// A list item's marker: its number as written ("3." "3)"), else a bullet; a task's none (its box).
QString markerOf(const markdown::BlockEntry &b)
{
    if (b.taskStatus)
        return {};
    static const QRegularExpression ordered(u"^\\s*(\\d{1,9}[.)])"_s);
    const QRegularExpressionMatch number = ordered.match(b.prefix);
    return number.hasMatch() ? number.captured(1) : u"•"_s;
}

// How each kind of the page's blocks is drawn in a message (a callout as a quote, HTML and
// frontmatter as code).
constexpr std::pair<BlockKind, ChatBlockKind> kKinds[] = {
        {BlockKind::Heading, ChatBlockKind::Heading}, {BlockKind::ListItem, ChatBlockKind::ListItem},
        {BlockKind::Quote, ChatBlockKind::Quote},     {BlockKind::Callout, ChatBlockKind::Quote},
        {BlockKind::Code, ChatBlockKind::Code},       {BlockKind::Html, ChatBlockKind::Code},
        {BlockKind::Frontmatter, ChatBlockKind::Code}, {BlockKind::Rule, ChatBlockKind::Rule},
        {BlockKind::Table, ChatBlockKind::Table}};

ChatBlockKind kindOf(BlockKind kind)
{
    for (const auto &[page, chat] : kKinds)
        if (page == kind)
            return chat;
    return ChatBlockKind::Paragraph;
}

} // namespace

std::vector<ChatBlock> chatBlocks(const QString &markdown, const markdown::RenderContext &context)
{
    const markdown::BlockDocument doc(markdown);
    const markdown::InlineRenderer renderer(context);
    std::vector<ChatBlock> out;
    for (int i = 0; i < doc.count(); ++i) {
        const markdown::BlockEntry &b = doc.at(i);
        ChatBlock block;
        block.kind = kindOf(b.kind);
        block.spaced = b.trailing.contains(u'\n');
        if (block.kind == ChatBlockKind::Code) {
            block.lang = b.lang;
            block.code = b.kind == BlockKind::Code ? markdown::fencedCode(b.body) : b.body;
        } else if (block.kind == ChatBlockKind::Table) {
            block.code = b.body;
        } else if (block.kind != ChatBlockKind::Rule) {
            block.text = renderer.renderBlockRuns(b.body, b.kind);
            block.level = b.headingLevel;
            block.depth = b.depth;
            block.task = b.taskStatus;
            if (block.kind == ChatBlockKind::ListItem)
                block.marker = markerOf(b);
        }
        out.push_back(std::move(block));
    }
    return out;
}

} // namespace brulion::views::atr
