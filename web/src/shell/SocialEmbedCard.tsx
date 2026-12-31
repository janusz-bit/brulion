import { Code2, Download, ExternalLink, Figma, MessageSquare, Pencil } from 'lucide-react';
import { Fragment, useEffect, useRef, useState, type MouseEvent } from 'react';
import { Button, EmbedFrame } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  isSafeExternalUrl,
  isTauriRuntime,
  openExternalUrl,
  type RichSocialEmbedBlock,
  type RichSocialEmbedProvider,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import {
  getSocialAvatarMonogram,
  getSocialProviderDisplayName,
  getSocialProviderEmbedOrigin,
  getSocialProviderHost,
  isSocialProviderInteractive,
  parseSocialEmbedUrl,
} from './socialEmbedFallback';
import { useLazyEmbedAutoLoad } from './useLazyEmbedAutoLoad';

export interface SocialEmbedCardProps {
  embed: RichSocialEmbedBlock;
  /** Optional Edit source callback (shown in Editor/Outline mode, hidden in Reading mode). */
  onEditSource?: () => void;
  /** Optional callback to archive this URL-only social/developer embed offline. */
  onSaveOffline?: () => void | Promise<void>;
  /** True while offline archiving is in progress for this card. */
  savingOffline?: boolean;
  /** Compact spacing for narrow inline contexts. */
  compact?: boolean;
  /** Optional test ID override (defaults to `social-embed-card`). */
  testId?: string;
  /** Defense-in-depth flag forbidding live iframe mounting (e.g. locked encrypted note). */
  autoLoadBlocked?: boolean;
}

const DEFAULT_IFRAME_HEIGHT = 280;
const INTERACTIVE_IFRAME_HEIGHT = 420;
const MIN_IFRAME_HEIGHT = 120;
const MAX_IFRAME_HEIGHT = 2400;

const PROVIDER_SANDBOX: Record<RichSocialEmbedProvider, string> = {
  bluesky: 'allow-scripts allow-same-origin allow-popups allow-popups-to-escape-sandbox',
  reddit: 'allow-scripts allow-same-origin allow-popups allow-popups-to-escape-sandbox',
  codepen:
    'allow-scripts allow-same-origin allow-presentation allow-popups allow-popups-to-escape-sandbox',
  figma:
    'allow-scripts allow-same-origin allow-presentation allow-popups allow-popups-to-escape-sandbox',
};

const PROVIDER_ALLOW: Record<RichSocialEmbedProvider, string> = {
  bluesky: 'clipboard-write',
  reddit: 'clipboard-write',
  codepen: 'fullscreen; clipboard-write',
  figma: 'fullscreen; clipboard-write',
};

const RESIZE_ORIGINS: Partial<Record<RichSocialEmbedProvider, string>> = {
  bluesky: 'https://embed.bsky.app',
  reddit: 'https://embed.reddit.com',
};

function handleExternalClick(event: MouseEvent<HTMLAnchorElement>, href: string): void {
  event.stopPropagation();
  if (isTauriRuntime()) {
    event.preventDefault();
    void openExternalUrl(href);
  }
}

function getSafeExternalTarget(embed: RichSocialEmbedBlock): string | null {
  if (isSafeExternalUrl(embed.url)) {
    return embed.url;
  }
  const reparsed = parseSocialEmbedUrl(embed.url);
  if (reparsed && isSafeExternalUrl(reparsed.canonicalUrl)) {
    return reparsed.canonicalUrl;
  }
  return null;
}

function getValidatedEmbedUrl(embed: RichSocialEmbedBlock): string | null {
  const reparsed = parseSocialEmbedUrl(embed.embedUrl);
  if (reparsed && reparsed.provider === embed.provider) {
    return reparsed.embedUrl;
  }
  const fromCanonical = parseSocialEmbedUrl(embed.url);
  if (fromCanonical && fromCanonical.provider === embed.provider) {
    return fromCanonical.embedUrl;
  }
  return null;
}

/**
 * Extracts a clamped height from a provider resize `postMessage` payload after verifying
 * the exact provider origin.
 *
 * - Bluesky (`https://embed.bsky.app`): `{ height: number }`
 * - Reddit (`https://embed.reddit.com`): `{ type: 'resize.embed', data: number | { height: number } }`
 */
