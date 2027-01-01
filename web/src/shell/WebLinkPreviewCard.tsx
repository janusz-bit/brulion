import { Download, ExternalLink, Globe, Pencil, ShieldAlert } from 'lucide-react';
import { useCallback, useEffect, useState, type MouseEvent } from 'react';
import { Button } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  isSafeExternalUrl,
  isTauriRuntime,
  linkPreviewFetch,
  openExternalUrl,
  type LinkPreviewResult,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { useLazyEmbedAutoLoad } from './useLazyEmbedAutoLoad';
import type { StandaloneWebBookmark } from './webLinkPreview';

export interface WebLinkPreviewCardProps {
  bookmark: StandaloneWebBookmark;
  /** Optional Edit source callback (shown in Editor/Outline mode, hidden in Reading mode). */
  onEditSource?: () => void;
  /** Optional callback to archive this web page offline (summary callout + full note + images). */
  onSaveOffline?: () => void | Promise<void>;
  /** True while offline archiving is in progress for this card. */
  savingOffline?: boolean;
  /** Compact spacing for narrow inline contexts. */
  compact?: boolean;
  /** Optional test ID override (defaults to `web-link-preview-card`). */
  testId?: string;
  /** Defense-in-depth flag forbidding fetches (e.g. locked encrypted note). */
  autoLoadBlocked?: boolean;
}

type CardStatus =
  | 'idle'
  | 'loading'
  | 'loaded'
  | 'blocked'
  | 'unsupported'
  | 'error';

function handleExternalClick(event: MouseEvent<HTMLAnchorElement>, href: string): void {
  event.stopPropagation();
  if (isTauriRuntime()) {
    event.preventDefault();
    void openExternalUrl(href);
  }
}

/**
 * Offline-first Nocny 2 / Papier 2 rich link preview card for standalone external web bookmarks
 * (OpenGraph / oEmbed metadata fetched strictly through Rust).
 *
 * Distinct from `LinkHoverPreview.tsx` (which previews internal `[[wiki-links]]` on hover).
 *
 * Security & privacy contract:
 * - Off by default (`autoLoadLinkPreviews === false`): zero automatic network requests.
 * - When enabled, uses `IntersectionObserver` lazy loading via `useLazyEmbedAutoLoad`.
 * - Never sends cookies or referrer headers; fetches run exclusively in Rust (`link_preview_fetch`).
 * - Renders only validated local cached thumbnails (`thumbnailSrc` via `convertFileSrc`), never raw
 *   remote `<img>` URLs from untrusted metadata.
 * - Refuses while App Lock is active, inside locked encrypted (`.mdenc`) notes, and for private,
 *   loopback, RFC1918, link-local, CGNAT, ULA, or local-DNS hosts even when auto-load is enabled.
 * - In the browser WASM edition, honestly surfaces `browser_unsupported` without fake stubs.
 */
