// CodeHighlighter (QML `CodeHighlighter`) — syntax colours of a code block in a chat answer
// (docs/UI.md "AI chat": ChatSegment's code part): a QSyntaxHighlighter on the QTextDocument of a
// read-only QML TextEdit that also writes the block's text into it, so an answer being written
// grows its block line by line — a text that only grows (the usual stream) is appended, and only
// its last line and the new ones are lexed again (core codefiles::lexCodeLine(), each line starting
// in the state the line before left: QTextBlock's userState), never the whole block per chunk.
//
//   TextEdit { id: code; readOnly: true; textFormat: TextEdit.PlainText }   // no `text` of its own
//   CodeHighlighter { textDocument: code.textDocument; language: "py"; text: part.code
//                     palette: Theme.syntaxPalette }
//
// language: a fence's info string (codefiles::languageForFence(): "py", "ts", "console", "diff" …;
// one the lexer does not know: no colours). palette: {tokenName: colour} (codeTokenName()'s names;
// a kind without one keeps the text's colour; "comment" is set in italics). tints: a diff's added
// and removed lines as runs {from, count, kind: "inserted" | "deleted"} (0-based lines) — the view
// paints them across the block's width, under the text (the Changes panel's tints).
#pragma once

#include "codefiles/highlight.h"

#include <QHash>
#include <QPointer>
#include <QQuickTextDocument>
#include <QSyntaxHighlighter>
#include <QTextCharFormat>
#include <QVariantList>
#include <QVariantMap>

namespace brulion::codefiles {

class CodeHighlighter : public QSyntaxHighlighter {
    Q_OBJECT
    Q_PROPERTY(QQuickTextDocument *textDocument READ textDocument WRITE setTextDocument NOTIFY textDocumentChanged FINAL)
    Q_PROPERTY(QString language READ language WRITE setLanguage NOTIFY languageChanged FINAL)
    /// languageForFence() of `language` ("" no colours).
    Q_PROPERTY(QString lexer READ lexer NOTIFY languageChanged FINAL)
    Q_PROPERTY(QString text READ text WRITE setText NOTIFY textChanged FINAL)
    Q_PROPERTY(QVariantMap palette READ palette WRITE setPalette NOTIFY paletteChanged FINAL)
    Q_PROPERTY(QVariantList tints READ tints NOTIFY tintsChanged FINAL)
    /// Lines lexed since the document was attached (tests: a growing text lexes only what is new).
    Q_PROPERTY(int linesLexed READ linesLexed NOTIFY textChanged FINAL)

public:
    explicit CodeHighlighter(QObject *parent = nullptr);

    QQuickTextDocument *textDocument() const { return m_quickDocument; }
    void setTextDocument(QQuickTextDocument *document);
    /// Attaches a QTextDocument directly (tests, C++ users).
    void attach(QTextDocument *document);
    QString language() const { return m_language; }
    void setLanguage(const QString &language);
    QString lexer() const { return m_lexer; }
    QString text() const { return m_text; }
    void setText(const QString &text);
    QVariantMap palette() const { return m_palette; }
    void setPalette(const QVariantMap &palette);
    QVariantList tints() const { return m_tints; }
    int linesLexed() const { return m_linesLexed; }

    /// The runs of added / removed lines of `text` lexed as `language` (pure; diff only, else []).
    static QVariantList diffTints(QStringView language, QStringView text);

Q_SIGNALS:
    void textDocumentChanged();
    void languageChanged();
    void textChanged();
    void paletteChanged();
    void tintsChanged();

protected:
    void highlightBlock(const QString &line) override;

private:
    void writeText();
    void updateTints();
    void rebuildFormats();

    QPointer<QQuickTextDocument> m_quickDocument;
    QString m_language;
    QString m_lexer;
    QString m_text;
    /// The text the document holds (what writeText() wrote last).
    QString m_written;
    QVariantMap m_palette;
    QHash<int, QTextCharFormat> m_formats;
    QVariantList m_tints;
    int m_linesLexed = 0;
};

} // namespace brulion::codefiles
