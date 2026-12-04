// The C++ oracle of atrament-rs's layout benchmark (rust/crates/atrament-layout/examples/bench.rs):
// tst_atrament_layout's tenThousandNodes (a list of 2500 rows, each an icon, a text that takes the
// rest and a trailing mark: 10 001 nodes) and the browser scenes, timed at -O2 as the Rust example
// times them. Built and run by oracle/run.sh; not part of the C++ build.
#include "layout/layout.h"

#include <algorithm>
#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <vector>

using namespace brulion::atrament;

namespace {

struct Paragraph {
    std::vector<float> words;
    Size operator()(std::optional<float> knownWidth, std::optional<float> knownHeight, AvailableSpace availableWidth,
                    AvailableSpace) const
    {
        const float space = 10, lineHeight = 20;
        float minContent = 0, maxContent = 0;
        for (const float word : words) {
            minContent = std::max(minContent, word);
            maxContent += (maxContent > 0 ? space : 0.0f) + word;
        }
        float width = maxContent;
        if (knownWidth)
            width = *knownWidth;
        else if (availableWidth.kind == AvailableSpace::Kind::Definite)
            width = std::min(maxContent, std::max(minContent, availableWidth.value));
        else if (availableWidth.kind == AvailableSpace::Kind::MinContent)
            width = minContent;
        float line = -1;
        int lines = 0;
        for (const float word : words) {
            if (line >= 0 && line + space + word <= width + 1e-3f)
                line += space + word;
            else {
                line = word;
                ++lines;
            }
        }
        return {width, knownHeight ? *knownHeight : float(lines) * lineHeight};
    }
};

LayoutStyle leaf(float w, float h)
{
    LayoutStyle s;
    s.width = Length::px(w);
    s.height = Length::px(h);
    s.flexShrink = 0;
    return s;
}

template<class F>
double fastestMs(int runs, F &&f)
{
    double best = 1e9;
    for (int i = 0; i < runs; ++i) {
        const auto t0 = std::chrono::steady_clock::now();
        f();
        best = std::min(best, std::chrono::duration<double, std::milli>(std::chrono::steady_clock::now() - t0).count());
    }
    return best;
}

} // namespace

int main(int argc, char **argv)
{
    LayoutEngine e;
    e.setMemoEnabled(false); // the frame laid out each time, as the Rust engine does
    std::vector<NodeId> rows;
    const auto build = [&]() {
        e.clear();
        rows.clear();
        for (int i = 0; i < 2500; ++i) {
            const NodeId icon = e.newLeaf(leaf(24, 24));
            LayoutStyle grow;
            grow.flexGrow = 1;
            const NodeId label = e.newLeaf(grow, Paragraph{{40, 55, 30, float(20 + i % 50)}});
            const NodeId trailing = e.newLeaf(leaf(16, 16));
            LayoutStyle row;
            row.flexDirection = FlexDirection::Row;
            row.padding = Edges::all(8);
            row.columnGap = 8;
            row.alignItems = AlignItems::Center;
            const NodeId kids[] = {icon, label, trailing};
            rows.push_back(e.newNode(row, kids));
        }
        LayoutStyle col;
        col.flexDirection = FlexDirection::Column;
        col.width = Length::px(800);
        return e.newNode(col, rows);
    };
    NodeId root = build();
    e.compute(root, Size{800, 600});
    // `build` or `compute` and a count: that part alone, for perf stat's counts.
    if (argc == 3) {
        const int n = std::atoi(argv[2]);
        for (int i = 0; i < n; ++i) {
            if (argv[1][0] == 'b')
                root = build();
            else
                e.compute(root, Size{800, 600});
        }
        return 0;
    }
    const Rect last = e.layout(rows.back()).rect;
    const double compute = fastestMs(10, [&] { e.compute(root, Size{800, 600}); });
    const double buildOnly = fastestMs(10, [&] { root = build(); });
    const double frame = fastestMs(10, [&] {
        root = build();
        e.compute(root, Size{800, 600});
    });
    std::printf("C++ 10 001 nodes: compute %.3f ms, build + compute %.3f ms (build %.3f ms), %zu measure calls; last row at %g, %g %g x %g\n",
                compute, frame, buildOnly, e.measureCalls(), last.left(), last.top(), last.width(), last.height());
    return 0;
}
