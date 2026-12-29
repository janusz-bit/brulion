import { ArrowRight, Pause, Play, RotateCcw, Square, Timer } from 'lucide-react';
import { useEffect, useMemo, useRef, useState } from 'react';
import { Badge, Button } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { DestinationKind } from '@/rpc';
import { useAppStore, type GlobalTimerItem } from '@/store/appStore';

export interface ShellTimerBannerProps {
  compact?: boolean;
}

function formatCountdown(seconds: number): string {
  const clamped = Math.max(0, Math.ceil(seconds));
  const hrs = Math.floor(clamped / 3600);
  const mins = Math.floor((clamped % 3600) / 60);
  const secs = clamped % 60;
  if (hrs > 0) {
    return `${hrs}:${String(mins).padStart(2, '0')}:${String(secs).padStart(2, '0')}`;
  }
  return `${String(mins).padStart(2, '0')}:${String(secs).padStart(2, '0')}`;
}

function computeRemaining(timer: GlobalTimerItem, nowMs: number): number {
  if (timer.state === 'done') return 0;
  if (timer.state === 'running' && timer.endAtMs != null) {
    return Math.max(0, (timer.endAtMs - nowMs) / 1000);
  }
  return Math.max(0, timer.remainingSeconds);
}

export function ShellTimerBanner({ compact = false }: ShellTimerBannerProps) {
  const { t, tp } = useI18n();
  const activeTimers = useAppStore((s) => s.activeTimers);
  const primaryTimerId = useAppStore((s) => s.primaryTimerId);
  const activeDestination = useAppStore((s) => s.activeDestination);
  const navigate = useAppStore((s) => s.navigate);
  const addTimerSeconds = useAppStore((s) => s.addTimerSeconds);
  const toggleTimerPause = useAppStore((s) => s.toggleTimerPause);
  const stopGlobalTimer = useAppStore((s) => s.stopGlobalTimer);
  const restartGlobalTimer = useAppStore((s) => s.restartGlobalTimer);
  const dismissGlobalTimer = useAppStore((s) => s.dismissGlobalTimer);
  const markGlobalTimerDone = useAppStore((s) => s.markGlobalTimerDone);
  const selectPrimaryTimer = useAppStore((s) => s.selectPrimaryTimer);

  const [nowMs, setNowMs] = useState<number>(() => Date.now());
  const [switcherOpen, setSwitcherOpen] = useState(false);
  const [announcement, setAnnouncement] = useState('');
  const announcedTenRef = useRef<Set<string>>(new Set());
  const prevStateRef = useRef<Record<string, string>>({});

  const hasRunning = activeTimers.some((tm) => tm.state === 'running');

  useEffect(() => {
    if (!hasRunning) return;
    const tick = () => {
      const current = Date.now();
      setNowMs(current);
      for (const tm of useAppStore.getState().activeTimers) {
        if (tm.state === 'running' && tm.endAtMs != null) {
          const rem = (tm.endAtMs - current) / 1000;
          if (rem <= 0) {
            markGlobalTimerDone(tm.id);
            if (typeof navigator !== 'undefined' && typeof navigator.vibrate === 'function') {
              navigator.vibrate([120, 80, 120]);
            }
          } else if (rem <= 10 && rem > 9 && !announcedTenRef.current.has(tm.id)) {
            announcedTenRef.current.add(tm.id);
            setAnnouncement(t('shellTimerTenSeconds'));
          }
        }
      }
    };
    tick();
    const id = window.setInterval(tick, 250);
    return () => window.clearInterval(id);
  }, [hasRunning, markGlobalTimerDone, t]);

  const primary = useMemo<GlobalTimerItem | null>(() => {
    if (activeTimers.length === 0) return null;
    if (primaryTimerId) {
      const exact = activeTimers.find((tm) => tm.id === primaryTimerId);
      if (exact) return exact;
    }
    return [...activeTimers].sort(
      (a, b) => computeRemaining(a, nowMs) - computeRemaining(b, nowMs),
    )[0]!;
  }, [activeTimers, primaryTimerId, nowMs]);

  useEffect(() => {
    const liveIds = new Set(activeTimers.map((tm) => tm.id));
    for (const id of Object.keys(prevStateRef.current)) {
      if (!liveIds.has(id)) {
        delete prevStateRef.current[id];
        announcedTenRef.current.delete(id);
      }
    }
    if (!primary) return;
    const prev = prevStateRef.current[primary.id];
    const kindLabel =
      primary.kind === 'rest' ? t('shellTimerKindRest') : t('shellTimerKindQuick');
    const fullLabel = primary.subject
      ? t('shellTimerLabel', { kind: kindLabel, subject: primary.subject })
      : kindLabel;
    if (!prev && primary.state === 'running') {
      setAnnouncement(
        t('shellTimerStartedStatus', {
          label: fullLabel,
          duration: formatCountdown(primary.durationSeconds),
        }),
      );
    } else if (prev && prev !== primary.state) {
      if (primary.state === 'done') {
        setAnnouncement(t('shellTimerDone'));
      } else if (primary.state === 'paused') {
        setAnnouncement(t('gymRestPaused'));
      } else if (primary.state === 'running' && prev === 'paused') {
        setAnnouncement(t('gymRestResume'));
      }
    }
    prevStateRef.current[primary.id] = primary.state;
  }, [activeTimers, primary, t]);

  if (!primary) {
    return null;
  }

  const isExtension = primary.source === 'extension';
  const remaining = computeRemaining(primary, nowMs);
  const ratio =
    primary.durationSeconds > 0 ? Math.max(0, Math.min(1, remaining / primary.durationSeconds)) : 0;

  const kindLabel =
    primary.kind === 'rest' ? t('shellTimerKindRest') : t('shellTimerKindQuick');
  const labelText =
    primary.state === 'done'
      ? primary.subject
        ? `${t('shellTimerDone')} · ${primary.subject}`
        : t('shellTimerDone')
      : primary.subject
        ? t('shellTimerLabel', { kind: kindLabel, subject: primary.subject })
        : kindLabel;

  const originLabel = (dest: DestinationKind): string => {
    switch (dest) {
      case 'gym':
        return t('navGym');
      case 'journal':
        return t('navJournal');
      case 'tasks':
        return t('navTasks');
      case 'habits':
        return t('navHabits');
      case 'flashcards':
        return t('navFlashcards');
      case 'calendar':
        return t('navCalendar');
      default:
        return t('navJournal');
    }
  };

  const canJump =
    Boolean(primary.originDestination) && primary.originDestination !== activeDestination;
  const jumpName = primary.originDestination ? originLabel(primary.originDestination) : '';
  const extraCount = activeTimers.length - 1;

  return (
    <div
      className="shell-banner shell-banner--timer"
      role="region"
      aria-label={t('shellTimerAria')}
      data-testid="shell-timer-banner"
      data-state={primary.state}
      data-source={primary.source ?? 'builtin'}
      data-timer-id={primary.id}
    >
      <span className="sr-only" role="status" aria-live="polite" data-testid="shell-timer-status">
        {announcement}
      </span>

      <span
        className="shell-timer__time"
        role="timer"
        aria-live="off"
        data-testid="shell-timer-time"
      >
        <Timer size={15} className="shell-timer__icon" aria-hidden="true" />
        <span data-testid="shell-timer-countdown">{formatCountdown(remaining)}</span>
      </span>

      {compact && canJump && primary.originDestination ? (
        <button
          type="button"
          className="shell-timer__label shell-timer__label-btn"
          aria-label={t('shellTimerJumpAria', { destination: jumpName })}
          data-testid="shell-timer-label"
          onClick={() => void navigate({ destination: primary.originDestination! })}
        >
          {labelText}
          {primary.state === 'paused' ? (
            <span className="shell-banner__hint"> · {t('gymRestPaused')}</span>
          ) : null}
        </button>
      ) : (
        <span className="shell-timer__label" data-testid="shell-timer-label">
          {labelText}
          {primary.state === 'paused' ? (
            <span className="shell-banner__hint"> · {t('gymRestPaused')}</span>
          ) : null}
        </span>
      )}

      <div className="shell-banner__actions">
        {extraCount > 0 ? (
          <div style={{ position: 'relative' }}>
            <button
              type="button"
              className="b-btn b-btn--ghost b-btn--sm"
              aria-label={tp('shellTimerMoreAria', extraCount)}
              data-testid="shell-timer-more-btn"
              onClick={() => setSwitcherOpen((v) => !v)}
            >
              <Badge kind="neutral">+{extraCount}</Badge>
            </button>
            {switcherOpen ? (
              <div
                className="b-popover"
                style={{
                  position: 'absolute',
                  right: 0,
                  top: '100%',
                  zIndex: 'var(--brulion-z-popover)',
                }}
              >
                {activeTimers
                  .filter((tm) => tm.id !== primary.id)
                  .map((tm) => (
                    <Button
                      key={tm.id}
                      type="button"
                      variant="ghost"
                      size="sm"
                      onClick={() => {
                        selectPrimaryTimer(tm.id);
                        setSwitcherOpen(false);
                      }}
                    >
                      {formatCountdown(computeRemaining(tm, nowMs))} · {tm.subject || kindLabel}
                    </Button>
                  ))}
              </div>
            ) : null}
          </div>
        ) : null}

        {primary.state === 'done' ? (
          <>
            {!isExtension ? (
              <Button
                type="button"
                variant="ghost"
                size="sm"
                icon={<RotateCcw size={13} />}
                data-testid="shell-timer-restart-btn"
                onClick={() => {
                  announcedTenRef.current.delete(primary.id);
                  restartGlobalTimer(primary.id);
                }}
              >
                {t('shellTimerRestart')}
              </Button>
            ) : null}
            <Button
              type="button"
              variant="secondary"
              size="sm"
              data-testid="shell-timer-dismiss-btn"
              onClick={() => dismissGlobalTimer(primary.id)}
            >
              {t('shellTimerDismiss')}
            </Button>
          </>
        ) : (
          <>
            {!isExtension ? (
              <>
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  aria-label={t('shellTimerAdd30Aria')}
                  data-testid="shell-timer-add30-btn"
                  onClick={() => addTimerSeconds(primary.id, 30)}
                >
                  <span className="voice-meta">{t('shellTimerAdd30')}</span>
                </Button>
                <Button
                  type="button"
                  variant="icon"
                  size="sm"
                  aria-label={primary.state === 'paused' ? t('gymRestResume') : t('gymRestPause')}
                  title={primary.state === 'paused' ? t('gymRestResume') : t('gymRestPause')}
                  aria-pressed={primary.state === 'paused'}
                  data-testid="shell-timer-pause-btn"
                  icon={primary.state === 'paused' ? <Play size={14} /> : <Pause size={14} />}
                  onClick={() => toggleTimerPause(primary.id)}
                />
              </>
            ) : null}
            {compact ? (
              <Button
                type="button"
                variant="icon"
                size="sm"
                aria-label={t('shellTimerStop')}
                title={t('shellTimerStop')}
                data-testid="shell-timer-stop-btn"
                icon={<Square size={13} />}
                onClick={() => stopGlobalTimer(primary.id)}
              />
            ) : (
              <Button
                type="button"
                variant="ghost"
                size="sm"
                icon={<Square size={12} />}
                data-testid="shell-timer-stop-btn"
                onClick={() => stopGlobalTimer(primary.id)}
              >
                {t('shellTimerStop')}
              </Button>
            )}
            {!compact && canJump && primary.originDestination ? (
              <Button
                type="button"
                variant="secondary"
                size="sm"
                aria-label={t('shellTimerJumpAria', { destination: jumpName })}
                data-testid="shell-timer-jump-btn"
                onClick={() => void navigate({ destination: primary.originDestination! })}
              >
                <span>{jumpName}</span>
                <ArrowRight size={13} aria-hidden="true" />
              </Button>
            ) : null}
          </>
        )}
      </div>

      <div
        className="shell-timer__progress"
        role="progressbar"
        aria-valuemin={0}
        aria-valuemax={primary.durationSeconds}
        aria-valuenow={Math.ceil(remaining)}
        aria-label={t('shellTimerProgressAria')}
        data-testid="shell-timer-progress"
      >
        <div
          className="shell-timer__progress-fill"
          style={{ transform: `scaleX(${primary.state === 'done' ? 0 : ratio})` }}
        />
      </div>
    </div>
  );
}
