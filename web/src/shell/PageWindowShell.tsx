import { ChevronLeft, ChevronRight, CornerDownLeft } from 'lucide-react';
import { Fragment, useCallback, useEffect, useRef, useState } from 'react';
import { Button, EmptyState, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  desktopReturnToMain,
  diagLogEvent,
  isTauriRuntime,
  normalizeRpcError,
  type PageDetail,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { PageView } from '@/views/PageView';
import { ViewErrorBoundary } from './ErrorBoundary';
import { LockScreenOverlay } from './LockScreenOverlay';
import { OverlayErrorBoundary } from './OverlayErrorBoundary';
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

  const canBack = historyIdx > 0;
  const canForward = historyIdx < history.length - 1;

  const goBack = useCallback(() => {
    setHistoryIdx((i) => {
      const next = Math.max(0, i - 1);
      pendingNavIdRef.current = history[next] ?? null;
      return next;
    });
  }, [history]);

  const goForward = useCallback(() => {
    setHistoryIdx((i) => {
      const next = Math.min(history.length - 1, i + 1);
      pendingNavIdRef.current = history[next] ?? null;
      return next;
    });
  }, [history]);

  const handleReturnToMain = useCallback(async () => {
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
          icon={<CornerDownLeft size={14} />}
          aria-label={t('pageWindowReturn')}
          title={`${t('pageWindowReturn')} (Ctrl+Shift+M)`}
          data-testid="page-window-return-btn"
          onClick={() => void handleReturnToMain()}
        >
          <span>{t('pageWindowReturn')}</span>
        </Button>
      </header>

      <main className="page-window__sheet">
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
      {isLocked ? <LockScreenOverlay /> : null}
    </div>
  );
}
