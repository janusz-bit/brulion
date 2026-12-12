import { Check, ChevronRight, Copy, ExternalLink, MonitorSmartphone } from 'lucide-react';
import { useId, useState } from 'react';
import { Badge, Button, Spinner } from '@/components';
import type { TranslationKey } from '@/i18n/pl';
import { useI18n } from '@/i18n/useI18n';
import { openExternalUrl, type PwaCacheState, type WebNotificationPermission } from '@/rpc';

const RELEASES_URL = 'https://github.com/janusz-bit/brulion/releases';

export interface BrowserPwaSettingsCardProps {
  state: {
    displayMode: 'standalone' | 'browser';
    cache: PwaCacheState;
    updateWaiting: boolean;
    online: boolean;
    version: string;
    cachedAt?: string;
    cacheSize?: string;
    installAvailable: boolean;
  };
  notifications: {
    permission: WebNotificationPermission;
    enabled: boolean;
  };
  origin: string;
  busy?: 'check' | 'cache' | 'test' | null;
  result?: { row: 'update' | 'cache' | 'test'; kind: 'success' | 'error'; text: string } | null;
  shouldShowRow: (id: string) => boolean;
  isRowHighlighted: (id: string) => boolean;
  onInstall: () => void;
  onCheckUpdate: () => void;
  onReload: () => void;
  onRefreshCache: () => void;
  onToggleNotifications: (next: boolean) => void;
  onSendTest: () => void;
  onCopyCorsHeaders: (headersText: string) => void;
}

interface CapItem {
  id: string;
  labelKey: TranslationKey;
  noteKey?: TranslationKey;
}

const BROWSER_CAPS: readonly CapItem[] = [
  { id: 'notes', labelKey: 'pwaCapNotes' },
  { id: 'webdav', labelKey: 'pwaCapWebdav', noteKey: 'pwaCapWebdavNote' },
  { id: 'ai', labelKey: 'pwaCapAi', noteKey: 'pwaCapAiNote' },
  { id: 'github-caldav', labelKey: 'pwaCapGithubCaldav', noteKey: 'pwaCapGithubCaldavNote' },
  { id: 'import-export', labelKey: 'pwaCapImportExport' },
  { id: 'pdf', labelKey: 'pwaCapPdf' },
  { id: 'search', labelKey: 'pwaCapSearch' },
  { id: 'automations', labelKey: 'pwaCapAutomations' },
  { id: 'extensions', labelKey: 'pwaCapExtensions' },
  { id: 'notifications', labelKey: 'pwaCapNotifications', noteKey: 'pwaCapNotificationsNote' },
];

const NATIVE_CAPS: readonly CapItem[] = [
  { id: 'terminal', labelKey: 'pwaCapTerminal', noteKey: 'pwaCapTerminalNote' },
  { id: 'git', labelKey: 'pwaCapGit', noteKey: 'pwaCapGitNote' },
  { id: 'syncthing', labelKey: 'pwaCapSyncthing', noteKey: 'pwaCapSyncthingNote' },
  { id: 'local-models', labelKey: 'pwaCapLocalModels', noteKey: 'pwaCapLocalModelsNote' },
];

function buildCorsHeadersBlock(origin: string): string {
  const safeOrigin = origin || 'https://app.brulion.local';
  return [
    `Access-Control-Allow-Origin: ${safeOrigin}`,
    'Access-Control-Allow-Methods: GET, PUT, DELETE, MKCOL, MOVE, PROPFIND, REPORT, OPTIONS',
    'Access-Control-Allow-Headers: Authorization, Content-Type, Depth, Destination, If-Match, If-None-Match, Overwrite',
  ].join('\n');
}

