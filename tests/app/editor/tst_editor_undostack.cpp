// UndoStack (src/app/editor/undostack.h): QUndoStack's behaviour for what PageController uses — a
// pushed step done at once, the steps waiting to be redone dropped by a push, steps of one id merged,
// undo and redo moving the index after the step (which sees where it was), clear, the signals.
#include "undostack.h"

#include <QSignalSpy>
#include <QStringList>
#include <QTest>

using namespace brulion::editor;
using namespace Qt::StringLiterals;

namespace {

// A step that writes what is done to it, with an id and words it merges.
class Step : public UndoCommand {
public:
    Step(QStringList *log, QString words, int id = -1, const UndoStack *stack = nullptr)
        : m_log(log), m_words(std::move(words)), m_id(id), m_stack(stack)
    { }
    void undo() override { m_log->append(u"undo "_s + m_words + at()); }
    void redo() override { m_log->append(u"redo "_s + m_words + at()); }
    int id() const override { return m_id; }
    bool mergeWith(const UndoCommand *other) override
    {
        m_words += static_cast<const Step *>(other)->m_words;
        return true;
    }
    QString words() const { return m_words; }

private:
    QString at() const { return m_stack ? u" @"_s + QString::number(m_stack->index()) : QString(); }
    QStringList *m_log;
    QString m_words;
    int m_id;
    const UndoStack *m_stack;
};

} // namespace

class TestUndoStack : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void pushDoesTheStep()
    {
        QStringList log;
        UndoStack stack;
        QVERIFY(!stack.canUndo() && !stack.canRedo());
        stack.push(new Step(&log, u"zażółć"_s));
        QCOMPARE(log, QStringList{u"redo zażółć"_s});
        QCOMPARE(stack.index(), 1);
        QCOMPARE(stack.count(), 1);
        QVERIFY(stack.canUndo() && !stack.canRedo());
    }

    // The step sees the index before it moves (PageController's undo token reads it there).
    void undoAndRedoMoveAfterTheStep()
    {
        QStringList log;
        UndoStack stack;
        stack.push(new Step(&log, u"a"_s, -1, &stack));
        stack.push(new Step(&log, u"b"_s, -1, &stack));
        log.clear();
        stack.undo();
        stack.undo();
        stack.undo(); // nothing left: nothing happens
        QCOMPARE(log, (QStringList{u"undo b @2"_s, u"undo a @1"_s}));
        QCOMPARE(stack.index(), 0);
        QVERIFY(!stack.canUndo() && stack.canRedo());
        log.clear();
        stack.redo();
        stack.redo();
        stack.redo(); // nothing to redo: nothing happens
        QCOMPARE(log, (QStringList{u"redo a @0"_s, u"redo b @1"_s}));
        QCOMPARE(stack.index(), 2);
    }

    void pushDropsWhatWaitedToBeRedone()
    {
        QStringList log;
        UndoStack stack;
        stack.push(new Step(&log, u"a"_s));
        stack.push(new Step(&log, u"b"_s));
        stack.undo();
        stack.push(new Step(&log, u"c"_s));
        QCOMPARE(stack.count(), 2);
        QCOMPARE(static_cast<const Step *>(stack.command(1))->words(), u"c"_s);
        QVERIFY(!stack.canRedo());
    }

    // Typing: steps of one id (not -1) become one; another id or -1 stays a step of its own.
    void stepsOfOneIdMerge()
    {
        QStringList log;
        UndoStack stack;
        stack.push(new Step(&log, u"g"_s, 1));
        stack.push(new Step(&log, u"ę"_s, 1));
        stack.push(new Step(&log, u"ś"_s, 1));
        QCOMPARE(stack.count(), 1);
        QCOMPARE(static_cast<const Step *>(stack.command(0))->words(), u"gęś"_s);
        stack.push(new Step(&log, u"x"_s, 2));
        stack.push(new Step(&log, u"y"_s, -1));
        stack.push(new Step(&log, u"z"_s, -1));
        QCOMPARE(stack.count(), 4);
        // A step is never merged into an undone one: it goes, and the last done one (-1 here)
        // takes no merge.
        stack.undo();
        stack.push(new Step(&log, u"!"_s, -1));
        QCOMPARE(stack.count(), 4);
        QCOMPARE(static_cast<const Step *>(stack.command(3))->words(), u"!"_s);
        // Back to "x" (id 2): the next step of id 2 merges into it, as QUndoStack's does.
        stack.undo();
        stack.undo();
        stack.push(new Step(&log, u"?"_s, 2));
        QCOMPARE(stack.count(), 2);
        QCOMPARE(static_cast<const Step *>(stack.command(1))->words(), u"x?"_s);
    }

    // Back several steps at once (PageController joins Vim's steps so): each undone in turn, the
    // index moved once they are; clamped to the steps there are.
    void setIndexWalksStepByStep()
    {
        QStringList log;
        UndoStack stack;
        for (const QString &w : {u"a"_s, u"b"_s, u"c"_s})
            stack.push(new Step(&log, w, -1, &stack));
        log.clear();
        stack.setIndex(1);
        QCOMPARE(log, (QStringList{u"undo c @3"_s, u"undo b @3"_s}));
        QCOMPARE(stack.index(), 1);
        log.clear();
        stack.setIndex(99);
        QCOMPARE(log, (QStringList{u"redo b @1"_s, u"redo c @1"_s}));
        QCOMPARE(stack.index(), 3);
        stack.setIndex(-5);
        QCOMPARE(stack.index(), 0);
    }

    void clearForgetsEverything()
    {
        QStringList log;
        UndoStack stack;
        stack.push(new Step(&log, u"a"_s));
        stack.push(new Step(&log, u"b"_s));
        stack.undo();
        QSignalSpy undo(&stack, &UndoStack::canUndoChanged);
        QSignalSpy redo(&stack, &UndoStack::canRedoChanged);
        stack.clear();
        QCOMPARE(stack.count(), 0);
        QCOMPARE(stack.index(), 0);
        QCOMPARE(undo.size(), 1);
        QCOMPARE(undo.last().at(0).toBool(), false);
        QCOMPARE(redo.last().at(0).toBool(), false);
        stack.clear(); // (already empty: nothing told)
        QCOMPARE(undo.size(), 1);
    }

    // As QUndoStack: both told after every push, undo and redo (the editor's buttons follow).
    void signalsAfterEveryChange()
    {
        QStringList log;
        UndoStack stack;
        QSignalSpy undo(&stack, &UndoStack::canUndoChanged);
        QSignalSpy redo(&stack, &UndoStack::canRedoChanged);
        stack.push(new Step(&log, u"a"_s, 1));
        stack.push(new Step(&log, u"b"_s, 1)); // merged: told too
        stack.undo();
        stack.redo();
        QCOMPARE(undo.size(), 4);
        QCOMPARE(redo.size(), 4);
        QCOMPARE(undo.at(2).at(0).toBool(), false);
        QCOMPARE(redo.at(2).at(0).toBool(), true);
    }

    void commandsOutsideAreNull()
    {
        UndoStack stack;
        QVERIFY(!stack.command(0));
        QVERIFY(!stack.command(-1));
    }
};

QTEST_GUILESS_MAIN(TestUndoStack)
#include "tst_editor_undostack.moc"
