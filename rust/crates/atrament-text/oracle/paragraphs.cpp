// The C++ oracle of atrament-rs's text (rust/crates/atrament-text): a corpus of paragraphs —
// Polish sentences with diacritics, numbers, punctuation, hyphens, URLs, emoji (the fallback
// face) — laid out by the C++ layoutParagraph with Brulion's bundled fonts at two widths. Writes
// the corpus and every line (start, end and next as UTF-16 offsets, width, baseline, height, the
// glyph count and the sum of the glyphs' x) to <out>/paragraphs.txt, and times the layouts (shaped
// and wrapped) and the rewraps (wrapped again without shaping), as the Rust example times its own;
// then HarfBuzz alone on the same runs as examples/harfrust_corpus.rs (runs of one face by the
// fonts' character maps, each shaped with the paragraph as context left out), for shaping's share.
// Built and run by oracle/run.sh; not part of the C++ build.
#include "text/fonts.h"
#include "text/textlayout.h"

#include <hb.h>

#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <string>
#include <vector>

using namespace brulion::atrament;

namespace {

std::u16string fromUtf8(const std::string &s)
{
    std::u16string out;
    for (std::size_t i = 0; i < s.size();) {
        const unsigned char c = s[i];
        char32_t cp;
        int n;
        if (c < 0x80) { cp = c; n = 1; }
        else if (c < 0xE0) { cp = c & 0x1F; n = 2; }
        else if (c < 0xF0) { cp = c & 0x0F; n = 3; }
        else { cp = c & 0x07; n = 4; }
        for (int k = 1; k < n; ++k)
            cp = (cp << 6) | (static_cast<unsigned char>(s[i + std::size_t(k)]) & 0x3F);
        i += std::size_t(n);
        if (cp >= 0x10000) {
            cp -= 0x10000;
            out += char16_t(0xD800 + (cp >> 10));
            out += char16_t(0xDC00 + (cp & 0x3FF));
        } else {
            out += char16_t(cp);
        }
    }
    return out;
}

struct Rng {
    std::uint32_t s = 0x2545F491u;
    int below(int n)
    {
        s = s * 1664525u + 1013904223u;
        return int((s >> 8) % std::uint32_t(n));
    }
};

const char *kWords[] = {"zażółć", "gęślą", "jaźń", "książka", "notatka", "dziennik", "przypomnienie", "Łódź",
                        "Gdańsk", "źdźbło", "się", "że", "który", "czwartek", "środa", "jutro", "o", "w", "i",
                        "na", "do", "zadanie", "spotkanie", "z", "projekt", "kalendarz", "ćwiczenie", "pięć",
                        "dwanaście", "wiadomość", "Brulion", "tekst", "akapit", "wiersz", "słowo", "edytor",
                        "biało-czerwona", "e-mail", "10.000", "1,5", "3/4", "14:30", "2026-12-04", "(nawias)",
                        "„cytat”", "przecinek,", "kropka.", "pytanie?", "wykrzyknik!", "—", "😀", "📅", "✅",
                        "🇵🇱", "👍🏽", "https://example.com/strona", "naprawdę-bardzo-długie-słowo-bez-spacji"};

std::string paragraph(Rng &r)
{
    const int words = 4 + r.below(40);
    std::string s;
    for (int i = 0; i < words; ++i) {
        if (i)
            s += ' ';
        s += kWords[r.below(int(std::size(kWords)))];
    }
    return s;
}

std::string escaped(const std::u16string &t, const std::string &utf8)
{
    (void)t;
    std::string out;
    for (const char c : utf8)
        out += c == '\n' ? std::string("\\n") : c == '\t' ? std::string("\\t") : std::string(1, c);
    return out;
}

} // namespace