export function BrowserPwaSettingsCard({
  state,
  notifications,
  origin,
  busy = null,
  result = null,
  shouldShowRow,
  isRowHighlighted,
  onInstall,
  onCheckUpdate,
  onReload,
  onRefreshCache,
  onToggleNotifications,
  onSendTest,
  onCopyCorsHeaders,
}: BrowserPwaSettingsCardProps) {
  const { t } = useI18n();
  const notifTitleId = useId();
  const notifDescId = useId();
  const [corsCopied, setCorsCopied] = useState(false);

  const rowHighlight = (id: string) =>
    isRowHighlighted(id) ? 'settings-row--highlighted' : '';

  const showInstallGroup =
    shouldShowRow('system-pwa-state') ||
    shouldShowRow('system-pwa-install') ||
    shouldShowRow('system-pwa-update') ||
    shouldShowRow('system-pwa-cache');

  const showNotifGroup =
    shouldShowRow('system-pwa-notifications') || shouldShowRow('system-pwa-notify-test');

  const showCapsGroup = shouldShowRow('system-pwa-caps');

  if (!showInstallGroup && !showNotifGroup && !showCapsGroup) {
    return null;
  }

  const cacheBadgeKind =
    state.cache === 'ready' ? 'success' : state.cache === 'pending' ? 'info' : 'neutral';
  const cacheBadgeLabel =
    state.cache === 'ready'
      ? t('pwaSetBadgeCacheReady')
      : state.cache === 'pending'
        ? t('pwaSetBadgeCachePending')
        : t('pwaSetBadgeCacheNone');

  const installDesc =
    state.displayMode === 'standalone'
      ? t('pwaSetInstalledDesc')
      : state.installAvailable
        ? t('pwaSetInstallDesc')
        : t('pwaSetInstallManualDesc');

  const notifBadgeKind =
    notifications.permission === 'granted'
      ? 'success'
      : notifications.permission === 'denied'
        ? 'warning'
        : 'neutral';
  const notifBadgeLabel =
    notifications.permission === 'granted'
      ? t('pwaSetNotifBadgeGranted')
      : notifications.permission === 'denied'
        ? t('pwaSetNotifBadgeDenied')
        : notifications.permission === 'default'
          ? t('pwaSetNotifBadgeDefault')
          : t('pwaSetNotifBadgeUnsupported');

  const notifDesc =
    notifications.permission === 'granted'
      ? t('pwaSetNotifDescGranted')
      : notifications.permission === 'denied'
        ? t('pwaSetNotifDescDenied')
        : notifications.permission === 'default'
          ? t('pwaSetNotifDescDefault')
          : t('pwaSetNotifDescUnsupported');

  const notifSwitchDisabled =
    notifications.permission === 'denied' || notifications.permission === 'unsupported';
  const notifChecked = notifications.enabled && notifications.permission === 'granted';
  const canSendTest = notifChecked && busy !== 'test';

  const corsHeadersText = buildCorsHeadersBlock(origin);

  const metaParts: string[] = [t('pwaSetStateVersion', { version: state.version })];
  if (state.cachedAt && state.cacheSize) {
    metaParts.push(t('pwaSetStateCachedAt', { time: state.cachedAt, size: state.cacheSize }));
  } else if (state.cachedAt) {
    metaParts.push(state.cachedAt);
  }

  return (
    <div className="pwa-settings" data-testid="settings-system-pwa">
      {showInstallGroup ? (
        <div className="pwa-settings__group" data-testid="settings-pwa-install-group">
          <div className="settings-group-label">{t('pwaSetInstallGroup')}</div>
          <div className="sheet-list">
            {shouldShowRow('system-pwa-state') ? (
              <>
                <div
                  className={`sheet-row ${rowHighlight('system-pwa-state')}`.trim()}
                  data-testid="settings-pwa-state-row"
                >
                  <div className="pwa-settings__text">
                    <div className="settings-field-title">{t('pwaSetStateTitle')}</div>
                    <div className="pwa-settings__badges">
                      <Badge
                        className="pwa-badge"
                        kind={state.displayMode === 'standalone' ? 'success' : 'neutral'}
                        data-testid="settings-pwa-badge-mode"
                      >
                        {state.displayMode === 'standalone'
                          ? t('pwaSetBadgeInstalled')
                          : t('pwaSetBadgeBrowserTab')}
                      </Badge>
                      <Badge
                        className="pwa-badge"
                        kind={cacheBadgeKind}
                        data-testid="settings-pwa-badge-cache"
                      >
                        {cacheBadgeLabel}
                      </Badge>
                      {state.updateWaiting ? (
                        <Badge
                          className="pwa-badge"
                          kind="info"
                          data-testid="settings-pwa-badge-update"
                        >
                          {t('pwaSetBadgeUpdate')}
                        </Badge>
                      ) : null}
                      {!state.online ? (
                        <Badge
                          className="pwa-badge"
                          kind="neutral"
                          data-testid="settings-pwa-badge-offline"
                        >
                          {t('pwaSetBadgeOffline')}
                        </Badge>
                      ) : null}
                    </div>
                    <div className="pwa-settings__meta">{metaParts.join(' · ')}</div>
                  </div>
                </div>
                <div className="sheet-divider" />
              </>
            ) : null}

            {shouldShowRow('system-pwa-install') ? (
              <>
                <div
                  className={`sheet-row settings-row--stack-mobile ${rowHighlight('system-pwa-install')}`.trim()}
                  data-testid="settings-pwa-install-row"
                >
                  <div className="pwa-settings__text">
                    <div className="settings-field-title">{t('pwaSetInstallTitle')}</div>
                    <div className="settings-field-desc">{installDesc}</div>
                  </div>
                  {state.displayMode !== 'standalone' ? (
                    <div className="pwa-settings__control">
                      <Button
                        type="button"
                        variant="secondary"
                        size="sm"
                        disabled={!state.installAvailable}
                        data-testid="settings-pwa-install-btn"
                        onClick={onInstall}
                      >
                        {t('pwaSetInstallBtn')}
                      </Button>
                    </div>
                  ) : null}
                </div>
                <div className="sheet-divider" />
              </>
            ) : null}

            {shouldShowRow('system-pwa-update') ? (
              <>
                <div
                  className={`sheet-row settings-row--stack-mobile ${rowHighlight('system-pwa-update')}`.trim()}
                  data-testid="settings-pwa-update-row"
                >
                  <div className="pwa-settings__text">
                    <div className="settings-field-title">{t('pwaSetUpdateTitle')}</div>
                    <div className="settings-field-desc">
                      {state.updateWaiting ? t('pwaSetUpdateReadyDesc') : t('pwaSetUpdateDesc')}
                    </div>
                    {result && result.row === 'update' ? (
                      <span
                        className="pwa-settings__result"
                        role="status"
                        aria-live="polite"
                        data-kind={result.kind}
                        data-testid="settings-pwa-update-result"
                      >
                        {result.text}
                      </span>
                    ) : null}
                  </div>
                  <div className="pwa-settings__control">
                    {state.updateWaiting ? (
                      <Button
                        type="button"
                        variant="secondary"
                        size="sm"
                        data-testid="settings-pwa-reload-btn"
                        onClick={onReload}
                      >
                        {t('pwaSetUpdateReloadBtn')}
                      </Button>
                    ) : (
                      <Button
                        type="button"
                        variant="secondary"
                        size="sm"
                        disabled={busy === 'check' || !state.online}
                        aria-busy={busy === 'check' ? true : undefined}
                        icon={busy === 'check' ? <Spinner size={12} /> : undefined}
                        data-testid="settings-pwa-check-update-btn"
                        onClick={onCheckUpdate}
                      >
                        {busy === 'check' ? t('pwaSetUpdateChecking') : t('pwaSetUpdateCheckBtn')}
                      </Button>
                    )}
                  </div>
                </div>
                <div className="sheet-divider" />
              </>
            ) : null}

            {shouldShowRow('system-pwa-cache') ? (
              <div
                className={`sheet-row settings-row--stack-mobile ${rowHighlight('system-pwa-cache')}`.trim()}
                data-testid="settings-pwa-cache-row"
              >
                <div className="pwa-settings__text">
                  <div className="settings-field-title">{t('pwaSetCacheTitle')}</div>
                  <div className="settings-field-desc">
                    {state.cache === 'unsupported'
                      ? t('pwaSetCacheUnsupported')
                      : t('pwaSetCacheDesc')}
                  </div>
                  {result && result.row === 'cache' ? (
                    <span
                      className="pwa-settings__result"
                      role="status"
                      aria-live="polite"
                      data-kind={result.kind}
                      data-testid="settings-pwa-cache-result"
                    >
                      {result.text}
                    </span>
                  ) : null}
                </div>
                <div className="pwa-settings__control">
                  <Button
                    type="button"
                    variant="secondary"
                    size="sm"
                    disabled={state.cache === 'unsupported' || !state.online || busy === 'cache'}
                    aria-busy={busy === 'cache' ? true : undefined}
                    icon={busy === 'cache' ? <Spinner size={12} /> : undefined}
                    data-testid="settings-pwa-refresh-cache-btn"
                    onClick={onRefreshCache}
                  >
                    {busy === 'cache' ? t('pwaSetCacheRefreshing') : t('pwaSetCacheRefreshBtn')}
                  </Button>
                </div>
              </div>
            ) : null}
          </div>
        </div>
      ) : null}

      {showNotifGroup ? (
        <div className="pwa-settings__group" data-testid="settings-pwa-notif-group">
          <div className="settings-group-label">{t('pwaSetNotifGroup')}</div>
          <div className="sheet-list">
            {shouldShowRow('system-pwa-notifications') ? (
              <>
                <div
                  className={`sheet-row ${rowHighlight('system-pwa-notifications')}`.trim()}
                  data-testid="settings-pwa-notif-row"
                >
                  <div className="pwa-settings__text">
                    <div className="settings-field-title" id={notifTitleId}>
                      {t('pwaSetNotifTitle')}
                    </div>
                    <div className="pwa-settings__badges">
                      <Badge
                        className="pwa-badge"
                        kind={notifBadgeKind}
                        data-permission={notifications.permission}
                        data-testid="settings-pwa-notif-badge"
                      >
                        {notifBadgeLabel}
                      </Badge>
                    </div>
                    <div className="settings-field-desc" id={notifDescId}>
                      {notifDesc}
                    </div>
                  </div>
                  <div className="pwa-settings__control">
                    <button
                      type="button"
                      role="switch"
                      aria-checked={notifChecked}
                      aria-labelledby={notifTitleId}
                      aria-describedby={notifDescId}
                      disabled={notifSwitchDisabled}
                      className={`b-switch ${notifChecked ? 'b-switch--on' : ''}`.trim()}
                      data-testid="settings-pwa-notif-switch"
                      onClick={() => onToggleNotifications(!notifChecked)}
                    >
                      <span className="b-switch__track" aria-hidden="true">
                        <span className="b-switch__thumb" />
                      </span>
                    </button>
                  </div>
                </div>
                <div className="sheet-divider" />
              </>
            ) : null}

            {shouldShowRow('system-pwa-notify-test') ? (
              <div
                className={`sheet-row settings-row--stack-mobile ${rowHighlight('system-pwa-notify-test')}`.trim()}
                data-testid="settings-pwa-notif-test-row"
              >
                <div className="pwa-settings__text">
                  <div className="settings-field-title">{t('pwaSetNotifTestTitle')}</div>
                  <div className="settings-field-desc">{t('pwaSetNotifTestDesc')}</div>
                  {result && result.row === 'test' ? (
                    <span
                      className="pwa-settings__result"
                      role="status"
                      aria-live="polite"
                      data-kind={result.kind}
                      data-testid="settings-pwa-notif-test-result"
                    >
                      {result.text}
                    </span>
                  ) : null}
                </div>
                <div className="pwa-settings__control">
                  <Button
                    type="button"
                    variant="secondary"
                    size="sm"
                    disabled={!canSendTest}
                    aria-busy={busy === 'test' ? true : undefined}
                    icon={busy === 'test' ? <Spinner size={12} /> : undefined}
                    data-testid="settings-pwa-notif-test-btn"
                    onClick={onSendTest}
                  >
                    {t('pwaSetNotifTestBtn')}
                  </Button>
                </div>
              </div>
            ) : null}
          </div>
        </div>
      ) : null}

      {showCapsGroup ? (
        <div className="pwa-settings__group" data-testid="settings-pwa-caps-group">
          <div className="settings-group-label">{t('pwaSetCapsGroup')}</div>
          <div className="sheet-list">
            <div className="pwa-caps">
              <section
                className="pwa-caps__col"
                data-kind="browser"
                data-testid="pwa-caps-browser"
              >
                <h3 className="pwa-caps__heading">{t('pwaCapsBrowserHeading')}</h3>
                <ul className="pwa-caps__list">
                  {BROWSER_CAPS.map((item) => (
                    <li
                      key={item.id}
                      className="pwa-caps__item"
                      data-testid={`pwa-cap-${item.id}`}
                    >
                      <Check size={14} className="pwa-caps__icon" aria-hidden="true" />
                      <span>
                        {t(item.labelKey)}
                        {item.noteKey ? (
                          <span className="pwa-caps__note">{t(item.noteKey)}</span>
                        ) : null}
                      </span>
                    </li>
                  ))}
                </ul>
              </section>

              <section
                className="pwa-caps__col"
                data-kind="native"
                data-testid="pwa-caps-native"
              >
                <h3 className="pwa-caps__heading">{t('pwaCapsNativeHeading')}</h3>
                <ul className="pwa-caps__list">
                  {NATIVE_CAPS.map((item) => (
                    <li
                      key={item.id}
                      className="pwa-caps__item"
                      data-testid={`pwa-cap-${item.id}`}
                    >
                      <MonitorSmartphone
                        size={14}
                        className="pwa-caps__icon"
                        aria-hidden="true"
                      />
                      <span>
                        {t(item.labelKey)}
                        {item.noteKey ? (
                          <span className="pwa-caps__note">{t(item.noteKey)}</span>
                        ) : null}
                      </span>
                    </li>
                  ))}
                </ul>
                <div style={{ marginTop: 'var(--brulion-space-3)' }}>
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    icon={<ExternalLink size={13} />}
                    data-testid="pwa-caps-get-app-btn"
                    onClick={() => void openExternalUrl(RELEASES_URL)}
                  >
                    {t('pwaCapsGetAppBtn')}
                  </Button>
                </div>
              </section>
            </div>

            <details className="pwa-cors" data-testid="pwa-cors">
              <summary className="pwa-cors__summary">
                <ChevronRight size={15} className="pwa-cors__chevron" aria-hidden="true" />
                <span>{t('pwaCorsSummary')}</span>
              </summary>
              <div className="pwa-cors__body">
                <p>{t('pwaCorsIntro')}</p>
                <p>
                  {t('pwaCorsOriginLabel')}{' '}
                  <code className="pwa-cors__origin" data-testid="pwa-cors-origin">
                    {origin}
                  </code>
                </p>
                <ul className="pwa-cors__points">
                  <li>{t('pwaCorsPointServers')}</li>
                  <li>{t('pwaCorsPointOllama')}</li>
                  <li>{t('pwaCorsPointCloud')}</li>
                </ul>
                <div className="pwa-cors__code-wrap">
                  <pre className="pwa-cors__code" data-testid="pwa-cors-code">
                    {corsHeadersText}
                  </pre>
                  <Button
                    type="button"
                    variant="icon"
                    size="sm"
                    className="pwa-cors__copy"
                    aria-label={corsCopied ? t('pwaCorsCopied') : t('pwaCorsCopyBtn')}
                    title={corsCopied ? t('pwaCorsCopied') : t('pwaCorsCopyBtn')}
                    icon={corsCopied ? <Check size={14} /> : <Copy size={14} />}
                    data-testid="pwa-cors-copy-btn"
                    onClick={() => {
                      void (async () => {
                        try {
                          const cbRes = await (
                            onCopyCorsHeaders as (
                              headersText: string,
                            ) => void | boolean | Promise<void | boolean>
                          )(corsHeadersText);
                          if (cbRes === false) {
                            setCorsCopied(false);
                            return;
                          }
                          if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
                            await navigator.clipboard.writeText(corsHeadersText);
                            setCorsCopied(true);
                            window.setTimeout(() => setCorsCopied(false), 2000);
                          } else if (cbRes === true) {
                            setCorsCopied(true);
                            window.setTimeout(() => setCorsCopied(false), 2000);
                          }
                        } catch {
                          setCorsCopied(false);
                        }
                      })();
                    }}
                  />
                </div>
                <p>{t('pwaCorsFailHint')}</p>
              </div>
            </details>
          </div>
        </div>
      ) : null}
    </div>
  );
}
