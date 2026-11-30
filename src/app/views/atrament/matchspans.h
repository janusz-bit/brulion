// A text with the characters a filter or a search matched (UTF-16 positions, as the models give
// them: SearchResultModel's titleMatches / excerptMatches, PageListModel's titleMatches) in a colour
// and bold — one span per run of adjacent positions; positions outside the text skipped.
#pragma once

#include "renderedspans.h"
#include "ui/atrament.h"

#include <QString>
#include <QVariantList>

namespace brulion::views::atr {

inline atrament::AnyElement matchedText(const QString &text, const QVariantList &positions, atrament::Color match,
                                        int maxLines)
{
    std::vector<atrament::TextSpan> spans;
    atrament::TextStyleRefinement marked;
    marked.color = match;
    marked.fontWeight = atrament::FontWeight{atrament::FontWeight::Bold};
    for (const QVariant &p : positions) {
        const int at = p.toInt();
        if (at < 0 || at >= text.size())
            continue;
        // (Adjacent positions grow the last span: one span per matched word.)
        if (!spans.empty() && spans.back().range.end == at)
            spans.back().range.end = at + 1;
        else
            spans.push_back({atrament::Range{at, at + 1}, marked});
    }
    return atrament::text(editor::atr::u16View(text)).spans(spans).maxLines(maxLines);
}

} // namespace brulion::views::atr