export function parseSocialResizeHeight(
  provider: RichSocialEmbedProvider,
  origin: string,
  rawData: unknown,
): number | null {
  const expectedOrigin = RESIZE_ORIGINS[provider];
  if (!expectedOrigin || origin !== expectedOrigin) return null;

  let data: unknown = rawData;
  if (typeof data === 'string') {
    if (data.length > 2048) return null;
    try {
      data = JSON.parse(data);
    } catch {
      return null;
    }
  }
  if (!data || typeof data !== 'object') return null;

  const obj = data as Record<string, unknown>;
  let rawHeight: unknown = Number.NaN;
  if (provider === 'bluesky') {
    rawHeight = obj.height;
  } else if (provider === 'reddit') {
    if (obj.type !== 'resize.embed') return null;
    if (typeof obj.data === 'number' || typeof obj.data === 'string') {
      rawHeight = obj.data;
    } else if (obj.data && typeof obj.data === 'object') {
      rawHeight = (obj.data as Record<string, unknown>).height;
    }
  }

  const numeric =
    typeof rawHeight === 'number'
      ? rawHeight
      : typeof rawHeight === 'string'
        ? Number(rawHeight)
        : Number.NaN;
  if (!Number.isFinite(numeric) || numeric <= 0) return null;
  return Math.min(MAX_IFRAME_HEIGHT, Math.max(MIN_IFRAME_HEIGHT, Math.ceil(numeric)));
}

function ProviderIcon({ provider }: { provider: RichSocialEmbedProvider }) {
  switch (provider) {
    case 'codepen':
      return <Code2 size={14} aria-hidden="true" />;
    case 'figma':
      return <Figma size={14} aria-hidden="true" />;
    case 'bluesky':
    case 'reddit':
      return <MessageSquare size={14} aria-hidden="true" />;
  }
}

/**
 * Offline-first Nocny 2 / Papier 2 card for embedded Bluesky, Reddit, CodePen, and Figma content.
 *
 * By default renders strictly local parsed metadata (extracted post text/author/links for
 * `<blockquote>` forms, caption/resource info for URL forms) with zero network requests and zero
 * `<iframe>`. Clicking "Load embed" (or enabling device-local lazy auto-loading in Settings → Editor)
 * mounts a sandboxed `<iframe>` strictly validated against the provider's official embed origin
 * (`referrerPolicy="no-referrer"`, `loading="lazy"`, never `allow-top-navigation`), with strict
 * `postMessage` origin + source checks for Bluesky and Reddit resizing, and refuses to mount while
 * App Lock is active or inside a locked `.mdenc` note.
 */
