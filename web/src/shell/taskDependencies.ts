import type { EditorBlock, EditorCommand } from '@/rpc';
import type { DependencyCandidateTask } from './TaskDependencyDialog';
import type { TaskStateValue } from './TaskStatusMenu';

/**
 * What the outliner's block menu and the Tasks view's status menu share when they edit a task's
 * `after::` blockers through `TaskDependencyDialog`: the block's state, the dialog's candidate list
 * and the two `editor.command`s the dialog's buttons send. Everything else (which blocks are
 * offered, where the result is kept) belongs to the caller.
 */

/** A task block's state as the status menu knows it; a block without a keyword is open or done. */
export function normalizeTaskStatus(block: EditorBlock): TaskStateValue {
  const raw = (block.taskStatus ?? '').toLowerCase();
  if (
    raw === 'todo' ||
    raw === 'doing' ||
    raw === 'now' ||
    raw === 'done' ||
    raw === 'waiting' ||
    raw === 'later' ||
    raw === 'cancelled'
  ) {
    return raw;
  }
  return block.done ? 'done' : 'todo';
}

/** The task blocks of one page, as the dependency dialog lists them (candidates for a blocker). */
export function buildDependencyCandidates(
  blocks: readonly EditorBlock[],
  pageTitle: string,
  emptyTitle: string,
): DependencyCandidateTask[] {
  return blocks
    .filter((block) => block.isTask)
    .map((block) => ({
      blockId: block.id,
      taskId: block.taskId ?? '',
      title: block.text || emptyTitle,
      pageTitle,
      status: normalizeTaskStatus(block),
      dependsOn: block.dependsOn ?? [],
      blocked: block.blocked,
    }));
}

/** Makes `candidate` a blocker of the block `subjectBlockId` (it gets an id when it has none). */
export function addBlockerCommand(
  subjectBlockId: string,
  candidate: DependencyCandidateTask,
): EditorCommand {
  return {
    type: 'setBlockDependency',
    blockId: subjectBlockId,
    action: 'add',
    dependencyId: candidate.taskId,
    targetBlockId: candidate.blockId,
  };
}

/** Removes the blocker `dependencyId` from the block `subjectBlockId`. */
export function removeBlockerCommand(subjectBlockId: string, dependencyId: string): EditorCommand {
  return {
    type: 'setBlockDependency',
    blockId: subjectBlockId,
    action: 'remove',
    dependencyId,
  };
}
