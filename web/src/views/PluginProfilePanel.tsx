import { Layers, Plug, ShieldAlert, Wrench } from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { Badge, BrulionIcon, Button, EmptyState, Spinner, Switch, type BadgeKind } from '@/components';
import type { TranslationKey } from '@/i18n';
import { useI18n } from '@/i18n/useI18n';
import type { PluginsProfileScopeParams, ResolvedPluginProfileDto } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { useLatestWins } from '@/utils/latestWins';

export interface PluginProfilePanelProps {
  projectId?: string;
  threadId?: string;
  presetId?: string;
  notesAccess?: boolean;
  readOnly?: boolean;
  initialProfile?: ResolvedPluginProfileDto | null;
}

const LAYER_LABELS: Record<string, TranslationKey> = {
  builtin: 'pluginProfileLayerBuiltin',
  notebook: 'pluginProfileLayerNotebook',
  device: 'pluginProfileLayerDevice',
  session: 'pluginProfileLayerSession',
};

const SOURCE_LABELS: Record<string, TranslationKey> = {
  builtin: 'pluginProfileSourceBuiltin',
  notebook: 'pluginProfileSourceNotebook',
  preset: 'pluginProfileSourcePreset',
  device: 'pluginProfileSourceDevice',
  project: 'pluginProfileSourceProject',
  thread: 'pluginProfileSourceThread',
  session: 'pluginProfileSourceSession',
  veto: 'pluginProfileSourceVeto',
};

const LOCK_LABELS: Record<string, TranslationKey> = {
  restricted_mode: 'pluginProfileLockRestricted',
  unapproved: 'pluginProfileLockUnapproved',
  device_disabled: 'pluginProfileLockDeviceDisabled',
  plugin_disabled: 'pluginProfileLockPluginDisabled',
  notes_access_disabled: 'pluginProfileLockNotesAccess',
  read_only: 'pluginProfileLockReadOnly',
};

export function profileSourceBadgeKind(source: string): BadgeKind {
  if (source === 'veto') return 'danger';
  if (source === 'device') return 'accent';
  if (source === 'thread' || source === 'session') return 'agent';
  if (source === 'notebook' || source === 'preset' || source === 'project') return 'info';
  return 'neutral';
}

export function profileSourceLabelKey(source: string): TranslationKey {
  return SOURCE_LABELS[source] ?? 'pluginProfileSourceBuiltin';
}

export function profileLockLabelKey(reason: string): TranslationKey | null {
  return LOCK_LABELS[reason] ?? null;
}

