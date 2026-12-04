// The C++ VimSession over a PageController + FakeEditorHost for the Rust port's differential test
// of Vim's keys (tests/oracle/vim.py, tests/vim_oracle.rs). Build from build-clang (inside
// `nix develop`) with the compile and link lines of tst_editor_vim (`ninja -t commands
// tests/app/editor/tst_editor_vim`: its last two), this file in place of tst_editor_vim.cpp and
// without the precompiled header's flags (-Xclang -include-pch …, -Xclang -include …).
// Run with TZ=UTC, QT_QPA_PLATFORM=offscreen and fresh XDG dirs. Each stdin line is the hex of
// "content \x1f row \x1f cursor (UTF-16) \x1f keys \x1f fresh" (the keys' tokens joined by \x1d;
// fresh "1": registers as new, "0": the last script's); each output
// line the hex of the steps' dumps joined by \x1e — after each token: the page's text \x1f
// "row:cursor" (UTF-16; "-" none) \x1f the mode \x1f the message \x1f the selected rows ("1,2") —
// and, last, the text after Esc and `u` back to the oldest change. No system clipboard.
#include "blocklistmodel.h"
#include "fakeeditorhost.h"
#include "pagecontroller.h"
#include "vimsession.h"

#include <QGuiApplication>

#include <iostream>
#include <string>

using namespace brulion;
using namespace brulion::editor;
using namespace Qt::StringLiterals;

int main(int argc, char **argv)
{
    QGuiApplication app(argc, argv);
    const QChar F(0x1f);
    std::string lineIn;
    while (std::getline(std::cin, lineIn)) {
        const QStringList f =
                QString::fromUtf8(QByteArray::fromHex(QByteArray::fromStdString(lineIn))).split(F);
        // A script from fresh registers and searches (no clipboard: "+ is a register), or with
        // those the scripts before it left.
        if (f.value(4) == u"1")
            *VimSession::shared() = vim::Shared();
        FakeEditorHost host;
        PageController page;
        VimSession vim;
        host.setFile(u"Strona.md"_s, f[0]);
        page.setNow(u"2026-11-20 18:30"_s);
        page.setSaveDelay(1000000);
        page.setHost(&host);
        page.setPath(u"Strona.md"_s);
        vim.setController(&page);
        vim.setEnabled(true);
        if (f[1].toInt() >= 0)
            page.startEditing(f[1].toInt(), f[2].toInt());
        QStringList steps;
        for (const QString &token : f[3].split(QChar(0x1d), Qt::SkipEmptyParts)) {
            vim.keys(token);
            QStringList selected;
            for (int r = 0; r < page.blocks()->rowCount(); ++r)
                if (page.blocks()->isRowSelected(r))
                    selected << QString::number(r);
            const QString caret = page.editingRow() < 0
                                          ? u"-"_s
                                          : u"%1:%2"_s.arg(page.editingRow()).arg(page.cursorPosition());
            steps << (page.text() + F + caret + F + vim.mode() + F + vim.message() + F + selected.join(u','));
        }
        vim.keys(u"<Esc><Esc>"_s);
        int guard = 0;
        while (page.canUndo() && guard++ < 2000)
            vim.keys(u"u"_s);
        steps << page.text();
        std::cout << steps.join(QChar(0x1e)).toUtf8().toHex().toStdString() << std::endl;
    }
}
