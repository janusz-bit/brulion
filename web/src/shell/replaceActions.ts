/**
 * Replacing in the whole notebook and taking it back, with what each of them tells (docs/UI.md
 * "Replace in the whole notebook"). The Undo stands in a toast, so it works after the window was
 * closed and from any view: everything here goes through the store, not through a component.
 */
import type { ToastItem } from '@/components';
import { translate, translatePlural } from '@/i18n';
import { normalizeRpcError, type ReplacePageRef, type RpcParams, type UiLanguage } from '@/rpc';
import { useAppStore } from '@/store/appStore';

/** How many pages a toast names; it says how many more there are. */
const NAMED_PAGES = 3;
/** The Undo of a change of many notes waits longer than a usual toast's action. */
const UNDO_TOAST_MS = 30_000;

let toastCount = 0;
const toastId = (kind: string) => `replace-${kind}-${Date.now()}-${(toastCount += 1)}`;

/** The toast whose Undo still works: only the last replace can be taken back. */
let undoToast: string | null = null;

/** A toast's one action, used once: the toast goes as it starts. */
function actionToast(toast: ToastItem & { onAction: () => void }): void {
  const { pushToast, dismissToast } = useAppStore.getState();
  pushToast({
    ...toast,
    onAction: () => {
      dismissToast(toast.id);
      toast.onAction();
    },
  });
}

/** `Żółw, Plan, Zakupy and 4 more`; a page whose title another one has too is named by its path. */
export function namedPages(language: UiLanguage, pages: ReplacePageRef[]): string {
  const names = pages.slice(0, NAMED_PAGES).map((page) => {
    const twins = pages.filter((other) => other.pageTitle === page.pageTitle).length;
    return twins > 1 || !page.pageTitle ? page.pageId.replace(/\.md$/i, '') : page.pageTitle;
  });
  const shown = names.join(', ');
  return pages.length > names.length
    ? translate(language, 'replaceNamesMore', { names: shown, count: pages.length - names.length })
    : shown;
}

/**
 * Applies a replace and tells what came of it: a toast with an Undo for what was written, and
 * one for the pages left alone, each named. Rejects when the whole call failed.
 */
export async function applyReplaceInNotebook(
  params: RpcParams<'replace.apply'>,
  onUndone?: () => void,
): Promise<void> {
  const res = await useAppStore.getState().applyReplace(params);
  if (!res) return;
  const { language, pushToast } = useAppStore.getState();
  if (res.changed.length > 0) {
    pushToast({
      id: toastId('changed'),
      message: translate(language, 'replaceLeftChangedToast', {
        names: namedPages(language, res.changed),
      }),
      tone: 'warning',
      durationMs: UNDO_TOAST_MS,
    });
  }
  if (res.failed.length > 0) {
    pushToast({
      id: toastId('failed'),
      message: translate(language, 'replaceFailedToast', {
        names: namedPages(language, res.failed),
      }),
      tone: 'danger',
      durationMs: UNDO_TOAST_MS,
    });
  }
  const token = res.undoToken;
  if (token) {
    if (undoToast) useAppStore.getState().dismissToast(undoToast);
    undoToast = toastId('applied');
    actionToast({
      id: undoToast,
      message: translate(language, 'replaceAppliedToast', {
        occurrences: translatePlural(language, 'replaceOccurrencesCount', res.replacedCount),
        pages: translatePlural(language, 'replacePagesCount', res.modifiedPages),
      }),
      tone: 'success',
      actionLabel: translate(language, 'commonUndo'),
      onAction: () => void undoReplaceInNotebook(token, onUndone),
      durationMs: UNDO_TOAST_MS,
    });
  }
}

/** Undoes the replace `token` stands for and tells which pages it left, and why. Never rejects. */
export async function undoReplaceInNotebook(token: string, onUndone?: () => void): Promise<void> {
  const { undoReplace, pushToast } = useAppStore.getState();
  const language = () => useAppStore.getState().language;
  const again = () => void undoReplaceInNotebook(token, onUndone);
  try {
    const res = await undoReplace(token);
    if (!res) return;
    if (res.restoredPages > 0) {
      pushToast({
        id: toastId('undone'),
        message: translate(language(), 'replaceUndoneToast', {
          pages: translatePlural(language(), 'replacePagesCount', res.restoredPages),
        }),
        tone: 'success',
      });
    }
    if (res.changed.length > 0) {
      pushToast({
        id: toastId('undo-left'),
        message: translate(language(), 'replaceUndoLeftToast', {
          names: namedPages(language(), res.changed),
        }),
        tone: 'warning',
        durationMs: UNDO_TOAST_MS,
      });
    }
    if (res.failed.length > 0) {
      actionToast({
        id: toastId('undo-failed'),
        message: translate(language(), 'replaceFailedToast', {
          names: namedPages(language(), res.failed),
        }),
        tone: 'danger',
        actionLabel: translate(language(), 'commonRetry'),
        onAction: again,
        durationMs: UNDO_TOAST_MS,
      });
    }
    onUndone?.();
  } catch (err) {
    const error = normalizeRpcError(err);
    if (error.code === 'not_found' || error.code === 'vault_not_open') {
      pushToast({
        id: toastId('undo-gone'),
        message: translate(language(), 'replaceUndoGone'),
        tone: 'warning',
      });
      return;
    }
    actionToast({
      id: toastId('undo-error'),
      message: error.message,
      tone: 'danger',
      actionLabel: translate(language(), 'commonRetry'),
      onAction: again,
      durationMs: UNDO_TOAST_MS,
    });
  }
}
