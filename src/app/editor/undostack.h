#pragma once

#include <QObject>

#include <memory>
#include <vector>

namespace brulion::editor {

/// One step of an UndoStack: the part of QUndoCommand the editor uses.
class UndoCommand {
public:
    virtual ~UndoCommand() = default;
    virtual void undo() = 0;
    /// Also run as the step is pushed.
    virtual void redo() = 0;
    /// Steps of the same id other than -1 may merge (mergeWith).
    virtual int id() const { return -1; }
    /// Takes `other`, pushed right after this step (and already done), into this step; false: the
    /// two stay steps of their own.
    virtual bool mergeWith(const UndoCommand *other)
    {
        Q_UNUSED(other)
        return false;
    }
};

/// The editor's history — QUndoStack's behaviour for what PageController uses, in QtCore (QUndoStack
/// is QtGui's since Qt 6, and the app's entry without Qt Quick runs without QtGui: docs/ATRAMENT.md,
/// E5). push() runs the step's redo(), drops the steps that waited to be redone, and merges the step
/// into the last one when their ids match (not -1); undo() and redo() move through the steps;
/// canUndoChanged and canRedoChanged are told after each of them, as QUndoStack tells them.
class UndoStack : public QObject {
    Q_OBJECT
public:
    explicit UndoStack(QObject *parent = nullptr);
    ~UndoStack() override;

    /// Takes `command`.
    void push(UndoCommand *command);
    void undo();
    void redo();
    /// Undoes or redoes the steps up to `index` (clamped), one by one; the index moves once they
    /// are done, as QUndoStack's setIndex().
    void setIndex(int index);
    /// Every step gone.
    void clear();

    bool canUndo() const { return m_index > 0; }
    bool canRedo() const { return m_index < count(); }
    /// How many steps are done (the next to undo is index() - 1).
    int index() const { return m_index; }
    int count() const { return int(m_commands.size()); }
    /// The `i`-th step (0 the oldest), or null.
    const UndoCommand *command(int i) const;
    UndoCommand *command(int i);

Q_SIGNALS:
    void canUndoChanged(bool canUndo);
    void canRedoChanged(bool canRedo);

private:
    void changed();

    std::vector<std::unique_ptr<UndoCommand>> m_commands;
    int m_index = 0;
};

} // namespace brulion::editor
