import { CloudDownload, CloudOff, RefreshCw, ShieldAlert } from 'lucide-react';
import { useMemo } from 'react';
import { BrulionIcon, Kbd, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { isTauriRuntime, isWasmRuntime } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { usePwaState } from './usePwaState';

export function StatusBar() {
  const { t } = useI18n();
  const syncStatus = useAppStore((s) => s.syncStatus);
  const syncProgress = useAppStore((s) => s.syncProgress);
  const syncPendingDeletions = useAppStore((s) => s.syncPendingDeletions);
  const conflicts = useAppStore((s) => s.conflicts);
  const upcomingReminder = useAppStore((s) => s.upcomingReminder);
  const waitingAgents = useAppStore((s) => s.waitingAgentsCount);
  const runningAgents = useAppStore((s) => s.runningAgentsCount);
  const totalPages = useAppStore((s) => s.tree?.totalPages ?? 0);
  const activePage = useAppStore((s) => s.activePage);
  const activeDestination = useAppStore((s) => s.activeDestination);
  const openTasks = useAppStore((s) => s.taskCounts.open);
  const unreadNotifications = useAppStore((s) => s.notificationsUnreadCount);
  const notificationsOpen = useAppStore((s) => s.notificationsOpen);
  const lockEnabled = useAppStore((s) => s.lockStatus.enabled);
  const pinConfigured = useAppStore((s) => s.lockStatus.pinConfigured);
  const vimModeEnabled = useAppStore((s) => s.vimModeEnabled);
  const vimStatusText = useAppStore((s) => s.vimStatusText);
  const vimCommandBuffer = useAppStore((s) => s.vimCommandBuffer);
  const activeThemePath = useAppStore((s) => s.activeThemePath);
  const triggerSync = useAppStore((s) => s.triggerSync);
  const openSettingsSection = useAppStore((s) => s.openSettingsSection);
  const setSyncDeletionGuardOpen = useAppStore((s) => s.setSyncDeletionGuardOpen);
  const navigate = useAppStore((s) => s.navigate);
  const setPaletteOpen = useAppStore((s) => s.setPaletteOpen);
  const setSwitcherOpen = useAppStore((s) => s.setSwitcherOpen);
  const setShortcutsOpen = useAppStore((s) => s.setShortcutsOpen);
  const setConflictModalOpen = useAppStore((s) => s.setConflictModalOpen);
  const setNotificationsOpen = useAppStore((s) => s.setNotificationsOpen);
  const openMaintenanceTab = useAppStore((s) => s.openMaintenanceTab);
  const setAppLockModalOpen = useAppStore((s) => s.setAppLockModalOpen);
  const lockVault = useAppStore((s) => s.lockVault);
  const toggleVimMode = useAppStore((s) => s.toggleVimMode);
  const setThemePagesModalOpen = useAppStore((s) => s.setThemePagesModalOpen);
  const pwa = usePwaState();
  const isBrowserRuntime = !isTauriRuntime() && isWasmRuntime();
  const pwaPillState: 'update' | 'offline' | 'cached' | null = !isBrowserRuntime
    ? null
    : pwa.updateWaiting
      ? 'update'
      : pwa.offline
        ? 'offline'
        : pwa.cacheReady
          ? 'cached'
          : null;

  const pageCounts = useMemo(() => {
    if (activeDestination !== 'page' || !activePage) return null;
    const text = activePage.content ?? '';
    const trimmed = text.trim();
    const words = trimmed ? trimmed.split(/\s+/).length : 0;
    const chars = text.length;
    return { words, chars };
  }, [activeDestination, activePage]);

  const isSyncing = syncStatus.state === 'syncing' || Boolean(syncProgress?.running);
  const hasSyncConflictState = syncStatus.state === 'conflict' || syncStatus.conflictCount > 0;
  const syncProgressPct =
    syncProgress && syncProgress.total > 0
      ? Math.min(100, Math.round((syncProgress.done / syncProgress.total) * 100))
      : null;

  const syncLabel = isSyncing
    ? t('syncSyncing')
    : syncStatus.state === 'conflict'
      ? t('syncConflict', { count: syncStatus.conflictCount })
      : syncStatus.state === 'offline'
        ? t('syncOffline')
        : syncStatus.state === 'local'
          ? t('syncLocal')
          : t('syncSynced');

  return (
    <footer className="shell-statusbar" data-testid="status-bar">
      <div className="shell-statusbar__group">
        <button
          type="button"
          className={`shell-statusbar__item ${hasSyncConflictState ? 'shell-statusbar__item--conflict' : ''} ${isSyncing ? 'shell-statusbar__item--syncing' : ''}`.trim()}
          data-testid={hasSyncConflictState ? 'statusbar-conflicts-btn' : 'statusbar-sync-btn'}
          aria-label={
            isSyncing && syncProgress && syncProgress.total > 0
              ? t('statusbarSyncProgressAria', {
                  done: syncProgress.done,
                  total: syncProgress.total,
                })
              : undefined
          }
          onClick={() => {
            if (isSyncing) {
              void openSettingsSection('sync');
            } else if (hasSyncConflictState) {
              setConflictModalOpen(true);
            } else {
              void triggerSync();
            }
          }}
          title={
            isSyncing && syncProgress
              ? `${syncProgress.phase}${syncProgress.path ? ` · ${syncProgress.path}` : ''}`
              : syncStatus.provider
          }
        >
          {isSyncing ? (
            <Spinner size={11} />
          ) : (
            <span
              className={`status-dot ${syncStatus.state === 'conflict' ? 'status-dot--conflict' : syncStatus.state === 'offline' ? 'status-dot--offline' : ''}`.trim()}
              aria-hidden="true"
            />
          )}
          <span>{syncLabel}</span>
          {isSyncing && syncProgress && syncProgress.total > 0 ? (
            <span
              className="voice-meta shell-statusbar__sync-count"
              data-testid="statusbar-sync-progress"
            >
              {syncProgress.done}/{syncProgress.total}
            </span>
          ) : (
            <span className="voice-meta">{syncStatus.lastSyncedAt}</span>
          )}
          {isSyncing ? (
            <span
              className="shell-statusbar__sync-line"
              aria-hidden="true"
              style={{ width: `${syncProgressPct ?? 35}%` }}
            />
          ) : null}
        </button>

        {syncPendingDeletions.length > 0 ? (
          <button
            type="button"
            className="shell-statusbar__item shell-statusbar__item--guard"
            data-testid="statusbar-sync-guard-btn"
            aria-label={t('statusbarSyncPausedAria')}
            onClick={() => setSyncDeletionGuardOpen(true)}
          >
            <ShieldAlert size={13} aria-hidden="true" />
            <span>{t('statusbarSyncPaused')}</span>
          </button>
        ) : null}

        {pwaPillState ? (
          <button
            type="button"
            className="shell-statusbar__item shell-statusbar__item--pwa"
            data-state={pwaPillState}
            data-testid="statusbar-pwa-pill"
            aria-label={
              pwaPillState === 'update'
                ? t('pwaPillUpdateAria')
                : pwaPillState === 'offline'
                  ? t('pwaPillOfflineAria')
                  : t('pwaPillCachedAria')
            }
            title={
              pwaPillState === 'update'
                ? t('pwaPillUpdateAria')
                : pwaPillState === 'offline'
                  ? t('pwaPillOfflineAria')
                  : t('pwaPillCachedAria')
            }
            onClick={() => void openSettingsSection('system')}
          >
            {pwaPillState === 'update' ? (
              <>
                <RefreshCw size={13} aria-hidden="true" />
                <span>{t('pwaPillUpdate')}</span>
              </>
            ) : pwaPillState === 'offline' ? (
              <>
                <CloudOff size={13} aria-hidden="true" />
                <span>{t('pwaPillOffline')}</span>
              </>
            ) : (
              <CloudDownload size={13} aria-hidden="true" />
            )}
          </button>
        ) : null}

        {!hasSyncConflictState && conflicts.length > 0 ? (
          <button
            type="button"
            className="shell-statusbar__item shell-statusbar__item--conflict"
            data-testid="statusbar-conflicts-btn"
            onClick={() => setConflictModalOpen(true)}
            aria-label={t('conflictsOpenResolver')}
          >
            <BrulionIcon name="file-diff" size={13} />
            <span className="voice-meta">{t('syncConflict', { count: conflicts.length })}</span>
          </button>
        ) : null}

        {upcomingReminder ? (
          <button
            type="button"
            className="shell-statusbar__item shell-statusbar__item--reminder"
            onClick={() => void navigate({ destination: 'calendar' })}
          >
            <BrulionIcon name="alarm-clock" size={13} />
            <span className="voice-meta">{upcomingReminder.time}</span>
            <span>{upcomingReminder.countdown}</span>
          </button>
        ) : null}

        {waitingAgents > 0 || runningAgents > 0 ? (
          <button
            type="button"
            className="shell-statusbar__item shell-statusbar__item--agent"
            onClick={() => void navigate({ destination: 'agents' })}
          >
            {runningAgents > 0 ? <Spinner size={11} /> : <BrulionIcon name="sparkles" size={13} />}
            <span className="voice-meta">
              {waitingAgents > 0
                ? t('statusAgentWaiting', { count: waitingAgents })
                : t('statusAgentRunning', { count: runningAgents })}
            </span>
          </button>
        ) : null}
      </div>

      <div className="shell-statusbar__group">
        <button
          type="button"
          className={`shell-statusbar__item ${vimModeEnabled ? 'shell-statusbar__item--vim' : ''}`.trim()}
          data-testid="statusbar-vim-btn"
          aria-pressed={vimModeEnabled}
          aria-label={t('vimToggleAria')}
          title={t('vimToggleAria')}
          onClick={() => void toggleVimMode()}
        >
          <BrulionIcon name="terminal" size={12} />
          <span className="voice-meta">
            {vimModeEnabled
              ? `VIM ${vimStatusText}${vimCommandBuffer ? ` ${vimCommandBuffer}` : ''}`
              : 'VIM'}
          </span>
        </button>
        <button
          type="button"
          className="shell-statusbar__item"
          data-testid="statusbar-themes-btn"
          aria-label={t('themePagesOpenAria')}
          title={t('themePagesTitle')}
          onClick={() => setThemePagesModalOpen(true)}
        >
          <BrulionIcon
            name="palette"
            size={13}
            style={activeThemePath ? { color: 'var(--brulion-accent)' } : undefined}
          />
        </button>
        {pageCounts ? (
          <span className="voice-meta" data-testid="statusbar-word-count">
            {pageCounts.words}w · {pageCounts.chars}c
          </span>
        ) : null}
        <button
          type="button"
          className="shell-statusbar__item"
          data-testid="statusbar-stats-btn"
          onClick={() => void openMaintenanceTab('stats')}
          aria-label={t('lifecycleMaintenanceTabStats')}
        >
          <span className="voice-meta">{t('statusPagesCount', { count: totalPages })}</span>
        </button>
        <span className="voice-meta">{t('statusTasksCount', { count: openTasks })}</span>
        <button
          type="button"
          className="shell-statusbar__item"
          data-testid="statusbar-maintenance-btn"
          onClick={() => void openMaintenanceTab('backups')}
          aria-label={t('lifecycleMaintenanceOpenAria')}
          title={t('lifecycleMaintenanceTitle')}
        >
          <BrulionIcon name="hard-drive" size={13} />
        </button>
        <button
          type="button"
          className="shell-statusbar__item"
          onClick={() => setSwitcherOpen(true)}
          aria-label={t('quickOpen')}
        >
          <Kbd>Ctrl+O</Kbd>
        </button>
        <button
          type="button"
          className="shell-statusbar__item"
          onClick={() => setPaletteOpen(true)}
          aria-label={t('shortcutPalette')}
        >
          <Kbd>Ctrl+K</Kbd>
        </button>
        <button
          type="button"
          className="shell-statusbar__item"
          data-testid="statusbar-shortcuts-btn"
          onClick={() => setShortcutsOpen(true)}
          aria-label={t('shortcutsOpenAria')}
        >
          <Kbd>?</Kbd>
        </button>
        <button
          type="button"
          className={`shell-statusbar__item ${unreadNotifications > 0 ? 'shell-statusbar__item--notif' : ''}`.trim()}
          data-testid="statusbar-notifications-btn"
          aria-label={t('notificationsOpenAria')}
          aria-expanded={notificationsOpen}
          onClick={() => setNotificationsOpen(!notificationsOpen)}
        >
          <BrulionIcon name="bell" size={13} />
          {unreadNotifications > 0 ? (
            <span
              className="shell-statusbar__notif-count voice-meta"
              data-testid="statusbar-notifications-badge"
            >
              {unreadNotifications}
            </span>
          ) : null}
        </button>
        <button
          type="button"
          className="shell-statusbar__item"
          data-testid="statusbar-applock-settings-btn"
          aria-label={t('appLockOpenAria')}
          title={t('appLockOpenAria')}
          onClick={() => setAppLockModalOpen(true)}
        >
          <BrulionIcon
            name="shield-check"
            size={13}
            style={pinConfigured ? { color: 'var(--brulion-accent)' } : undefined}
          />
        </button>
        {lockEnabled ? (
          <button
            type="button"
            className="shell-statusbar__item"
            data-testid="statusbar-lock-btn"
            aria-label={t('lockStatusBarAria')}
            title={t('lockStatusBarAria')}
            onClick={() => void lockVault()}
          >
            <BrulionIcon name="lock" size={13} />
          </button>
        ) : null}
      </div>
    </footer>
  );
}
