import { Download, ExternalLink, Headphones, Pencil, Play } from 'lucide-react';
import { useEffect, useState, type MouseEvent } from 'react';
import { Button, EmbedFrame } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  isSafeExternalUrl,
  isTauriRuntime,
  openExternalUrl,
  type RichMediaEmbedBlock,
  type RichMediaEmbedProvider,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import {
  getMediaProviderDisplayName,
  getMediaProviderHost,
  isMediaProviderAudio,
  isSoundCloudApiEmbedUrl,
  parseMediaEmbedUrl,
} from './mediaEmbedFallback';
import { useLazyEmbedAutoLoad } from './useLazyEmbedAutoLoad';
import { formatYouTubeTimestamp } from './youtubeEmbedFallback';

export interface MediaEmbedCardProps {
  embed: RichMediaEmbedBlock;
  /** Optional Edit source callback (shown in Editor/Outline mode, hidden in Reading mode). */
  onEditSource?: () => void;
  /** Optional callback to archive media metadata and thumbnail offline. */
  onSaveOffline?: () => void | Promise<void>;
  /** True while offline archiving is in progress for this card. */
  savingOffline?: boolean;
  /** Compact spacing for narrow inline contexts. */
  compact?: boolean;
  /** Optional test ID override (defaults to `media-embed-card`). */
  testId?: string;
  /** Defense-in-depth flag forbidding live iframe mounting (e.g. locked encrypted note). */
  autoLoadBlocked?: boolean;
}

const PROVIDER_SANDBOX: Record<RichMediaEmbedProvider, string> = {
  vimeo:
    'allow-scripts allow-same-origin allow-presentation allow-popups allow-popups-to-escape-sandbox',
  loom: 'allow-scripts allow-same-origin allow-presentation allow-popups allow-popups-to-escape-sandbox',
  spotify: 'allow-scripts allow-same-origin allow-popups allow-popups-to-escape-sandbox',
  soundcloud: 'allow-scripts allow-same-origin allow-popups allow-popups-to-escape-sandbox',
};

const PROVIDER_ALLOW: Record<RichMediaEmbedProvider, string> = {
  vimeo: 'fullscreen; picture-in-picture',
  loom: 'fullscreen; picture-in-picture',
  spotify: 'encrypted-media; clipboard-write; picture-in-picture',
  soundcloud: 'clipboard-write',
};

function handleExternalClick(event: MouseEvent<HTMLAnchorElement>, href: string): void {
  event.stopPropagation();
  if (isTauriRuntime()) {
    event.preventDefault();
    void openExternalUrl(href);
  }
}

function getSafeExternalTarget(embed: RichMediaEmbedBlock): string | null {
  if (isSafeExternalUrl(embed.url)) {
    return embed.url;
  }
  const reparsed = parseMediaEmbedUrl(embed.url);
  if (reparsed && isSafeExternalUrl(reparsed.canonicalUrl)) {
    return reparsed.canonicalUrl;
  }
  return null;
}

function getValidatedEmbedUrl(embed: RichMediaEmbedBlock): string | null {
  const reparsed = parseMediaEmbedUrl(embed.embedUrl);
  if (reparsed && reparsed.provider === embed.provider) {
    return reparsed.embedUrl;
  }
  const fromCanonical = parseMediaEmbedUrl(embed.url);
  if (fromCanonical && fromCanonical.provider === embed.provider) {
    return fromCanonical.embedUrl;
  }
  return null;
}

/**
 * Offline-first Nocny 2 / Papier 2 card for embedded Vimeo, Spotify, SoundCloud, and Loom media.
 *
 * By default renders strictly local metadata with zero network requests and zero `<iframe>`.
 * Clicking "Load player" (or enabling device-local lazy auto-loading in Settings → Editor) mounts
 * a sandboxed, privacy-hardened `<iframe>` (`dnt=1` on Vimeo, `auto_play=false` on SoundCloud,
 * never `autoplay=1`, `referrerPolicy="no-referrer"`, `loading="lazy"`), and refuses to mount
 * while App Lock is active or inside a locked `.mdenc` note.
 */
