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
import { useLatestWins } from '@/utils/latestWins';

/** The line a task of the list is written on: its id is `<page>#L<0-based line>`. */
export function taskLineFromId(taskId: string): number | null {
  const match = /#L(\d+)$/.exec(taskId);
  return match ? Number(match[1]) : null;
}

/**
 * Whether a block's line still says the listed task: the task's words in order, and besides them
 * only what the parser takes out of a task's text (`📅 …`, `⛔ …`, `[#A]`, `%%…%%`), which never
 * begins with a letter or a digit.
 */
export function lineSaysTask(blockText: string, taskText: string): boolean {
  const wordsOf = (text: string) => text.split(/\s+/).filter(Boolean);
  const words = wordsOf(taskText);
  let next = 0;
  let inMetadata = false;
  for (const token of wordsOf(blockText.split('\n', 1)[0] ?? '')) {
    if (next < words.length && token === words[next]) {
      next += 1;
      inMetadata = false;
    } else if (inMetadata || !/^[\p{L}\p{N}]/u.test(token)) {
      inMetadata = true;
    } else {
      return false;
    }
  }
  return next === words.length;
}

/**
 * The task block of `blocks` that the list's `task` stands for, if the page still has it there. The
 * list can be older than the page: after a line was added or removed above, the same line number is
 * another task, whose blockers must not be edited in this one's name.
 */
export function findTaskBlock(blocks: readonly EditorBlock[], task: TaskItem): EditorBlock | null {
  const line = taskLineFromId(task.id);
  if (line === null) return null;
  const block = blocks.find((candidate) => candidate.isTask === true && candidate.line === line);
  return block && lineSaysTask(block.text, task.text) ? block : null;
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

  const [menuPage, setMenuPage] = useState<PageBlocks | null>(null);
  const [dialog, setDialog] = useState<{ page: PageBlocks; subjectBlockId: string } | null>(null);
  // The dialog asked for last: another task's menu, closing the dialog and leaving the view end it.
  const dialogGuard = useLatestWins();
  // The dialog's edits, one after another, so that an older answer never replaces a newer one.
  const editsRef = useRef<Promise<void>>(Promise.resolve());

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
    dialogGuard.invalidate();
    let cancelled = false;
    void readPage(menuPageId, menuPageTitle)
      .then((next) => {
        if (!cancelled && next) setMenuPage(next);
      })
      .catch(() => {
        // No count rather than another page's: asking for the dialog reads the page again and
        // reports the error then.
        if (!cancelled) setMenuPage(null);
      });
    return () => {
      cancelled = true;
    };
  }, [menuTaskId, menuPageId, menuPageTitle, readPage, dialogGuard]);

  const menuDependencyCount = useMemo(() => {
    if (!menuTask || !menuPage || menuPage.pageId !== menuTask.pageId) return 0;
    return findTaskBlock(menuPage.blocks, menuTask)?.dependsOn?.length ?? 0;
  }, [menuTask, menuPage]);

  const openDependencies = useCallback(async () => {
    if (!menuTask) return;
    const task = menuTask;
    onFocusTarget(task);
    const ticket = dialogGuard.begin();
    try {
      const fresh = await readPage(task.pageId, task.pageTitle);
      if (!ticket.isCurrent()) return;
      const block = fresh ? findTaskBlock(fresh.blocks, task) : null;
      if (!fresh || !block) {
        pushToast({
          id: `task-deps-missing-${Date.now()}`,
          message: t('taskDepsTaskMissing'),
          tone: 'danger',
        });
        return;
      }
      setDialog({ page: fresh, subjectBlockId: block.id });
    } catch (err) {
      if (!ticket.isCurrent()) return;
      pushToast({
        id: `task-deps-err-${Date.now()}`,
        message: normalizeRpcError(err).message,
        tone: 'danger',
      });
    }
  }, [dialogGuard, menuTask, onFocusTarget, pushToast, readPage, t]);

  const page = dialog?.page ?? null;
  const subject = useMemo(
    () => dialog?.page.blocks.find((b) => b.id === dialog.subjectBlockId) ?? null,
    [dialog],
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
    (command: EditorCommand) => {
      if (!page) return;
      const pageId = page.pageId;
      const ticket = dialogGuard.watch();
      editsRef.current = editsRef.current.then(async () => {
        try {
          const res = await runEditorCommand(pageId, command);
          if (!res || !ticket.isCurrent()) return;
          setDialog((prev) => (prev ? { ...prev, page: { ...prev.page, blocks: res.blocks } } : prev));
        } catch (err) {
          // Said also after the dialog closed: the edit is not in the note.
          pushToast({
            id: `task-deps-err-${Date.now()}`,
            message: normalizeRpcError(err).message,
            tone: 'danger',
          });
        }
      });
    },
    [dialogGuard, page, pushToast, runEditorCommand],
  );

  const dialogProps: TaskDependencyDialogProps = {
    open: Boolean(subject),
    subjectTitle: subject ? markdownToPreviewText(subject.text) : '',
    subjectBlockId: subject?.id ?? '',
    subjectTaskId: subject?.taskId,
    currentBlockerIds: subject?.dependsOn ?? [],
    candidates,
    onAddBlocker: (candidate) => {
      if (subject) runCommand(addBlockerCommand(subject.id, candidate));
    },
    onRemoveBlocker: (dependencyId) => {
      if (subject) runCommand(removeBlockerCommand(subject.id, dependencyId));
    },
    onClose: () => {
      dialogGuard.invalidate();
      setDialog(null);
    },
  };

  return { menuDependencyCount, openDependencies, dialogProps };
}