export function SocialEmbedCard({
  embed,
  onEditSource,
  onSaveOffline,
  savingOffline = false,
  compact = false,
  testId,
  autoLoadBlocked = false,
}: SocialEmbedCardProps) {
  const { t } = useI18n();
  const autoLoadEnabled = useAppStore((s) => s.settings?.autoLoadSocialEmbeds === true);
  const appLocked = useAppStore((s) => s.lockStatus.locked);
  const activePageLocked = useAppStore(
    (s) =>
      s.activeDestination === 'page' &&
      Boolean(s.activePage?.encrypted && s.activePage.unlocked === false),
  );
  const blocked = autoLoadBlocked || appLocked || activePageLocked;
  const iframeRef = useRef<HTMLIFrameElement | null>(null);

  const isInteractive = isSocialProviderInteractive(embed.provider);
  const baseHeight = isInteractive ? INTERACTIVE_IFRAME_HEIGHT : DEFAULT_IFRAME_HEIGHT;

  const {
    containerRef,
    isLive,
    toggleLive,
    setLive,
  } = useLazyEmbedAutoLoad<HTMLElement>({
    enabled: autoLoadEnabled,
    blocked,
    embedKey: `${embed.provider}:${embed.itemId}`,
  });
  const [frameLoaded, setFrameLoaded] = useState(false);
  const [iframeHeight, setIframeHeight] = useState(baseHeight);

  const expectedOrigin = getSocialProviderEmbedOrigin(embed.provider);
  const iframeUrl = isLive ? getValidatedEmbedUrl(embed) : null;

  useEffect(() => {
    if (!isLive) {
      setFrameLoaded(false);
      setIframeHeight(baseHeight);
      return;
    }

    setFrameLoaded(false);
    setIframeHeight(baseHeight);

    if (!RESIZE_ORIGINS[embed.provider]) return;

    const onMessage = (event: MessageEvent) => {
      if (event.origin !== expectedOrigin) return;
      const iframeWindow = iframeRef.current?.contentWindow ?? null;
      if (!iframeWindow || event.source !== iframeWindow) return;

      const nextHeight = parseSocialResizeHeight(embed.provider, event.origin, event.data);
      if (nextHeight !== null) {
        setIframeHeight(nextHeight);
        setFrameLoaded(true);
      }
    };

    window.addEventListener('message', onMessage);
    return () => {
      window.removeEventListener('message', onMessage);
    };
  }, [isLive, iframeUrl, embed.provider, expectedOrigin, baseHeight]);

  const providerName = getSocialProviderDisplayName(embed.provider);
  const hostLabel = getSocialProviderHost(embed.provider);
  const safeExternalUrl = getSafeExternalTarget(embed);
  const monogram = getSocialAvatarMonogram(embed);
  const paragraphs = embed.paragraphs ?? [];
  const textDir =
    embed.dir === 'rtl' || embed.dir === 'ltr' || embed.dir === 'auto' ? embed.dir : 'auto';

  const primaryName =
    embed.authorName ||
    embed.community ||
    (embed.authorHandle ? `@${embed.authorHandle}` : providerName);
  const secondaryMeta = (() => {
    if (embed.provider === 'reddit') {
      return embed.authorHandle ? `u/${embed.authorHandle}` : hostLabel;
    }
    if (embed.provider === 'bluesky') {
      return embed.authorName && embed.authorHandle ? `@${embed.authorHandle}` : undefined;
    }
    if (embed.provider === 'codepen') {
      return embed.authorHandle ? `@${embed.authorHandle}` : hostLabel;
    }
    return embed.resourceKind || hostLabel;
  })();

  const titleLabel =
    embed.caption || embed.title || t('socialEmbedTitle', { provider: providerName });
  const stageHint = isInteractive
    ? t('socialEmbedInteractiveHint', { provider: providerName })
    : t('socialEmbedOfflineHint', { provider: providerName });

  const cardClasses = [
    'social-embed-card',
    `social-embed-card--${embed.provider}`,
    isInteractive ? 'social-embed-card--interactive' : 'social-embed-card--post',
    compact ? 'social-embed-card--compact' : '',
    isLive ? 'social-embed-card--live' : '',
  ]
    .filter(Boolean)
    .join(' ');

  return (
    // oxlint-disable-next-line jsx-a11y/click-events-have-key-events, jsx-a11y/no-noninteractive-element-interactions -- stops click propagation to the editor line underneath; not an interactive control
    <article
      ref={containerRef}
      className={cardClasses}
      data-testid={testId ?? 'social-embed-card'}
      data-embed-index={embed.index}
      data-provider={embed.provider}
      data-item-id={embed.itemId}
      data-resource-kind={embed.resourceKind}
      data-source-kind={embed.sourceKind}
      data-live={isLive ? 'true' : 'false'}
      aria-label={titleLabel}
      onClick={(e) => e.stopPropagation()}
    >
      <header className="social-embed-card__head">
        <div className="social-embed-card__author">
          <span className="social-embed-card__avatar" aria-hidden="true">
            {monogram}
          </span>
          <div className="social-embed-card__identity">
            <span className="social-embed-card__name">{primaryName}</span>
            {secondaryMeta ? (
              <span className="social-embed-card__handle voice-meta">{secondaryMeta}</span>
            ) : null}
          </div>
        </div>

        <div className="social-embed-card__head-actions">
          <span className="social-embed-card__badge voice-meta">
            <ProviderIcon provider={embed.provider} />
            <span>{providerName}</span>
          </span>
          {onEditSource ? (
            <Button
              type="button"
              variant="ghost"
              size="sm"
              className="rbv-quiet-pill social-embed-card__source-btn"
              data-testid="social-embed-edit-source"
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
        </div>
      </header>

      <div className="social-embed-card__body">
        {isLive && iframeUrl ? (
          <div className="social-embed-card__frame-wrap" data-testid="social-embed-frame-wrap">
            {!frameLoaded ? (
              <div className="social-embed-card__loading" data-testid="social-embed-loading">
                {t('socialEmbedLoading', { provider: providerName })}
              </div>
            ) : null}
            <EmbedFrame
              ref={iframeRef}
              className="social-embed-card__iframe"
              data-testid="social-embed-iframe"
              title={titleLabel}
              src={iframeUrl}
              style={{ height: `${iframeHeight}px` }}
              sandbox={PROVIDER_SANDBOX[embed.provider]}
              allow={PROVIDER_ALLOW[embed.provider]}
              allowFullScreen={isInteractive}
              referrerPolicy="no-referrer"
              loading="lazy"
              onLoad={() => setFrameLoaded(true)}
            />
          </div>
        ) : paragraphs.length > 0 ? (
          <div
            className="social-embed-card__text"
            lang={embed.lang || undefined}
            dir={textDir}
          >
            {embed.title ? <p className="social-embed-card__title">{embed.title}</p> : null}
            {paragraphs.map((runs, pIdx) => (
              <p key={pIdx} className="social-embed-card__p">
                {runs.map((run, rIdx) => {
                  if (run.kind === 'break') {
                    return <br key={rIdx} />;
                  }
                  if (run.kind === 'link') {
                    if (isSafeExternalUrl(run.href)) {
                      return (
                        <a
                          key={rIdx}
                          className="social-embed-card__link"
                          href={run.href}
                          target="_blank"
                          rel="noopener noreferrer"
                          onClick={(e) => handleExternalClick(e, run.href)}
                        >
                          {run.label || run.href}
                        </a>
                      );
                    }
                    return <Fragment key={rIdx}>{run.label || run.href}</Fragment>;
                  }
                  return <Fragment key={rIdx}>{run.text}</Fragment>;
                })}
              </p>
            ))}
          </div>
        ) : (
          <Button
            type="button"
            variant="ghost"
            className="social-embed-card__stage"
            data-testid="social-embed-load-btn"
            aria-label={`${t('socialEmbedLoad')}: ${titleLabel}`}
            onClick={(e) => {
              e.stopPropagation();
              setFrameLoaded(false);
              setLive(true);
            }}
          >
            <span className="social-embed-card__stage-icon" aria-hidden="true">
              <ProviderIcon provider={embed.provider} />
            </span>
            <span className="social-embed-card__stage-meta">
              <span className="social-embed-card__stage-title">{titleLabel}</span>
              <span className="social-embed-card__stage-hint">{stageHint}</span>
            </span>
          </Button>
        )}
      </div>

      <footer className="social-embed-card__foot">
        <span className="social-embed-card__meta voice-meta">
          {embed.dateLabel || `${hostLabel} · ${embed.itemId}`}
        </span>

        <div className="social-embed-card__foot-actions">
          {onSaveOffline && embed.sourceKind !== 'html' && !blocked ? (
            <Button
              type="button"
              variant="ghost"
              size="sm"
              className="x-embed-card__widget-btn"
              data-testid="social-embed-save-offline"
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
            data-testid="social-embed-toggle"
            aria-pressed={isLive}
            onClick={(e) => {
              e.stopPropagation();
              setFrameLoaded(false);
              toggleLive();
            }}
          >
            {isLive ? t('xEmbedOfflineCard') : t('socialEmbedLoad')}
          </Button>

          {safeExternalUrl ? (
            <a
              className="x-embed-card__open-link"
              data-testid="social-embed-open-link"
              href={safeExternalUrl}
              target="_blank"
              rel="noopener noreferrer"
              onClick={(e) => handleExternalClick(e, safeExternalUrl)}
            >
              <span>{t('socialEmbedOpenOnProvider', { provider: providerName })}</span>
              <ExternalLink size={12} aria-hidden="true" />
            </a>
          ) : null}
        </div>
      </footer>
    </article>
  );
}
