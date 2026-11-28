#pragma once
// The model's arithmetic on a llama-server (llama.cpp's own server — on a GPU, many conversations
// at once) for the bench's long runs: the attempts training data is made of (docs/FINETUNE.md).
// Everything else stays the app's: ai::answerLocally() writes the prompt (local::prompt), cuts a
// request that is too long (local::shorten) and reads the answer (local::reply); this runner only
// turns the prompt's pieces into tokens and lets the server write the answer — as the app's runner
// (ai/llamarunner.cpp) does on the device:
//
//   * a control piece is its one token; a text is tokenized with no control token read in it, cut
//     after the first letter of every place that spells one (llama.cpp still reads its
//     user-defined tokens, the tool tags, inside plain text);
//   * the same sampling: penalties for repeating over the last 64 tokens, top-k, temperature, the
//     request's seed — nothing else; the tool calls kept to the request's tools by the same grammar
//     (local::bindGrammar, lazy from a call's first tag on), which the server applies on the
//     processor (its sampling on the GPU takes no grammar);
//   * the vocabulary's first token (BOS) before a prompt that leaves it to the tokenizer
//     (Prompt::bos: Llama 3's, Gemma's), where the tokenizer adds one;
//   * the answer ends with the model's end of turn or a control token that starts another turn
//     (Prompt::stops), as there; its tokens are pieces of text and control tokens again.
//
// The server holds the whole context for every conversation (-c <slots × context>, -np <slots>):
//
//   llama-server -m model.gguf -c 131072 -np 8 -ngl 99 -fa on --special --no-context-shift --port 8091
//   assistantbench::ServerRunner runner(QUrl(u"http://127.0.0.1:8091"_s), vocabulary, 16384);
//
// `--special` is needed: with it the server writes control tokens as their text, so that a turn
// ends at Prompt::stops. One runner is used from one thread at a time (each its own connection).

#include "ai/localrunner.h"

#include <QByteArray>
#include <QHash>
#include <QJsonObject>
#include <QList>
#include <QString>
#include <QStringList>
#include <QUrl>

#include <memory>
#include <optional>

class QNetworkAccessManager;

namespace brulion::assistantbench {

/// A model's vocabulary as llama.cpp has it from the model's file (GGUF: tokenizer.ggml.tokens,
/// tokenizer.ggml.token_type), for a byte-level BPE tokenizer ("gpt2": LFM3's, Qwen's, Llama 3's)
/// or SentencePiece ("llama": Gemma's).
struct Vocabulary {
    /// The control tokens — control or user-defined (token_type 3, 4) — whose text has two bytes
    /// or more: text → token. What llama.cpp's runner keeps apart from plain text.
    QHash<QString, int> controls;
    /// What each token writes: its bytes (a control token: its text; an unused one: nothing).
    QList<QByteArray> bytes;
};

/// nullopt with `error` for a file that is not a model's, or one of another kind of tokenizer.
std::optional<Vocabulary> readVocabulary(const QString &ggufFile, QString *error);

/// A prompt or an answer as the model read or wrote it: its pieces and the tokens of each.
struct Tokenized {
    QList<ai::local::Piece> pieces;
    QList<QList<int>> tokens; ///< of each piece
    QList<int> all() const;
};

class ServerRunner : public ai::LocalRunner {
public:
    ServerRunner(QUrl url, std::shared_ptr<const Vocabulary> vocabulary, int contextTokens);
    ~ServerRunner() override;

    int contextTokens() const override { return m_contextTokens; }
    bool sees() const override { return false; }
    QString device() const override;
    Result generate(const ai::local::Prompt &prompt, const Params &params) override;

    /// Pieces as the app's runner gives them to the model: a control piece its one token, a text
    /// its tokens with no control token read in it — a loose tag the vocabulary has no token for
    /// (Piece::loose) its letters, read with the texts around it up to the next control token or
    /// the prompt's stable part's end (`stable`, Prompt::stable). nullopt with `error` (a picture, a
    /// control token the vocabulary lacks, the server not answering).
    std::optional<Tokenized> tokenize(const QList<ai::local::Piece> &pieces, QString *error, qsizetype stable = -1);

    /// Of the last generate(), when the model answered (status Ok; else empty): the prompt and the
    /// answer as tokens — the answer without the token that ended it.
    const Tokenized &lastPrompt() const { return m_lastPrompt; }
    const Tokenized &lastAnswer() const { return m_lastAnswer; }

private:
    std::optional<QJsonObject> post(const QString &path, const QJsonObject &body, int timeoutMs, QString *error);
    bool tokenizeText(const QString &text, QList<int> *out, QString *error);
    /// A piece's one token; -1 when it is read as text (a text, a loose tag this vocabulary spells
    /// in letters); nullopt with `error` (a picture, a control token the vocabulary lacks).
    std::optional<int> tokenOf(const ai::local::Piece &piece, QString *error) const;
    /// The texts gathered in `words` as one piece of `out`, its tokens the server's.
    bool flushWords(QString *words, Tokenized *out, QString *error);
    /// The prompt's tokens: its pieces, and the vocabulary's BOS first where Prompt::bos asks for it.
    std::optional<Tokenized> promptOf(const ai::local::Prompt &prompt, QString *error);
    /// The server's answer as the runner's result (its pieces until an end of turn or a stop);
    /// false with `r->error` for a token not of the vocabulary.
    bool readAnswer(const QJsonObject &answer, const QStringList &stops, Result *r);
    /// The token the vocabulary puts first (BOS) where its tokenizer adds one, -1 none; nullopt
    /// with `error` when the server does not answer.
    std::optional<int> firstToken(QString *error);

    QUrl m_url;
    std::shared_ptr<const Vocabulary> m_vocabulary;
    QHash<int, QString> m_controlTexts;   ///< token → text
    QList<QByteArray> m_controlSpellings; ///< their texts, UTF-8
    int m_contextTokens;
    std::unique_ptr<QNetworkAccessManager> m_network;
    QHash<QString, QList<int>> m_known; ///< texts tokenized before (the system text, the tools)
    std::optional<int> m_firstToken;     ///< firstToken(), once asked
    Tokenized m_lastPrompt;
    Tokenized m_lastAnswer;
};

} // namespace brulion::assistantbench
