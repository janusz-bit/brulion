// IBus's protocol as the X11 platform's input method (src/atrament/freedesktop/ibus.h), its pure
// parts: characters against UTF-8 bytes (Polish letters, an emoji), the input method's answers as
// edits — a commit, a preedit with its caret, a hidden one, a deletion around the caret before and
// after it, past the text's ends — and IBus's modifier state with its release bit.
#include "freedesktop/ibus.h"

#include <QtTest>

using namespace brulion::atrament::freedesktop;

class TestAtramentIbus : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void charsAndBytes()
    {
        const std::string text = "zażółć😀!";
        QCOMPARE(bytesOfChars(text, 0), 0);
        QCOMPARE(bytesOfChars(text, 3), 4);   // z a ż
        QCOMPARE(bytesOfChars(text, 6), 10);  // … ó ł ć
        QCOMPARE(bytesOfChars(text, 7), 14);  // the emoji: four bytes, one character
        QCOMPARE(bytesOfChars(text, 99), 15); // (past the end: all of it)
        QCOMPARE(charsOfBytes(text, 4), 3);
        QCOMPARE(charsOfBytes(text, 14), 7);
        QCOMPARE(charsOfBytes(text, 99), 8);
        QCOMPARE(charsOfBytes(text, 3), 3); // (inside ż: it counts)
    }

    void commits()
    {
        const ImeEvents e = commitEvents("ż");
        QCOMPARE(QString::fromStdString(*e.commit), QStringLiteral("ż"));
        QVERIFY(!e.preedit);
        QVERIFY(!e.empty());
    }

    void preedits()
    {
        const ImeEvents shown = preeditEvents("żó", 1, true); // the caret after ż: 2 bytes
        QCOMPARE(QString::fromStdString(*shown.preedit), QStringLiteral("żó"));
        QCOMPARE(shown.preeditCursorBegin, 2);
        QCOMPARE(shown.preeditCursorEnd, 2);
        QVERIFY(preeditEvents("żó", 1, false).empty()); // hidden: the preedit ends
        QVERIFY(preeditEvents("", 0, true).empty());
    }

    void deletions()
    {
        // "zażółć|", the caret at the end (10 bytes): two characters before it, "łć", 4 bytes.
        const ImeEvents before = deletionEvents(-2, 2, "zażółć", 10);
        QCOMPARE(before.deleteBefore, 4u);
        QCOMPARE(before.deleteAfter, 0u);
        // "za|żółć": one character after the caret ("ż", 2 bytes).
        const ImeEvents after = deletionEvents(0, 1, "zażółć", 2);
        QCOMPARE(after.deleteBefore, 0u);
        QCOMPARE(after.deleteAfter, 2u);
        // Around it: one before, one after.
        const ImeEvents around = deletionEvents(-1, 2, "zażółć", 4); // "zaż|ółć": ż and ó
        QCOMPARE(around.deleteBefore, 2u);
        QCOMPARE(around.deleteAfter, 2u);
        // Past the ends: what there is.
        const ImeEvents past = deletionEvents(-9, 99, "ab", 1);
        QCOMPARE(past.deleteBefore, 1u);
        QCOMPARE(past.deleteAfter, 1u);
    }

    void states()
    {
        QCOMPARE(ibusState(0x0001, false), 0x0001u);          // shift
        QCOMPARE(ibusState(0x0004 | 0x0080, false), 0x0084u); // control, mod5 (AltGr)
        QCOMPARE(ibusState(0x2000 | 0x0001, false), 0x0001u); // (the group's bits are not IBus's)
        QCOMPARE(ibusState(0, true), 1u << 30);               // a release
    }
};

QTEST_GUILESS_MAIN(TestAtramentIbus)
#include "tst_atrament_ibus.moc"
