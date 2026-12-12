import {
  AlertCircle,
  Check,
  Copy,
  ExternalLink,
  RefreshCw,
  ScrollText,
  Sparkles,
} from 'lucide-react';
import { useEffect, useState } from 'react';
import { Badge, Button, SegmentedControl } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  DEFAULT_DESKTOP_SETTINGS,
  applyPwaUpdate,
  checkPwaUpdate,
  diagGetLogs,
  diagSetDetailed,
  isTauriRuntime,
  isWasmRuntime,
  openExternalUrl,
  promptPwaInstall,
  refreshPwaCache,
  requestWebNotificationPermission,
  sendWebNotification,
  setWebNotificationsEnabled,
  type TrayClickAction,
} from '@/rpc';
import { BrowserPwaSettingsCard } from '@/shell/BrowserPwaSettingsCard';
import { ShortcutField } from '@/shell/ShortcutField';
import { usePwaState } from '@/shell/usePwaState';
import { useAppStore } from '@/store/appStore';

type UiTrayAction = 'window' | 'calendar' | 'capture';

function toUiTrayAction(val: TrayClickAction): UiTrayAction {
  if (val === 'calendar' || val === 'capture') return val;
  return 'window';
}

function fromUiTrayAction(val: UiTrayAction): TrayClickAction {
  if (val === 'calendar' || val === 'capture') return val;
  return 'show';
}

function fmtVer(v: string): string {
  const trimmed = v.trim();
  if (!trimmed) return '';
  return trimmed.startsWith('v') ? trimmed : `v${trimmed}`;
}

export interface SettingsSystemSectionProps {
  desktopNative: boolean;
  closeToTray: boolean;
  onToggleCloseToTray: () => Promise<void> | void;
  shouldShowRow: (entryId: string) => boolean;
  isRowHighlighted: (entryId: string) => boolean;
}

