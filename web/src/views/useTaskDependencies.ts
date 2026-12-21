import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useI18n } from '@/i18n/useI18n';
import { normalizeRpcError, type EditorBlock, type EditorCommand, type TaskItem } from '@/rpc';
import type { TaskDependencyDialogProps } from '@/shell/TaskDependencyDialog';
import {
  addBlockerCommand,
  buildDependencyCandidates,
  removeBlockerCommand,
} from '@/shell/taskDependencies';
import { markdownToPreviewText } from '@/shell/plainText';
import { useAppStore } from '@/store/appStore';

/** The line a task of the list is written on: its id is `<page>#L<0-based line>`. */
export function taskLineFromId(taskId: string): number | null {
  const match = /#L(\d+)$/.exec(taskId);
  return match ? Number(match[1]) : null;
}

/** The task block of `blocks` that the list's `task` stands for, if the page still has it. */
export function findTaskBlock(blocks: readonly EditorBlock[], task: TaskItem): EditorBlock | null {
  const line = taskLineFromId(task.id);
  if (line === null) return null;
  return blocks.find((block) => block.isTask === true && block.line === line) ?? null;
}

interface PageBlocks {
  pageId: string;
  pageTitle: string;
  blocks: EditorBlock[];
}

export interface TaskDependencies {
  /** How many tasks block the one whose status menu is open (0 until its page has loaded). */
  menuDependencyCount: number;
  /** "Dependencies…" of the status menu: opens the dialog on the menu's task. */
  openDependencies: () => Promise<void>;
  /** Props of `TaskDependencyDialog`; its `open` is false while no task's dialog is shown. */
  dialogProps: TaskDependencyDialogProps;
}

/**
 * The Tasks view's way to edit a task's blockers: the same `TaskDependencyDialog` and the same
 * `setBlockDependency` commands as the outliner (`shell/taskDependencies.ts`), on the block that
 * the listed task is written as. The list's items do not carry `dependsOn`, so the task's page is
 * read with `editor.blocks` when the menu opens and again when the dialog is asked for.
 *
 * `onFocusTarget` is called before the dialog opens, so that the dialog gives the focus back to the
 * task's row when it closes.
 */
export function useTaskDependencies(
  menuTask: TaskItem | null,
  onFocusTarget: (task: TaskItem) => void,
): TaskDependencies {
  const { t } = useI18n();
  const client = useAppStore((s) => s.client);
  const runEditorCommand = useAppStore((s) => s.runEditorCommand);
  const pushToast = useAppStore((s) => s.pushToast);

  const [page, setPage] = useState<PageBlocks | null>(null);
  const [subjectBlockId, setSubjectBlockId] = useState<string | null>(null);
  const requestRef = useRef(0);

  const menuTaskId = menuTask?.id ?? null;
  const menuPageId = menuTask?.pageId ?? null;
  const menuPageTitle = menuTask?.pageTitle ?? '';

  const readPage = useCallback(
    async (pageId: string, pageTitle: string): Promise<PageBlocks | null> => {
      if (!client) return null;
      const res = await client.call('editor.blocks', { pageId });
      return { pageId, pageTitle, blocks: res.blocks };
    },
    [client],
  );

  // The menu shows how many blockers its task has: read the page when the menu opens.
  useEffect(() => {
    if (!menuTaskId || !menuPageId) return;
    let cancelled = false;
    void readPage(menuPageId, menuPageTitle)
      .then((next) => {
        if (!cancelled && next) setPage(next);
      })
      .catch(() => {
        // No count rather than another page's: asking for the dialog reads the page again and
        // reports the error then.
        if (!cancelled) setPage(null);
      });
    return () => {
      cancelled = true;
    };
  }, [menuTaskId, menuPageId, menuPageTitle, readPage]);

  const menuDependencyCount = useMemo(() => {
    if (!menuTask || !page || page.pageId !== menuTask.pageId) return 0;
    return findTaskBlock(page.blocks, menuTask)?.dependsOn?.length ?? 0;
  }, [menuTask, page]);

  const openDependencies = useCallback(async () => {
    if (!menuTask) return;
    const task = menuTask;
    onFocusTarget(task);
    const ticket = ++requestRef.current;
    try {
      const fresh = await readPage(task.pageId, task.pageTitle);
      if (ticket !== requestRef.current) return;
      const block = fresh ? findTaskBlock(fresh.blocks, task) : null;
      if (!fresh || !block) {
        pushToast({
          id: `task-deps-missing-${Date.now()}`,
          message: t('taskDepsTaskMissing'),
          tone: 'danger',
        });
        return;
      }
      setPage(fresh);
      setSubjectBlockId(block.id);
    } catch (err) {
      if (ticket !== requestRef.current) return;
      pushToast({
        id: `task-deps-err-${Date.now()}`,
        message: normalizeRpcError(err).message,
        tone: 'danger',
      });
    }
  }, [menuTask, onFocusTarget, pushToast, readPage, t]);

  const subject = useMemo(
    () => (subjectBlockId && page ? (page.blocks.find((b) => b.id === subjectBlockId) ?? null) : null),
    [page, subjectBlockId],
  );

  const candidates = useMemo(
    () =>
      page
        ? buildDependencyCandidates(
            page.blocks.map((b) => ({ ...b, text: markdownToPreviewText(b.text) })),
            page.pageTitle,
            t('emptyBlockPlaceholder'),
          )
        : [],
    [page, t],
  );

  const runCommand = useCallback(
    async (command: EditorCommand) => {
      if (!page) return;
      const pageId = page.pageId;
      try {
        const res = await runEditorCommand(pageId, command);
        if (!res) return;
        setPage((prev) => (prev && prev.pageId === pageId ? { ...prev, blocks: res.blocks } : prev));
      } catch (err) {
        pushToast({
          id: `task-deps-err-${Date.now()}`,
          message: normalizeRpcError(err).message,
          tone: 'danger',
        });
      }
    },
    [page, pushToast, runEditorCommand],
  );

  const dialogProps: TaskDependencyDialogProps = {
    open: Boolean(subject),
    subjectTitle: subject ? markdownToPreviewText(subject.text) : '',
    subjectBlockId: subject?.id ?? '',
    subjectTaskId: subject?.taskId,
    currentBlockerIds: subject?.dependsOn ?? [],
    candidates,
    onAddBlocker: (candidate) => {
      if (subject) void runCommand(addBlockerCommand(subject.id, candidate));
    },
    onRemoveBlocker: (dependencyId) => {
      if (subject) void runCommand(removeBlockerCommand(subject.id, dependencyId));
    },
    onClose: () => {
      requestRef.current += 1;
      setSubjectBlockId(null);
    },
  };

  return { menuDependencyCount, openDependencies, dialogProps };
}
