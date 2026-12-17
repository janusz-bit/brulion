import { Check, CircleAlert, Copy, RotateCw, TriangleAlert } from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { Badge, Button, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  mcpSupervisorClearLog,
  mcpSupervisorConfigure,
  mcpSupervisorRestart,
  mcpSupervisorStatus,
  subscribeMcpStatus,
  type McpSupervisorStatusDto,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { LogDrawer, StatusPill } from './SettingsAutomationM9b';
import { InlineConfirm, SettingsCard, SettingsSwitchRow } from './SettingsM7Primitives';

export function SettingsMcpSupervisorCard({ nativeTauri }: { nativeTauri: boolean }) {
  const { t } = useI18n();
  const pushToast = useAppStore((s) => s.pushToast);
  const isAndroid = useAppStore((s) => s.platform === 'android');
  const mcpSupported = nativeTauri && !isAndroid;

  const [status, setStatus] = useState<McpSupervisorStatusDto | null>(null);
  const [portDraft, setPortDraft] = useState('8780');
  const [publicUrlDraft, setPublicUrlDraft] = useState('');
  const [editingPassword, setEditingPassword] = useState(false);
  const [passwordDraft, setPasswordDraft] = useState('');
  const [confirmClearPw, setConfirmClearPw] = useState(false);
  const [busy, setBusy] = useState(false);
  const [copiedEndpoint, setCopiedEndpoint] = useState(false);
  const copiedTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  const reportError = useCallback(
    (err: unknown, prefix: string) => {
      pushToast({
        id: `${prefix}-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    },
    [pushToast],
  );

  useEffect(() => {
    return () => {
      if (copiedTimerRef.current !== null) {
        clearTimeout(copiedTimerRef.current);
        copiedTimerRef.current = null;
      }
    };
  }, []);

  const loadStatus = useCallback(async () => {
    if (!mcpSupported) return;
    try {
      const s = await mcpSupervisorStatus();
      setStatus(s);
      setPortDraft(String(s.port));
      setPublicUrlDraft(s.publicUrl);
    } catch (err) {
      reportError(err, 'mcp-status-err');
    }
  }, [mcpSupported, reportError]);

  useEffect(() => {
    void loadStatus();
    if (!mcpSupported) return;
    return subscribeMcpStatus((s) => setStatus(s));
  }, [loadStatus, mcpSupported]);

  const portNum = Number.parseInt(portDraft, 10);
  const portInvalid = Number.isNaN(portNum) || portNum < 1024 || portNum > 65535;
  const trimmedPublic = publicUrlDraft.trim();
  const publicUrlInvalid = trimmedPublic.length > 0 && !trimmedPublic.startsWith('https://');

  const stateLabel = (st: McpSupervisorStatusDto['state']) => {
    switch (st) {
      case 'running':
        return t('mcpRemoteStateRunning');
      case 'starting':
        return t('mcpRemoteStateStarting');
      case 'restarting':
        return t('mcpRemoteStateRestarting');
      case 'error':
        return t('mcpRemoteStateError');
      default:
        return t('mcpRemoteStateOff');
    }
  };

  const handleToggle = async () => {
    if (!mcpSupported || busy) return;
    setBusy(true);
    try {
      const next = await mcpSupervisorConfigure({
        enabled: !(status?.enabled ?? false),
        port: portInvalid ? 8780 : portNum,
        ...(publicUrlInvalid ? {} : { publicUrl: trimmedPublic }),
      });
      setStatus(next);
    } catch (err) {
      reportError(err, 'mcp-err');
    } finally {
      setBusy(false);
    }
  };

  const handleApplyConfig = async () => {
    if (!mcpSupported || portInvalid || publicUrlInvalid) return;
    try {
      const next = await mcpSupervisorConfigure({
        port: portNum,
        publicUrl: trimmedPublic,
      });
      setStatus(next);
    } catch (err) {
      reportError(err, 'mcp-config-err');
    }
  };

  const handleReadOnlyChange = async (readOnly: boolean) => {
    if (!mcpSupported) return;
    try {
      const next = await mcpSupervisorConfigure({ readOnly });
      setStatus(next);
    } catch (err) {
      reportError(err, 'mcp-readonly-err');
    }
  };

  const handleSavePassword = async () => {
    if (!mcpSupported || !passwordDraft.trim()) return;
    try {
      const next = await mcpSupervisorConfigure({ password: passwordDraft.trim() });
      setStatus(next);
      setPasswordDraft('');
      setEditingPassword(false);
    } catch (err) {
      reportError(err, 'mcp-pw-save-err');
    }
  };

  const handleClearPassword = async () => {
    if (!mcpSupported) return;
    try {
      const next = await mcpSupervisorConfigure({ clearPassword: true });
      setStatus(next);
      setConfirmClearPw(false);
    } catch (err) {
      reportError(err, 'mcp-pw-clear-err');
    }
  };

  const handleRestart = async () => {
    if (!mcpSupported || busy) return;
    setBusy(true);
    try {
      const next = await mcpSupervisorRestart();
      setStatus(next);
    } catch (err) {
      reportError(err, 'mcp-restart-err');
    } finally {
      setBusy(false);
    }
  };

  const handleClearLog = async () => {
    if (!mcpSupported) return;
    try {
      const next = await mcpSupervisorClearLog();
      setStatus(next);
    } catch (err) {
      reportError(err, 'mcp-log-clear-err');
    }
  };

  const handleCopyEndpoint = () => {
    const url = status?.endpoint ?? 'http://127.0.0.1:8780/mcp';
    if (navigator.clipboard?.writeText) {
      void navigator.clipboard.writeText(url).catch(() => {});
    }
    setCopiedEndpoint(true);
    pushToast({ id: `mcp-copy-${Date.now()}`, message: t('commonCopied'), tone: 'success' });
    if (copiedTimerRef.current !== null) {
      clearTimeout(copiedTimerRef.current);
    }
    copiedTimerRef.current = setTimeout(() => {
      copiedTimerRef.current = null;
      setCopiedEndpoint(false);
    }, 1500);
  };

  const currentState = status?.state ?? 'off';
  const enabled = Boolean(status?.enabled);
  const endpoint = status?.endpoint ?? `http://127.0.0.1:${portDraft || '8780'}/mcp`;
  const hasPublicWithoutPassword =
    trimmedPublic.startsWith('https://') && !status?.hasPassword;

  return (
    <SettingsCard
      title={t('mcpRemoteCardTitle')}
      description={t('mcpRemoteCardDesc')}
      testId="mcp-remote-card"
      dataCard="mcp-remote"
      headerRight={
        <div className="m9b-head-controls">
          <StatusPill
            state={currentState}
            label={stateLabel(currentState)}
            testId="mcp-remote-status"
          />
          {mcpSupported ? (
            <button
              type="button"
              role="switch"
              aria-checked={enabled}
              aria-busy={busy}
              aria-label={t('mcpRemoteToggleAria')}
              className={`b-switch${enabled ? ' b-switch--on' : ''}`}
              data-checked={enabled ? 'true' : 'false'}
              onClick={() => void handleToggle()}
              data-testid="mcp-remote-toggle"
            >
              <span className="b-switch__track" aria-hidden="true">
                <span className="b-switch__thumb" />
              </span>
            </button>
          ) : null}
        </div>
      }
    >
      {!mcpSupported ? (
        <p
          className="sp-hint"
          data-testid={isAndroid ? 'mcp-remote-android-unavailable' : undefined}
        >
          {isAndroid ? t('mcpRemoteAndroidUnavailable') : t('commonUnavailableInBuild')}
        </p>
      ) : (
        <div className="m9b-server">
          <div className="m9b-field">
            <span className="m9b-field__label">{t('mcpRemoteEndpoint')}</span>
            <div
              className="m9b-endpoint"
              data-inactive={!enabled ? 'true' : 'false'}
              data-testid="mcp-remote-endpoint"
            >
              <span className="m9b-endpoint__url">{endpoint}</span>
              {status?.readOnly ? (
                <Badge kind="info" data-testid="mcp-remote-readonly-badge">
                  {t('mcpRemoteReadOnlyBadge')}
                </Badge>
              ) : null}
              <Button
                variant="ghost"
                size="sm"
                onClick={handleCopyEndpoint}
                data-testid="mcp-remote-endpoint-copy"
              >
                {copiedEndpoint ? <Check size={13} /> : <Copy size={13} />}
                <span>{copiedEndpoint ? t('commonCopied') : t('mcpRemoteEndpointCopy')}</span>
              </Button>
            </div>
          </div>

          {currentState === 'restarting' && status ? (
            <div className="m9b-banner" role="status" data-testid="mcp-remote-backoff">
              <Spinner size={14} />
              <span className="m9b-banner__text">
                {t('mcpRemoteBackoff', {
                  seconds: Math.max(1, Math.round(status.nextRestartDelayMs / 1000)),
                  attempt: status.failures,
                  max: status.maxFailures,
                })}
              </span>
              <Button variant="ghost" size="sm" onClick={() => void handleRestart()}>
                {t('mcpRemoteRestartNow')}
              </Button>
            </div>
          ) : null}

          {currentState === 'error' && status ? (
            <div
              className="m9b-banner m9b-banner--danger"
              role="alert"
              data-testid="mcp-remote-backoff"
            >
              <CircleAlert size={14} />
              <span className="m9b-banner__text">
                {status.error || t('mcpRemoteGaveUp', { max: status.maxFailures })}
              </span>
              <Button variant="ghost" size="sm" onClick={() => void handleRestart()}>
                {t('commonRetry')}
              </Button>
            </div>
          ) : null}

          <div className="m9b-grid">
            <div className="m9b-field">
              <label className="m9b-field__label">{t('mcpRemotePort')}</label>
              <input
                className="b-field sp-field--short sp-field--mono"
                type="text"
                inputMode="numeric"
                value={portDraft}
                onChange={(e) => setPortDraft(e.target.value)}
                onBlur={() => void handleApplyConfig()}
                aria-invalid={portInvalid}
                data-testid="mcp-remote-port"
              />
              {portInvalid ? (
                <span className="sp-inline-error">{t('chatHooksPortError')}</span>
              ) : null}
            </div>

            <div className="m9b-field">
              <label className="m9b-field__label">{t('mcpRemotePublicUrl')}</label>
              <input
                className="b-field sp-field--mono"
                type="url"
                value={publicUrlDraft}
                placeholder="https://…"
                onChange={(e) => setPublicUrlDraft(e.target.value)}
                onBlur={() => void handleApplyConfig()}
                aria-invalid={publicUrlInvalid}
                data-testid="mcp-remote-public-url"
              />
              {publicUrlInvalid ? (
                <span className="sp-inline-error">{t('mcpRemotePublicUrlError')}</span>
              ) : null}
            </div>
          </div>

          <SettingsSwitchRow
            title={t('mcpRemoteReadOnly')}
            description={t('mcpRemoteReadOnlyDesc')}
            checked={Boolean(status?.readOnly)}
            onChange={(v) => void handleReadOnlyChange(v)}
            testId="mcp-remote-readonly-toggle"
          />

          <div className="m9b-field">
            <span className="m9b-field__label">{t('mcpRemotePassword')}</span>
            <div className="m9b-password">
              <Badge
                kind={status?.hasPassword ? 'success' : 'warning'}
                data-testid="mcp-remote-password-badge"
              >
                {status?.hasPassword ? t('mcpRemotePasswordSet') : t('mcpRemotePasswordNone')}
              </Badge>

              {!editingPassword && !confirmClearPw ? (
                <>
                  <Button
                    variant="ghost"
                    size="sm"
                    onClick={() => setEditingPassword(true)}
                    data-testid="mcp-remote-password-set"
                  >
                    {status?.hasPassword
                      ? t('mcpRemotePasswordUpdateBtn')
                      : t('mcpRemotePasswordSetBtn')}
                  </Button>
                  {status?.hasPassword ? (
                    <Button
                      variant="danger"
                      size="sm"
                      onClick={() => setConfirmClearPw(true)}
                      data-testid="mcp-remote-password-clear"
                    >
                      {t('mcpRemotePasswordClear')}
                    </Button>
                  ) : null}
                </>
              ) : null}

              {confirmClearPw ? (
                <InlineConfirm
                  prompt={t('mcpRemotePasswordClearConfirm')}
                  confirmLabel={t('mcpRemotePasswordClear')}
                  onConfirm={() => void handleClearPassword()}
                  onCancel={() => setConfirmClearPw(false)}
                />
              ) : null}

              {editingPassword ? (
                <div className="m9b-password__edit">
                  <input
                    className="b-field"
                    type="password"
                    autoComplete="new-password"
                    value={passwordDraft}
                    placeholder={t('mcpRemotePasswordPlaceholder')}
                    onChange={(e) => setPasswordDraft(e.target.value)}
                    data-testid="mcp-remote-password-input"
                  />
                  <Button
                    variant="primary"
                    size="sm"
                    disabled={!passwordDraft.trim()}
                    onClick={() => void handleSavePassword()}
                    data-testid="mcp-remote-password-save"
                  >
                    {t('commonSave')}
                  </Button>
                  <Button
                    variant="ghost"
                    size="sm"
                    onClick={() => {
                      setPasswordDraft('');
                      setEditingPassword(false);
                    }}
                  >
                    {t('commonCancel')}
                  </Button>
                </div>
              ) : null}
            </div>
          </div>

          {hasPublicWithoutPassword ? (
            <div className="m9b-banner" role="status">
              <TriangleAlert size={14} />
              <span className="m9b-banner__text">{t('mcpRemotePasswordWarn')}</span>
            </div>
          ) : null}

          <div className="m9b-actions m9b-actions--end">
            <Button
              variant="secondary"
              size="sm"
              disabled={!enabled || busy}
              onClick={() => void handleRestart()}
              data-testid="mcp-remote-restart"
            >
              <RotateCw size={13} />
              <span>{t('mcpRemoteRestart')}</span>
            </Button>
          </div>

          <LogDrawer
            title={t('mcpRemoteLogTitle')}
            lines={status?.log ?? []}
            defaultOpen={currentState === 'error'}
            onClear={() => void handleClearLog()}
            clearLabel={t('chatHooksLogClear')}
            emptyLabel={t('chatHooksLogEmpty')}
            countLabel={t('chatHooksLogCount', { count: status?.log.length ?? 0 })}
            logAriaLabel={t('mcpRemoteLogAria')}
            testId="mcp-remote-log"
          />
        </div>
      )}
    </SettingsCard>
  );
}