export function SettingsSystemSection({
  desktopNative,
  closeToTray,
  onToggleCloseToTray,
  shouldShowRow,
  isRowHighlighted,
}: SettingsSystemSectionProps) {
  const { t } = useI18n();
  const desktopSettings = useAppStore((s) => s.desktopSettings);
  const ipcStatus = useAppStore((s) => s.ipcStatus);
  const updateStatus = useAppStore((s) => s.updateStatus);
  const checkingUpdate = useAppStore((s) => s.checkingUpdate);
  const loadDesktopSettings = useAppStore((s) => s.loadDesktopSettings);
  const saveDesktopSettings = useAppStore((s) => s.saveDesktopSettings);
  const loadIpcStatus = useAppStore((s) => s.loadIpcStatus);
  const setIpcEnabled = useAppStore((s) => s.setIpcEnabled);
  const checkForUpdates = useAppStore((s) => s.checkForUpdates);
  const unskipUpdateVersion = useAppStore((s) => s.unskipUpdateVersion);
  const setLogsOpen = useAppStore((s) => s.setLogsOpen);
  const setIntroOpen = useAppStore((s) => s.setIntroOpen);
  const pushToast = useAppStore((s) => s.pushToast);

  const cfg = desktopSettings ?? DEFAULT_DESKTOP_SETTINGS;

  const [shortcutDraft, setShortcutDraft] = useState(cfg.globalCaptureShortcut);
  const [applyingShortcut, setApplyingShortcut] = useState(false);
  const [logProblemCount, setLogProblemCount] = useState(0);
  const [detailedLog, setDetailedLog] = useState(cfg.detailedLog);
  const pwa = usePwaState();
  const browserRuntime = !isTauriRuntime() && isWasmRuntime();
  const [pwaBusy, setPwaBusy] = useState<'check' | 'cache' | 'test' | null>(null);
  const [pwaResult, setPwaResult] = useState<{
    row: 'update' | 'cache' | 'test';
    kind: 'success' | 'error';
    text: string;
  } | null>(null);

  useEffect(() => {
    void loadDesktopSettings();
    if (desktopNative) {
      void loadIpcStatus();
    }
    void diagGetLogs({ limit: 500 })
      .then((snap) => {
        setLogProblemCount(snap.problemCount);
        setDetailedLog(snap.detailed);
      })
      .catch(() => {});
  }, [desktopNative, loadDesktopSettings, loadIpcStatus]);

  useEffect(() => {
    setShortcutDraft(cfg.globalCaptureShortcut);
  }, [cfg.globalCaptureShortcut]);

  useEffect(() => {
    setDetailedLog(cfg.detailedLog);
  }, [cfg.detailedLog]);

  const copyText = async (value: string) => {
    try {
      if (navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(value);
      }
    } catch {
      // ignore clipboard errors in jsdom
    }
    pushToast({
      id: `sys-copy-${Date.now()}`,
      message: t('settingsSystemCopied'),
      tone: 'success',
    });
  };

  const shortcutDirty = shortcutDraft !== cfg.globalCaptureShortcut;
  const shortcutErrorLower = (cfg.shortcutError ?? '').toLowerCase();
  const shortcutUnavailable =
    !shortcutDirty &&
    Boolean(cfg.shortcutError) &&
    (shortcutErrorLower.includes('wayland') ||
      shortcutErrorLower.includes('unavailable') ||
      shortcutErrorLower.includes('unsupported') ||
      shortcutErrorLower.includes('portal'));
  const shortcutConflict =
    !shortcutDirty && Boolean(cfg.shortcutError) && !shortcutUnavailable;

  const shortcutBadge: { kind: 'success' | 'neutral' | 'danger' | 'warning'; text: string } =
    shortcutDirty
      ? { kind: 'neutral', text: t('settingsSystemShortcutUnsaved') }
      : !cfg.globalCaptureShortcut
        ? { kind: 'neutral', text: t('settingsSystemShortcutNone') }
        : shortcutUnavailable
          ? { kind: 'warning', text: t('settingsSystemShortcutUnavailable') }
          : shortcutConflict
            ? { kind: 'danger', text: t('settingsSystemShortcutConflict') }
            : { kind: 'success', text: t('settingsSystemShortcutRegistered') };

  const handleApplyShortcut = async () => {
    setApplyingShortcut(true);
    try {
      await saveDesktopSettings({ globalCaptureShortcut: shortcutDraft });
    } finally {
      setApplyingShortcut(false);
    }
  };

  const handleResetShortcut = async () => {
    const def = cfg.defaultShortcut || DEFAULT_DESKTOP_SETTINGS.defaultShortcut;
    setShortcutDraft(def);
    setApplyingShortcut(true);
    try {
      await saveDesktopSettings({ globalCaptureShortcut: def });
    } finally {
      setApplyingShortcut(false);
    }
  };

  const handleToggleDetailedLog = async () => {
    const next = !detailedLog;
    setDetailedLog(next);
    await diagSetDetailed(next).catch(() => {});
    await saveDesktopSettings({ detailedLog: next });
  };

  const remoteEnabled = ipcStatus?.enabled ?? cfg.remoteControl;
  const remoteRunning = ipcStatus?.running ?? false;
  const remoteError = ipcStatus?.error;

  const dismissedVer = updateStatus?.dismissedVersion || cfg.dismissedUpdateVersion || '';
  const updateState: 'idle' | 'checking' | 'current' | 'available' | 'skipped' | 'error' =
    checkingUpdate
      ? 'checking'
      : updateStatus?.error
        ? 'error'
        : updateStatus?.updateAvailable
          ? dismissedVer && dismissedVer === updateStatus.latestVersion
            ? 'skipped'
            : 'available'
          : updateStatus?.checkedAt
            ? 'current'
            : 'idle';

  const rowHighlight = (id: string) =>
    isRowHighlighted(id) ? 'settings-row--highlighted' : '';

  const showGroupA =
    desktopNative &&
    (shouldShowRow('system-start-at-login') ||
      shouldShowRow('system-close-to-tray') ||
      shouldShowRow('system-tray-action') ||
      shouldShowRow('system-capture-shortcut'));

  const showGroupB =
    desktopNative &&
    (shouldShowRow('system-remote-control') || shouldShowRow('system-remote-status'));

  const showGroupC =
    shouldShowRow('system-auto-update') ||
    shouldShowRow('system-update-status') ||
    shouldShowRow('system-detailed-logging') ||
    shouldShowRow('system-logs') ||
    shouldShowRow('system-rerun-intro') ||
    shouldShowRow('system-legal');

  return (
    <div className="settings-subcard-stack" data-testid="settings-system-section">
      <div>
        <h1 className="view-title settings-section-title">{t('settingsSectionSystem')}</h1>
        <p className="settings-intro">{t('settingsSystemDesc')}</p>
      </div>

      {showGroupA ? (
        <section data-testid="settings-system-desktop">
          <div className="settings-group-label">{t('settingsSystemDesktopGroup')}</div>
          <div className="sheet-list">
            {shouldShowRow('system-start-at-login') ? (
              <>
                <div
                  className={`sheet-row ${rowHighlight('system-start-at-login')}`.trim()}
                  data-testid="settings-start-at-login-row"
                >
                  <div>
                    <div id="sys-autostart-title" className="settings-field-title">
                      {t('settingsSystemStartAtLoginTitle')}
                    </div>
                    <div id="sys-autostart-desc" className="settings-field-desc">
                      {t('settingsSystemStartAtLoginDesc')}
                    </div>
                  </div>
                  <button
                    type="button"
                    role="switch"
                    aria-checked={cfg.startAtLogin}
                    aria-label={t('settingsSystemStartAtLoginTitle')}
                    aria-labelledby="sys-autostart-title"
                    aria-describedby="sys-autostart-desc"
                    className={`b-switch ${cfg.startAtLogin ? 'b-switch--on' : ''}`.trim()}
                    data-testid="settings-start-at-login-switch"
                    onClick={() => void saveDesktopSettings({ startAtLogin: !cfg.startAtLogin })}
                  >
                    <span className="b-switch__track" aria-hidden="true">
                      <span className="b-switch__thumb" />
                    </span>
                  </button>
                </div>
                <div className="sheet-divider" />
              </>
            ) : null}

            {shouldShowRow('system-close-to-tray') ? (
              <>
                <div
                  className={`sheet-row ${rowHighlight('system-close-to-tray')}`.trim()}
                  data-testid="settings-system-close-to-tray-row"
                >
                  <div>
                    <div id="sys-tray-close-title" className="settings-field-title">
                      {t('settingsCloseToTrayTitle')}
                    </div>
                    <div id="sys-tray-close-desc" className="settings-field-desc">
                      {t('settingsCloseToTrayDesc')}
                    </div>
                  </div>
                  <button
                    type="button"
                    role="switch"
                    aria-checked={closeToTray}
                    aria-label={t('settingsCloseToTrayTitle')}
                    aria-labelledby="sys-tray-close-title"
                    aria-describedby="sys-tray-close-desc"
                    className={`b-switch ${closeToTray ? 'b-switch--on' : ''}`.trim()}
                    data-testid="settings-system-close-to-tray-switch"
                    onClick={() => void onToggleCloseToTray()}
                  >
                    <span className="b-switch__track" aria-hidden="true">
                      <span className="b-switch__thumb" />
                    </span>
                  </button>
                </div>
                <div className="sheet-divider" />
              </>
            ) : null}

            {shouldShowRow('system-tray-action') ? (
              <>
                <div
                  className={`sheet-row settings-row--stack-mobile ${rowHighlight('system-tray-action')}`.trim()}
                  data-testid="settings-tray-action-row"
                >
                  <div>
                    <div className="settings-field-title">
                      {t('settingsSystemTrayActionTitle')}
                    </div>
                    <div className="settings-field-desc">{t('settingsSystemTrayActionDesc')}</div>
                  </div>
                  <SegmentedControl<UiTrayAction>
                    role="radiogroup"
                    ariaLabel={t('settingsSystemTrayActionTitle')}
                    testIdPrefix="settings-tray-action"
                    value={toUiTrayAction(cfg.trayClick)}
                    onChange={(val) =>
                      void saveDesktopSettings({ trayClick: fromUiTrayAction(val) })
                    }
                    options={[
                      { value: 'window', label: t('settingsSystemTrayActionWindow') },
                      { value: 'calendar', label: t('settingsSystemTrayActionCalendar') },
                      { value: 'capture', label: t('settingsSystemTrayActionCapture') },
                    ]}
                  />
                </div>
                <div className="sheet-divider" />
              </>
            ) : null}

            {shouldShowRow('system-capture-shortcut') ? (
              <div
                className={`sheet-row settings-row-col ${rowHighlight('system-capture-shortcut')}`.trim()}
                data-testid="settings-capture-shortcut-row"
              >
                <div>
                  <div className="settings-field-title">{t('settingsSystemShortcutTitle')}</div>
                  <div className="settings-field-desc">{t('settingsSystemShortcutDesc')}</div>
                </div>
                <div className="shortcut-row__controls">
                  <ShortcutField
                    value={shortcutDraft}
                    onChange={setShortcutDraft}
                    testId="settings-capture-shortcut-field"
                    ariaLabel={t('settingsSystemShortcutFieldAria', {
                      shortcut: shortcutDraft || t('settingsSystemShortcutNone'),
                    })}
                    recordingLabel={t('settingsSystemShortcutRecording')}
                    emptyLabel={t('settingsSystemShortcutNone')}
                  />
                  <Button
                    type="button"
                    variant="primary"
                    size="sm"
                    disabled={!shortcutDirty}
                    loading={applyingShortcut}
                    data-testid="settings-capture-shortcut-apply"
                    onClick={() => void handleApplyShortcut()}
                  >
                    {t('settingsSystemShortcutApply')}
                  </Button>
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    data-testid="settings-capture-shortcut-reset"
                    onClick={() => void handleResetShortcut()}
                  >
                    {t('settingsSystemShortcutReset')}
                  </Button>
                  <span role="status" aria-live="polite">
                    <Badge kind={shortcutBadge.kind} data-testid="settings-capture-shortcut-status">
                      {shortcutBadge.text}
                    </Badge>
                  </span>
                </div>

                {shortcutConflict ? (
                  <div className="settings-system-inline-error" role="alert">
                    <AlertCircle size={14} aria-hidden="true" />
                    <span>{t('settingsSystemShortcutConflictHint')}</span>
                  </div>
                ) : null}

                {shortcutUnavailable ? (
                  <div className="settings-system-inline-hint">
                    <span>{t('settingsSystemShortcutUnavailableHint')}</span>
                    <span className="code-hint" data-testid="settings-capture-shortcut-cli-hint">
                      brulion-cli app capture
                    </span>
                    <Button
                      type="button"
                      variant="ghost"
                      size="sm"
                      icon={<Copy size={12} />}
                      onClick={() => void copyText('brulion-cli app capture')}
                    >
                      {t('settingsSystemCopyCommand')}
                    </Button>
                  </div>
                ) : null}
              </div>
            ) : null}
          </div>
        </section>
      ) : null}

      {showGroupB ? (
        <section data-testid="settings-system-remote">
          <div className="settings-group-label">{t('settingsSystemRemoteGroup')}</div>
          <div
            className={`sheet-list ${!remoteEnabled ? 'settings-system-group--disabled' : ''}`.trim()}
          >
            <div
              className={`sheet-row ${rowHighlight('system-remote-control')}`.trim()}
              data-testid="settings-remote-control-row"
            >
              <div>
                <div id="sys-remote-title" className="settings-field-title">
                  {t('settingsSystemRemoteTitle')}
                </div>
                <div id="sys-remote-desc" className="settings-field-desc">
                  {t('settingsSystemRemoteDesc')}
                </div>
              </div>
              <button
                type="button"
                role="switch"
                aria-checked={remoteEnabled}
                aria-label={t('settingsSystemRemoteTitle')}
                aria-labelledby="sys-remote-title"
                aria-describedby="sys-remote-desc"
                className={`b-switch ${remoteEnabled ? 'b-switch--on' : ''}`.trim()}
                data-testid="settings-remote-control-switch"
                onClick={() => void setIpcEnabled(!remoteEnabled)}
              >
                <span className="b-switch__track" aria-hidden="true">
                  <span className="b-switch__thumb" />
                </span>
              </button>
            </div>

            <div className="sheet-divider" />

            <div
              className="sheet-row settings-row--stack-mobile"
              role="status"
              aria-live="polite"
              data-testid="settings-remote-status-row"
            >
              <div className="settings-system-status" data-testid="settings-remote-status">
                <span
                  className={`status-dot ${!remoteEnabled ? 'status-dot--offline' : remoteError ? 'status-dot--conflict' : ''}`.trim()}
                  aria-hidden="true"
                />
                <span>
                  {!remoteEnabled
                    ? t('settingsSystemRemoteOff')
                    : remoteError
                      ? t('settingsSystemRemoteError')
                      : remoteRunning
                        ? t('settingsSystemRemoteListening')
                        : t('settingsSystemRemoteOff')}
                </span>
                {remoteEnabled && ipcStatus?.socketPath ? (
                  <span
                    className="voice-meta settings-system-status__path"
                    title={ipcStatus.socketPath}
                    data-testid="settings-remote-socket-path"
                  >
                    {ipcStatus.socketPath}
                  </span>
                ) : null}
              </div>

              <div className="settings-perm-actions">
                {remoteEnabled && ipcStatus?.socketPath ? (
                  <Button
                    type="button"
                    variant="icon"
                    size="sm"
                    aria-label={t('settingsSystemRemoteCopyPath')}
                    title={t('settingsSystemRemoteCopyPath')}
                    data-testid="settings-remote-socket-copy"
                    icon={<Copy size={14} />}
                    onClick={() => void copyText(ipcStatus.socketPath)}
                  />
                ) : null}
                {remoteError ? (
                  <Button
                    type="button"
                    variant="secondary"
                    size="sm"
                    data-testid="settings-remote-retry-btn"
                    onClick={() => void setIpcEnabled(true)}
                  >
                    {t('retry')}
                  </Button>
                ) : null}
              </div>
            </div>

            {remoteEnabled ? (
              <>
                <div className="sheet-divider" />
                <div
                  className="sheet-row settings-row--stack-mobile"
                  data-testid="settings-remote-hint-row"
                >
                  <div>
                    <div className="settings-field-desc">{t('settingsSystemRemoteHint')}</div>
                    <div className="code-hint" data-testid="settings-remote-cli-hint">
                      brulion-cli app state
                    </div>
                  </div>
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    icon={<Copy size={13} />}
                    data-testid="settings-remote-cli-copy"
                    onClick={() => void copyText('brulion-cli app state')}
                  >
                    {t('settingsSystemCopyCommand')}
                  </Button>
                </div>
              </>
            ) : null}
          </div>
        </section>
      ) : null}

      {showGroupC ? (
        <section data-testid="settings-system-updates">
          <div className="settings-group-label">{t('settingsSystemUpdatesGroup')}</div>
          <div className="sheet-list">
            {shouldShowRow('system-auto-update') ? (
              <>
                <div
                  className={`sheet-row ${rowHighlight('system-auto-update')}`.trim()}
                  data-testid="settings-auto-update-row"
                >
                  <div>
                    <div id="sys-autoupdate-title" className="settings-field-title">
                      {t('settingsSystemAutoUpdateTitle')}
                    </div>
                    <div id="sys-autoupdate-desc" className="settings-field-desc">
                      {t('settingsSystemAutoUpdateDesc')}
                    </div>
                  </div>
                  <button
                    type="button"
                    role="switch"
                    aria-checked={cfg.checkUpdates}
                    aria-label={t('settingsSystemAutoUpdateTitle')}
                    aria-labelledby="sys-autoupdate-title"
                    aria-describedby="sys-autoupdate-desc"
                    className={`b-switch ${cfg.checkUpdates ? 'b-switch--on' : ''}`.trim()}
                    data-testid="settings-auto-update-switch"
                    onClick={() => void saveDesktopSettings({ checkUpdates: !cfg.checkUpdates })}
                  >
                    <span className="b-switch__track" aria-hidden="true">
                      <span className="b-switch__thumb" />
                    </span>
                  </button>
                </div>
                <div className="sheet-divider" />
              </>
            ) : null}

            {shouldShowRow('system-update-status') ? (
              <>
                <div
                  className={`sheet-row settings-row--stack-mobile ${rowHighlight('system-update-status')}`.trim()}
                  data-testid="settings-update-status-row"
                >
                  <div>
                    <div className="settings-field-title">
                      {t('settingsSystemUpdateStatusTitle')}
                    </div>
                    <div
                      className="settings-field-desc settings-system-status"
                      role="status"
                      aria-live="polite"
                      data-testid="settings-update-status"
                      data-state={updateState}
                    >
                      {updateState === 'checking' ? (
                        <span>{t('settingsSystemUpdateChecking')}</span>
                      ) : updateState === 'current' ? (
                        <>
                          <Check size={14} aria-hidden="true" />
                          <span>
                            {t('settingsSystemUpdateCurrent', {
                              version: fmtVer(updateStatus?.currentVersion || cfg.appVersion),
                            })}
                          </span>
                        </>
                      ) : updateState === 'available' ? (
                        <>
                          <span>
                            {t('settingsSystemUpdateAvailable', {
                              version: fmtVer(updateStatus?.latestVersion || ''),
                            })}
                          </span>
                          {updateStatus?.releaseUrl ? (
                            <a
                              href={updateStatus.releaseUrl}
                              target="_blank"
                              rel="noreferrer"
                              className="b-btn b-btn--ghost b-btn--sm"
                              data-testid="settings-update-notes-link"
                              onClick={(e) => {
                                e.preventDefault();
                                void openExternalUrl(updateStatus.releaseUrl);
                              }}
                            >
                              <span>{t('shellUpdateNotes')}</span>
                              <ExternalLink size={12} aria-hidden="true" />
                            </a>
                          ) : null}
                        </>
                      ) : updateState === 'skipped' ? (
                        <>
                          <span>
                            {t('settingsSystemUpdateSkipped', {
                              version: fmtVer(updateStatus?.latestVersion || ''),
                            })}
                          </span>
                          <Button
                            type="button"
                            variant="ghost"
                            size="sm"
                            data-testid="settings-update-unskip-btn"
                            onClick={() => void unskipUpdateVersion()}
                          >
                            {t('settingsSystemUpdateUnskip')}
                          </Button>
                        </>
                      ) : updateState === 'error' ? (
                        <span className="settings-system-inline-error">
                          <AlertCircle size={14} aria-hidden="true" />
                          <span>
                            {t('settingsSystemUpdateError')}
                            {updateStatus?.error ? ` — ${updateStatus.error}` : ''}
                          </span>
                        </span>
                      ) : (
                        <span>{t('settingsSystemUpdateNever')}</span>
                      )}
                    </div>
                  </div>

                  <Button
                    type="button"
                    variant="secondary"
                    size="sm"
                    loading={checkingUpdate}
                    icon={<RefreshCw size={13} />}
                    data-testid="settings-check-updates-btn"
                    onClick={() => void checkForUpdates()}
                  >
                    {t('settingsSystemCheckNow')}
                  </Button>
                </div>
                <div className="sheet-divider" />
              </>
            ) : null}

            {shouldShowRow('system-detailed-logging') ? (
              <>
                <div
                  className={`sheet-row ${rowHighlight('system-detailed-logging')}`.trim()}
                  data-testid="settings-detailed-logging-row"
                >
                  <div>
                    <div id="sys-detailed-log-title" className="settings-field-title">
                      {t('settingsSystemDetailedLogTitle')}
                    </div>
                    <div id="sys-detailed-log-desc" className="settings-field-desc">
                      {t('settingsSystemDetailedLogDesc')}
                    </div>
                  </div>
                  <button
                    type="button"
                    role="switch"
                    aria-checked={detailedLog}
                    aria-label={t('settingsSystemDetailedLogTitle')}
                    aria-labelledby="sys-detailed-log-title"
                    aria-describedby="sys-detailed-log-desc"
                    className={`b-switch ${detailedLog ? 'b-switch--on' : ''}`.trim()}
                    data-testid="settings-detailed-logging-switch"
                    onClick={() => void handleToggleDetailedLog()}
                  >
                    <span className="b-switch__track" aria-hidden="true">
                      <span className="b-switch__thumb" />
                    </span>
                  </button>
                </div>
                <div className="sheet-divider" />
              </>
            ) : null}

            {shouldShowRow('system-logs') ? (
              <>
                <div
                  className={`sheet-row settings-row--stack-mobile ${rowHighlight('system-logs')}`.trim()}
                  data-testid="settings-logs-row"
                >
                  <div>
                    <div className="settings-field-title">{t('settingsSystemLogsTitle')}</div>
                    <div className="settings-field-desc">
                      {logProblemCount > 0
                        ? t('settingsSystemLogsProblems', { count: logProblemCount })
                        : t('logsEmpty')}
                    </div>
                  </div>
                  <div className="settings-perm-actions">
                    {logProblemCount > 0 ? (
                      <Badge kind="danger" data-testid="settings-logs-problem-badge">
                        {logProblemCount}
                      </Badge>
                    ) : null}
                    <Button
                      type="button"
                      variant="secondary"
                      size="sm"
                      icon={<ScrollText size={14} />}
                      data-testid="settings-open-logs-btn"
                      onClick={() => setLogsOpen(true)}
                    >
                      {t('settingsSystemOpenLogs')}
                    </Button>
                  </div>
                </div>
                <div className="sheet-divider" />
              </>
            ) : null}

            {shouldShowRow('system-rerun-intro') ? (
              <>
                <div
                  className={`sheet-row settings-row--stack-mobile ${rowHighlight('system-rerun-intro')}`.trim()}
                  data-testid="settings-rerun-intro-row"
                >
                  <div>
                    <div className="settings-field-title">{t('settingsSystemIntroTitle')}</div>
                    <div className="settings-field-desc">{t('settingsSystemIntroDesc')}</div>
                  </div>
                  <Button
                    type="button"
                    variant="secondary"
                    size="sm"
                    icon={<Sparkles size={14} />}
                    data-testid="settings-rerun-intro-btn"
                    onClick={() => setIntroOpen(true, true)}
                  >
                    {t('settingsSystemRerunIntro')}
                  </Button>
                </div>
                <div className="sheet-divider" />
              </>
            ) : null}

            {shouldShowRow('system-legal') ? (
              <div
                className={`sheet-row settings-row--stack-mobile ${rowHighlight('system-legal')}`.trim()}
              >
                <div className="settings-field-title">{t('settingsSystemLegalTitle')}</div>
                <div className="settings-system-links">
                  <a
                    href={cfg.licenseUrl}
                    target="_blank"
                    rel="noreferrer"
                    className="b-btn b-btn--ghost b-btn--sm"
                    data-testid="settings-license-link"
                    onClick={(e) => {
                      e.preventDefault();
                      void openExternalUrl(cfg.licenseUrl);
                    }}
                  >
                    <span>{t('settingsSystemLicense')}</span>
                    <ExternalLink size={12} aria-hidden="true" />
                  </a>
                  <a
                    href={cfg.sourceUrl}
                    target="_blank"
                    rel="noreferrer"
                    className="b-btn b-btn--ghost b-btn--sm"
                    data-testid="settings-source-link"
                    onClick={(e) => {
                      e.preventDefault();
                      void openExternalUrl(cfg.sourceUrl);
                    }}
                  >
                    <span>{t('settingsSystemSource')}</span>
                    <ExternalLink size={12} aria-hidden="true" />
                  </a>
                </div>
              </div>
            ) : null}
          </div>
        </section>
      ) : null}

      {browserRuntime ? (
        <BrowserPwaSettingsCard
          state={{
            displayMode: pwa.installed ? 'standalone' : 'browser',
            cache: pwa.cacheState,
            updateWaiting: pwa.updateWaiting,
            online: !pwa.offline,
            version: updateStatus?.currentVersion || cfg.appVersion,
            cachedAt: pwa.cachedAt,
            cacheSize: pwa.cacheSize,
            installAvailable: pwa.canInstall && !pwa.installed,
          }}
          notifications={{
            permission: pwa.notificationPermission,
            enabled: pwa.notificationsEnabled,
          }}
          origin={typeof window !== 'undefined' ? window.location.origin : ''}
          busy={pwaBusy}
          result={pwaResult}
          shouldShowRow={shouldShowRow}
          isRowHighlighted={isRowHighlighted}
          onInstall={() => {
            void promptPwaInstall();
          }}
          onCheckUpdate={() => {
            setPwaBusy('check');
            setPwaResult(null);
            void checkPwaUpdate()
              .then((res) => {
                if (!res.ok) {
                  setPwaResult({
                    row: 'update',
                    kind: 'error',
                    text: t('pwaSetUpdateFailed', { reason: res.error ?? 'Unknown error' }),
                  });
                } else if (!res.updateAvailable) {
                  setPwaResult({
                    row: 'update',
                    kind: 'success',
                    text: t('pwaSetUpdateNone'),
                  });
                }
              })
              .finally(() => setPwaBusy(null));
          }}
          onReload={() => applyPwaUpdate()}
          onRefreshCache={() => {
            setPwaBusy('cache');
            setPwaResult(null);
            void refreshPwaCache()
              .then((res) => {
                if (res.ok) {
                  setPwaResult({
                    row: 'cache',
                    kind: 'success',
                    text: t('pwaSetCacheDone'),
                  });
                } else {
                  setPwaResult({
                    row: 'cache',
                    kind: 'error',
                    text: t('pwaSetCacheFailed', { reason: res.error ?? 'Unknown error' }),
                  });
                }
              })
              .finally(() => setPwaBusy(null));
          }}
          onToggleNotifications={(next) => {
            if (next && pwa.notificationPermission === 'default') {
              void requestWebNotificationPermission();
              return;
            }
            setWebNotificationsEnabled(next);
          }}
          onSendTest={() => {
            setPwaBusy('test');
            setPwaResult(null);
            void sendWebNotification({
              title: t('appName'),
              body: t('pwaSetNotifTestBody'),
              tag: 'brulion-pwa-test',
            })
              .then((sent) => {
                if (sent) {
                  setPwaResult({
                    row: 'test',
                    kind: 'success',
                    text: t('pwaSetNotifTestSent'),
                  });
                } else {
                  setPwaResult({
                    row: 'test',
                    kind: 'error',
                    text: t('pwaSetNotifTestFailed', { reason: 'Permission unavailable' }),
                  });
                }
              })
              .finally(() => setPwaBusy(null));
          }}
          onCopyCorsHeaders={(headersText) => {
            if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
              void navigator.clipboard.writeText(headersText);
            }
            pushToast({
              id: 'pwa-cors-copied',
              message: t('pwaCorsCopied'),
              tone: 'success',
            });
          }}
        />
      ) : null}
    </div>
  );
}
