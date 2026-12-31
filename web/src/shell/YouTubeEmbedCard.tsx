import { Download, ExternalLink, Pencil, Play } from 'lucide-react';
import { useEffect, useState, type MouseEvent } from 'react';
import { Button } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  isSafeExternalUrl,
  isTauriRuntime,
  openExternalUrl,
  type RichYouTubeEmbedBlock,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { useLazyEmbedAutoLoad } from './useLazyEmbedAutoLoad';
import {
  buildCanonicalYouTubeWatchUrl,
  buildYouTubeEmbedIframeUrl,
  formatYouTubeTimestamp,
} from './youtubeEmbedFallback';

export interface YouTubeEmbedCardProps {
  embed: RichYouTubeEmbedBlock;
  /** Optional Edit source callback (shown in Editor/Outline mode, hidden in Reading mode). */
  onEditSource?: () => void;
  /** Optional callback to archive video metadata and thumbnail offline. */
  onSaveOffline?: () => void | Promise<void>;
  /** True while offline archiving is in progress for this card. */
  savingOffline?: boolean;
  /** Compact spacing for narrow inline contexts. */
  compact?: boolean;
  /** Optional test ID override (defaults to `youtube-embed-card`). */
  testId?: string;
  /** Defense-in-depth flag forbidding live iframe mounting (e.g. locked encrypted note). */
  autoLoadBlocked?: boolean;
}

function YouTubeLogoGlyph() {
  return (
    <svg
      className="youtube-embed-card__logo"
      width="16"
      height="16"
      viewBox="0 0 24 24"
      fill="currentColor"
      aria-hidden="true"
    >
      <path d="M23.498 6.186a3.016 3.016 0 0 0-2.122-2.136C19.505 3.545 12 3.545 12 3.545s-7.505 0-9.377.505A3.017 3.017 0 0 0 .502 6.186C0 8.07 0 12 0 12s0 3.93.502 5.814a3.016 3.016 0 0 0 2.122 2.136c1.871.505 9.376.505 9.376.505s7.505 0 9.377-.505a3.015 3.015 0 0 0 2.122-2.136C24 15.93 24 12 24 12s0-3.93-.502-5.814zM9.545 15.568V8.432L15.818 12l-6.273 3.568z" />
    </svg>
  );
}

function handleExternalClick(event: MouseEvent<HTMLAnchorElement>, href: string): void {
  event.stopPropagation();
  if (isTauriRuntime()) {
    event.preventDefault();
    void openExternalUrl(href);
  }
}

/**
 * Offline-first Nocny 2 / Papier 2 card for embedded YouTube videos (sibling of `XPostEmbedCard`).
 *
 * By default renders strictly local metadata with zero network requests and zero `<iframe>`.
 * Clicking the play stage or "Load player" (or enabling device-local lazy auto-loading in
 * Settings → Editor) mounts an isolated privacy-enhanced
 * `https://www.youtube-nocookie.com/embed/...` `<iframe>` with `rel=0` (never `autoplay=1`) and
 * `strict-origin-when-cross-origin` referrer policy (required by YouTube to avoid Error 153), and
 * switches back to the offline card at any time.
 */
