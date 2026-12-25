import { useCallback, useEffect, useId, useMemo, useState } from 'react';
import { BrulionIcon, Button, Chip } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  acpDevicePublishStatus,
  acpDevicesManage,
  DEFAULT_ACP_DEVICES_MANAGE,
  DEFAULT_DEVICE_PUBLISH_STATUS,
  isTauriRuntime,
  type AcpDevicesManageDto,
  type DevicePublishLinkDto,
  type DevicePublishStatusDto,
} from '@/rpc';
import { forgetDevicePrompts } from '@/shell/sessionDrafts';
import { useAppStore } from '@/store/appStore';

/**
 * Combines a pasted host offer/URL with an optional 6-digit pairing code into a payload
 * accepted by Rust `acp_devices_manage` (`inspect_offer_input`).
 *
 * - Plain host URLs (`http://192.168.1.42:8790` or bare `host:8790`) + code become
 *   `brulion://pair?url=<encoded>&code=<encoded>`.
 * - Existing `brulion://` URIs without a `code=` parameter get `code=` appended.
 * - Notebook HTML offers (`<!--...`) and JSON offers (`{...}`) are returned unchanged.
 */
export function composePairOfferInput(rawOffer: string, pairingCode: string): string {
  const offer = rawOffer.trim();
  if (!offer) return '';
  const code = pairingCode.trim().replace(/\s+/g, '');
  if (!code) return offer;
  if (offer.startsWith('{') || offer.startsWith('<!--')) {
    return offer;
  }
  if (/^brulion:\/\//i.test(offer)) {
    if (/[?&]code=[^&]+/i.test(offer)) {
      return offer;
    }
    const separator = offer.includes('?') ? '&' : '?';
    return `${offer}${separator}code=${encodeURIComponent(code)}`;
  }
  return `brulion://pair?url=${encodeURIComponent(offer)}&code=${encodeURIComponent(code)}`;
}

export interface AcpDevicesPanelProps {
  /** Controlled device management state (used by AgentsView to keep sidebar synced). */
  devicesState?: AcpDevicesManageDto;
  devicesBusy?: boolean;
  devicesError?: string | null;
  publishLinks?: Map<string, DevicePublishLinkDto>;
  onRefresh?: () => Promise<void> | void;
  onStateChange?: (next: AcpDevicesManageDto) => void;
  onPaired?: () => void;
  onRemoved?: () => void;
  /** Optional pre-filled offer/URI from a deep link or QR scan (`brulion://pair?...`). */
  prefilledOffer?: string | null;
  onConsumePrefilledOffer?: () => void;
  /** Visual container variant: `'settings'` matches SettingsCard, `'agents'` matches acp-card. */
  variant?: 'agents' | 'settings';
  /** Optional DOM id for scroll-to anchors (e.g. from Settings AI local notice). */
  id?: string;
}

