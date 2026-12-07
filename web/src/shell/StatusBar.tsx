import { AlarmClock, Bot } from 'lucide-react';
import { Kbd, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { useAppStore } from '@/store/appStore';

export function StatusBar() {
  const { t } = useI18n();
  const syncStatus = useAppStore((s) => s.syncStatus);
  const upcomingReminder = useAppStore((s) => s.upcomingReminder);
  const waitingAgents = useAppStore((s) => s.waitingAgentsCount);
  const runningAgents = useAppStore((s) => s.runningAgentsCount);
  const totalPages = useAppStore((s) => s.tree?.totalPages ?? 0);
  const openTasks = useAppStore((s) => s.taskCounts.open);
  const triggerSync = useAppStore((s) => s.triggerSync);
  const navigate = useAppStore((s) => s.navigate);
  const setPaletteOpen = useAppStore((s) => s.setPaletteOpen);
  const setSwitcherOpen = useAppStore((s) => s.setSwitcherOpen);

  const syncLabel =
    syncStatus.state === 'syncing'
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
          className="shell-statusbar__item"
          onClick={() => void triggerSync()}
          title={syncStatus.provider}
        >
          {syncStatus.state === 'syncing' ? (
            <Spinner size={11} />
          ) : (
            <span
              className={`status-dot ${syncStatus.state === 'conflict' ? 'status-dot--conflict' : syncStatus.state === 'offline' ? 'status-dot--offline' : ''}`.trim()}
              aria-hidden="true"
            />
          )}
          <span>{syncLabel}</span>
          <span className="voice-meta">{syncStatus.lastSyncedAt}</span>
        </button>

        {upcomingReminder ? (
          <button
            type="button"
            className="shell-statusbar__item shell-statusbar__item--reminder"
            onClick={() => void navigate({ destination: 'calendar' })}
          >
            <AlarmClock size={13} />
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
            {runningAgents > 0 ? <Spinner size={11} /> : <Bot size={13} />}
            <span className="voice-meta">
              {waitingAgents > 0
                ? t('statusAgentWaiting', { count: waitingAgents })
                : t('statusAgentRunning', { count: runningAgents })}
            </span>
          </button>
        ) : null}
      </div>

      <div className="shell-statusbar__group">
        <span className="voice-meta">{t('statusPagesCount', { count: totalPages })}</span>
        <span className="voice-meta">{t('statusTasksCount', { count: openTasks })}</span>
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
          aria-label="Command palette"
        >
          <Kbd>Ctrl+K</Kbd>
        </button>
      </div>
    </footer>
  );
}
