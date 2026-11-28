#include "pdftextlayer.h"

namespace brulion::pdfview {

QList<pdfoutline::PageText> textLayerOf(const QList<std::pair<int, attachments::Page>> &pages)
{
    QList<pdfoutline::PageText> out;
    for (const auto &[number, page] : pages) {
        if (page.source != attachments::PageSource::Ocr)
            continue;
        pdfoutline::PageText text{number, {}};
        for (const attachments::Word &w : page.words) {
            if (w.length > 0 && w.start >= 0 && w.start + w.length <= page.text.size())
                text.words.append({page.text.mid(w.start, w.length), w.box});
        }
        if (!text.words.isEmpty())
            out.append(text);
    }
    return out;
}

} // namespace brulion::pdfview
