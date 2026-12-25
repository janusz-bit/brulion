import { AlertTriangle, ChevronLeft, ChevronRight, CornerDownLeft } from 'lucide-react';
import {
  Fragment,
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  useSyncExternalStore,
} from 'react';
import { Button, EmptyState, Spinner, ToastStack } from '@/components';
import { translate } from '@/i18n';
import { useI18n } from '@/i18n/useI18n';
import {
  desktopReturnToMain,
  diagLogEvent,
  isTauriRuntime,
  normalizeRpcError,
  subscribeNotebookLeaving,
  toastInMainWindow,
  windowHold,
  type PageDetail,
} from '@/rpc';
import { leaveWindow, showsEncryptedText, useAppStore } from '@/store/appStore';
import { PageView } from '@/views/PageView';
import {
  holdsNotSavedText,
  isNotSavedToast,
  saveOpenFields,
  settleWithin,
  leftTextsAnswered,
  unsavedTexts,
} from './draftFlush';
import { ViewErrorBoundary } from './ErrorBoundary';
import { LockScreenOverlay } from './LockScreenOverlay';
import { OverlayErrorBoundary } from './OverlayErrorBoundary';
import { UnsavedSourceQuestion } from './UnsavedSourceQuestion';
import { focusIfAllowed } from './focusGuard';
import { unsavedDrafts, type UnsavedDraft, watchSessionDrafts } from './sessionDrafts';
import { leaveSources, useUnsavedSources } from './sourceSaves';
import { copyNotSaved } from './typedField';
import { WritingDialog } from './WritingDialog';
import { useAppLockActivity } from './useAppLockActivity';
import { useEncryptedNotesLock } from './useEncryptedNotesLock';

export interface PageWindowShellProps {
  initialPageId: string;
}

async function closeCurrentOsWindow(): Promise<void> {
  if (!isTauriRuntime()) return;
  try {
    const { getCurrentWindow } = await import('@tauri-apps/api/window');
    await getCurrentWindow().close();
  } catch {
    window.close();
  }
}

/** The shell closes the window when nothing is heard of it; it is told that the user is asked. */
function holdWindow(): void {
  windowHold().catch((err: unknown) => {
    const reason = normalizeRpcError(err).message;
    void diagLogEvent('app', 'error', `a note's window closes while it asks: ${reason}`);
  });
}

/** Whoever closes this window (its button, Ctrl+W, the shell): what is typed in it is saved first. */
function useCloseAfterSaving(): void {
  useEffect(() => {
    if (!isTauriRuntime()) return;
    let isDisposed = false;
    let unlisten: (() => void) | null = null;
    void (async () => {
      try {
        const { getCurrentWindow } = await import('@tauri-apps/api/window');
        const stop = await getCurrentWindow().onCloseRequested(async (event) => {
          if (!(await leaveWindow(holdWindow))) event.preventDefault();
        });
        if (isDisposed) stop();
        else unlisten = stop;
      } catch (err) {
        const reason = normalizeRpcError(err).message;
        void diagLogEvent('app', 'warning', `a note's window closes without saving: ${reason}`);
      }
    })();
    return () => {
      isDisposed = true;
      unlisten?.();
    };
  }, []);
}

/** How long a save before the notebook is left is waited for here: a little less than the shell waits. */
const SAVE_BEFORE_LEAVING_MS = 2_500;

/** The window goes with its notebook, and the main window says so, and what was lost here. */
async function closeWithNotebook(): Promise<void> {
  const { ready, language, vaultName, toasts } = useAppStore.getState();
  try {
    if (ready) {
      const message = translate(language, 'pageWindowsClosedToast', { name: vaultName });
      await toastInMainWindow(`note-windows-closed-${Date.now()}`, message);
    }
    for (const { id, message, tone } of toasts.filter(isNotSavedToast)) {
      await toastInMainWindow(`${id}-${Date.now()}`, message, tone);
    }
  } catch (err) {
    const reason = normalizeRpcError(err).message;
    void diagLogEvent('app', 'warning', `a note's window closes and nobody says so: ${reason}`);
  }
  await closeCurrentOsWindow();
}

interface HeldWork {
  /** The texts on the screen. */
  texts: string[];
  /** Drafts that are on the screen of nobody (a table is one of the texts while its editor is). */
  hasDrafts: boolean;
  /** Drafts of a note that is locked: they are there again once it is unlocked. */
  hasLockedDrafts: boolean;
}

/**
 * The note is one of the notebook the window was opened from. What is typed is saved before that
 * notebook is left; after it the window closes, unless a text or a draft is only here: what it holds
 * is answered then, for the window to say so.
 */
