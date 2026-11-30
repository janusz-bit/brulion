#include "chatblocks.h"

#include "markdown/blockdocument.h"
#include "markdown/inlinerenderer.h"

#include <QRegularExpression>
#include <QStringList>

#include <algorithm>
#include <optional>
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

// A table's cells rendered, each column's share of the width (its longest cell's characters).
ChatTable tableOf(const QString &body, const markdown::InlineRenderer &renderer)
{
    ChatTable t;
    const std::optional<calc::TableModel> model = calc::parseTable(body);
    if (!model)
        return t;
    const auto cell = [&renderer](const QString &text) { return renderer.renderBlockRuns(text, BlockKind::Paragraph); };
    t.aligns.assign(model->aligns.cbegin(), model->aligns.cend());
    for (const QString &h : model->header)
        t.header.push_back(cell(h));
    for (const QStringList &row : model->rows) {
        std::vector<markdown::RenderedText> &cells = t.rows.emplace_back();
        for (const QString &c : row)
            cells.push_back(cell(c));
    }
    for (std::size_t c = 0; c < t.header.size(); ++c) {
        qsizetype longest = t.header[c].text.size();
        for (const std::vector<markdown::RenderedText> &row : t.rows)
            longest = std::max(longest, row[c].text.size());
        t.weights.push_back(int(std::clamp<qsizetype>(longest, 4, 40)));
    }
    return t;
}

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
            block.table = tableOf(b.body, renderer);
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
