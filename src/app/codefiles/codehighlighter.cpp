#include "codehighlighter.h"

#include <QColor>
#include <QTextCursor>
#include <QTextDocument>

using namespace Qt::StringLiterals;

namespace brulion::codefiles {

namespace {

/// QTextBlock's userState of a CodeState (-1, a block not lexed yet: nothing open).
int packState(CodeState s)
{
    return (int(s.kind) << 16) | int(s.data);
}

CodeState unpackState(int state)
{
    if (state < 0)
        return {};
    return {quint8(state >> 16), quint16(state & 0xffff)};
}

constexpr CodeToken AllTokens[] = {CodeToken::Keyword,  CodeToken::Type,         CodeToken::Constant, CodeToken::Builtin,
                                   CodeToken::Function, CodeToken::Number,       CodeToken::String,   CodeToken::Comment,
                                   CodeToken::Preprocessor, CodeToken::Tag,      CodeToken::Attribute, CodeToken::Property,
                                   CodeToken::Variable, CodeToken::Inserted,     CodeToken::Deleted};

} // namespace

CodeHighlighter::CodeHighlighter(QObject *parent) : QSyntaxHighlighter(parent) { }

void CodeHighlighter::setTextDocument(QQuickTextDocument *document)
{
    if (m_quickDocument == document)
        return;
    m_quickDocument = document;
    attach(document ? document->textDocument() : nullptr);
    Q_EMIT textDocumentChanged();
}

void CodeHighlighter::attach(QTextDocument *document)
{
    m_linesLexed = 0;
    if (document) {
        // (Read-only text written in pieces: no undo history to grow.)
        document->setUndoRedoEnabled(false);
        m_written = document->toPlainText();
    } else {
        m_written.clear();
    }
    setDocument(document);
    writeText();
}

void CodeHighlighter::setLanguage(const QString &language)
{
    if (m_language == language)
        return;
    m_language = language;
    const QString lexer = languageForFence(language);
    const bool relex = lexer != m_lexer;
    m_lexer = lexer;
    Q_EMIT languageChanged();
    if (relex) {
        rehighlight();
        updateTints();
    }
}

void CodeHighlighter::setText(const QString &text)
{
    if (m_text == text)
        return;
    m_text = text;
    writeText();
    Q_EMIT textChanged();
}

void CodeHighlighter::writeText()
{
    QTextDocument *doc = document();
    if (doc && m_written != m_text) {
        if (!m_written.isEmpty() && m_text.startsWith(m_written)) {
            // The stream grew: append (QSyntaxHighlighter lexes the blocks that changed, the last
            // line and the new ones, and goes on only while a line's state changes).
            QTextCursor cursor(doc);
            cursor.movePosition(QTextCursor::End);
            cursor.insertText(QStringView(m_text).sliced(m_written.size()).toString());
        } else {
            doc->setPlainText(m_text);
        }
        m_written = m_text;
    }
    updateTints();
}

void CodeHighlighter::setPalette(const QVariantMap &palette)
{
    if (m_palette == palette)
        return;
    m_palette = palette;
    rebuildFormats();
    Q_EMIT paletteChanged();
    rehighlight();
}

void CodeHighlighter::rebuildFormats()
{
    m_formats.clear();
    for (const CodeToken kind : AllTokens) {
        const QVariant value = m_palette.value(codeTokenName(kind));
        QColor colour = value.value<QColor>();
        if (!colour.isValid())
            colour = QColor::fromString(value.toString());
        QTextCharFormat format;
        if (colour.isValid())
            format.setForeground(colour);
        if (kind == CodeToken::Comment)
            format.setFontItalic(true);
        if (format.isValid() && (colour.isValid() || kind == CodeToken::Comment))
            m_formats.insert(int(kind), format);
    }
}

void CodeHighlighter::highlightBlock(const QString &line)
{
    ++m_linesLexed;
    CodeState state = unpackState(previousBlockState());
    if (m_lexer.isEmpty()) {
        setCurrentBlockState(-1);
        return;
    }
    for (const CodeSpan &s : lexCodeLine(m_lexer, line, &state)) {
        const auto it = m_formats.constFind(int(s.kind));
        if (it != m_formats.cend())
            setFormat(s.from, s.length, *it);
    }
    setCurrentBlockState(packState(state));
}

void CodeHighlighter::updateTints()
{
    QVariantList tints = diffTints(m_lexer, m_text);
    if (tints == m_tints)
        return;
    m_tints = std::move(tints);
    Q_EMIT tintsChanged();
}

QVariantList CodeHighlighter::diffTints(QStringView language, QStringView text)
{
    QVariantList out;
    if (language != u"diff")
        return out;
    int line = 0;
    int runFrom = -1;
    QChar runSign;
    const auto close = [&](int end) {
        if (runFrom >= 0)
            out.append(QVariantMap{{u"from"_s, runFrom},
                                   {u"count"_s, end - runFrom},
                                   {u"kind"_s, runSign == u'+' ? u"inserted"_s : u"deleted"_s}});
        runFrom = -1;
    };
    for (qsizetype at = 0; at <= text.size(); ++line) {
        qsizetype end = text.indexOf(u'\n', at);
        if (end < 0)
            end = text.size();
        const QStringView l = text.sliced(at, end - at);
        // (A file's header, "--- a/x" / "+++ b/x", is no change.)
        const bool header = l.startsWith(u"+++ ") || l.startsWith(u"--- ") || l == u"+++" || l == u"---";
        const QChar sign = !header && !l.isEmpty() && (l.front() == u'+' || l.front() == u'-') ? l.front() : QChar();
        if (sign != runSign) {
            close(line);
            runFrom = sign.isNull() ? -1 : line;
            runSign = sign;
        }
        at = end + 1;
    }
    close(line);
    return out;
}

} // namespace brulion::codefiles
