// ChatBlocks — an AI chat message as Atrament draws it (docs/ATRAMENT.md "The views in Atrament
// (M3)", step 11): its Markdown read into blocks once, where it enters — a paragraph, a heading, a
// list item (its depth and marker, a task's status instead), a quote, a code block (its language,
// its lines without the fences), a rule, a table (its body, for tablelayout.h) — each text one
// markdown::RenderedText (the editor's InlineRenderer: drawn by renderedSpans, its links
// renderedLinks), and whether a blank line follows (more room below). Pure: the tests' and the
// transcript view's.
#pragma once

#include "markdown/renderedtext.h"
#include "types.h"

#include <QString>

#include <optional>
#include <vector>

namespace brulion::markdown {
struct RenderContext;
}

namespace brulion::views::atr {

enum class ChatBlockKind { Paragraph, Heading, ListItem, Quote, Code, Rule, Table };

struct ChatBlock {
    ChatBlockKind kind = ChatBlockKind::Paragraph;
    int level = 0;                  // a heading's (1–6)
    int depth = 0;                  // a list item's nesting
    QString marker;                 // a list item's "•" or its number as written ("3."); a task's: ""
    std::optional<TaskStatus> task; // a task item's box
    markdown::RenderedText text;    // what a paragraph, a heading, an item or a quote says
    QString code;                   // a code block's lines; a table's body
    QString lang;                   // a code block's language
    bool spaced = false;            // a blank line after it
};

std::vector<ChatBlock> chatBlocks(const QString &markdown, const markdown::RenderContext &context);

} // namespace brulion::views::atr
