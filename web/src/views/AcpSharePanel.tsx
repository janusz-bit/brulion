import { Check, ChevronDown, CircleAlert, Copy, Monitor, Network } from 'lucide-react';
import { useCallback, useEffect, useId, useMemo, useRef, useState } from 'react';
import { Badge, Button, SegmentedControl, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  acpShareConfigure,
  acpShareCreatePairingCode,
  acpShareRevokeDevice,
  acpShareStart,
  acpShareStatus,
  acpShareStop,
  acpShareUpdateScopes,
  DEFAULT_ACP_SHARE_STATUS,
  isAndroidTauri,
  isTauriRuntime,
  type AcpPairedDeviceDto,
  type AcpShareStatusDto,
} from '@/rpc';
import { copySecret } from '@/shell/copySecret';
import { useAppStore } from '@/store/appStore';
import { sanitizeSvgMarkup, useSafeSvgMount } from './ChatRichCards';
import { InlineConfirm, SettingsCard, SettingsSwitchRow } from './SettingsM7Primitives';

const SCOPES = ['notes', 'code', 'agents'] as const;
const SCOPE_ALIAS: Record<(typeof SCOPES)[number], string> = {
  notes: 'see',
  code: 'steer',
  agents: 'start',
};

function hasScope(scopes: string[], sc: (typeof SCOPES)[number]): boolean {
  return scopes.includes(sc) || scopes.includes(SCOPE_ALIAS[sc]);
}

function formatExpiry(expiresAtMs: number, nowMs: number): { text: string; expired: boolean; urgent: boolean } {
  const remainingSec = Math.max(0, Math.ceil((expiresAtMs - nowMs) / 1000));
  const mins = Math.floor(remainingSec / 60);
  const secs = remainingSec % 60;
  return {
    text: `${mins}:${String(secs).padStart(2, '0')}`,
    expired: remainingSec <= 0,
    urgent: remainingSec > 0 && remainingSec < 60,
  };
}

async function copyText(text: string, secret = false): Promise<boolean> {
  try {
    if (secret) {
      await copySecret(text);
    } else {
      await navigator.clipboard?.writeText(text);
    }
    return true;
  } catch {
    return false;
  }
}