export function YouTubeEmbedCard({
  embed,
  onEditSource,
  onSaveOffline,
  savingOffline = false,
  compact = false,
  testId,
  autoLoadBlocked = false,
}: YouTubeEmbedCardProps) {
  const { t } = useI18n();
  const autoLoadEnabled = useAppStore((s) => s.settings?.autoLoadYouTubeEmbeds === true);
  const appLocked = useAppStore((s) => s.lockStatus.locked);
  const activePageLocked = useAppStore(
    (s) =>
      s.activeDestination === 'page' &&
      Boolean(s.activePage?.encrypted && s.activePage.unlocked === false),
  );
  const blocked = autoLoadBlocked || appLocked || activePageLocked;
  const {
    containerRef,
    isLive: livePlayer,
    toggleLive,
    setLive,
  } = useLazyEmbedAutoLoad<HTMLElement>({
    enabled: autoLoadEnabled,
    blocked,
    embedKey: `${embed.videoId}:${embed.startSeconds ?? ''}:${embed.playlistId ?? ''}`,
  });
  const [playerLoaded, setPlayerLoaded] = useState(false);

  useEffect(() => {
    if (!livePlayer) {
      setPlayerLoaded(false);
    }
  }, [livePlayer]);

  const safeWatchUrl = isSafeExternalUrl(embed.url)
    ? embed.url
    : buildCanonicalYouTubeWatchUrl(
        embed.videoId,
        embed.startSeconds,
        embed.playlistId,
        embed.isShorts,
      );

  const iframeUrl = livePlayer
    ? buildYouTubeEmbedIframeUrl(embed.videoId, {
        startSeconds: embed.startSeconds,
        playlistId: embed.playlistId,
      })
    : null;

  const formattedStart =
    typeof embed.startSeconds === 'number' && embed.startSeconds > 0
      ? formatYouTubeTimestamp(embed.startSeconds)
      : null;

  const titleLabel = embed.caption || t('youtubeEmbedTitle');

  const cardClasses = [
    'youtube-embed-card',
    compact ? 'youtube-embed-card--compact' : '',
    livePlayer ? 'youtube-embed-card--live' : '',
  ]
    .filter(Boolean)
    .join(' ');

  return (
    // oxlint-disable-next-line jsx-a11y/click-events-have-key-events, jsx-a11y/no-noninteractive-element-interactions -- the handler only keeps the click from reaching the editor line or card under it; it is not an action
    <article
      ref={containerRef}
      className={cardClasses}
      data-testid={testId ?? 'youtube-embed-card'}
      data-embed-index={embed.index}
      data-video-id={embed.videoId}
      data-source-kind={embed.sourceKind}
      data-live={livePlayer ? 'true' : 'false'}
      aria-label={titleLabel}
      onClick={(e) => e.stopPropagation()}
    >
      <header className="youtube-embed-card__head">
        <div className="youtube-embed-card__identity">
          <YouTubeLogoGlyph />
          <span className="youtube-embed-card__title">{titleLabel}</span>
          {embed.isShorts ? (
            <span className="youtube-embed-card__pill voice-meta">Shorts</span>
          ) : null}
          {formattedStart ? (
            <span
              className="youtube-embed-card__pill voice-meta"
              data-testid="youtube-embed-timestamp"
            >
              {formattedStart}
            </span>
          ) : null}
        </div>

        {onEditSource ? (
          <button
            type="button"
            className="rbv-quiet-pill youtube-embed-card__source-btn"
            data-testid="youtube-embed-edit-source"
            aria-label={t('richInlineEditSource')}
            title={t('richInlineEditSource')}
            onClick={(e) => {
              e.stopPropagation();
              onEditSource();
            }}
          >
            <Pencil size={12} aria-hidden="true" />
            <span>{t('xEmbedEditSource')}</span>
          </button>
        ) : null}
      </header>

      <div className="youtube-embed-card__body">
        {livePlayer && iframeUrl ? (
          <div className="youtube-embed-card__player-wrap" data-testid="youtube-embed-player-wrap">
            {!playerLoaded ? (
              <div className="youtube-embed-card__loading" data-testid="youtube-embed-loading">
                {t('youtubeEmbedLoading')}
              </div>
            ) : null}
            <div className="youtube-embed-card__ratio">
              <iframe
                className="youtube-embed-card__iframe"
                data-testid="youtube-embed-iframe"
                title={titleLabel}
                src={iframeUrl}
                sandbox="allow-scripts allow-same-origin allow-presentation allow-popups allow-popups-to-escape-sandbox"
                allow="accelerometer; autoplay; clipboard-write; encrypted-media; gyroscope; picture-in-picture; web-share"
                allowFullScreen
                referrerPolicy="strict-origin-when-cross-origin"
                loading="lazy"
                onLoad={() => setPlayerLoaded(true)}
              />
            </div>
          </div>
        ) : (
          <button
            type="button"
            className="youtube-embed-card__stage"
            data-testid="youtube-embed-play-btn"
            aria-label={`${t('youtubeEmbedLoadPlayer')}: ${titleLabel}`}
            onClick={(e) => {
              e.stopPropagation();
              setPlayerLoaded(false);
              setLive(true);
            }}
          >
            <span className="youtube-embed-card__play-circle" aria-hidden="true">
              <Play size={22} fill="currentColor" />
            </span>
            <span className="youtube-embed-card__stage-meta">
              <span className="youtube-embed-card__stage-title">{titleLabel}</span>
              <span className="youtube-embed-card__stage-hint">{t('youtubeEmbedOfflineHint')}</span>
            </span>
          </button>
        )}
      </div>

      <footer className="youtube-embed-card__foot">
        <span className="youtube-embed-card__id voice-meta">
          youtube.com · {embed.videoId}
        </span>

        <div className="youtube-embed-card__foot-actions">
          {onSaveOffline && !blocked ? (
            <Button
              type="button"
              variant="ghost"
              size="sm"
              className="x-embed-card__widget-btn"
              data-testid="youtube-embed-save-offline"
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

          <button
            type="button"
            className="x-embed-card__widget-btn"
            data-testid="youtube-embed-toggle-player"
            aria-pressed={livePlayer}
            onClick={(e) => {
              e.stopPropagation();
              setPlayerLoaded(false);
              toggleLive();
            }}
          >
            {livePlayer ? t('xEmbedOfflineCard') : t('youtubeEmbedLoadPlayer')}
          </button>

          <a
            className="x-embed-card__open-link"
            data-testid="youtube-embed-open-link"
            href={safeWatchUrl}
            target="_blank"
            rel="noopener noreferrer"
            onClick={(e) => handleExternalClick(e, safeWatchUrl)}
          >
            <span>{t('youtubeEmbedOpenOnYouTube')}</span>
            <ExternalLink size={12} aria-hidden="true" />
          </a>
        </div>
      </footer>
    </article>
  );
}
