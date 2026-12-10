import { MonitorDown, RefreshCw } from 'lucide-react';
import { Button } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  applyPwaUpdate,
  dismissPwaBanner,
  isTauriRuntime,
  isWasmRuntime,
  promptPwaInstall,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { usePwaState } from './usePwaState';

export interface ShellPwaBannerProps {
  compact?: boolean;
  browserRuntime?: boolean;
  updateWaiting?: boolean;
  installAvailable?: boolean;
  onReload?: () => void;
  onInstall?: () => void;
  onDismiss?: (variant: 'update' | 'install') => void;
}

export function ShellPwaBanner({
  compact = false,
  browserRuntime,
  updateWaiting,
  installAvailable,
  onReload,
  onInstall,
  onDismiss,
}: ShellPwaBannerProps) {
  const { t } = useI18n();
  const focusMode = useAppStore((s) => s.focusMode);
  const activeTimers = useAppStore((s) => s.activeTimers);
  const pwa = usePwaState();

  const isBrowserRuntime = browserRuntime ?? (!isTauriRuntime() && isWasmRuntime());
  if (!isBrowserRuntime || focusMode) {
    return null;
  }

  // Phone never shows more than two top strips: hold back while a timer runs.
  if (compact && activeTimers.length > 0) {
    return null;
  }

  const showUpdate = updateWaiting ?? (pwa.updateWaiting && !pwa.dismissedUpdate);
  const showInstall =
    installAvailable ?? (pwa.canInstall && !pwa.installed && !pwa.dismissedInstall);

  const variant: 'update' | 'install' | null = showUpdate
    ? 'update'
    : showInstall
      ? 'install'
      : null;

  if (!variant) {
    return null;
  }

  const isUpdate = variant === 'update';
  const title = isUpdate
    ? t('pwaBannerUpdateTitle')
    : compact
      ? t('pwaBannerInstallTitleShort')
      : t('pwaBannerInstallTitle');
  const hint = isUpdate ? t('pwaBannerUpdateHint') : t('pwaBannerInstallHint');

  const handleReload = () => {
    if (onReload) {
      onReload();
      return;
    }
    applyPwaUpdate();
  };

  const handleInstall = () => {
    if (onInstall) {
      onInstall();
      return;
    }
    void promptPwaInstall();
  };

  const handleDismiss = () => {
    if (onDismiss) {
      onDismiss(variant);
      return;
    }
    dismissPwaBanner(variant);
  };

  return (
    <div
      className="shell-banner shell-banner--pwa"
      data-variant={variant}
      data-testid="shell-pwa-banner"
      role="region"
      aria-label={t('pwaBannerAria')}
    >
      <span className="sr-only" role="status" aria-live="polite">
        {title}
      </span>

      <div className="shell-banner__info">
        {isUpdate ? (
          <RefreshCw size={15} className="shell-banner__icon" aria-hidden="true" />
        ) : (
          <MonitorDown size={15} className="shell-banner__icon" aria-hidden="true" />
        )}
        <span className="shell-banner__title">{title}</span>
        {!compact ? <span className="shell-banner__hint">{hint}</span> : null}
      </div>

      <div className="shell-banner__actions">
        {isUpdate ? (
          <Button
            type="button"
            variant="primary"
            size="sm"
            data-testid="shell-pwa-reload-btn"
            onClick={handleReload}
          >
            {t('pwaBannerReloadBtn')}
          </Button>
        ) : (
          <Button
            type="button"
            variant="secondary"
            size="sm"
            data-testid="shell-pwa-install-btn"
            onClick={handleInstall}
          >
            {t('pwaBannerInstallBtn')}
          </Button>
        )}
        <Button
          type="button"
          variant="ghost"
          size="sm"
          data-testid="shell-pwa-later-btn"
          onClick={handleDismiss}
        >
          {t('pwaBannerLaterBtn')}
        </Button>
      </div>
    </div>
  );
}
