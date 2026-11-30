// brulion-core-probe-reached: the core as the app uses it at a notebook's opening (docs/ATRAMENT.md
// "M5 in the browser", step 1, the lower side) — a small Polish notebook written into the file
// system, opened and indexed, every block of every page rendered as the editor shows it, a
// calculation evaluated and an extension's Luau command run — so the linker keeps what the app
// reaches and drops the rest, unlike brulion-core-probe (every function kept). It prints what it
// did (a check that it did it), to be measured by scripts/web-core-probe.sh.
#include "calc/calc.h"
#include "extensions/engine.h"
#include "extensions/notebookhost.h"
#include "index/vaultindex.h"
#include "markdown/inlinerenderer.h"
#include "notebook/session.h"

#include <QCoreApplication>
#include <QDir>
#include <QFile>

#include <cstdio>

using namespace brulion;
using namespace Qt::StringLiterals;

namespace {

void write(const QString &path, const QString &text)
{
    QDir().mkpath(path.section(u'/', 0, -2));
    QFile f(path);
    if (f.open(QIODevice::WriteOnly))
        f.write(text.toUtf8());
}

} // namespace

int main(int argc, char **argv)
{
    QCoreApplication app(argc, argv);
    const QString root = u"/notatnik"_s;
    write(root + u"/Zakupy.md"_s, u"- [ ] mleko #dom\n- chleb do [[Przepisy]] ⏰ jutro 9:00\n- **żółty** ser\n"_s);
    write(root + u"/Przepisy.md"_s, u"# Przepisy\n\nZupa ogórkowa: 2 l wody.\n\n```calc\nwoda = 2 l\nwoda * 3\n```\n"_s);
    write(root + u"/journals/2026_11_30.md"_s, u"- spotkanie z Łucją #praca\n- TODO zadzwonić\n"_s);

    notebook::Notebook nb;
    notebook::Notebook::Options options;
    options.indexCache = false;
    QString error;
    if (!nb.open(root, options, &error)) {
        std::fprintf(stderr, "open: %s\n", qPrintable(error));
        return 1;
    }
    VaultIndex &index = nb.index();
    const markdown::InlineRenderer renderer;
    qsizetype html = 0;
    int blocks = 0;
    for (const VaultPath &path : index.paths()) {
        if (const ParsedNote *note = index.note(path)) {
            for (const Block &block : note->blocks) {
                html += renderer.renderBlock(block.text.view(), block.kind).size();
                ++blocks;
            }
        }
    }
    calc::Scope scope;
    const auto lines = calc::evaluateCalc(u"woda = 2 l\nwoda * 3 + 500 ml"_s, scope);

    extensions::NotebookHost host(nb.vault(), index, {});
    extensions::Engine engine;
    engine.start(&host, {});
    engine.load({u"sonda"_s, u"b.command(\"ile\", function(ctx) return #b.pages() end)"_s, {}, {}, {}});
    const extensions::Result r = engine.runCommand(u"sonda"_s, u"ile"_s, {});

    std::printf("pages %d, blocks %d, html %d chars, calc %s, luau %s\n", int(index.paths().size()), blocks,
                int(html), lines.isEmpty() ? "-" : qPrintable(lines.last().value), qPrintable(r.value.toString()));
    return 0;
}