export function AcpDevicesPanel({
  devicesState: controlledState,
  devicesBusy: controlledBusy,
  devicesError: controlledError,
  publishLinks: controlledPublishLinks,
  onRefresh,
  onStateChange,
  onPaired,
  onRemoved,
  prefilledOffer,
  onConsumePrefilledOffer,
  variant = 'agents',
  id,
}: AcpDevicesPanelProps) {
  const { t } = useI18n();
  const pushToast = useAppStore((s) => s.pushToast);
  const nativeTauri = isTauriRuntime();
  const titleId = useId();
  const isControlled = controlledState !== undefined;

  const [localState, setLocalState] = useState<AcpDevicesManageDto>(DEFAULT_ACP_DEVICES_MANAGE);
  const [localPublishStatus, setLocalPublishStatus] = useState<DevicePublishStatusDto>(
    DEFAULT_DEVICE_PUBLISH_STATUS,
  );
  const [localBusy, setLocalBusy] = useState(false);
  const [localError, setLocalError] = useState<string | null>(null);

  const [offerInput, setOfferInput] = useState('');
  const [pairingCodeInput, setPairingCodeInput] = useState('');
  const [deviceNameInput, setDeviceNameInput] = useState('');

  useEffect(() => {
    if (!prefilledOffer) return;
    setOfferInput(prefilledOffer);
    onConsumePrefilledOffer?.();
  }, [prefilledOffer, onConsumePrefilledOffer]);

  const devicesState = isControlled ? controlledState : localState;
  const devicesBusy = Boolean(controlledBusy) || localBusy;
  const devicesError = localError ?? controlledError ?? null;

  const publishLinks = useMemo(() => {
    if (controlledPublishLinks) return controlledPublishLinks;
    return new Map<string, DevicePublishLinkDto>(
      localPublishStatus.enabled
        ? localPublishStatus.links.map((link) => [link.deviceId, link])
        : [],
    );
  }, [controlledPublishLinks, localPublishStatus]);

  const applyState = useCallback(
    (next: AcpDevicesManageDto) => {
      if (!isControlled) {
        setLocalState(next);
      }
      onStateChange?.(next);
    },
    [isControlled, onStateChange],
  );

  const loadStandalone = useCallback(async () => {
    if (!nativeTauri) return;
    setLocalBusy(true);
    setLocalError(null);
    try {
      const res = await acpDevicesManage({ action: 'status' });
      setLocalState(res);
      onStateChange?.(res);
    } catch (err) {
      setLocalError(err instanceof Error ? err.message : String(err));
    } finally {
      setLocalBusy(false);
    }
    try {
      setLocalPublishStatus(await acpDevicePublishStatus());
    } catch {
      // Keep the last status read.
    }
  }, [nativeTauri, onStateChange]);

  useEffect(() => {
    if (isControlled || !nativeTauri) return;
    let cancelled = false;
    setLocalBusy(true);
    setLocalError(null);
    void (async () => {
      try {
        const res = await acpDevicesManage({ action: 'status' });
        if (!cancelled) {
          setLocalState(res);
          onStateChange?.(res);
        }
      } catch (err) {
        if (!cancelled) {
          setLocalError(err instanceof Error ? err.message : String(err));
        }
      } finally {
        if (!cancelled) {
          setLocalBusy(false);
        }
      }
      try {
        const pub = await acpDevicePublishStatus();
        if (!cancelled) {
          setLocalPublishStatus(pub);
        }
      } catch {
        // Ignore when publish status is unavailable.
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [isControlled, nativeTauri, onStateChange]);

  const handleRefresh = async () => {
    setLocalError(null);
    if (onRefresh) {
      await onRefresh();
    } else {
      await loadStandalone();
    }
  };

  const handleInspectOffer = async () => {
    const composed = composePairOfferInput(offerInput, pairingCodeInput);
    if (!nativeTauri || devicesBusy || !composed) return;
    setLocalBusy(true);
    setLocalError(null);
    try {
      const res = await acpDevicesManage({
        action: 'inspectOffer',
        offerOrUrl: composed,
        ...(deviceNameInput.trim() ? { name: deviceNameInput.trim() } : {}),
      });
      applyState(res);
      if (!res.ok && res.message) {
        setLocalError(res.message);
      }
    } catch (err) {
      setLocalError(err instanceof Error ? err.message : String(err));
    } finally {
      setLocalBusy(false);
    }
  };

  const handlePairDevice = async (overrideOffer?: string, overrideName?: string) => {
    const rawOffer = overrideOffer
      ? overrideOffer.trim()
      : composePairOfferInput(offerInput, pairingCodeInput);
    if (!nativeTauri || devicesBusy || !rawOffer) return;
    setLocalBusy(true);
    setLocalError(null);
    try {
      const targetName = (overrideName ?? deviceNameInput).trim();
      const res = await acpDevicesManage({
        action: 'pair',
        offerOrUrl: rawOffer,
        ...(targetName ? { name: targetName } : {}),
      });
      applyState(res);
      if (res.ok) {
        if (!overrideOffer) {
          setOfferInput('');
          setPairingCodeInput('');
          setDeviceNameInput('');
        }
        pushToast({
          id: `acp-pair-${Date.now()}`,
          message: res.message || t('acpDevicePairedToast'),
          tone: 'success',
        });
        onPaired?.();
      } else if (res.message) {
        setLocalError(res.message);
      }
    } catch (err) {
      setLocalError(err instanceof Error ? err.message : String(err));
    } finally {
      setLocalBusy(false);
    }
  };

  const handleRemoveDevice = async (deviceId: string) => {
    if (!nativeTauri || devicesBusy) return;
    setLocalBusy(true);
    setLocalError(null);
    try {
      const res = await acpDevicesManage({
        action: 'remove',
        deviceId,
      });
      if (!res.devices.some((dev) => dev.id === deviceId)) forgetDevicePrompts(deviceId);
      applyState(res);
      pushToast({
        id: `acp-remove-${Date.now()}`,
        message: res.message || t('acpDeviceRemovedToast'),
        tone: 'neutral',
      });
      onRemoved?.();
    } catch (err) {
      setLocalError(err instanceof Error ? err.message : String(err));
    } finally {
      setLocalBusy(false);
    }
  };

  const publishStateLabel = (link: DevicePublishLinkDto) => {
    switch (link.state) {
      case 'publishing':
        return t('acpPublishStatePublishing');
      case 'oldHost':
        return t('acpPublishStateOldHost');
      case 'unpaired':
        return t('acpPublishStateUnpaired');
      case 'offline':
        return t('acpPublishStateOffline');
      default:
        return t('acpPublishStateConnecting');
    }
  };

  const title = variant === 'settings' ? t('acpConnectComputerTitle') : t('acpDevicesSectionTitle');
  const subtitle =
    variant === 'settings' ? t('acpConnectComputerSubtitle') : t('acpDevicesSectionSubtitle');
  const pairButtonVariant = variant === 'settings' ? 'secondary' : 'primary';

  const headerActions = (
    <div className="acp-devices__head-actions">
      <span data-testid="acp-tailscale-badge">
        <Chip
          kind={devicesState.tailscale.running ? 'done' : 'neutral'}
          icon={<BrulionIcon name="shield-check" size={12} />}
        >
          {devicesState.tailscale.running
            ? `${t('acpTailscaleRunningBadge')}${devicesState.tailscale.tailnet ? ` · ${devicesState.tailscale.tailnet}` : ''}`
            : t('acpTailscaleOfflineBadge')}
        </Chip>
      </span>
      <Button
        type="button"
        variant="secondary"
        size="sm"
        icon={<BrulionIcon name="refresh-cw" size={13} />}
        loading={devicesBusy}
        disabled={!nativeTauri}
        onClick={() => void handleRefresh()}
      >
        {t('acpUsageRefreshBtn')}
      </Button>
    </div>
  );

  return (
    <section
      id={id}
      className={variant === 'settings' ? 'sp-card acp-card--settings' : 'acp-card'}
      aria-labelledby={titleId}
      data-testid="acp-devices-card"
    >
      {variant === 'settings' ? (
        <header className="sp-card__head">
          <div className="sp-card__head-row">
            <h2 id={titleId} className="sp-card__title acp-card__title">
              <BrulionIcon name="laptop" size={16} />
              <span>{title}</span>
            </h2>
            {headerActions}
          </div>
          <p className="settings-field-desc">{subtitle}</p>
        </header>
      ) : (
        <div className="acp-card__head">
          <div>
            <h2 id={titleId} className="acp-card__title">
              <BrulionIcon name="network" size={16} />
              <span>{title}</span>
            </h2>
            <p className="acp-card__subtitle">{subtitle}</p>
          </div>
          {headerActions}
        </div>
      )}

      {devicesState.tailscale.running && devicesState.tailscale.dnsName ? (
        <div className="acp-notice">
          <strong>{devicesState.tailscale.dnsName}</strong>
          {devicesState.tailscale.ipv4 ? ` (${devicesState.tailscale.ipv4})` : ''}
          {devicesState.tailscale.login ? ` · ${devicesState.tailscale.login}` : ''}
        </div>
      ) : null}

      <div className="acp-connect-guide" data-testid="acp-connect-guide">
        <div className="acp-connect-guide__title">{t('acpConnectGuideTitle')}</div>
        <ol className="acp-connect-guide__steps">
          <li>{t('acpConnectGuideStep1')}</li>
          <li>{t('acpConnectGuideStep2')}</li>
        </ol>
      </div>

      <div className="acp-form-row">
        <label className="acp-field acp-field--wide">
          <span className="acp-field__label">{t('acpOfferInputLabel')}</span>
          <input
            type="text"
            className="acp-input acp-input--mono"
            data-testid="acp-offer-input"
            placeholder={t('acpOfferInputPlaceholder')}
            value={offerInput}
            onChange={(e) => setOfferInput(e.target.value)}
          />
        </label>
        <label className="acp-field acp-field--code">
          <span className="acp-field__label">{t('acpPairingCodeInputLabel')}</span>
          <input
            type="text"
            inputMode="numeric"
            autoComplete="one-time-code"
            className="acp-input acp-input--mono"
            data-testid="acp-pairing-code-input"
            placeholder={t('acpPairingCodeInputPlaceholder')}
            value={pairingCodeInput}
            onChange={(e) => setPairingCodeInput(e.target.value)}
          />
        </label>
        <label className="acp-field">
          <span className="acp-field__label">{t('acpDeviceNameLabel')}</span>
          <input
            type="text"
            className="acp-input"
            data-testid="acp-device-name-input"
            placeholder={t('acpDeviceNamePlaceholder')}
            value={deviceNameInput}
            onChange={(e) => setDeviceNameInput(e.target.value)}
          />
        </label>
      </div>

      <div className="acp-devices__actions">
        <Button
          type="button"
          variant="secondary"
          size="sm"
          disabled={!nativeTauri || devicesBusy || !offerInput.trim()}
          data-testid="acp-inspect-offer-btn"
          onClick={() => void handleInspectOffer()}
        >
          {t('acpInspectOfferBtn')}
        </Button>
        <Button
          type="button"
          variant={pairButtonVariant}
          size="sm"
          loading={devicesBusy}
          disabled={!nativeTauri || !offerInput.trim()}
          data-testid="acp-pair-device-btn"
          onClick={() => void handlePairDevice()}
        >
          {t('acpPairDeviceBtn')}
        </Button>
      </div>

      {devicesError ? (
        <div className="acp-error-banner" role="alert">
          {devicesError}
        </div>
      ) : null}

      {devicesState.inspectedOffer ? (
        <div className="acp-offer-preview" data-testid="acp-offer-preview">
          <div className="acp-drop-item__top">
            <strong>
              {devicesState.inspectedOffer.displayName || devicesState.inspectedOffer.host}
            </strong>
            <Chip
              kind={
                devicesState.inspectedOffer.trusted || devicesState.inspectedOffer.isTailnetHost
                  ? 'done'
                  : 'reminder'
              }
            >
              {devicesState.inspectedOffer.trusted || devicesState.inspectedOffer.isTailnetHost
                ? t('acpTrustBadgeTrusted')
                : t('acpTrustBadgeUntrusted')}
            </Chip>
          </div>
          <div className="voice-meta">{devicesState.inspectedOffer.url}</div>
          {devicesState.inspectedOffer.trustReason ? (
            <div className="acp-offer-preview__reason">
              {devicesState.inspectedOffer.trustReason}
            </div>
          ) : null}
        </div>
      ) : null}

      {devicesState.notebookOffers.length > 0 ? (
        <div className="acp-devices__notebook-offers">
          <div className="acp-field__label">{t('acpNotebookOffersTitle')}</div>
          {devicesState.notebookOffers.map((offer) => (
            <div key={offer.url} className="acp-device-item">
              <div className="acp-device-item__top">
                <div>
                  <strong>{offer.host}</strong>{' '}
                  <span className="voice-meta acp-devices__muted">{offer.url}</span>
                </div>
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  onClick={() => void handlePairDevice(offer.url, offer.host)}
                >
                  {t('acpPairDeviceBtn')}
                </Button>
              </div>
            </div>
          ))}
        </div>
      ) : null}

      {devicesState.devices.length === 0 ? (
        <div className="acp-devices__empty">{t('acpDevicesEmpty')}</div>
      ) : (
        <div className="acp-device-list" data-testid="acp-paired-devices-list">
          {devicesState.devices.map((dev) => (
            <div
              key={dev.id}
              className="acp-device-item"
              data-testid="acp-paired-device-item"
            >
              <div className="acp-device-item__top">
                <div className="acp-devices__item-title">
                  <BrulionIcon name="laptop" size={15} />
                  <strong>{dev.name}</strong>
                  <Chip kind={dev.tailnetTrusted ? 'done' : 'neutral'}>
                    {dev.tailnetTrusted
                      ? t('acpTrustBadgeTrusted')
                      : t('acpTrustBadgeUntrusted')}
                  </Chip>
                  {dev.hasToken ? (
                    <Chip kind="accent">{t('acpDeviceHasTokenBadge')}</Chip>
                  ) : null}
                </div>
                <Button
                  type="button"
                  variant="danger"
                  size="sm"
                  icon={<BrulionIcon name="trash-2" size={13} />}
                  disabled={devicesBusy}
                  data-testid="acp-remove-device-btn"
                  onClick={() => void handleRemoveDevice(dev.id)}
                >
                  {t('acpRemoveDeviceBtn')}
                </Button>
              </div>
              <div className="voice-meta acp-devices__muted">
                {dev.url}
                {dev.agents.length > 0 ? ` · ${dev.agents.join(', ')}` : ''}
              </div>
              {publishLinks.has(dev.id) ? (
                <div
                  className="voice-meta acp-devices__muted"
                  data-testid={`acp-device-publish-${dev.id}`}
                  data-publish-state={publishLinks.get(dev.id)?.state}
                >
                  {publishStateLabel(publishLinks.get(dev.id) as DevicePublishLinkDto)}
                </div>
              ) : null}
            </div>
          ))}
        </div>
      )}
    </section>
  );
}