export function WebLinkPreviewCard({
  bookmark,
  onEditSource,
  onSaveOffline,
  savingOffline = false,
  compact = false,
  testId,
  autoLoadBlocked = false,
}: WebLinkPreviewCardProps) {
  const { t } = useI18n();
  const autoLoadEnabled = useAppStore((s) => s.settings?.autoLoadLinkPreviews === true);
  const appLocked = useAppStore((s) => s.lockStatus.locked);
  const activePagePath = useAppStore((s) =>
    s.activeDestination === 'page' ? s.activePage?.id : undefined,
  );
  const activePageLocked = useAppStore(
    (s) =>
      s.activeDestination === 'page' &&
      Boolean(s.activePage?.encrypted && s.activePage.unlocked === false),
  );
  const securityBlocked = autoLoadBlocked || appLocked || activePageLocked;

  const { containerRef, isLive, setLive } = useLazyEmbedAutoLoad<HTMLElement>({
    enabled: autoLoadEnabled && !bookmark.isPrivateHost,
    blocked: securityBlocked,
    embedKey: bookmark.url,
  });

  const [trackedUrl, setTrackedUrl] = useState(bookmark.url);
  const [status, setStatus] = useState<CardStatus>(() =>
    bookmark.isPrivateHost ? 'blocked' : 'idle',
  );
  const [preview, setPreview] = useState<LinkPreviewResult | null>(null);
  const [errorCode, setErrorCode] = useState<string | null>(() =>
    bookmark.isPrivateHost ? 'private_host' : null,
  );
  const [errorMessage, setErrorMessage] = useState<string | null>(null);
  const [fetchNonce, setFetchNonce] = useState(0);

  if (trackedUrl !== bookmark.url) {
    setTrackedUrl(bookmark.url);
    setStatus(bookmark.isPrivateHost ? 'blocked' : 'idle');
    setPreview(null);
    setErrorCode(bookmark.isPrivateHost ? 'private_host' : null);
    setErrorMessage(null);
    setFetchNonce(0);
  }

  const runFetch = useCallback(
    async (isAuto: boolean, signal: { cancelled: boolean }) => {
      if (bookmark.isPrivateHost) {
        if (!signal.cancelled) {
          setStatus('blocked');
          setErrorCode('private_host');
        }
        return;
      }
      if (securityBlocked) {
        if (!signal.cancelled) {
          setStatus('blocked');
          setErrorCode(appLocked ? 'locked' : 'note_locked');
        }
        return;
      }
      if (!signal.cancelled) {
        setStatus('loading');
        setErrorCode(null);
        setErrorMessage(null);
      }
      const res = await linkPreviewFetch(bookmark.url, {
        allowNetwork: true,
        isAuto,
        pagePath: activePagePath,
      });
      if (signal.cancelled) return;
      if (res.ok) {
        setPreview(res);
        setStatus('loaded');
        setErrorCode(null);
        setErrorMessage(null);
        return;
      }
      if (res.unsupported || res.errorCode === 'browser_unsupported') {
        setStatus('unsupported');
        setErrorCode('browser_unsupported');
        setErrorMessage(res.error ?? null);
        return;
      }
      if (
        res.errorCode === 'invalid_url' ||
        res.errorCode === 'locked' ||
        res.errorCode === 'note_locked'
      ) {
        setStatus('blocked');
        setErrorCode(res.errorCode);
        setErrorMessage(res.error ?? null);
        return;
      }
      setStatus('error');
      setErrorCode(res.errorCode ?? 'fetch_failed');
      setErrorMessage(res.error ?? null);
    },
    [bookmark.url, bookmark.isPrivateHost, securityBlocked, appLocked, activePagePath],
  );

  useEffect(() => {
    if (bookmark.isPrivateHost) {
      setStatus('blocked');
      setErrorCode('private_host');
      return;
    }
    if (securityBlocked) {
      setPreview(null);
      setStatus('blocked');
      setErrorCode(appLocked ? 'locked' : 'note_locked');
      return;
    }
    if (!isLive) {
      if (status !== 'idle') {
        setStatus('idle');
      }
      return;
    }
    if (preview && fetchNonce === 0) {
      setStatus('loaded');
      return;
    }
    const signal = { cancelled: false };
    void runFetch(autoLoadEnabled && fetchNonce === 0, signal);
    return () => {
      signal.cancelled = true;
    };
    // Intentionally omit `status` and `preview` checks from loops; `fetchNonce` drives explicit retries.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [isLive, bookmark.isPrivateHost, securityBlocked, appLocked, fetchNonce]);

  const safeHref =
    typeof preview?.url === 'string' && isSafeExternalUrl(preview.url)
      ? preview.url
      : isSafeExternalUrl(bookmark.url)
        ? bookmark.url
        : null;
  const displayTitle =
    (status === 'loaded' ? preview?.title : undefined) || bookmark.label || bookmark.hostname;
  const displaySite = (status === 'loaded' ? preview?.siteName : undefined) || bookmark.hostname;
  const displayDesc = status === 'loaded' ? preview?.description : undefined;
  const safeThumbSrc = status === 'loaded' ? preview?.thumbnailSrc : undefined;

  const blockedMessage = (() => {
    if (errorCode === 'locked') return t('linkPreviewBlockedAppLock');
    if (errorCode === 'note_locked') return t('linkPreviewBlockedEncrypted');
    return t('linkPreviewBlockedPrivateHost');
  })();

  const cardClasses = [
    'link-preview-card',
    compact ? 'link-preview-card--compact' : '',
    `link-preview-card--${status}`,
  ]
    .filter(Boolean)
    .join(' ');

  return (
    <article
      ref={containerRef}
      className={cardClasses}
      data-testid={testId ?? 'web-link-preview-card'}
      data-url={bookmark.url}
      data-hostname={bookmark.hostname}
      data-status={status}
      data-error={errorCode ?? ''}
      aria-label={displayTitle}
    >
      <div className="link-preview-card__layout">
        {safeThumbSrc ? (
          <div className="link-preview-card__thumb-wrap">
            <img
              className="link-preview-card__thumb"
              data-testid="web-link-preview-thumb"
              src={safeThumbSrc}
              alt=""
              loading="lazy"
              decoding="async"
            />
          </div>
        ) : null}

        <div className="link-preview-card__content">
          <header className="link-preview-card__head">
            <span className="link-preview-card__site voice-meta">
              {status === 'blocked' ? (
                <ShieldAlert size={13} aria-hidden="true" />
              ) : (
                <Globe size={13} aria-hidden="true" />
              )}
              <span>{displaySite}</span>
            </span>

            <div className="link-preview-card__head-actions">
              {status === 'loaded' && preview?.fromCache ? (
                <span className="link-preview-card__badge voice-meta">
                  {t('linkPreviewCachedBadge')}
                </span>
              ) : null}
              {onEditSource ? (
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  className="rbv-quiet-pill link-preview-card__source-btn"
                  data-testid="web-link-preview-edit-source"
                  aria-label={t('richInlineEditSource')}
                  icon={<Pencil size={12} aria-hidden="true" />}
                  onClick={(e) => {
                    e.stopPropagation();
                    onEditSource();
                  }}
                >
                  {t('linkPreviewSourceAction')}
                </Button>
              ) : null}
            </div>
          </header>

          <div className="link-preview-card__body">
            <p className="link-preview-card__title" data-testid="web-link-preview-title">
              {displayTitle}
            </p>
            {status === 'loaded' && displayDesc ? (
              <p className="link-preview-card__desc" data-testid="web-link-preview-desc">
                {displayDesc}
              </p>
            ) : status === 'loading' ? (
              <p className="link-preview-card__hint voice-meta" data-testid="web-link-preview-loading">
                {t('linkPreviewLoading')}
              </p>
            ) : status === 'blocked' ? (
              <p className="link-preview-card__error voice-meta" data-testid="web-link-preview-blocked">
                {blockedMessage}
              </p>
            ) : status === 'unsupported' ? (
              <p
                className="link-preview-card__hint voice-meta"
                data-testid="web-link-preview-unsupported"
              >
                {t('linkPreviewBrowserUnsupported')}
              </p>
            ) : status === 'error' ? (
              <p className="link-preview-card__error voice-meta" data-testid="web-link-preview-error">
                {errorMessage || t('linkPreviewError')}
              </p>
            ) : (
              <p className="link-preview-card__hint voice-meta">
                {t('linkPreviewOfflineHint')}
              </p>
            )}
          </div>

          <footer className="link-preview-card__foot">
            <div className="link-preview-card__foot-actions">
              {status === 'idle' && !bookmark.isPrivateHost && !securityBlocked ? (
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  className="link-preview-card__action-btn"
                  data-testid="web-link-preview-load-btn"
                  onClick={(e) => {
                    e.stopPropagation();
                    setFetchNonce((n) => n + 1);
                    setLive(true);
                  }}
                >
                  {t('linkPreviewLoad')}
                </Button>
              ) : null}

              {status === 'loaded' ? (
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  className="link-preview-card__action-btn"
                  data-testid="web-link-preview-hide-btn"
                  onClick={(e) => {
                    e.stopPropagation();
                    setLive(false);
                  }}
                >
                  {t('linkPreviewHide')}
                </Button>
              ) : null}

              {status === 'error' && !bookmark.isPrivateHost && !securityBlocked ? (
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  className="link-preview-card__action-btn"
                  data-testid="web-link-preview-retry-btn"
                  onClick={(e) => {
                    e.stopPropagation();
                    setFetchNonce((n) => n + 1);
                    setLive(true);
                  }}
                >
                  {t('linkPreviewRetry')}
                </Button>
              ) : null}

              {onSaveOffline && !bookmark.isPrivateHost && !securityBlocked ? (
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  className="link-preview-card__action-btn"
                  data-testid="web-link-preview-save-offline"
                  loading={savingOffline}
                  disabled={savingOffline}
                  icon={<Download size={12} aria-hidden="true" />}
                  onClick={(e) => {
                    e.stopPropagation();
                    void onSaveOffline();
                  }}
                >
                  {savingOffline ? t('offlineArchiveSaving') : t('offlineArchiveAction')}
                </Button>
              ) : null}

              {safeHref ? (
                <a
                  className="link-preview-card__open-link"
                  data-testid="web-link-preview-open-link"
                  href={safeHref}
                  target="_blank"
                  rel="noopener noreferrer"
                  onClick={(e) => handleExternalClick(e, safeHref)}
                >
                  <span>{t('linkPreviewOpenLink')}</span>
                  <ExternalLink size={12} aria-hidden="true" />
                </a>
              ) : null}
            </div>
          </footer>
        </div>
      </div>
    </article>
  );
}