export function AcpTargetPicker({
  devices,
  selectedDeviceId,
  onSelectDevice,
  onPairNew,
}: {
  devices: AcpPairedDeviceDto[];
  selectedDeviceId: string | null;
  onSelectDevice: (deviceId: string | null) => void;
  onPairNew?: () => void;
}) {
  const { t } = useI18n();
  const platform = useAppStore((s) => s.platform);
  const localLabel = platform === 'android' ? t('acpTargetThisDevice') : t('acpTargetThis');
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!open) return;
    const onPointerDown = (e: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        setOpen(false);
      }
    };
    document.addEventListener('mousedown', onPointerDown);
    window.addEventListener('keydown', onKeyDown);
    return () => {
      document.removeEventListener('mousedown', onPointerDown);
      window.removeEventListener('keydown', onKeyDown);
    };
  }, [open]);

  const activeDevice = selectedDeviceId
    ? devices.find((d) => d.id === selectedDeviceId) ?? null
    : null;
  const activeLabel = activeDevice?.name || localLabel;

  // Compact SegmentedControl when <= 2 paired devices
  if (devices.length > 0 && devices.length <= 2) {
    return (
      <div className="acp-target" data-testid="acp-target">
        <span className="acp-target__label">{t('acpTargetLabel')}</span>
        <SegmentedControl<string>
          ariaLabel={t('acpTargetAria', { device: activeLabel })}
          testIdPrefix="acp-target-seg"
          value={selectedDeviceId ?? 'local'}
          onChange={(v) => onSelectDevice(v === 'local' ? null : v)}
          options={[
            { value: 'local', label: localLabel },
            ...devices.map((d) => ({
              value: d.id,
              label: d.name,
            })),
          ]}
        />
        {onPairNew ? (
          <Button
            type="button"
            variant="ghost"
            size="sm"
            data-testid="acp-target-pair"
            onClick={onPairNew}
          >
            {t('acpTargetPairNew')}
          </Button>
        ) : null}
      </div>
    );
  }

  return (
    <div ref={rootRef} className="acp-target" data-testid="acp-target">
      <span className="acp-target__label">{t('acpTargetLabel')}</span>
      <button
        type="button"
        className="agents-unified-chip-btn acp-target__trigger"
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-label={t('acpTargetAria', { device: activeLabel })}
        data-testid="acp-target-trigger"
        onClick={() => setOpen((v) => !v)}
      >
        <span
          className="asm-dot"
          data-state="online"
          aria-hidden="true"
        />
        <span>{activeLabel}</span>
        <ChevronDown size={13} aria-hidden="true" />
      </button>

      {open ? (
        <div className="acp-target__menu" role="listbox" data-testid="acp-target-menu">
          <div
            role="option"
            tabIndex={0}
            aria-selected={!selectedDeviceId}
            data-testid="acp-target-option-local"
            onClick={() => {
              onSelectDevice(null);
              setOpen(false);
            }}
            onKeyDown={(e) => {
              if (e.key === 'Enter' || e.key === ' ') {
                e.preventDefault();
                onSelectDevice(null);
                setOpen(false);
              }
            }}
          >
            <Monitor size={14} aria-hidden="true" />
            <span>{localLabel}</span>
            <span className="acp-target__seen">{t('acpTargetOnline')}</span>
          </div>

          {devices.map((dev) => (
            <div
              key={dev.id}
              role="option"
              tabIndex={0}
              aria-selected={selectedDeviceId === dev.id}
              data-testid={`acp-target-option-${dev.id}`}
              onClick={() => {
                onSelectDevice(dev.id);
                setOpen(false);
              }}
              onKeyDown={(e) => {
                if (e.key === 'Enter' || e.key === ' ') {
                  e.preventDefault();
                  onSelectDevice(dev.id);
                  setOpen(false);
                }
              }}
            >
              <span className="asm-dot" data-state="online" aria-hidden="true" />
              <div>
                <div>{dev.name}</div>
                <div className="acp-target__host">{dev.host || dev.url}</div>
              </div>
              <span className="acp-target__seen">
                {dev.tailnetTrusted ? t('acpShareStatusTailscale') : t('acpTargetOnline')}
              </span>
            </div>
          ))}

          {onPairNew ? (
            <div className="acp-target__pair">
              <Button
                type="button"
                variant="ghost"
                size="sm"
                data-testid="acp-target-pair"
                onClick={() => {
                  setOpen(false);
                  onPairNew();
                }}
              >
                {t('acpTargetPairNew')}
              </Button>
            </div>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}

export function AcpSharePanel() {
  const { t } = useI18n();
  const platform = useAppStore((s) => s.platform);
  const needsSharingHintId = useId();
  const tailscaleTitleId = useId();
  const tailscaleDescId = useId();

  const [status, setStatus] = useState<AcpShareStatusDto>(DEFAULT_ACP_SHARE_STATUS);
  const [portInput, setPortInput] = useState('8790');
  const [portError, setPortError] = useState<string | null>(null);
  const [useTailscale, setUseTailscale] = useState(false);
  const [trustTailnet, setTrustTailnet] = useState(true);
  const [busy, setBusy] = useState(false);
  const [checkingTailscale, setCheckingTailscale] = useState(false);
  const [retrying, setRetrying] = useState(false);
  const [copiedKey, setCopiedKey] = useState<string | null>(null);
  const [revokeId, setRevokeId] = useState<string | null>(null);
  const [nowMs, setNowMs] = useState(() => Date.now());

  const supported = isTauriRuntime() && !isAndroidTauri(platform);

  const applyStatus = useCallback((res: AcpShareStatusDto, syncPort = true) => {
    setStatus(res);
    if (syncPort) {
      setPortInput(String(res.port || 8790));
    }
    setUseTailscale(res.useTailscale);
    setTrustTailnet(res.trustTailnet);
  }, []);

  const refresh = useCallback(async () => {
    if (!supported) return;
    try {
      const res = await acpShareStatus();
      applyStatus(res);
    } catch (err) {
      setStatus((prev) => ({
        ...prev,
        error: err instanceof Error ? err.message : String(err),
      }));
    }
  }, [applyStatus, supported]);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  useEffect(() => {
    if (!status.pairingExpiresAtMs) return;
    setNowMs(Date.now());
    const id = window.setInterval(() => setNowMs(Date.now()), 1000);
    return () => window.clearInterval(id);
  }, [status.pairingExpiresAtMs]);

  const parsedPort = Number.parseInt(portInput, 10);
  const validPort = Number.isFinite(parsedPort) && parsedPort >= 1024 && parsedPort <= 65535;
  const portDirtyWhileRunning = status.running && parsedPort !== status.port;

  const handleCheckTailscale = async () => {
    if (!supported || busy || checkingTailscale) return;
    setCheckingTailscale(true);
    try {
      const res = await acpShareStatus({ probeTailscale: true });
      applyStatus(res);
    } catch (err) {
      setStatus((prev) => ({
        ...prev,
        error: err instanceof Error ? err.message : String(err),
      }));
    } finally {
      setCheckingTailscale(false);
    }
  };

  // Asks again how sharing stands. It never starts or stops sharing: that is the switch's alone.
  const handleRetry = async () => {
    if (busy || retrying) return;
    const shownError = status.error;
    setRetrying(true);
    try {
      const res = await acpShareStatus();
      // The backend keeps the last failed start's error until the next start: that one was read
      // here already, so only a new error stays on screen. A port being edited stays the user's.
      applyStatus(
        res.error === shownError ? { ...res, error: undefined } : res,
        portInput === String(status.port),
      );
    } catch (err) {
      setStatus((prev) => ({
        ...prev,
        error: err instanceof Error ? err.message : String(err),
      }));
    } finally {
      setRetrying(false);
    }
  };

  const applyToggleChange = async (nextUseTailscale: boolean, nextTrustTailnet: boolean) => {
    if (busy) return;
    const prevUseTailscale = useTailscale;
    const prevTrustTailnet = trustTailnet;
    setUseTailscale(nextUseTailscale);
    setTrustTailnet(nextTrustTailnet);

    if (status.running) {
      if (!validPort) {
        setUseTailscale(prevUseTailscale);
        setTrustTailnet(prevTrustTailnet);
        setPortError(t('acpSharePortInvalid'));
        return;
      }
      setPortError(null);
      setBusy(true);
      try {
        const res = await acpShareStart({
          port: parsedPort,
          useTailscale: nextUseTailscale,
          trustTailnet: nextTrustTailnet,
        });
        applyStatus(res);
      } catch (err) {
        setUseTailscale(prevUseTailscale);
        setTrustTailnet(prevTrustTailnet);
        setStatus((prev) => ({
          ...prev,
          error: err instanceof Error ? err.message : String(err),
        }));
      } finally {
        setBusy(false);
      }
      return;
    }

    setBusy(true);
    try {
      const res = await acpShareConfigure({
        ...(validPort ? { port: parsedPort } : {}),
        useTailscale: nextUseTailscale,
        trustTailnet: nextTrustTailnet,
      });
      applyStatus(res, validPort);
    } catch (err) {
      setUseTailscale(prevUseTailscale);
      setTrustTailnet(prevTrustTailnet);
      setStatus((prev) => ({
        ...prev,
        error: err instanceof Error ? err.message : String(err),
      }));
    } finally {
      setBusy(false);
    }
  };

  const handleRestartWithPort = async () => {
    if (busy || !status.running) return;
    if (!validPort) {
      setPortError(t('acpSharePortInvalid'));
      return;
    }
    setPortError(null);
    setBusy(true);
    try {
      const res = await acpShareStart({
        port: parsedPort,
        useTailscale,
        trustTailnet,
      });
      applyStatus(res);
    } catch (err) {
      setStatus((prev) => ({
        ...prev,
        error: err instanceof Error ? err.message : String(err),
      }));
    } finally {
      setBusy(false);
    }
  };

  const handlePortBlur = async () => {
    if (busy || status.running || !validPort || parsedPort === status.port) return;
    try {
      const res = await acpShareConfigure({
        port: parsedPort,
        useTailscale,
        trustTailnet,
      });
      applyStatus(res);
    } catch (err) {
      setStatus((prev) => ({
        ...prev,
        error: err instanceof Error ? err.message : String(err),
      }));
    }
  };

  const handleToggleSharing = async () => {
    if (busy) return;
    if (!status.running) {
      if (!validPort) {
        setPortError(t('acpSharePortInvalid'));
        return;
      }
      setPortError(null);
      setBusy(true);
      try {
        const res = await acpShareStart({
          port: parsedPort,
          useTailscale,
          trustTailnet,
        });
        applyStatus(res);
      } catch (err) {
        setStatus((prev) => ({
          ...prev,
          error: err instanceof Error ? err.message : String(err),
        }));
      } finally {
        setBusy(false);
      }
    } else {
      setBusy(true);
      try {
        const res = await acpShareStop();
        applyStatus(res);
      } catch (err) {
        setStatus((prev) => ({
          ...prev,
          error: err instanceof Error ? err.message : String(err),
        }));
      } finally {
        setBusy(false);
      }
    }
  };

  const handleGenerateCode = async () => {
    setBusy(true);
    try {
      const res = await acpShareCreatePairingCode();
      setStatus(res);
      setNowMs(Date.now());
    } catch (err) {
      setStatus((prev) => ({
        ...prev,
        error: err instanceof Error ? err.message : String(err),
      }));
    } finally {
      setBusy(false);
    }
  };

  const handleCopy = async (key: string, value: string) => {
    // The code and the link that carries it let a device in; the address does not.
    const ok = await copyText(value, key === 'code' || key === 'uri');
    if (!ok) return;
    setCopiedKey(key);
    window.setTimeout(() => setCopiedKey((cur) => (cur === key ? null : cur)), 2000);
  };

  const handleToggleScope = async (
    deviceId: string,
    currentScopes: string[],
    scope: (typeof SCOPES)[number],
  ) => {
    const alias = SCOPE_ALIAS[scope];
    const has = hasScope(currentScopes, scope);
    const next = has
      ? currentScopes.filter((s) => s !== scope && s !== alias)
      : [...currentScopes.filter((s) => s !== scope && s !== alias), alias];
    try {
      const res = await acpShareUpdateScopes(deviceId, next);
      setStatus(res);
    } catch (err) {
      setStatus((prev) => ({
        ...prev,
        error: err instanceof Error ? err.message : String(err),
      }));
    }
  };

  const handleRevoke = async (deviceId: string) => {
    try {
      const res = await acpShareRevokeDevice(deviceId);
      setStatus(res);
      setRevokeId(null);
    } catch (err) {
      setStatus((prev) => ({
        ...prev,
        error: err instanceof Error ? err.message : String(err),
      }));
    }
  };

  const effectiveAddress =
    status.useTailscale && status.tailscaleUrl ? status.tailscaleUrl : status.lanUrl;
  const expiry = status.pairingExpiresAtMs
    ? formatExpiry(status.pairingExpiresAtMs, nowMs)
    : null;
  const pairState = !status.pairingCode
    ? 'idle'
    : expiry?.expired
      ? 'expired'
      : 'active';
  const safeQrSvg = useMemo(
    () => (status.pairingQrSvg ? sanitizeSvgMarkup(status.pairingQrSvg) : ''),
    [status.pairingQrSvg],
  );
  const mountQrSvg = useSafeSvgMount(safeQrSvg);

  const badgeState = busy
    ? 'starting'
    : status.error && !status.running
      ? 'error'
      : status.running && status.useTailscale
        ? 'tailscale'
        : status.running
          ? 'sharing'
          : 'stopped';

  const headerRight = supported ? (
    <div className="acp-share__head-right">
      <Badge
        kind={
          badgeState === 'sharing' || badgeState === 'tailscale'
            ? 'success'
            : badgeState === 'starting'
              ? 'info'
              : badgeState === 'error'
                ? 'danger'
                : 'neutral'
        }
        data-testid="acp-share-status"
        data-state={badgeState}
      >
        {badgeState === 'starting' ? <Spinner size={11} /> : null}
        {badgeState === 'tailscale' ? <Network size={12} aria-hidden="true" /> : null}
        <span>
          {badgeState === 'starting'
            ? t('acpShareStatusStarting')
            : badgeState === 'tailscale'
              ? t('acpShareStatusTailscale')
              : badgeState === 'sharing'
                ? t('acpShareStatusSharing', { port: status.port })
                : badgeState === 'error'
                  ? t('acpShareStatusError')
                  : t('acpShareStatusStopped')}
        </span>
      </Badge>
      <button
        type="button"
        role="switch"
        aria-checked={status.running}
        aria-label={t('acpShareToggleAria')}
        disabled={busy}
        data-testid="acp-share-toggle"
        className={`b-switch ${status.running ? 'b-switch--on' : ''}`.trim()}
        onClick={() => void handleToggleSharing()}
      >
        <span className="b-switch__track" aria-hidden="true">
          <span className="b-switch__thumb" />
        </span>
      </button>
    </div>
  ) : null;

  return (
    <SettingsCard
      title={t('acpShareTitle')}
      description={t('acpShareDesc')}
      headerRight={headerRight}
      testId="acp-share"
    >
      {!supported ? (
        <div className="io-web-notice">{t('commonUnavailableInBuild')}</div>
      ) : (
        <>
          {status.error ? (
            <div className="sp-inline-error" role="alert" data-testid="acp-share-error">
              <CircleAlert size={13} aria-hidden="true" />
              <span>{status.error}</span>
              <Button
                type="button"
                variant="ghost"
                size="sm"
                disabled={busy || retrying}
                data-testid="acp-share-retry"
                onClick={() => void handleRetry()}
              >
                {retrying ? <Spinner size={12} /> : null}
                {t('commonRetry')}
              </Button>
            </div>
          ) : null}

          <div className="acp-share__config">
            <div className="sheet-row sp-row">
              <div>
                <div className="settings-field-title">{t('acpSharePort')}</div>
                {portError ? (
                  <div className="sp-inline-error" role="alert">
                    {portError}
                  </div>
                ) : null}
              </div>
              <div className="sp-row__control">
                <input
                  type="text"
                  inputMode="numeric"
                  className="b-field acp-share__port"
                  aria-label={t('acpSharePort')}
                  value={portInput}
                  disabled={busy}
                  data-testid="acp-share-port"
                  onChange={(e) => {
                    setPortInput(e.target.value);
                    setPortError(null);
                  }}
                  onBlur={() => void handlePortBlur()}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter' && portDirtyWhileRunning && validPort && !busy) {
                      e.preventDefault();
                      void handleRestartWithPort();
                    }
                  }}
                />
              </div>
            </div>

            <div className="sheet-row sp-row">
              <div>
                <div id={tailscaleTitleId} className="settings-field-title">
                  {t('acpShareTailscale')}
                </div>
                <div id={tailscaleDescId} className="settings-field-desc">
                  {status.tailscaleAvailable
                    ? t('acpShareTailscaleDesc')
                    : t('acpShareTailscaleMissing')}
                </div>
              </div>
              <div className="sp-row__control">
                {!status.tailscaleAvailable ? (
                  <Button
                    type="button"
                    variant="secondary"
                    size="sm"
                    disabled={busy || checkingTailscale}
                    data-testid="acp-share-check-tailscale"
                    onClick={() => void handleCheckTailscale()}
                  >
                    {checkingTailscale ? <Spinner size={12} /> : null}
                    <span>{t('acpShareCheckTailscale')}</span>
                  </Button>
                ) : null}
                <button
                  type="button"
                  role="switch"
                  aria-checked={useTailscale}
                  aria-label={t('acpShareTailscale')}
                  aria-labelledby={tailscaleTitleId}
                  aria-describedby={tailscaleDescId}
                  disabled={!status.tailscaleAvailable || busy}
                  data-testid="acp-share-tailscale"
                  className={`b-switch ${useTailscale ? 'b-switch--on' : ''}`.trim()}
                  onClick={() => {
                    if (status.tailscaleAvailable && !busy) {
                      void applyToggleChange(!useTailscale, trustTailnet);
                    }
                  }}
                >
                  <span className="b-switch__track" aria-hidden="true">
                    <span className="b-switch__thumb" />
                  </span>
                </button>
              </div>
            </div>

            <SettingsSwitchRow
              title={t('acpShareTrustTailnet')}
              description={t('acpShareTrustTailnetDesc')}
              checked={useTailscale && trustTailnet}
              disabled={!useTailscale || !status.tailscaleAvailable || busy}
              testId="acp-share-trust-tailnet"
              onChange={(next) => void applyToggleChange(useTailscale, next)}
            />

            <div className="sheet-row sp-row sp-row--wrap">
              <div className="settings-field-title">{t('acpShareAddress')}</div>
              <div className="sp-row__control">
                <code className="acp-share__addr" data-testid="acp-share-address">
                  {effectiveAddress}
                </code>
                <button
                  type="button"
                  className="asm-icon-btn"
                  aria-label={t('acpShareCopyAddress')}
                  data-testid="acp-share-address-copy"
                  onClick={() => void handleCopy('addr', effectiveAddress)}
                >
                  {copiedKey === 'addr' ? <Check size={14} /> : <Copy size={14} />}
                </button>
              </div>
            </div>

            {portDirtyWhileRunning ? (
              <div className="acp-share__restart-row" data-testid="acp-share-restart-row">
                <p className="sp-hint">{t('acpShareRestartNote')}</p>
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  disabled={busy || !validPort}
                  data-testid="acp-share-restart"
                  onClick={() => void handleRestartWithPort()}
                >
                  {t('acpShareRestart')}
                </Button>
              </div>
            ) : null}
          </div>

          <div className="sheet-divider" />

          {/* Pairing code + QR */}
          <section className="acp-pair" data-testid="acp-share-pair" data-state={pairState}>
            <h3 className="acp-share__section-title">{t('acpSharePairTitle')}</h3>
            {pairState === 'idle' ? (
              <>
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  disabled={!status.running || busy}
                  aria-describedby={!status.running ? needsSharingHintId : undefined}
                  data-testid="acp-share-pair-generate"
                  onClick={() => void handleGenerateCode()}
                >
                  {t('acpSharePairGenerate')}
                </Button>
                {!status.running ? (
                  <p id={needsSharingHintId} className="sp-hint">
                    {t('acpSharePairNeedsSharing')}
                  </p>
                ) : null}
              </>
            ) : (
              <div className="acp-pair__grid">
                {safeQrSvg ? (
                  <div
                    className="acp-pair__qr"
                    role="img"
                    aria-label={t('acpSharePairQrAlt')}
                    data-testid="acp-share-pair-qr"
                    ref={mountQrSvg}
                  />
                ) : null}
                <div className="acp-pair__main">
                  <output
                    className="acp-pair__code"
                    aria-label={t('acpSharePairCodeAria', {
                      code: (status.pairingCode ?? '').split('').join(' '),
                    })}
                    data-testid="acp-share-pair-code"
                  >
                    {status.pairingCode}
                  </output>
                  <div
                    className="acp-pair__expiry"
                    role="timer"
                    aria-live="off"
                    data-urgent={expiry?.urgent ? 'true' : 'false'}
                    data-testid="acp-share-pair-expiry"
                  >
                    {expiry?.expired
                      ? t('acpSharePairExpired')
                      : t('acpSharePairExpires', { time: expiry?.text ?? '10:00' })}
                  </div>
                  {status.pairingUri ? (
                    <div className="acp-pair__uri-row">
                      <code className="acp-pair__uri" data-testid="acp-share-pair-uri">
                        {status.pairingUri}
                      </code>
                      <button
                        type="button"
                        className="asm-icon-btn"
                        aria-label={t('acpSharePairCopyLink')}
                        data-testid="acp-share-pair-uri-copy"
                        onClick={() => void handleCopy('uri', status.pairingUri ?? '')}
                      >
                        {copiedKey === 'uri' ? <Check size={14} /> : <Copy size={14} />}
                      </button>
                    </div>
                  ) : null}
                  <div className="acp-pair__actions">
                    <Button
                      type="button"
                      variant="ghost"
                      size="sm"
                      data-testid="acp-share-pair-code-copy"
                      onClick={() => void handleCopy('code', status.pairingCode ?? '')}
                    >
                      {copiedKey === 'code' ? t('commonCopied') : t('acpSharePairCopyCode')}
                    </Button>
                    <Button
                      type="button"
                      variant="ghost"
                      size="sm"
                      disabled={busy}
                      data-testid="acp-share-pair-regenerate"
                      onClick={() => void handleGenerateCode()}
                    >
                      {t('acpSharePairRegenerate')}
                    </Button>
                  </div>
                </div>
              </div>
            )}
          </section>

          <div className="sheet-divider" />

          {/* Paired devices */}
          <section data-testid="acp-share-devices">
            <h3 className="acp-share__section-title">{t('acpShareDevicesTitle')}</h3>
            {status.pairedClients.length === 0 ? (
              <p className="sp-hint" data-testid="acp-share-devices-empty">
                {t('acpShareDevicesEmpty')}
              </p>
            ) : (
              <ul className="sp-list-reset">
                {status.pairedClients.map((client) => {
                  const confirming = revokeId === client.id;
                  return (
                    <li
                      key={client.id}
                      className="acp-paired"
                      data-testid={`acp-share-device-${client.id}`}
                    >
                      <div className="acp-paired__id">
                        <span className="asm-dot" data-state="online" aria-hidden="true" />
                        <span className="acp-paired__name">{client.name}</span>
                        <span className="acp-paired__seen">
                          {client.lastUsed
                            ? t('acpShareLastSeen', { time: client.lastUsed })
                            : t('acpShareNeverSeen')}
                        </span>
                      </div>

                      <div
                        className="acp-paired__scopes"
                        role="group"
                        aria-label={t('acpShareScopesAria', { device: client.name })}
                      >
                        {SCOPES.map((sc) => {
                          const pressed = hasScope(client.scopes, sc);
                          const label =
                            sc === 'notes'
                              ? t('acpShareScopeNotes')
                              : sc === 'code'
                                ? t('acpShareScopeCode')
                                : t('acpShareScopeAgents');
                          return (
                            <button
                              key={sc}
                              type="button"
                              className="acp-scope"
                              aria-pressed={pressed}
                              data-testid={`acp-share-device-${client.id}-scope-${sc}`}
                              onClick={() =>
                                void handleToggleScope(client.id, client.scopes, sc)
                              }
                            >
                              <Check size={12} aria-hidden="true" />
                              <span>{label}</span>
                            </button>
                          );
                        })}
                      </div>

                      <div>
                        {confirming ? (
                          <InlineConfirm
                            prompt={t('acpShareRevokeConfirm', { device: client.name })}
                            confirmLabel={t('acpShareRevoke')}
                            testId={`acp-share-device-${client.id}-revoke-confirm`}
                            onConfirm={() => void handleRevoke(client.id)}
                            onCancel={() => setRevokeId(null)}
                          />
                        ) : (
                          <Button
                            type="button"
                            variant="ghost"
                            size="sm"
                            data-testid={`acp-share-device-${client.id}-revoke`}
                            onClick={() => setRevokeId(client.id)}
                          >
                            {t('acpShareRevoke')}
                          </Button>
                        )}
                      </div>
                    </li>
                  );
                })}
              </ul>
            )}
          </section>
        </>
      )}
    </SettingsCard>
  );
}
