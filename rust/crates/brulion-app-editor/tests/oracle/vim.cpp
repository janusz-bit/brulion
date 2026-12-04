// The C++ VimSession over a PageController + FakeEditorHost (and over source mode's TextEdit) for
// the Rust port's differential test of Vim's keys (tests/oracle/vim.py, tests/vim_oracle.rs).
// Build from build-clang (inside `nix develop`) with the compile and link lines of tst_editor_vim
// (`ninja -t commands tests/app/editor/tst_editor_vim`: its last two), this file in place of
// tst_editor_vim.cpp and without the precompiled header's flags (-Xclang -include-pch …,
// -Xclang -include …). Run inside `nix develop` (QtQuick's QML) with TZ=UTC,
// QT_QPA_PLATFORM=offscreen and fresh XDG dirs. Each stdin line is the hex of
// "content \x1f row \x1f cursor (UTF-16) \x1f keys \x1f fresh \x1f mode" (the keys' tokens joined by
// \x1d; fresh "1": registers as new, "0": the last script's; mode "s": source mode — the content is
// the source TextEdit's text, the cursor its position); each output line the hex of the steps'
// dumps joined by \x1e — after each token: the page's text \x1f "row:cursor" (UTF-16; "-" none)
// \x1f the mode \x1f the message \x1f the selected rows ("1,2"); in source mode: the TextEdit's
// text \x1f its cursorPosition \x1f the mode \x1f the message \x1f its selectedText \x1f the visual
// block's positions ("1,3,9,11") — and, last, the text after Esc and `u` back to the oldest change
// (the page's, or the TextEdit's). No system clipboard.
#include "blocklistmodel.h"
#include "fakeeditorhost.h"
#include "pagecontroller.h"
#include "vimsession_qml.h"

#include <QGuiApplication>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickTextDocument>
#include <QTextDocument>

#include <iostream>
#include <memory>
#include <string>

using namespace brulion;
using namespace brulion::editor;
using namespace Qt::StringLiterals;

int main(int argc, char **argv)
{
    QGuiApplication app(argc, argv);
    QQmlEngine engine;
    const QChar F(0x1f);
    std::string lineIn;
    while (std::getline(std::cin, lineIn)) {
        const QStringList f =
                QString::fromUtf8(QByteArray::fromHex(QByteArray::fromStdString(lineIn))).split(F);
        // A script from fresh registers and searches (no clipboard: "+ is a register), or with
        // those the scripts before it left.
        if (f.value(4) == u"1")
            *VimSession::shared() = vim::Shared();
        const bool source = f.value(5) == u"s";
        FakeEditorHost host;
        PageController page;
        QmlVimSession vim;
        host.setFile(u"Strona.md"_s, source ? u"- a\n"_s : f[0]);
        page.setNow(u"2026-11-20 18:30"_s);
        page.setSaveDelay(1000000);
        page.setHost(&host);
        page.setPath(u"Strona.md"_s);
        vim.setController(&page);
        vim.setEnabled(true);
        std::unique_ptr<QObject> object;
        QQuickItem *edit = nullptr;
        if (source) {
            // Source mode: the content is the TextEdit's text, the cursor its position.
            page.setSourceMode(true);
            QQmlComponent component(&engine);
            component.setData("import QtQuick\nTextEdit { textFormat: TextEdit.PlainText }", QUrl());
            object.reset(component.create());
            edit = qobject_cast<QQuickItem *>(object.get());
            if (!edit) {
                std::cerr << component.errorString().toStdString() << std::endl;
                return 1;
            }
            edit->setProperty("text", f[0]);
            edit->setProperty("cursorPosition", f[2].toInt());
            vim.setSourceEdit(edit);
        } else if (f[1].toInt() >= 0) {
            page.startEditing(f[1].toInt(), f[2].toInt());
        }
        QStringList steps;
        for (const QString &token : f[3].split(QChar(0x1d), Qt::SkipEmptyParts)) {
            vim.keys(token);
            if (source) {
                QStringList block;
                for (const int p : vim.blockSelection())
                    block << QString::number(p);
                steps << (edit->property("text").toString() + F + edit->property("cursorPosition").toString() + F
                          + vim.mode() + F + vim.message() + F + edit->property("selectedText").toString() + F
                          + block.join(u','));
                continue;
            }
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
        if (source) {
            QTextDocument *doc = edit->property("textDocument").value<QQuickTextDocument *>()->textDocument();
            while (doc->isUndoAvailable() && guard++ < 2000)
                vim.keys(u"u"_s);
            steps << edit->property("text").toString();
        } else {
            while (page.canUndo() && guard++ < 2000)
                vim.keys(u"u"_s);
            steps << page.text();
        }
        std::cout << steps.join(QChar(0x1e)).toUtf8().toHex().toStdString() << std::endl;
    }
}