export function MediaEmbedCard({
  embed,
  onEditSource,
  onSaveOffline,
  savingOffline = false,
  compact = false,
  testId,
  autoLoadBlocked = false,
}: MediaEmbedCardProps) {
  const { t } = useI18n();
  const autoLoadEnabled = useAppStore((s) => s.settings?.autoLoadMediaEmbeds === true);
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
    embedKey: `${embed.provider}:${embed.itemId}:${embed.startSeconds ?? ''}`,
  });
  const [playerLoaded, setPlayerLoaded] = useState(false);

  useEffect(() => {
    if (!livePlayer) {
      setPlayerLoaded(false);
    }
  }, [livePlayer]);

  const providerName = getMediaProviderDisplayName(embed.provider);
  const isAudio = isMediaProviderAudio(embed.provider);
  const isApiSoundCloud =
    embed.provider === 'soundcloud' && isSoundCloudApiEmbedUrl(embed.url);
  const hostLabel = isApiSoundCloud ? 'api.soundcloud.com' : getMediaProviderHost(embed.provider);
  const safeExternalUrl = getSafeExternalTarget(embed);
  const iframeUrl = livePlayer ? getValidatedEmbedUrl(embed) : null;

  const formattedStart =
    typeof embed.startSeconds === 'number' && embed.startSeconds > 0
      ? formatYouTubeTimestamp(embed.startSeconds)
      : null;

  const titleLabel = embed.caption || t('mediaEmbedTitle', { provider: providerName });
  const stageHint =
    embed.provider === 'vimeo'
      ? t('mediaEmbedOfflineHintVimeo')
      : t('mediaEmbedOfflineHint', { provider: providerName });

  const cardClasses = [
    'media-embed-card',
    `media-embed-card--${embed.provider}`,
    isAudio ? 'media-embed-card--audio' : 'media-embed-card--video',
    compact ? 'media-embed-card--compact' : '',
    livePlayer ? 'media-embed-card--live' : '',
  ]
    .filter(Boolean)
    .join(' ');

  return (
    // oxlint-disable-next-line jsx-a11y/click-events-have-key-events, jsx-a11y/no-noninteractive-element-interactions -- stops click propagation to the editor line underneath; not an interactive control
    <article
      ref={containerRef}
      className={cardClasses}
      data-testid={testId ?? 'media-embed-card'}
      data-embed-index={embed.index}
      data-provider={embed.provider}
      data-item-id={embed.itemId}
      data-resource-kind={embed.resourceKind}
      data-source-kind={embed.sourceKind}
      data-live={livePlayer ? 'true' : 'false'}
      aria-label={titleLabel}
      onClick={(e) => e.stopPropagation()}
    >
      <header className="media-embed-card__head">
        <div className="media-embed-card__identity">
          <span className="media-embed-card__badge voice-meta">{providerName}</span>
          <span className="media-embed-card__title">{titleLabel}</span>
          {embed.resourceKind && embed.resourceKind !== 'video' ? (
            <span className="media-embed-card__pill voice-meta">{embed.resourceKind}</span>
          ) : null}
          {formattedStart ? (
            <span
              className="media-embed-card__pill voice-meta"
              data-testid="media-embed-timestamp"
            >
              {formattedStart}
            </span>
          ) : null}
        </div>

        {onEditSource ? (
          <Button
            type="button"
            variant="ghost"
            size="sm"
            className="rbv-quiet-pill media-embed-card__source-btn"
            data-testid="media-embed-edit-source"
            aria-label={t('richInlineEditSource')}
            icon={<Pencil size={12} aria-hidden="true" />}
            onClick={(e) => {
              e.stopPropagation();
              onEditSource();
            }}
          >
            {t('xEmbedEditSource')}
          </Button>
        ) : null}
      </header>

      <div className="media-embed-card__body">
        {livePlayer && iframeUrl ? (
          <div className="media-embed-card__player-wrap" data-testid="media-embed-player-wrap">
            {!playerLoaded ? (
              <div className="media-embed-card__loading" data-testid="media-embed-loading">
                {t('mediaEmbedLoading', { provider: providerName })}
              </div>
            ) : null}
            <div
              className={
                isAudio
                  ? 'media-embed-card__audio-frame'
                  : 'media-embed-card__ratio'
              }
            >
              <EmbedFrame
                className="media-embed-card__iframe"
                data-testid="media-embed-iframe"
                title={titleLabel}
                src={iframeUrl}
                sandbox={PROVIDER_SANDBOX[embed.provider]}
                allow={PROVIDER_ALLOW[embed.provider]}
                allowFullScreen={!isAudio}
                referrerPolicy="no-referrer"
                loading="lazy"
                onLoad={() => setPlayerLoaded(true)}
              />
            </div>
          </div>
        ) : (
          <Button
            type="button"
            variant="ghost"
            className="media-embed-card__stage"
            data-testid="media-embed-play-btn"
            aria-label={`${t('mediaEmbedLoadPlayer')}: ${titleLabel}`}
            onClick={(e) => {
              e.stopPropagation();
              setPlayerLoaded(false);
              setLive(true);
            }}
          >
            <span className="media-embed-card__play-circle" aria-hidden="true">
              {isAudio ? <Headphones size={20} /> : <Play size={22} fill="currentColor" />}
            </span>
            <span className="media-embed-card__stage-meta">
              <span className="media-embed-card__stage-title">{titleLabel}</span>
              <span className="media-embed-card__stage-hint">{stageHint}</span>
            </span>
          </Button>
        )}
      </div>

      <footer className="media-embed-card__foot">
        <span className="media-embed-card__id voice-meta">
          {hostLabel} · {embed.itemId}
        </span>

        <div className="media-embed-card__foot-actions">
          {onSaveOffline && !blocked ? (
            <Button
              type="button"
              variant="ghost"
              size="sm"
              className="x-embed-card__widget-btn"
              data-testid="media-embed-save-offline"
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

          <Button
            type="button"
            variant="ghost"
            size="sm"
            className="x-embed-card__widget-btn"
            data-testid="media-embed-toggle-player"
            aria-pressed={livePlayer}
            onClick={(e) => {
              e.stopPropagation();
              setPlayerLoaded(false);
              toggleLive();
            }}
          >
            {livePlayer ? t('xEmbedOfflineCard') : t('mediaEmbedLoadPlayer')}
          </Button>

          {safeExternalUrl ? (
            <a
              className="x-embed-card__open-link"
              data-testid="media-embed-open-link"
              href={safeExternalUrl}
              target="_blank"
              rel="noopener noreferrer"
              onClick={(e) => handleExternalClick(e, safeExternalUrl)}
            >
              <span>
                {isApiSoundCloud
                  ? t('mediaEmbedOpenPlayer')
                  : t('mediaEmbedOpenOnProvider', { provider: providerName })}
              </span>
              <ExternalLink size={12} aria-hidden="true" />
            </a>
          ) : null}
        </div>
      </footer>
    </article>
  );
}
