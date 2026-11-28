#include "notebook/reviewlog.h"

#include "vault/vault.h"

#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QTemporaryDir>
#include <QTest>

using namespace Qt::StringLiterals;
using namespace brulion;

class TestNotebookReviewLog : public QObject {
    Q_OBJECT
    QTemporaryDir m_tmp;

    void write(const QString &path, const QByteArray &text)
    {
        const QString file = m_tmp.filePath(u"v/"_s + path);
        QDir().mkpath(QFileInfo(file).absolutePath());
        QFile f(file);
        QVERIFY(f.open(QIODevice::WriteOnly));
        f.write(text);
    }

private Q_SLOTS:
    // Every month's page in either language; other pages are no log, however their lines look.
    void readsEveryLogPage()
    {
        write(u"Fiszki/Powtórki 2026-10.md"_s, "Powtórki fiszek: 2026-10.\n\n- 2026-10-31 10:00 dobrze · nowa · Peru <!--a1-->\n");
        write(u"Fiszki/Powtórki 2026-11.md"_s, "- 2026-11-02 10:00 znowu · powtórka · Peru <!--a1-->\r\n");
        write(u"Flashcards/Reviews 2026-11.md"_s, "- 2026-11-03 09:00 easy · review · Peru <!--a1-->\n");
        write(u"Notatki/Powtórki.md"_s, "- 2026-11-04 09:00 good · review · Peru <!--a1-->\n");
        write(u"Fiszki/Słówka.md"_s, "- 2026-11-05 09:00 good · review · Peru <!--a1-->\n");
        Vault v(m_tmp.filePath(u"v"_s), m_tmp.filePath(u"state"_s));
        QVERIFY(v.open());
        const QList<fsrsfit::Review> log = notebook::reviewLog(v);
        QCOMPARE(log.size(), 3);
        QList<int> grades;
        for (const fsrsfit::Review &r : log) {
            QCOMPARE(r.card, u"a1"_s);
            grades << r.grade;
        }
        std::sort(grades.begin(), grades.end());
        QCOMPARE(grades, (QList<int>{1, 3, 4}));
    }

    // The notebook's own parameters when it has all 21, FSRS's defaults otherwise.
    void notebookWeights()
    {
        FlashcardsConfig c;
        QCOMPARE(notebook::notebookWeights(c), fsrsfit::defaultWeights());
        c.fsrsWeights = {1, 2, 3};
        QCOMPARE(notebook::notebookWeights(c), fsrsfit::defaultWeights());
        c.fsrsWeights = QList<double>(fsrsfit::defaultWeights().cbegin(), fsrsfit::defaultWeights().cend());
        c.fsrsWeights[2] = 4.5;
        QCOMPARE(notebook::notebookWeights(c)[2], 4.5);
        QCOMPARE(notebook::notebookWeights(c)[3], fsrsfit::defaultWeights()[3]);
    }
};

QTEST_GUILESS_MAIN(TestNotebookReviewLog)
#include "tst_notebook_reviewlog.moc"