export function PluginProfilePanel({
  projectId,
  threadId,
  presetId,
  notesAccess,
  readOnly,
  initialProfile = null,
}: PluginProfilePanelProps) {
  const { t } = useI18n();
  const client = useAppStore((s) => s.client);
  const restrictedMode = useAppStore((s) => s.restrictedMode);
  const extensionsRevision = useAppStore((s) => s.extensionsRevision);
  const locked = useAppStore((s) => s.lockStatus.locked);
  const pushToast = useAppStore((s) => s.pushToast);

  const [profile, setProfile] = useState<ResolvedPluginProfileDto | null>(initialProfile);
  const [loading, setLoading] = useState(initialProfile === null);
  const [busyKey, setBusyKey] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const mountedRef = useRef(true);
  const requests = useLatestWins();

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const buildScope = useCallback((): PluginsProfileScopeParams => {
    return {
      restrictedMode,
      ...(projectId ? { projectId } : {}),
      ...(threadId ? { threadId } : {}),
      ...(presetId ? { presetId } : {}),
      ...(typeof notesAccess === 'boolean' ? { notesAccess } : {}),
      ...(typeof readOnly === 'boolean' ? { readOnly } : {}),
    };
  }, [notesAccess, presetId, projectId, readOnly, restrictedMode, threadId]);

  const refreshProfile = useCallback(async () => {
    if (!client || locked) {
      setLoading(false);
      return;
    }
    const ticket = requests.begin();
    setLoading(true);
    setError(null);
    try {
      const next = await client.call('plugins.profile.get', buildScope());
      if (mountedRef.current && ticket.isCurrent()) {
        setProfile(next);
      }
    } catch (err) {
      if (mountedRef.current && ticket.isCurrent()) {
        const msg = err instanceof Error ? err.message : String(err);
        setError(t('pluginProfileLoadError', { error: msg }));
      }
    } finally {
      if (mountedRef.current && ticket.isCurrent()) {
        setLoading(false);
      }
    }
  }, [buildScope, client, locked, requests, t]);

  useEffect(() => {
    void refreshProfile();
  }, [extensionsRevision, refreshProfile]);

  const handlePluginDeviceOverride = useCallback(
    async (pluginId: string, nextValue: boolean | null) => {
      if (!client) return;
      setBusyKey(`plugin:${pluginId}`);
      try {
        const updated = await client.call('plugins.profile.setDeviceOverride', {
          plugins: { [pluginId]: nextValue },
          scope: buildScope(),
        });
        if (mountedRef.current) {
          setProfile(updated);
        }
      } catch (err) {
        const msg = err instanceof Error ? err.message : String(err);
        pushToast({
          id: `pp-plugin-err-${Date.now()}`,
          message: t('pluginProfileUpdateError', { error: msg }),
          tone: 'danger',
        });
      } finally {
        if (mountedRef.current) {
          setBusyKey(null);
        }
      }
    },
    [buildScope, client, pushToast, t],
  );

  const handleToolsetDeviceOverride = useCallback(
    async (toolsetKey: string, nextValue: boolean | undefined) => {
      if (!client) return;
      setBusyKey(`toolset:${toolsetKey}`);
      try {
        await client.call('plugins.toolsets.set', {
          scope: 'global',
          toolsetKey,
          ...(typeof nextValue === 'boolean' ? { enabled: nextValue } : {}),
        });
        await refreshProfile();
      } catch (err) {
        const msg = err instanceof Error ? err.message : String(err);
        pushToast({
          id: `pp-toolset-err-${Date.now()}`,
          message: t('pluginProfileUpdateError', { error: msg }),
          tone: 'danger',
        });
      } finally {
        if (mountedRef.current) {
          setBusyKey(null);
        }
      }
    },
    [client, pushToast, refreshProfile, t],
  );

  return (
    <section
      className="plugin-profile-panel"
      data-testid="plugin-profile-panel"
      aria-label={t('pluginProfileTitle')}
    >
      <div className="pp-header">
        <div className="pp-header__copy">
          <h2 className="pp-title">{t('pluginProfileTitle')}</h2>
          <p className="pp-subtitle">{t('pluginProfileSubtitle')}</p>
        </div>
        <Button
          variant="ghost"
          size="sm"
          loading={loading}
          data-testid="plugin-profile-refresh-btn"
          icon={<BrulionIcon name="refresh-cw" size={13} />}
          onClick={() => void refreshProfile()}
        >
          {t('pluginProfileRefresh')}
        </Button>
      </div>

      {restrictedMode ? (
        <div
          className="pp-notice pp-notice--warning"
          role="status"
          data-testid="plugin-profile-restricted-banner"
        >
          <ShieldAlert size={15} aria-hidden="true" />
          <span>{t('pluginProfileRestrictedNotice')}</span>
        </div>
      ) : null}

      {error ? (
        <div className="pp-notice pp-notice--danger" role="alert" data-testid="plugin-profile-error">
          <ShieldAlert size={15} aria-hidden="true" />
          <span>{error}</span>
        </div>
      ) : null}

      {loading && !profile ? (
        <div className="pp-loading" role="status" aria-label={t('pluginProfileLoading')}>
          <Spinner />
          <span>{t('pluginProfileLoading')}</span>
        </div>
      ) : null}

      {profile ? (
        <>
          {profile.warnings.length > 0 ? (
            <div
              className="pp-warnings"
              role="alert"
              data-testid="plugin-profile-warnings"
            >
              <div className="pp-warnings__head">
                <ShieldAlert size={15} aria-hidden="true" />
                <strong className="pp-warnings__title">
                  {t('pluginProfileWarningsHeading', { count: profile.warnings.length })}
                </strong>
              </div>
              <p className="pp-warnings__hint">{t('pluginProfileWarningsHint')}</p>
              <ul className="pp-warnings__list">
                {profile.warnings.map((warning, idx) => (
                  <li key={`${idx}-${warning}`}>{warning}</li>
                ))}
              </ul>
            </div>
          ) : null}

          <div className="pp-section" data-testid="plugin-profile-layers">
            <h3 className="pp-section__heading">
              <Layers size={14} aria-hidden="true" />
              <span>{t('pluginProfileLayersHeading')}</span>
            </h3>
            <div className="pp-layers-grid">
              {profile.layers.map((layer) => {
                const layerKey = LAYER_LABELS[layer.layer];
                const pluginCount = Object.keys(layer.pluginOverrides).length;
                const toolsetCount = Object.keys(layer.toolsetOverrides).length;
                const presetCount = layer.presetIds.length;
                return (
                  <article
                    key={layer.layer}
                    className="pp-layer-card"
                    data-testid={`plugin-profile-layer-${layer.layer}`}
                  >
                    <div className="pp-layer-card__top">
                      <Badge kind={profileSourceBadgeKind(layer.layer)}>
                        {layerKey ? t(layerKey) : layer.label}
                      </Badge>
                      {layer.warnings.length > 0 ? (
                        <Badge kind="warning">
                          {t('pluginProfileWarningsHeading', { count: layer.warnings.length })}
                        </Badge>
                      ) : null}
                    </div>
                    {layer.sourcePath ? (
                      <code className="pp-code-meta">{layer.sourcePath}</code>
                    ) : null}
                    <div className="pp-layer-card__stats">
                      <span className="pp-meta-item">
                        {t('pluginProfileLayerPluginsCount', { count: pluginCount })}
                      </span>
                      <span className="pp-meta-item">
                        {t('pluginProfileLayerToolsetsCount', { count: toolsetCount })}
                      </span>
                      <span className="pp-meta-item">
                        {t('pluginProfileLayerPresetsCount', { count: presetCount })}
                      </span>
                    </div>
                  </article>
                );
              })}
            </div>
          </div>

          <div className="pp-section" data-testid="plugin-profile-plugins">
            <h3 className="pp-section__heading">
              <Plug size={14} aria-hidden="true" />
              <span>{t('pluginProfileEffectivePluginsHeading')}</span>
            </h3>
            {profile.effectivePlugins.length === 0 ? (
              <EmptyState message={t('pluginProfileEffectivePluginsEmpty')} />
            ) : (
              <div className="pp-list">
                {profile.effectivePlugins.map((plugin) => {
                  const lockKey = plugin.lockedReason
                    ? profileLockLabelKey(plugin.lockedReason)
                    : null;
                  const hardVeto =
                    plugin.lockedReason === 'restricted_mode' ||
                    plugin.lockedReason === 'unapproved';
                  const isBusy = busyKey === `plugin:${plugin.id}`;
                  return (
                    <div
                      key={plugin.id}
                      className="pp-row"
                      data-testid={`plugin-profile-plugin-${plugin.id}`}
                    >
                      <div className="pp-row__main">
                        <div className="pp-row__title-line">
                          <span className="pp-row__name">{plugin.name}</span>
                          <code className="pp-code-meta">{plugin.id}</code>
                          <Badge kind={profileSourceBadgeKind(plugin.source)}>
                            {t(profileSourceLabelKey(plugin.source))}
                          </Badge>
                          {lockKey ? (
                            <Badge kind={plugin.source === 'veto' ? 'danger' : 'warning'}>
                              {t(lockKey)}
                            </Badge>
                          ) : null}
                        </div>
                      </div>
                      <div className="pp-row__controls">
                        {plugin.source === 'device' ? (
                          <Button
                            variant="ghost"
                            size="sm"
                            disabled={isBusy}
                            aria-label={t('pluginProfileResetOverrideAria', { name: plugin.name })}
                            data-testid={`plugin-profile-plugin-reset-${plugin.id}`}
                            onClick={() => void handlePluginDeviceOverride(plugin.id, null)}
                          >
                            {t('pluginProfileResetOverride')}
                          </Button>
                        ) : null}
                        <Switch
                          checked={plugin.enabled}
                          disabled={hardVeto}
                          busy={isBusy}
                          testId={`plugin-profile-plugin-switch-${plugin.id}`}
                          aria-label={t('pluginProfilePluginToggleAria', { name: plugin.name })}
                          onChange={(next) => void handlePluginDeviceOverride(plugin.id, next)}
                        />
                      </div>
                    </div>
                  );
                })}
              </div>
            )}
          </div>

          <div className="pp-section" data-testid="plugin-profile-toolsets">
            <h3 className="pp-section__heading">
              <Wrench size={14} aria-hidden="true" />
              <span>{t('pluginProfileToolsetsHeading')}</span>
            </h3>
            {profile.effectiveToolsets.length === 0 ? (
              <EmptyState message={t('pluginProfileToolsetsEmpty')} />
            ) : (
              <div className="pp-list">
                {profile.effectiveToolsets.map((ts) => {
                  const lockKey = ts.lockedReason ? profileLockLabelKey(ts.lockedReason) : null;
                  const hardVeto = ts.source === 'veto';
                  const isBusy = busyKey === `toolset:${ts.key}`;
                  return (
                    <div
                      key={ts.key}
                      className="pp-row"
                      data-testid={`plugin-profile-toolset-${ts.key}`}
                    >
                      <div className="pp-row__main">
                        <div className="pp-row__title-line">
                          <span className="pp-row__name">{ts.label}</span>
                          <code className="pp-code-meta">{ts.key}</code>
                          <Badge kind="neutral">
                            {t('pluginProfileToolsCount', { count: ts.tools.length })}
                          </Badge>
                          <Badge kind={profileSourceBadgeKind(ts.source)}>
                            {t(profileSourceLabelKey(ts.source))}
                          </Badge>
                          {lockKey ? (
                            <Badge kind={ts.source === 'veto' ? 'danger' : 'warning'}>
                              {t(lockKey)}
                            </Badge>
                          ) : null}
                        </div>
                      </div>
                      <div className="pp-row__controls">
                        {ts.source === 'device' ? (
                          <Button
                            variant="ghost"
                            size="sm"
                            disabled={isBusy}
                            aria-label={t('pluginProfileResetOverrideAria', { name: ts.label })}
                            data-testid={`plugin-profile-toolset-reset-${ts.key}`}
                            onClick={() => void handleToolsetDeviceOverride(ts.key, undefined)}
                          >
                            {t('pluginProfileResetOverride')}
                          </Button>
                        ) : null}
                        <Switch
                          checked={ts.enabled}
                          disabled={hardVeto}
                          busy={isBusy}
                          testId={`plugin-profile-toolset-switch-${ts.key}`}
                          aria-label={t('pluginProfileToolsetToggleAria', { name: ts.label })}
                          onChange={(next) => void handleToolsetDeviceOverride(ts.key, next)}
                        />
                      </div>
                    </div>
                  );
                })}
              </div>
            )}
          </div>

          <div className="pp-split-grid">
            <div className="pp-section" data-testid="plugin-profile-seams">
              <h3 className="pp-section__heading">
                <span>{t('pluginProfileSeamsHeading')}</span>
              </h3>
              {profile.seams.length === 0 ? (
                <EmptyState message={t('pluginProfileSeamsEmpty')} />
              ) : (
                <div className="pp-list">
                  {profile.seams.map((seam) => (
                    <div key={`${seam.pluginId}:${seam.seam}:${seam.key}`} className="pp-row">
                      <div className="pp-row__main">
                        <div className="pp-row__title-line">
                          <span className="pp-row__name">{seam.label}</span>
                          <Badge kind="info">{seam.seam}</Badge>
                          <Badge kind={seam.enabled ? 'success' : 'neutral'}>
                            {seam.enabled
                              ? t('pluginProfileStateEnabled')
                              : t('pluginProfileStateDisabled')}
                          </Badge>
                        </div>
                        <code className="pp-code-meta">
                          {seam.pluginId}:{seam.key}
                        </code>
                      </div>
                    </div>
                  ))}
                </div>
              )}
            </div>

            <div className="pp-section" data-testid="plugin-profile-middleware">
              <h3 className="pp-section__heading">
                <span>{t('pluginProfileMiddlewareHeading')}</span>
              </h3>
              {profile.middleware.length === 0 ? (
                <EmptyState message={t('pluginProfileMiddlewareEmpty')} />
              ) : (
                <div className="pp-list">
                  {profile.middleware.map((entry) => (
                    <div
                      key={`${entry.stage}:${entry.pluginId}:${entry.generation}`}
                      className="pp-row"
                    >
                      <div className="pp-row__main">
                        <div className="pp-row__title-line">
                          <span className="pp-row__name">{entry.pluginName}</span>
                          <code className="pp-code-meta">{entry.stage}</code>
                          <Badge kind="neutral">
                            {t('pluginProfileMiddlewarePriority', { priority: entry.priority })}
                          </Badge>
                          <Badge kind={entry.capped ? 'warning' : 'success'}>
                            {entry.capped
                              ? t('pluginProfileMiddlewareCapped')
                              : t('pluginProfileStateEnabled')}
                          </Badge>
                        </div>
                      </div>
                    </div>
                  ))}
                </div>
              )}
            </div>
          </div>
        </>
      ) : null}
    </section>
  );
}
