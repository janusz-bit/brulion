#include "undostack.h"

#include <algorithm>

namespace brulion::editor {

UndoStack::UndoStack(QObject *parent) : QObject(parent) { }

UndoStack::~UndoStack() = default;

void UndoStack::push(UndoCommand *command)
{
    std::unique_ptr<UndoCommand> step(command);
    step->redo();
    // What waited to be redone goes (QUndoStack: before it tries to merge).
    m_commands.resize(std::size_t(m_index));
    UndoCommand *last = m_index > 0 ? m_commands[std::size_t(m_index - 1)].get() : nullptr;
    if (last && last->id() != -1 && last->id() == step->id() && last->mergeWith(step.get())) {
        changed();
        return;
    }
    m_commands.push_back(std::move(step));
    ++m_index;
    changed();
}

void UndoStack::undo()
{
    if (m_index == 0)
        return;
    // (The index moves after the step, as QUndoStack's: the step sees where it was.)
    m_commands[std::size_t(m_index - 1)]->undo();
    --m_index;
    changed();
}

void UndoStack::redo()
{
    if (m_index == count())
        return;
    m_commands[std::size_t(m_index)]->redo();
    ++m_index;
    changed();
}

void UndoStack::setIndex(int index)
{
    index = std::clamp(index, 0, count());
    int at = m_index;
    while (at < index)
        m_commands[std::size_t(at++)]->redo();
    while (at > index)
        m_commands[std::size_t(--at)]->undo();
    m_index = index;
    changed();
}

void UndoStack::clear()
{
    if (m_commands.empty() && m_index == 0)
        return;
    m_commands.clear();
    m_index = 0;
    changed();
}

const UndoCommand *UndoStack::command(int i) const
{
    return i >= 0 && i < count() ? m_commands[std::size_t(i)].get() : nullptr;
}

UndoCommand *UndoStack::command(int i)
{
    return i >= 0 && i < count() ? m_commands[std::size_t(i)].get() : nullptr;
}

void UndoStack::changed()
{
    Q_EMIT canUndoChanged(canUndo());
    Q_EMIT canRedoChanged(canRedo());
}

} // namespace brulion::editor

// Its moc here, not in brulion_editor_model's one moc file (AUTOMOC's mocs_compilation.cpp), which
// the app's entry links for any of the library's QObjects (docs/ATRAMENT.md, E1).
#include "moc_undostack.cpp"
