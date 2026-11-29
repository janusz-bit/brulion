// The generated 1 000-block page of Atrament's page benchmarks (bench_atrament_page,
// bench_atrament_window) and the fonts they lay it out in: one generator, so the page every
// benchmark (and docs/GPUI-EVALUATION.md's GPUI prototype, which reads its export) draws is the
// same text.
#pragma once

#include "text/fonts.h"

#include <QString>
#include <QStringList>

#include <memory>
#include <string>

namespace brulion::bench {

// A page as people write them (no randomness: the same page everywhere): headings, nested list
// items, tasks, links, tags, emphasis, long wrapped items, Polish text.
inline QString atramentBenchPage(int blocks)
{
    using namespace Qt::StringLiterals;
    QStringList lines;
    for (int k = 0; k < blocks; ++k) {
        if (k % 50 == 0)
            lines << u"## Rozdział %1: zażółć gęślą jaźń"_s.arg(k / 50 + 1);
        else if (k % 9 == 4)
            lines << u"  - zagnieżdżony punkt %1: źdźbło trawy, `kod` i **gęś**"_s.arg(k);
        else if (k % 13 == 6)
            lines << u"- %1 Długi punkt, który zawija się na kilka linii: zażółć gęślą jaźń, pchnąć w tę łódź jeża "
                     "lub ośm skrzyń fig, a potem jeszcze raz to samo, bo tak się pisze notatki."_s.arg(k);
        else if (k % 7 == 3)
            lines << u"- [ ] Zadanie %1 do zrobienia z [[Stroną]] i #tagiem"_s.arg(k);
        else if (k % 11 == 5)
            lines << u"- [x] Zrobione %1 ~~dawno~~"_s.arg(k);
        else
            lines << u"- punkt %1 o [[Stronie %2]] i #tag%3, *kursywą* oraz ==ważne=="_s.arg(k).arg(k % 17).arg(k % 5);
    }
    return lines.join(u'\n') + u'\n';
}

// The UI fonts the page is laid out in (Brulion's bundled Inter, JetBrains Mono, the emoji font).
inline std::shared_ptr<atrament::FontCollection> atramentBenchFonts()
{
    static std::shared_ptr<atrament::FontCollection> fonts = [] {
        auto f = std::make_shared<atrament::FontCollection>();
        const std::string dir = BRULION_SOURCE_DIR "/assets/fonts/";
        for (const char *file : {"ui/BrulionInter-Regular.ttf", "ui/BrulionInter-Bold.ttf", "ui/BrulionInter-Italic.ttf",
                                 "ui/BrulionJetBrainsMono-Regular.ttf", "BrulionEmoji.ttf"})
            f->addFontFile(dir + file);
        f->setFallbackFamilies({u"Brulion Emoji", u"Brulion Inter"});
        return f;
    }();
    return fonts;
}

} // namespace brulion::bench