function useNotebookOfWindow(): HeldWork | null {
  const notebookIsAway = useAppStore((s) => s.notebookIsAway);
  const hasMessage = useAppStore((s) => s.toasts.some(holdsNotSavedText));
  // (Read again without it: the text of an encrypted note goes with its key.)
  const showsSecret = useAppStore(showsEncryptedText);
  const pageId = useAppStore((s) => s.activePage?.id);
  const [texts, setTexts] = useState<string[] | null>(null);
  const hasDraft = (isHeld: (draft: UnsavedDraft) => boolean) => () => unsavedDrafts().some(isHeld);
  const hasDrafts = useSyncExternalStore(
    watchSessionDrafts,
    hasDraft(
      (draft) =>
        !draft.hidden && !(texts?.length && draft.kind === 'table' && draft.pageId === pageId),
    ),
  );
  const hasLockedDrafts = useSyncExternalStore(watchSessionDrafts, hasDraft(({ hidden }) => hidden));
  useEffect(
    () => subscribeNotebookLeaving(() => settleWithin(saveOpenFields(), SAVE_BEFORE_LEAVING_MS)),
    [],
  );
  useEffect(() => {
    if (!notebookIsAway) return;
    let isOver = false;
    void (async () => {
      // (A save still on its way is answered first.)
      await Promise.allSettled(saveOpenFields());
      await leftTextsAnswered();
      if (!isOver) setTexts(unsavedTexts());
    })();
    return () => {
      isOver = true;
      setTexts(null);
    };
  }, [notebookIsAway, showsSecret]);
  const holdsNothing = texts?.length === 0 && !hasMessage && !hasDrafts && !hasLockedDrafts;
  useEffect(() => {
    if (holdsNothing) void closeWithNotebook();
  }, [holdsNothing]);
  return holdsNothing || !texts ? null : { texts, hasDrafts, hasLockedDrafts };
}

async function setCurrentOsWindowTitle(title: string): Promise<void> {
  if (!isTauriRuntime()) return;
  try {
    const { getCurrentWindow } = await import('@tauri-apps/api/window');
    await getCurrentWindow().setTitle(title);
  } catch (err) {
    const reason = err instanceof Error ? err.message : String(err);
    void diagLogEvent('app', 'warning', `the title of a note's window was not changed: ${reason}`);
  }
}

async function getCurrentWindowLabel(): Promise<string | undefined> {
  if (!isTauriRuntime()) return undefined;
  try {
    const { getCurrentWindow } = await import('@tauri-apps/api/window');
    return getCurrentWindow().label;
  } catch {
    return undefined;
  }
}

