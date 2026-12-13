import {
  ChevronDown,
  ChevronRight,
  CircleX,
  FileLock,
  Info,
  KeyRound,
  ShieldAlert,
  ShieldCheck,
} from 'lucide-react';
import { useState } from 'react';
import { Badge, Button, EmptyState, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { KeychainStatusDto, SyncHistoryRunDto, SyncProgressDto } from '@/rpc';

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

function formatDurationMs(ms: number): string {
  const secs = Math.max(0, Math.round(ms / 1000));
  const mins = Math.floor(secs / 60);
  const rem = secs % 60;
  return `${mins}:${String(rem).padStart(2, '0')}`;
}

export interface CredentialStorageBadgeProps {
  keychain: KeychainStatusDto;
  hasSecret: boolean;
  futureTense?: boolean;
  testId?: string;
  onMigrate?: () => Promise<void> | void;
  showDescription?: boolean;
}

export function CredentialStorageBadge({
  keychain,
  hasSecret,
  futureTense = false,
  testId = 'sync-keychain-badge',
  onMigrate,
  showDescription = false,
}: CredentialStorageBadgeProps) {
  const { t } = useI18n();
  const [migrating, setMigrating] = useState(false);
  const [infoOpen, setInfoOpen] = useState(false);

  const storageState: 'keychain' | 'keystore' | 'file' | 'none' = (() => {
    if (!hasSecret && !futureTense) return 'none';
    if (keychain.backend === 'android-keystore') return 'keystore';
    if (keychain.available && keychain.backend !== 'file-0600') return 'keychain';
    return 'file';
  })();

  const badgeKind =
    storageState === 'keychain' || storageState === 'keystore'
      ? 'success'
      : storageState === 'file'
        ? 'warning'
        : 'neutral';

  const label = futureTense
    ? storageState === 'file'
      ? t('settingsSyncKeychainBadgeFile')
      : t('settingsSyncKeychainFuture')
    : storageState === 'keystore'
      ? t('settingsSyncKeychainBadgeKeystore')
      : storageState === 'keychain'
        ? t('settingsSyncKeychainBadgeKeychain')
        : storageState === 'file'
          ? t('settingsSyncKeychainBadgeFile')
          : t('settingsSyncKeychainBadgeNone');

  const desc =
    storageState === 'keystore'
      ? t('settingsSyncKeychainDescKeystore')
      : storageState === 'keychain'
        ? t('settingsSyncKeychainDescKeychain')
        : storageState === 'file'
          ? t('settingsSyncKeychainDescFile')
          : t('settingsSyncKeychainDescNone');

  const icon =
    storageState === 'keystore' ? (
      <ShieldCheck size={12} aria-hidden="true" />
    ) : storageState === 'file' ? (
      <FileLock size={12} aria-hidden="true" />
    ) : (
      <KeyRound size={12} aria-hidden="true" />
    );

  return (
    <div className="settings-sync-keychain">
      <Badge
        kind={badgeKind}
        className="settings-sync-keychain__badge"
        role="status"
        data-testid={testId}
        data-storage={storageState}
      >
        {icon}
        <span>{label}</span>
      </Badge>
      <Button
        variant="icon"
        size="sm"
        aria-label={t('settingsSyncKeychainTooltip')}
        aria-expanded={infoOpen}
        title={t('settingsSyncKeychainTooltip')}
        data-testid={testId === 'sync-keychain-badge' ? 'sync-keychain-info-btn' : undefined}
        icon={<Info size={13} />}
        onClick={() => setInfoOpen((prev) => !prev)}
      />
      {storageState === 'file' && keychain.available && onMigrate ? (
        <Button
          variant="ghost"
          size="sm"
          disabled={migrating}
          data-testid="sync-keychain-migrate-btn"
          onClick={async () => {
            setMigrating(true);
            try {
              await onMigrate();
            } finally {
              setMigrating(false);
            }
          }}
        >
          {t('settingsSyncKeychainMigrate')}
        </Button>
      ) : null}
      {infoOpen ? (
        <span className="settings-field-desc" role="note" data-testid={`${testId}-info`}>
          {t('settingsSyncKeychainTooltip')}
        </span>
      ) : null}
      {showDescription ? <span className="settings-field-desc">{desc}</span> : null}
    </div>
  );
}

export interface SyncLiveProgressProps {
  progress: SyncProgressDto;
  cancelling: boolean;
  onCancel: () => void;
}

export function SyncLiveProgress({ progress, cancelling, onCancel }: SyncLiveProgressProps) {
  const { t } = useI18n();

  const phaseLabel = (() => {
    if (cancelling) return t('settingsSyncPhaseCancelling');
    switch (progress.phase.toLowerCase()) {
      case 'connecting':
        return t('settingsSyncPhaseConnecting');
      case 'listing':
        return t('settingsSyncPhaseListing');
      case 'comparing':
        return t('settingsSyncPhaseComparing');
      case 'saving':
        return t('settingsSyncPhaseSaving');
      default:
        return t('settingsSyncPhaseSyncing');
    }
  })();

  const hasDeterminateCount = progress.total > 0;
  const pct = hasDeterminateCount
    ? Math.min(100, Math.round((progress.done / progress.total) * 100))
    : 0;

  return (
    <div className="sync-progress" data-testid="sync-live-progress">
      <div className="sync-progress__head">
        <Spinner size={14} />
        <span
          className="sync-progress__phase"
          aria-live="polite"
          data-testid="sync-progress-phase"
        >
          {phaseLabel}
        </span>
        {hasDeterminateCount ? (
          <span
            className="voice-meta sync-progress__count"
            aria-live="off"
            data-testid="sync-progress-count"
          >
            {t('settingsSyncProgressCount', {
              done: progress.done,
              total: progress.total,
            })}
          </span>
        ) : null}
        <Button
          variant="ghost"
          size="sm"
          disabled={cancelling}
          data-testid="sync-cancel-btn"
          onClick={onCancel}
        >
          {cancelling ? t('settingsSyncPhaseCancelling') : t('settingsSyncCancel')}
        </Button>
      </div>

      <div
        className="sync-progress__track"
        role="progressbar"
        aria-valuemin={0}
        aria-valuemax={hasDeterminateCount ? progress.total : undefined}
        aria-valuenow={hasDeterminateCount ? progress.done : undefined}
        aria-valuetext={
          hasDeterminateCount
            ? t('settingsSyncProgressAria', {
                done: progress.done,
                total: progress.total,
              })
            : phaseLabel
        }
        data-testid="sync-progress-bar"
      >
        <div
          className={`sync-progress__bar ${!hasDeterminateCount ? 'sync-progress__bar--indeterminate' : ''}`.trim()}
          style={hasDeterminateCount ? { width: `${pct}%` } : undefined}
        />
      </div>

      <div className="sync-progress__meta" aria-live="off">
        <span
          className="voice-meta sync-progress__path"
          title={progress.path}
          data-testid="sync-progress-path"
        >
          {progress.path || '—'}
        </span>
        <span className="voice-meta sync-progress__bytes" data-testid="sync-progress-bytes">
          {formatBytes(progress.bytesDone)}
        </span>
        <span className="voice-meta" aria-hidden="true">
          ·
        </span>
        <span className="voice-meta sync-progress__elapsed" data-testid="sync-progress-elapsed">
          {formatDurationMs(progress.elapsedMs)}
        </span>
      </div>
    </div>
  );
}

export interface SyncGuardBannerProps {
  count: number;
  onReview: () => void;
}

export function SyncGuardBanner({ count, onReview }: SyncGuardBannerProps) {
  const { t } = useI18n();
  if (count <= 0) return null;
  return (
    <div className="sync-guard-banner" role="alert" data-testid="sync-guard-banner">
      <div className="sync-guard-banner__main">
        <ShieldAlert size={16} aria-hidden="true" />
        <span>{t('settingsSyncGuardBanner', { count })}</span>
      </div>
      <Button
        variant="secondary"
        size="sm"
        data-testid="sync-guard-review-btn"
        onClick={onReview}
      >
        {t('settingsSyncGuardReview')}
      </Button>
    </div>
  );
}

export interface SyncHistoryListProps {
  runs: SyncHistoryRunDto[];
  onClear: () => Promise<void> | void;
  onOpenConflicts: () => void;
  onOpenGuard: () => void;
}

const INITIAL_HISTORY_LIMIT = 10;

export function SyncHistoryList({
  runs,
  onClear,
  onOpenConflicts,
  onOpenGuard,
}: SyncHistoryListProps) {
  const { t } = useI18n();
  const [expandedRun, setExpandedRun] = useState<number | null>(null);
  const [visibleLimit, setVisibleLimit] = useState(INITIAL_HISTORY_LIMIT);
  const [confirmClear, setConfirmClear] = useState(false);

  const visibleRuns = runs.slice(0, visibleLimit);

  const triggerLabel = (trigger: string) => {
    switch (trigger) {
      case 'scheduled':
        return t('settingsSyncTriggerScheduled');
      case 'startup':
        return t('settingsSyncTriggerStartup');
      default:
        return t('settingsSyncTriggerManual');
    }
  };

  const outcomeBadge = (outcome: string) => {
    switch (outcome) {
      case 'ok':
        return { kind: 'success' as const, label: t('settingsSyncOutcomeOk'), icon: null };
      case 'conflicts':
        return { kind: 'info' as const, label: t('settingsSyncOutcomeConflicts'), icon: null };
      case 'errors':
        return { kind: 'warning' as const, label: t('settingsSyncOutcomeErrors'), icon: null };
      case 'needsConfirmation':
        return {
          kind: 'warning' as const,
          label: t('settingsSyncOutcomePaused'),
          icon: <ShieldAlert size={11} aria-hidden="true" />,
        };
      case 'cancelled':
        return { kind: 'neutral' as const, label: t('settingsSyncOutcomeCancelled'), icon: null };
      default:
        return { kind: 'danger' as const, label: t('settingsSyncOutcomeFailed'), icon: null };
    }
  };

  const actionLabel = (action: string) => {
    switch (action) {
      case 'upload':
      case 'createFolderRemote':
        return `↑ ${t('settingsSyncRunActionUploaded')}`;
      case 'download':
      case 'createFolderLocal':
        return `↓ ${t('settingsSyncRunActionDownloaded')}`;
      case 'merge':
        return `⇄ ${t('settingsSyncRunActionMerged')}`;
      case 'conflict':
        return `≠ ${t('settingsSyncRunActionConflict')}`;
      default:
        return `− ${t('settingsSyncRunActionDeleted')}`;
    }
  };

  return (
    <section className="integration-subcard sync-history" data-testid="sync-history-list">
      <div className="sync-history__head">
        <strong>{t('settingsSyncHistoryTitle')}</strong>
        {runs.length > 0 ? (
          confirmClear ? (
            <div className="lifecycle-row__confirm">
              <span>{t('settingsSyncHistoryClearConfirm')}</span>
              <Button
                variant="danger"
                size="sm"
                onClick={async () => {
                  await onClear();
                  setConfirmClear(false);
                }}
              >
                {t('settingsSyncHistoryClear')}
              </Button>
              <Button variant="ghost" size="sm" onClick={() => setConfirmClear(false)}>
                {t('settingsSyncCancel')}
              </Button>
            </div>
          ) : (
            <Button
              variant="ghost"
              size="sm"
              data-testid="sync-history-clear-btn"
              onClick={() => setConfirmClear(true)}
            >
              {t('settingsSyncHistoryClear')}
            </Button>
          )
        ) : null}
      </div>

      {runs.length === 0 ? (
        <div data-testid="sync-history-empty">
          <EmptyState message={t('settingsSyncHistoryEmpty')} />
        </div>
      ) : (
        <div className="sync-history__list">
          {visibleRuns.map((run) => {
            const isOpen = expandedRun === run.runNumber;
            const badge = outcomeBadge(run.outcome);
            const totalDeleted = run.deletedLocal + run.deletedRemote;
            const detailId = `sync-run-details-${run.runNumber}`;
            return (
              <div key={run.runNumber}>
                <button
                  type="button"
                  className="sync-history__row"
                  aria-expanded={isOpen}
                  aria-controls={detailId}
                  data-testid={`sync-history-row-${run.runNumber}`}
                  onClick={() => setExpandedRun(isOpen ? null : run.runNumber)}
                >
                  <span aria-hidden="true">
                    {isOpen ? <ChevronDown size={14} /> : <ChevronRight size={14} />}
                  </span>
                  <time className="voice-meta" dateTime={run.startedAt}>
                    {run.startedAt}
                  </time>
                  <Badge kind="neutral">{triggerLabel(run.trigger)}</Badge>
                  <Badge kind={badge.kind}>
                    {badge.icon}
                    <span>{badge.label}</span>
                  </Badge>
                  <span
                    className="voice-meta sync-history__counters"
                    data-testid={`sync-history-counters-${run.runNumber}`}
                  >
                    <span
                      className={run.uploaded === 0 ? 'sync-history__counter--zero' : undefined}
                      aria-label={t('settingsSyncCounterUploaded', { count: run.uploaded })}
                      title={t('settingsSyncCounterUploaded', { count: run.uploaded })}
                    >
                      ↑{run.uploaded}
                    </span>
                    <span
                      className={run.downloaded === 0 ? 'sync-history__counter--zero' : undefined}
                      aria-label={t('settingsSyncCounterDownloaded', { count: run.downloaded })}
                      title={t('settingsSyncCounterDownloaded', { count: run.downloaded })}
                    >
                      ↓{run.downloaded}
                    </span>
                    <span
                      className={run.merged === 0 ? 'sync-history__counter--zero' : undefined}
                      aria-label={t('settingsSyncCounterMerged', { count: run.merged })}
                      title={t('settingsSyncCounterMerged', { count: run.merged })}
                    >
                      ⇄{run.merged}
                    </span>
                    <span
                      className={totalDeleted === 0 ? 'sync-history__counter--zero' : undefined}
                      aria-label={t('settingsSyncCounterDeleted', { count: totalDeleted })}
                      title={t('settingsSyncCounterDeleted', { count: totalDeleted })}
                    >
                      −{totalDeleted}
                    </span>
                  </span>
                  <span
                    className="voice-meta"
                    title={t('settingsSyncRunDuration', { time: formatDurationMs(run.durationMs) })}
                  >
                    {formatDurationMs(run.durationMs)}
                  </span>
                </button>

                {isOpen ? (
                  <div
                    id={detailId}
                    role="region"
                    aria-label={t('settingsSyncRunDetailsAria', { time: run.startedAt })}
                    className="sync-run"
                    data-testid={`sync-run-details-${run.runNumber}`}
                  >
                    {run.errorMessage ? (
                      <div className="sync-run__fatal">{run.errorMessage}</div>
                    ) : null}

                    {run.errors.map((err, idx) => (
                      <div key={`err-${idx}-${err.path}`} className="sync-run__error">
                        <span className="sync-run__action">
                          <CircleX size={12} aria-hidden="true" /> {t('settingsSyncRunActionError')}
                        </span>
                        <span className="voice-meta">
                          {err.path} — {err.message}
                        </span>
                      </div>
                    ))}

                    {run.changes.map((ch, idx) => (
                      <div key={`ch-${idx}-${ch.path}`} className="sync-run__change">
                        <span className="sync-run__action">{actionLabel(ch.action)}</span>
                        <span className="voice-meta">{ch.path}</span>
                      </div>
                    ))}

                    {!run.errorMessage && run.errors.length === 0 && run.changes.length === 0 ? (
                      <span className="settings-field-desc">{t('settingsSyncRunNoChanges')}</span>
                    ) : null}

                    {run.outcome === 'conflicts' || run.outcome === 'needsConfirmation' ? (
                      <div className="sync-run__actions">
                        {run.outcome === 'conflicts' ? (
                          <Button
                            variant="secondary"
                            size="sm"
                            data-testid={`sync-run-open-conflicts-${run.runNumber}`}
                            onClick={onOpenConflicts}
                          >
                            {t('conflictsOpenResolver')}
                          </Button>
                        ) : null}
                        {run.outcome === 'needsConfirmation' ? (
                          <Button variant="secondary" size="sm" onClick={onOpenGuard}>
                            {t('settingsSyncGuardReview')}
                          </Button>
                        ) : null}
                      </div>
                    ) : null}
                  </div>
                ) : null}
              </div>
            );
          })}
        </div>
      )}

      {runs.length > visibleLimit ? (
        <div>
          <Button
            variant="ghost"
            size="sm"
            data-testid="sync-history-more-btn"
            onClick={() => setVisibleLimit((prev) => prev + 10)}
          >
            {t('settingsSyncHistoryMore')}
          </Button>
        </div>
      ) : null}
    </section>
  );
}