int main(int argc, char **argv)
{
    if (argc < 3) {
        std::fprintf(stderr, "usage: %s <source dir> <out dir>\n", argv[0]);
        return 2;
    }
    const std::string fonts = std::string(argv[1]) + "/assets/fonts/";
    FontCollection collection;
    const FaceId inter = collection.addFontFile(fonts + "ui/BrulionInter-Regular.ttf").at(0);
    collection.addFontFile(fonts + "BrulionEmoji.ttf");
    collection.addFontFile(fonts + "BrulionMath.otf");
    collection.setFallbackFamilies({u"Brulion Emoji", u"Brulion Math"});

    Rng r;
    std::vector<std::string> corpus;
    for (int i = 0; i < 1000; ++i)
        corpus.push_back(paragraph(r));
    std::vector<std::u16string> texts;
    for (const std::string &s : corpus)
        texts.push_back(fromUtf8(s));

    const auto runsOf = [&](const std::u16string &t) {
        FontRun run;
        run.length = int(t.size());
        run.face = inter;
        run.fontSize = 15;
        return std::vector<FontRun>{run};
    };
    std::ofstream out(std::string(argv[2]) + "/paragraphs.txt");
    // The whole corpus first (C lines), then the lines of the first 200 paragraphs (P, W, L).
    for (const std::string &s : corpus)
        out << "C\t" << s << "\n";
    // Lines of the first 200 paragraphs at two widths, for the Rust layout to match.
    for (int i = 0; i < 200; ++i) {
        out << "P\t" << escaped(texts[std::size_t(i)], corpus[std::size_t(i)]) << "\n";
        const std::vector<FontRun> runs = runsOf(texts[std::size_t(i)]);
        for (const float width : {320.0f, 180.0f}) {
            ParagraphStyle style;
            style.wrapWidth = width;
            const TextLayout l = layoutParagraph(collection, texts[std::size_t(i)], runs, style);
            out << "W\t" << width << "\t" << l.size().width << "\t" << l.size().height << "\n";
            for (const TextLine &line : l.lines()) {
                float sumX = 0;
                for (std::uint32_t g = line.firstGlyph; g < line.firstGlyph + line.glyphCount; ++g)
                    sumX += l.glyphs()[g].position.x;
                out << "L\t" << line.start << "\t" << line.end << "\t" << line.next << "\t" << line.width << "\t"
                    << line.baseline << "\t" << line.height << "\t" << line.glyphCount << "\t" << sumX << "\n";
            }
        }
    }

    // The times, the best of ROUNDS (default 5) rounds of each part (PART: layout, rewrap or shape;
    // all three by default — one part at a time lets `perf stat` count its instructions):
    // every paragraph laid out at 320 (shaped and wrapped), each rewrapped at 180.
    const char *roundsEnv = std::getenv("ROUNDS");
    const int rounds = roundsEnv ? std::max(1, std::atoi(roundsEnv)) : 5;
    const char *partEnv = std::getenv("PART");
    const auto wants = [&](const char *part) { return !partEnv || std::strcmp(partEnv, part) == 0; };
    std::vector<std::vector<FontRun>> runs;
    for (const std::u16string &t : texts)
        runs.push_back(runsOf(t));
    ParagraphStyle wide;
    wide.wrapWidth = 320;
    ParagraphStyle narrow;
    narrow.wrapWidth = 180;
    double layoutMs = 0, rewrapMs = 0;
    std::size_t lines = 0;
    if (wants("layout")) {
        layoutMs = 1e9;
        for (int round = 0; round < rounds; ++round) {
            std::vector<TextLayout> layouts;
            layouts.reserve(texts.size());
            const auto t0 = std::chrono::steady_clock::now();
            for (std::size_t i = 0; i < texts.size(); ++i)
                layouts.push_back(layoutParagraph(collection, texts[i], runs[i], wide));
            layoutMs = std::min(layoutMs,
                                std::chrono::duration<double, std::milli>(std::chrono::steady_clock::now() - t0).count());
        }
    }
    if (wants("rewrap")) {
        rewrapMs = 1e9;
        std::vector<TextLayout> layouts;
        for (std::size_t i = 0; i < texts.size(); ++i)
            layouts.push_back(layoutParagraph(collection, texts[i], runs[i], wide));
        for (int round = 0; round < rounds; ++round) {
            const auto t0 = std::chrono::steady_clock::now();
            lines = 0;
            for (std::size_t i = 0; i < texts.size(); ++i)
                lines += rewrapParagraph(collection, layouts[i], runs[i], narrow).lines().size();
            rewrapMs = std::min(rewrapMs,
                                std::chrono::duration<double, std::milli>(std::chrono::steady_clock::now() - t0).count());
        }
    }

    // HarfBuzz alone, the runs examples/harfrust_corpus.rs shapes with HarfRust.
    const FaceId faces[] = {inter, FaceId(1), FaceId(2)};
    hb_buffer_t *buffer = hb_buffer_create();
    double shapeMs = 1e9;
    std::size_t shapedGlyphs = 0;
    long long advance = 0;
    for (int round = 0; round < (wants("shape") ? rounds : 0); ++round) {
        shapedGlyphs = 0;
        advance = 0;
        const auto t0 = std::chrono::steady_clock::now();
        for (const std::string &s : corpus) {
            auto faceFor = [&](char32_t c) {
                for (int f = 0; f < 3; ++f) {
                    hb_codepoint_t g;
                    if (hb_font_get_nominal_glyph(collection.hbFont(faces[f]), c, &g))
                        return f;
                }
                return 0;
            };
            auto shapeRun = [&](std::size_t a, std::size_t b, int f) {
                hb_buffer_clear_contents(buffer);
                hb_buffer_add_utf8(buffer, s.data() + a, int(b - a), 0, int(b - a));
                hb_buffer_set_direction(buffer, HB_DIRECTION_LTR);
                hb_buffer_guess_segment_properties(buffer);
                hb_shape(collection.hbFont(faces[f]), buffer, nullptr, 0);
                unsigned count = 0;
                const hb_glyph_position_t *pos = hb_buffer_get_glyph_positions(buffer, &count);
                shapedGlyphs += count;
                for (unsigned k = 0; k < count; ++k)
                    advance += pos[k].x_advance;
            };
            std::size_t start = 0;
            int face = -1;
            for (std::size_t i = 0; i < s.size();) {
                const unsigned char c0 = s[i];
                const int n = c0 < 0x80 ? 1 : c0 < 0xE0 ? 2 : c0 < 0xF0 ? 3 : 4;
                char32_t c = n == 1 ? c0 : n == 2 ? c0 & 0x1F : n == 3 ? c0 & 0x0F : c0 & 0x07;
                for (int k = 1; k < n; ++k)
                    c = (c << 6) | (static_cast<unsigned char>(s[i + std::size_t(k)]) & 0x3F);
                const bool joins = (c >= 0xFE00 && c <= 0xFE0F) || c == 0x200D || (c >= 0x1F3FB && c <= 0x1F3FF);
                const int f = joins && face >= 0 ? face : faceFor(c);
                if (f != face) {
                    if (face >= 0)
                        shapeRun(start, i, face);
                    start = i;
                    face = f;
                }
                i += std::size_t(n);
            }
            shapeRun(start, s.size(), face);
        }
        shapeMs = std::min(shapeMs, std::chrono::duration<double, std::milli>(std::chrono::steady_clock::now() - t0).count());
    }
    hb_buffer_destroy(buffer);
    std::printf("HarfBuzz: %zu paragraphs shaped in %.3f ms (%zu glyphs, %lld font units of advance)\n", corpus.size(),
                shapeMs, shapedGlyphs, advance);

    std::size_t units = 0;
    for (const std::u16string &t : texts)
        units += t.size();
    std::printf("C++ text: %zu paragraphs (%zu UTF-16 units): layout %.3f ms, rewrap %.3f ms (%zu lines at 180)\n",
                texts.size(), units, layoutMs, rewrapMs, lines);
    return 0;
}