export function PageWindowShell({ initialPageId }: PageWindowShellProps) {
  const { t } = useI18n();
  const ready = useAppStore((s) => s.ready);
  const client = useAppStore((s) => s.client);
  const activePage = useAppStore((s) => s.activePage);
  const openPage = useAppStore((s) => s.openPage);
  const isLocked = useAppStore((s) => s.lockStatus.locked);
  const writingDialog = useAppStore((s) => s.writingDialog);
  const closeWritingDialog = useAppStore((s) => s.closeWritingDialog);
  const toasts = useAppStore((s) => s.toasts);
  const dismissToast = useAppStore((s) => s.dismissToast);
  const unsavedSources = useUnsavedSources((s) => s.asked);
  const notebookIsAway = useAppStore((s) => s.notebookIsAway);
  const vaultName = useAppStore((s) => s.vaultName);
  const kept = useNotebookOfWindow();
  const sheetRef = useRef<HTMLElement | null>(null);
  const leftFieldRef = useRef<HTMLElement | null>(null);
  // Nothing takes what a field hands over when it is left: it stays open, with its text. It has no
  // keys meanwhile (WebKitGTK leaves the focus in a field that becomes inert, and writes there).
  useLayoutEffect(() => {
    const sheet = sheetRef.current;
    if (!notebookIsAway || !sheet) return;
    const hold = (event: FocusEvent) => event.stopPropagation();
    sheet.addEventListener('focusout', hold, true);
    const field = document.activeElement;
    leftFieldRef.current = field instanceof HTMLElement && sheet.contains(field) ? field : null;
    leftFieldRef.current?.blur();
    return () => sheet.removeEventListener('focusout', hold, true);
  }, [notebookIsAway]);
  useLayoutEffect(() => {
    if (!notebookIsAway) focusIfAllowed(leftFieldRef.current);
  }, [notebookIsAway]);
  useCloseAfterSaving();

  const [history, setHistory] = useState<string[]>([initialPageId]);
  const [historyIdx, setHistoryIdx] = useState(0);
  const [page, setPage] = useState<PageDetail | null>(null);
  const [loading, setLoading] = useState(true);
  const [missing, setMissing] = useState(false);
  const pendingNavIdRef = useRef<string | null>(initialPageId);

  const currentPageId = history[historyIdx] ?? initialPageId;

  useEncryptedNotesLock();
  useAppLockActivity(true);

  // Nothing is read behind the lock. A note it kept from being read is read after the unlock.
  const awaitsUnlock = isLocked && loading;
  useEffect(() => {
    if (!ready || !client || !currentPageId || awaitsUnlock) return;
    let cancelled = false;
    pendingNavIdRef.current = currentPageId;
    setLoading(true);
    setMissing(false);
    void openPage(currentPageId)
      .then(async () => {
        const loaded = await client.call('page.read', { pageId: currentPageId });
        if (!cancelled) {
          if (pendingNavIdRef.current === currentPageId) {
            pendingNavIdRef.current = null;
          }
          // The store's page is the newer one: a note may have been locked since this was read.
          const { activePage: shown } = useAppStore.getState();
          setPage(shown?.id === currentPageId ? shown : loaded);
          setLoading(false);
        }
      })
      .catch((err: unknown) => {
        // (`lock.changed` is on its way: the note still loads.)
        if (!cancelled && normalizeRpcError(err).code !== 'locked') {
          if (pendingNavIdRef.current === currentPageId) {
            pendingNavIdRef.current = null;
          }
          setPage(null);
          setMissing(true);
          setLoading(false);
        }
      });
    return () => {
      cancelled = true;
    };
  }, [ready, client, currentPageId, openPage, awaitsUnlock]);

  // Keep synced with store edits to the open page
  useEffect(() => {
    if (activePage && activePage.id === currentPageId) {
      setPage(activePage);
    }
  }, [activePage, currentPageId]);

  // The system shows the title wherever it lists the windows: behind the lock it names no note.
  const windowTitle = isLocked
    ? t('appName')
    : t('pageWindowTitle', { title: page?.title || t('untitledPage') });
  // (Until the note is read, the system's title is the one the window was made with.)
  const titleKnown = isLocked || page !== null;
  useEffect(() => {
    document.title = windowTitle;
    if (titleKnown) void setCurrentOsWindowTitle(windowTitle);
  }, [windowTitle, titleKnown]);

  // (The other notebook may have a page of the same name.)
  const canBack = !notebookIsAway && historyIdx > 0;
  const canForward = !notebookIsAway && historyIdx < history.length - 1;

  const goBy = useCallback(
    async (step: number) => {
      if (useAppStore.getState().notebookIsAway) return;
      const leave = leaveSources();
      if (leave !== true && !(await leave)) return;
      setHistoryIdx((i) => {
        const next = Math.min(history.length - 1, Math.max(0, i + step));
        pendingNavIdRef.current = history[next] ?? null;
        return next;
      });
    },
    [history],
  );
  const goBack = useCallback(() => void goBy(-1), [goBy]);
  const goForward = useCallback(() => void goBy(1), [goBy]);

  const handleReturnToMain = useCallback(async () => {
    if (useAppStore.getState().notebookIsAway) return;
    // (The window is about to close, which would ask too: after the main one shows the page.)
    if (!(await leaveWindow()) || useAppStore.getState().notebookIsAway) return;
    const label = await getCurrentWindowLabel();
    await desktopReturnToMain(currentPageId, label);
    if (!isTauriRuntime()) {
      window.location.search = '';
    }
  }, [currentPageId]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (useAppStore.getState().lockStatus.locked) return;
      const mod = event.ctrlKey || event.metaKey;
      if (event.altKey && event.key === 'ArrowLeft') {
        event.preventDefault();
        goBack();
      } else if (event.altKey && event.key === 'ArrowRight') {
        event.preventDefault();
        goForward();
      } else if (mod && event.shiftKey && event.key.toLowerCase() === 'm') {
        event.preventDefault();
        void handleReturnToMain();
      } else if (mod && event.key.toLowerCase() === 'w') {
        event.preventDefault();
        void closeCurrentOsWindow();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [goBack, goForward, handleReturnToMain]);

  const folderSegments: string[] = (page?.folderName ?? '')
    .split('/')
    .map((s) => s.trim())
    .filter(Boolean);
  const collapsedFolders: string[] =
    folderSegments.length > 2
      ? [folderSegments[0]!, '…', folderSegments[folderSegments.length - 1]!]
      : folderSegments;

  // Keep history updated if user navigates to another page via wikilink inside PageView
  useEffect(() => {
    if (!activePage?.id) return;
    if (pendingNavIdRef.current !== null) {
      if (activePage.id === pendingNavIdRef.current) {
        pendingNavIdRef.current = null;
      }
      return;
    }
    if (activePage.id === currentPageId) return;
    setHistory((prev) => [...prev.slice(0, historyIdx + 1), activePage.id]);
    setHistoryIdx((i) => i + 1);
  }, [activePage?.id, currentPageId, historyIdx]);

  return (
    <div
      className="window-root window-root--page"
      data-testid="page-window-shell"
      data-window="page"
    >
      <header className="page-window__bar" role="banner" data-tauri-drag-region="">
        <nav className="page-window__nav" aria-label={t('pageWindowHistoryAria')}>
          <Button
            type="button"
            variant="icon"
            size="sm"
            disabled={!canBack}
            aria-label={t('pageWindowBack')}
            title={`${t('pageWindowBack')} (Alt+←)`}
            data-testid="page-window-back-btn"
            icon={<ChevronLeft size={15} />}
            onClick={goBack}
          />
          <Button
            type="button"
            variant="icon"
            size="sm"
            disabled={!canForward}
            aria-label={t('pageWindowForward')}
            title={`${t('pageWindowForward')} (Alt+→)`}
            data-testid="page-window-forward-btn"
            icon={<ChevronRight size={15} />}
            onClick={goForward}
          />
        </nav>

        <nav
          className="page-window__crumbs"
          aria-label={t('pageWindowBreadcrumbAria')}
          data-testid="page-window-breadcrumb"
        >
          {collapsedFolders.map((seg, idx) => (
            <Fragment key={`${seg}-${idx}`}>
              <span className="page-window__crumb">{seg}</span>
              <span className="page-window__crumb-sep" aria-hidden="true">
                /
              </span>
            </Fragment>
          ))}
          <span className="page-window__title" aria-current="page" data-testid="page-window-title">
            {page?.title || t('untitledPage')}
          </span>
        </nav>

        <Button
          type="button"
          variant="ghost"
          size="sm"
          disabled={notebookIsAway}
          icon={<CornerDownLeft size={14} />}
          aria-label={t('pageWindowReturn')}
          title={`${t('pageWindowReturn')} (Ctrl+Shift+M)`}
          data-testid="page-window-return-btn"
          onClick={() => void handleReturnToMain()}
        >
          <span>{t('pageWindowReturn')}</span>
        </Button>
      </header>

      {kept ? (
        <div
          className="m10a-banner m10a-banner--error page-window__away"
          role="alert"
          data-testid="page-window-away"
        >
          <AlertTriangle size={16} aria-hidden="true" />
          <span>
            {t('pageWindowNotebookNotOpen', { name: vaultName })}
            {kept.texts.length > 0 ? ` ${t('pageWindowTextStays')}` : null}
            {kept.hasDrafts ? ` ${t('pageWindowWorkStays')}` : null}
            {kept.hasLockedDrafts ? ` ${t('pageWindowLockedWorkStays')}` : null}
          </span>
          {kept.texts.length > 0 ? (
            <div className="m10a-banner__actions">
              <Button
                type="button"
                variant="secondary"
                size="sm"
                data-testid="page-window-copy-btn"
                onClick={() => void copyNotSaved(unsavedTexts().join('\n\n'), 'page-window')}
              >
                {t('pageWindowCopyUnsaved')}
              </Button>
            </div>
          ) : null}
        </div>
      ) : null}
      <main
        ref={sheetRef}
        className="page-window__sheet"
        {...(notebookIsAway ? { inert: true } : {})}
      >
        {loading || !ready ? (
          <div className="shell-lazy-fallback">
            <Spinner size={20} label={t('loading')} />
          </div>
        ) : missing || !page ? (
          <EmptyState
            message={t('pageWindowMissing')}
            action={
              <Button
                type="button"
                variant="secondary"
                size="sm"
                onClick={() => void handleReturnToMain()}
              >
                {t('pageWindowReturn')}
              </Button>
            }
          />
        ) : (
          <ViewErrorBoundary scope="view" name="page-window" resetKey={page.id}>
            <PageView pageOverride={page} isStandaloneWindow />
          </ViewErrorBoundary>
        )}
      </main>

      <OverlayErrorBoundary
        name="writing-dialog"
        open={Boolean(writingDialog?.open)}
        onClose={closeWritingDialog}
      >
        <WritingDialog />
      </OverlayErrorBoundary>
      <OverlayErrorBoundary
        name="unsaved-source"
        open={Boolean(unsavedSources)}
        onClose={() => useUnsavedSources.getState().answer(false)}
      >
        <UnsavedSourceQuestion />
      </OverlayErrorBoundary>
      {isLocked ? <LockScreenOverlay /> : null}
      <ToastStack toasts={toasts} onDismiss={dismissToast} closeLabel={t('close')} />
    </div>
  );
}
