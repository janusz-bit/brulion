import { ChevronRight, Plug, ShieldAlert, Wrench } from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Badge, Button, EmptyState, Popover, Spinner, Switch, type BadgeKind } from '@/components';
import type { TranslationKey } from '@/i18n';
import { useI18n } from '@/i18n/useI18n';
import {
  diagLogEvent,
  normalizeRpcError,
  type EffectiveToolsetEntryDto,
  type PluginTranscriptEventDto,
  type ResolvedPluginProfileDto,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { useLatestWins } from '@/utils/latestWins';
import {
  profileLockLabelKey,
  profileSourceBadgeKind,
  profileSourceLabelKey,
} from './PluginProfilePanel';

export interface AgentToolsetPickerProps {
  threadId?: string;
  projectId?: string;
  presetId?: string;
  switchedTools?: Record<string, boolean>;
  notesAccess: boolean;
  readOnly?: boolean;
  disabled?: boolean;
  onSelectPreset: (presetId: string | undefined) => Promise<void> | void;
  onToggleToolset?: (toolsetKey: string, enabled: boolean | undefined) => Promise<void> | void;
}

const OUTCOME_LABELS: Record<string, TranslationKey> = {
  applied: 'pluginTranscriptOutcomeApplied',
  denied: 'pluginTranscriptOutcomeDenied',
  annotated: 'pluginTranscriptOutcomeAnnotated',
  mutated: 'pluginTranscriptOutcomeMutated',
  continued: 'pluginTranscriptOutcomeContinued',
  warning: 'pluginTranscriptOutcomeWarning',
  error: 'pluginTranscriptOutcomeError',
};

function outcomeBadgeKind(outcome: string): BadgeKind {
  if (outcome === 'denied' || outcome === 'error') return 'danger';
  if (outcome === 'warning') return 'warning';
  if (outcome === 'mutated' || outcome === 'continued') return 'agent';
  if (outcome === 'annotated') return 'info';
  return 'success';
}

function applyDraftSwitchedTools(
  toolsets: EffectiveToolsetEntryDto[],
  draftSwitchedTools: Record<string, boolean> | undefined,
): EffectiveToolsetEntryDto[] {
  if (!draftSwitchedTools || Object.keys(draftSwitchedTools).length === 0) {
    return toolsets;
  }
  return toolsets.map((ts) => {
    if (ts.source === 'veto' || ts.lockedReason === 'device_disabled') {
      return ts;
    }
    if (ts.key in draftSwitchedTools) {
      return {
        ...ts,
        enabled: Boolean(draftSwitchedTools[ts.key]),
        source: 'thread',
      };
    }
    return ts;
  });
}

export function AgentToolsetPicker({
  threadId,
  projectId,
  presetId,
  switchedTools,
  notesAccess,
  readOnly = false,
  disabled = false,
  onSelectPreset,
  onToggleToolset,
}: AgentToolsetPickerProps) {
  const { t } = useI18n();
  const client = useAppStore((s) => s.client);
  const restrictedMode = useAppStore((s) => s.restrictedMode);
  const extensionsRevision = useAppStore((s) => s.extensionsRevision);
  const locked = useAppStore((s) => s.lockStatus.locked);
  const pushToast = useAppStore((s) => s.pushToast);

  const [open, setOpen] = useState(false);
  const [profile, setProfile] = useState<ResolvedPluginProfileDto | null>(null);
  const [loading, setLoading] = useState(false);
  const [busy, setBusy] = useState(false);

  const triggerRef = useRef<HTMLButtonElement | null>(null);
  const mountedRef = useRef(true);
  const requests = useLatestWins();

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const refreshProfile = useCallback(async () => {
    if (!client || locked) return;
    const ticket = requests.begin();
    setLoading(true);
    try {
      const next = await client.call('plugins.profile.get', {
        restrictedMode,
        notesAccess,
        readOnly,
        ...(projectId ? { projectId } : {}),
        ...(threadId ? { threadId } : {}),
        ...(presetId ? { presetId } : {}),
      });
      if (mountedRef.current && ticket.isCurrent()) {
        setProfile(next);
      }
    } catch (err) {
      // Quietly degrade in composer while logging diagnostics; user can reopen popover to retry.
      void diagLogEvent(
        'extensions',
        'warning',
        `plugins.profile.get failed in AgentToolsetPicker: ${normalizeRpcError(err).message}`,
      );
    } finally {
      if (mountedRef.current && ticket.isCurrent()) {
        setLoading(false);
      }
    }
  }, [client, locked, notesAccess, presetId, projectId, readOnly, requests, restrictedMode, threadId]);

  useEffect(() => {
    void refreshProfile();
  }, [extensionsRevision, refreshProfile]);

  useEffect(() => {
    if (open) {
      void refreshProfile();
    }
  }, [open, refreshProfile]);

  const effectiveToolsets = useMemo(() => {
    const base = profile?.effectiveToolsets ?? [];
    return threadId ? base : applyDraftSwitchedTools(base, switchedTools);
  }, [profile, switchedTools, threadId]);

  const enabledCount = useMemo(
    () => effectiveToolsets.filter((ts) => ts.enabled).length,
    [effectiveToolsets],
  );
  const hasVeto = useMemo(
    () => effectiveToolsets.some((ts) => ts.source === 'veto'),
    [effectiveToolsets],
  );

  const selectedPreset = useMemo(() => {
    const id = presetId || profile?.activePresetId;
    if (!id) return null;
    return profile?.presets.find((p) => p.id === id) ?? null;
  }, [presetId, profile]);

  const handlePresetChange = async (nextId: string) => {
    const normalized = nextId.trim() || undefined;
    setBusy(true);
    try {
      await onSelectPreset(normalized);
      await refreshProfile();
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      pushToast({
        id: `atp-preset-err-${Date.now()}`,
        message: t('agentToolsetPresetError', { error: msg }),
        tone: 'danger',
      });
    } finally {
      if (mountedRef.current) {
        setBusy(false);
      }
    }
  };

  const handleToggle = async (toolsetKey: string, nextEnabled: boolean | undefined) => {
    setBusy(true);
    try {
      if (threadId && client) {
        await client.call('plugins.toolsets.set', {
          scope: 'thread',
          scopeId: threadId,
          toolsetKey,
          ...(typeof nextEnabled === 'boolean' ? { enabled: nextEnabled } : {}),
        });
      }
      await onToggleToolset?.(toolsetKey, nextEnabled);
      await refreshProfile();
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      pushToast({
        id: `atp-toggle-err-${Date.now()}`,
        message: t('agentToolsetUpdateError', { error: msg }),
        tone: 'danger',
      });
    } finally {
      if (mountedRef.current) {
        setBusy(false);
      }
    }
  };

  const buttonLabel =
    enabledCount > 0
      ? t('agentToolsetPickerBtnCount', { count: enabledCount })
      : t('agentToolsetPickerBtn');

  return (
    <div className="atp-root">
      <Button
        ref={triggerRef}
        variant="ghost"
        size="sm"
        className={`t3-composer-control atp-trigger-btn ${hasVeto ? 'atp-trigger-btn--veto' : ''}`.trim()}
        data-testid="agent-toolset-picker-btn"
        aria-haspopup="dialog"
        aria-expanded={open}
        aria-label={t('agentToolsetPickerAria')}
        disabled={disabled}
        icon={<Wrench size={13} aria-hidden="true" />}
        onClick={() => setOpen((prev) => !prev)}
      >
        <span>{buttonLabel}</span>
        {selectedPreset ? (
          <Badge kind="agent" className="atp-trigger-preset">
            {selectedPreset.label}
          </Badge>
        ) : null}
        {hasVeto ? (
          <ShieldAlert size={12} className="atp-trigger-veto-icon" aria-hidden="true" />
        ) : null}
      </Button>

      <Popover
        open={open}
        onClose={() => setOpen(false)}
        anchor={{ ref: triggerRef }}
        triggerRef={triggerRef}
        placement="top-start"
        aria-label={t('agentToolsetPopoverAria')}
        testId="agent-toolset-popover"
        className="atp-popover"
        qaName="agent-toolset-popover"
        estimatedSize={{ width: 340, height: 340 }}
      >
        <div className="atp-popover__body">
          <div className="atp-section">
            <label htmlFor="agent-preset-select" className="atp-section__label">
              {t('agentToolsetPresetLabel')}
            </label>
            <select
              id="agent-preset-select"
              data-testid="agent-preset-select"
              className="atp-select"
              value={presetId ?? profile?.activePresetId ?? ''}
              disabled={busy || loading}
              onChange={(e) => void handlePresetChange(e.target.value)}
            >
              <option value="">{t('agentToolsetPresetNone')}</option>
              {(profile?.presets ?? []).map((preset) => (
                <option key={preset.id} value={preset.id}>
                  {preset.label}
                </option>
              ))}
            </select>
            {selectedPreset?.description ? (
              <p className="atp-preset-desc">{selectedPreset.description}</p>
            ) : null}
          </div>

          {!notesAccess ? (
            <div
              className="atp-veto-banner"
              role="status"
              data-testid="agent-toolset-veto-notes"
            >
              <ShieldAlert size={14} aria-hidden="true" />
              <span>{t('agentToolsetVetoNotesOff')}</span>
            </div>
          ) : null}

          {restrictedMode ? (
            <div
              className="atp-veto-banner"
              role="status"
              data-testid="agent-toolset-veto-restricted"
            >
              <ShieldAlert size={14} aria-hidden="true" />
              <span>{t('agentToolsetVetoRestricted')}</span>
            </div>
          ) : null}

          <div className="atp-section">
            <div className="atp-section__head">
              <span className="atp-section__label">{t('agentToolsetListHeading')}</span>
              {loading ? <Spinner size={12} /> : null}
            </div>

            {effectiveToolsets.length === 0 ? (
              <EmptyState message={t('agentToolsetEmpty')} className="atp-empty" />
            ) : (
              <div className="atp-list">
                {effectiveToolsets.map((ts) => {
                  const lockKey = ts.lockedReason ? profileLockLabelKey(ts.lockedReason) : null;
                  const isLocked =
                    ts.source === 'veto' || ts.lockedReason === 'device_disabled';
                  return (
                    <div
                      key={ts.key}
                      className="atp-row"
                      data-testid={`agent-toolset-row-${ts.key}`}
                    >
                      <div className="atp-row__info">
                        <div className="atp-row__title-line">
                          <span className="atp-row__label">{ts.label}</span>
                          <Badge
                            kind={profileSourceBadgeKind(ts.source)}
                            data-testid={`agent-toolset-source-${ts.key}`}
                          >
                            {t(profileSourceLabelKey(ts.source))}
                          </Badge>
                        </div>
                        <div className="atp-row__meta">
                          <code className="atp-row__key">{ts.key}</code>
                          {lockKey ? (
                            <Badge
                              kind={ts.source === 'veto' ? 'danger' : 'warning'}
                              data-testid={`agent-toolset-veto-${ts.key}`}
                            >
                              {t(lockKey)}
                            </Badge>
                          ) : null}
                        </div>
                      </div>
                      <div className="atp-row__actions">
                        {ts.source === 'thread' && !isLocked ? (
                          <Button
                            variant="ghost"
                            size="sm"
                            disabled={busy}
                            aria-label={t('pluginProfileResetOverrideAria', { name: ts.label })}
                            data-testid={`agent-toolset-reset-${ts.key}`}
                            onClick={() => void handleToggle(ts.key, undefined)}
                          >
                            {t('pluginProfileResetOverride')}
                          </Button>
                        ) : null}
                        <Switch
                          checked={ts.enabled}
                          disabled={isLocked || busy}
                          testId={`agent-toolset-toggle-${ts.key}`}
                          aria-label={t('agentToolsetToggleAria', { name: ts.label })}
                          onChange={(next) => void handleToggle(ts.key, next)}
                        />
                      </div>
                    </div>
                  );
                })}
              </div>
            )}
          </div>
        </div>
      </Popover>
    </div>
  );
}

export interface PluginTranscriptEventsProps {
  events?: PluginTranscriptEventDto[];
}

export function PluginTranscriptEvents({ events }: PluginTranscriptEventsProps) {
  const { t } = useI18n();
  if (!events || events.length === 0) return null;

  const deniedOrError = events.some((ev) => ev.outcome === 'denied' || ev.outcome === 'error');
  const hasWarning = !deniedOrError && events.some((ev) => ev.outcome === 'warning');

  return (
    <details
      className="t3-plugin-events"
      data-testid="plugin-transcript-events"
    >
      <summary
        className="t3-plugin-events__summary"
        aria-label={t('pluginTranscriptEventsAria')}
      >
        <span className="t3-plugin-events__lead-icon" aria-hidden="true">
          <Plug size={13} />
        </span>
        <span className="t3-plugin-events__label">
          {t('pluginTranscriptEventsHeading', { count: events.length })}
        </span>
        {deniedOrError ? (
          <Badge kind="danger">{t('pluginTranscriptOutcomeDenied')}</Badge>
        ) : hasWarning ? (
          <Badge kind="warning">{t('pluginTranscriptOutcomeWarning')}</Badge>
        ) : null}
        <ChevronRight size={12} className="t3-plugin-events__chevron" aria-hidden="true" />
      </summary>
      <ol className="t3-plugin-events__list">
        {events.map((ev, idx) => {
          const outcomeKey = OUTCOME_LABELS[ev.outcome] ?? 'pluginTranscriptOutcomeApplied';
          return (
            <li
              key={`${idx}-${ev.pluginId}-${ev.stage}-${ev.timestampMs}`}
              className="t3-plugin-events__row"
              data-outcome={ev.outcome}
            >
              <div className="t3-plugin-events__row-head">
                <code className="t3-plugin-events__plugin">{ev.pluginId}</code>
                <code className="t3-plugin-events__stage">
                  {ev.toolName ? `${ev.stage} · ${ev.toolName}` : ev.stage}
                </code>
                <Badge kind={outcomeBadgeKind(ev.outcome)}>{t(outcomeKey)}</Badge>
                <span className="t3-plugin-events__elapsed">
                  {t('pluginTranscriptElapsedMs', { ms: ev.elapsedMs })}
                </span>
              </div>
              {ev.summary ? (
                <p className="t3-plugin-events__text">{ev.summary}</p>
              ) : null}
            </li>
          );
        })}
      </ol>
    </details>
  );
}
