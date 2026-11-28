// FSRS fitted to the notebook's review log on the real Workspace (workspaceflashcards.cpp): the
// result told, the parameters saved in the notebook's settings and given to the flashcards; too few
// reviews: nothing saved; the notebook closed meanwhile: nothing told.
#include "workspace.h"

#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>
#include <QThreadPool>

using namespace Qt::StringLiterals;
using brulion::shell::Workspace;

namespace {

bool writeFile(const QString &file, const QByteArray &bytes)
{
    QDir().mkpath(QFileInfo(file).absolutePath());
    QFile f(file);
    return f.open(QIODevice::WriteOnly) && f.write(bytes) == bytes.size();
}

/// `cards` cards graded Good when new, then remembered twenty and forty days later.
QByteArray rememberedLog(int cards)
{
    QByteArray log = "Powtórki fiszek: 2026-10.\n\n";
    for (int i = 0; i < cards; ++i) {
        const QByteArray card = " · Słówko " + QByteArray::number(i) + " <!--s" + QByteArray::number(i) + "-->\n";
        log += "- 2026-08-01 10:00 dobrze · nowa" + card;
        log += "- 2026-08-21 10:00 dobrze · powtórka" + card;
        log += "- 2026-09-30 10:00 dobrze · powtórka" + card;
    }
    return log;
}

} // namespace

class TestWorkspaceFlashcards : public QObject {
    Q_OBJECT
    QTemporaryDir m_tmp;

    std::unique_ptr<Workspace> open(const QString &name, const QByteArray &log)
    {
        const QString root = m_tmp.filePath(name);
        writeFile(root + u"/Fiszki/Powtórki 2026-10.md"_s, log);
        writeFile(root + u"/Nauka.md"_s, "#fiszki\nżółw::turtle\n");
        auto ws = std::make_unique<Workspace>();
        if (!ws->open(root, m_tmp.filePath(name + u"-state"_s)))
            return {};
        ws->finishIndexing();
        return ws;
    }

    static QString weightsOf(const Workspace &ws)
    {
        return ws.vaultConfig().value(u"flashcards"_s).toMap().value(u"fsrsWeights"_s).toString();
    }

private Q_SLOTS:
    void fittedAndSaved()
    {
        auto ws = open(u"nauka"_s, rememberedLog(100));
        QVERIFY(ws);
        QCOMPARE(weightsOf(*ws), QString());
        QSignalSpy fitted(ws.get(), &Workspace::flashcardsFitted);
        ws->fitFlashcards();
        QVERIFY(fitted.wait(60'000));
        const QVariantMap r = fitted.first().first().toMap();
        QVERIFY(r.value(u"fitted"_s).toBool());
        QVERIFY(r.value(u"saved"_s).toBool());
        QCOMPARE(r.value(u"cards"_s).toInt(), 100);
        QCOMPARE(r.value(u"reviews"_s).toInt(), 200);
        QVERIFY(r.value(u"lossAfter"_s).toDouble() < r.value(u"lossBefore"_s).toDouble());
        const QString text = fitted.first().at(1).toString();
        QVERIFY2(text.startsWith(u"Fitted to 200 reviews of 100 cards and saved"_s), qPrintable(text));
        // In the notebook's settings: 21 numbers.
        QCOMPARE(weightsOf(*ws).split(u", "_s).size(), 21);
        QVERIFY(QFile(m_tmp.filePath(u"nauka/.brulion/config.json"_s)).exists());
        // Back to FSRS's defaults (Settings → Flashcards, "Use the defaults").
        QVERIFY(ws->setConfig({{u"flashcards"_s, QVariantMap{{u"fsrsWeights"_s, QString()}}}}));
        QCOMPARE(weightsOf(*ws), QString());
    }

    void tooFewReviews()
    {
        auto ws = open(u"mało"_s, rememberedLog(5));
        QVERIFY(ws);
        QSignalSpy fitted(ws.get(), &Workspace::flashcardsFitted);
        ws->fitFlashcards();
        QVERIFY(fitted.wait(60'000));
        const QVariantMap r = fitted.first().first().toMap();
        QVERIFY(!r.value(u"fitted"_s).toBool());
        QVERIFY(!r.value(u"saved"_s).toBool());
        QCOMPARE(r.value(u"reviews"_s).toInt(), 10);
        QCOMPARE(r.value(u"needed"_s).toInt(), 64);
        QVERIFY(fitted.first().at(1).toString().startsWith(u"Not enough reviews yet: 10 of the 64 needed"_s));
        QCOMPARE(weightsOf(*ws), QString());
    }

    void closedMeanwhile()
    {
        auto ws = open(u"zamknięty"_s, rememberedLog(100));
        QVERIFY(ws);
        QSignalSpy fitted(ws.get(), &Workspace::flashcardsFitted);
        ws->fitFlashcards();
        ws->close();
        QThreadPool::globalInstance()->waitForDone(60'000);
        QCoreApplication::processEvents();
        QCOMPARE(fitted.size(), 0);
        QVERIFY(!QFile(m_tmp.filePath(u"zamknięty/.brulion/config.json"_s)).exists());
        // And with no notebook at all: nothing.
        ws->fitFlashcards();
        QThreadPool::globalInstance()->waitForDone(60'000);
        QCoreApplication::processEvents();
        QCOMPARE(fitted.size(), 0);
    }
};

QTEST_MAIN(TestWorkspaceFlashcards)
#include "tst_workspace_flashcards.moc"
