import { Download, Ellipsis, ExternalLink } from 'lucide-react';
import { useState } from 'react';
import { Button } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { openExternalUrl } from '@/rpc';
import { useAppStore } from '@/store/appStore';

export interface ShellUpdateBannerProps {
  compact?: boolean;
}

function fmtVersion(v: string): string {
  const trimmed = v.trim();
  if (!trimmed) return '';
  return trimmed.startsWith('v') ? trimmed : `v${trimmed}`;
}

export function ShellUpdateBanner({ compact = false }: ShellUpdateBannerProps) {
  const { t } = useI18n();
  const focusMode = useAppStore((s) => s.focusMode);
  const updateStatus = useAppStore((s) => s.updateStatus);
  const updateDismissedSession = useAppStore((s) => s.updateDismissedSession);
  const desktopSettings = useAppStore((s) => s.desktopSettings);
  const activeTimers = useAppStore((s) => s.activeTimers);
  const dismissUpdateLater = useAppStore((s) => s.dismissUpdateLater);
  const skipUpdateVersion = useAppStore((s) => s.skipUpdateVersion);

  const [moreOpen, setMoreOpen] = useState(false);

  if (focusMode || updateDismissedSession || !updateStatus || !updateStatus.updateAvailable) {
    return null;
  }

  const dismissedVer =
    updateStatus.dismissedVersion || desktopSettings?.dismissedUpdateVersion || '';
  if (dismissedVer && dismissedVer === updateStatus.latestVersion) {
    return null;
  }

  // Phone never shows more than two top strips: hold back update banner while a timer runs.
  if (compact && activeTimers.length > 0) {
    return null;
  }

  const latestLabel = fmtVersion(updateStatus.latestVersion);
  const currentLabel = fmtVersion(updateStatus.currentVersion);
  const releaseUrl = updateStatus.releaseUrl || 'https://github.com/janusz-bit/brulion/releases';

  return (
    <div
      className="shell-banner shell-banner--update"
      role="region"
      aria-label={t('shellUpdateAria')}
      data-testid="shell-update-banner"
    >
      <span className="sr-only" role="status" aria-live="polite">
        {t('shellUpdateTitle', { version: latestLabel })}
      </span>

      <div className="shell-banner__info">
        <Download size={15} className="shell-banner__icon" aria-hidden="true" />
        <span className="shell-banner__title">
          {compact ? (
            <>
              <span className="voice-meta" data-testid="shell-update-version">
                {latestLabel}
              </span>{' '}
              {t('shellUpdateTitleShort', { version: '' }).trim()}
            </>
          ) : (
            <>
              {t('shellUpdateTitle', { version: latestLabel }).split(latestLabel)[0]}
              <span className="voice-meta" data-testid="shell-update-version">
                {latestLabel}
              </span>
              {t('shellUpdateTitle', { version: latestLabel }).split(latestLabel)[1] ?? ''}
            </>
          )}
        </span>
        {!compact && currentLabel ? (
          <span className="shell-banner__hint">
            ({t('shellUpdateCurrent', { version: currentLabel })})
          </span>
        ) : null}
      </div>

      <div className="shell-banner__actions">
        <a
          href={releaseUrl}
          target="_blank"
          rel="noreferrer"
          className="b-btn b-btn--secondary b-btn--sm"
          data-testid="shell-update-notes-btn"
          onClick={(e) => {
            e.preventDefault();
            void openExternalUrl(releaseUrl);
          }}
        >
          <span>{t('shellUpdateNotes')}</span>
          <ExternalLink size={13} aria-hidden="true" />
        </a>

        {compact ? (
          <div style={{ position: 'relative' }}>
            <Button
              type="button"
              variant="icon"
              size="sm"
              aria-label={t('shellUpdateMoreAria')}
              title={t('shellUpdateMoreAria')}
              aria-expanded={moreOpen}
              data-testid="shell-update-more-btn"
              icon={<Ellipsis size={15} />}
              onClick={() => setMoreOpen((v) => !v)}
            />
            {moreOpen ? (
              <div className="b-popover" style={{ position: 'absolute', right: 0, top: '100%', zIndex: 40 }}>
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  data-testid="shell-update-later-btn"
                  onClick={() => {
                    setMoreOpen(false);
                    dismissUpdateLater();
                  }}
                >
                  {t('shellUpdateLater')}
                </Button>
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  data-testid="shell-update-skip-btn"
                  onClick={() => {
                    setMoreOpen(false);
                    void skipUpdateVersion(updateStatus.latestVersion);
                  }}
                >
                  {t('shellUpdateSkip')}
                </Button>
              </div>
            ) : null}
          </div>
        ) : (
          <>
            <Button
              type="button"
              variant="ghost"
              size="sm"
              data-testid="shell-update-later-btn"
              onClick={dismissUpdateLater}
            >
              {t('shellUpdateLater')}
            </Button>
            <Button
              type="button"
              variant="ghost"
              size="sm"
              data-testid="shell-update-skip-btn"
              onClick={() => void skipUpdateVersion(updateStatus.latestVersion)}
            >
              {t('shellUpdateSkip')}
            </Button>
          </>
        )}
      </div>
    </div>
  );
}
