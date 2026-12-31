import { Download, ExternalLink, Pencil } from 'lucide-react';
import { Fragment, useEffect, useId, useRef, useState, type MouseEvent } from 'react';
import { Button } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  isSafeExternalUrl,
  isTauriRuntime,
  openExternalUrl,
  type RichXEmbedBlock,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { useLazyEmbedAutoLoad } from './useLazyEmbedAutoLoad';
import {
  buildXWidgetIframeUrl,
  extractAuthorMonogram,
  sanitizeXWidgetEmbedId,
} from './xEmbedFallback';

export interface XPostEmbedCardProps {
  embed: RichXEmbedBlock;
  /** Optional Edit source callback (shown in Editor/Outline mode, hidden in Reading mode). */
  onEditSource?: () => void;
  /** Optional callback to archive this URL-only X post offline (blockquote + images). */
  onSaveOffline?: () => void | Promise<void>;
  /** True while offline archiving is in progress for this card. */
  savingOffline?: boolean;
  /** Compact spacing for narrow inline contexts. */
  compact?: boolean;
  /** Optional test ID override (defaults to `x-embed-card`). */
  testId?: string;
  /** Defense-in-depth flag forbidding live iframe mounting (e.g. locked encrypted note). */
  autoLoadBlocked?: boolean;
}

const TRUSTED_WIDGET_ORIGINS = new Set([
  'https://platform.twitter.com',
  'https://platform.x.com',
]);

const DEFAULT_IFRAME_HEIGHT = 240;
const MIN_IFRAME_HEIGHT = 120;
const MAX_IFRAME_HEIGHT = 2400;

function XLogoGlyph() {
  return (
    <svg
      className="x-embed-card__logo"
      width="14"
      height="14"
      viewBox="0 0 24 24"
      fill="currentColor"
      aria-hidden="true"
    >
      <path d="M18.244 2.25h3.308l-7.227 8.26 8.502 11.24H16.17l-5.214-6.817L4.99 21.75H1.68l7.73-8.835L1.254 2.25H8.08l4.713 6.231zm-1.161 17.52h1.833L7.084 4.126H5.117z" />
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
 * Offline-first Nocny 2 card for embedded X posts (Variant A — Brulion Rich Card).
 *
 * By default renders strictly local parsed content with zero network requests and zero `<script>`
 * execution. The user can click "Load X widget" to opt-in load the official X widget inside a
 * sandboxed `<iframe>` (with `dnt=true` and origin-checked auto-resize), enable device-local lazy
 * auto-loading in Settings → Editor, and toggle any card back offline at any time.
 */
export function XPostEmbedCard({
  embed,
  onEditSource,
  onSaveOffline,
  savingOffline = false,
  compact = false,
  testId,
  autoLoadBlocked = false,
}: XPostEmbedCardProps) {
  const { t, language } = useI18n();
  const dark = useAppStore((s) => s.dark);
  const autoLoadEnabled = useAppStore((s) => s.settings?.autoLoadXEmbeds === true);
  const appLocked = useAppStore((s) => s.lockStatus.locked);
  const activePageLocked = useAppStore(
    (s) =>
      s.activeDestination === 'page' &&
      Boolean(s.activePage?.encrypted && s.activePage.unlocked === false),
  );
  const rawReactId = useId();
  const embedId = sanitizeXWidgetEmbedId(`brulion-x-${rawReactId}-${embed.statusId}`, embed.statusId);
  const iframeRef = useRef<HTMLIFrameElement | null>(null);

  const blocked = autoLoadBlocked || appLocked || activePageLocked;
  const {
    containerRef,
    isLive: liveWidget,
    toggleLive,
  } = useLazyEmbedAutoLoad<HTMLElement>({
    enabled: autoLoadEnabled,
    blocked,
    embedKey: embed.statusId,
  });
  const [widgetLoaded, setWidgetLoaded] = useState(false);
  const [iframeHeight, setIframeHeight] = useState(DEFAULT_IFRAME_HEIGHT);

  const safeCanonicalUrl = isSafeExternalUrl(embed.url)
    ? embed.url
    : `https://x.com/i/status/${embed.statusId}`;

  const iframeUrl = liveWidget
    ? buildXWidgetIframeUrl(embed, { dark, language, embedId })
    : null;

  useEffect(() => {
    if (!liveWidget) {
      setWidgetLoaded(false);
      setIframeHeight(DEFAULT_IFRAME_HEIGHT);
      return;
    }

    setWidgetLoaded(false);

    const onMessage = (event: MessageEvent) => {
      if (!TRUSTED_WIDGET_ORIGINS.has(event.origin)) return;

      let rawData: unknown = event.data;
      if (typeof rawData === 'string') {
        try {
          rawData = JSON.parse(rawData);
        } catch {
          return;
        }
      }
      if (!rawData || typeof rawData !== 'object') return;

      const data = rawData as Record<string, unknown>;
      const payload = data['twttr.embed'] as Record<string, unknown> | undefined;
      if (!payload || typeof payload !== 'object') return;

      const iframeWindow = iframeRef.current?.contentWindow ?? null;
      if (event.source !== null) {
        if (!iframeWindow || event.source !== iframeWindow) return;
      } else if (typeof payload.id !== 'string' || payload.id !== embedId) {
        return;
      }

      if (payload.method === 'twttr.private.rendered' || payload.method === 'twttr.private.no_results') {
        setWidgetLoaded(true);
        return;
      }

      if (payload.method !== 'twttr.private.resize') return;
      const params = payload.params;
      if (!Array.isArray(params) || params.length === 0) return;
      const first = params[0] as Record<string, unknown> | undefined;
      const rawHeight =
        typeof first?.height === 'number'
          ? first.height
          : typeof first?.height === 'string'
            ? Number(first.height)
            : Number.NaN;
      if (Number.isFinite(rawHeight) && rawHeight > 0) {
        const clamped = Math.min(
          MAX_IFRAME_HEIGHT,
          Math.max(MIN_IFRAME_HEIGHT, Math.ceil(rawHeight)),
        );
        setIframeHeight(clamped);
        setWidgetLoaded(true);
      }
    };

    window.addEventListener('message', onMessage);
    return () => {
      window.removeEventListener('message', onMessage);
    };
  }, [liveWidget, iframeUrl, embedId]);

  const primaryName =
    embed.authorName || (embed.authorHandle ? `@${embed.authorHandle}` : 'X');
  const secondaryHandle =
    embed.authorName && embed.authorHandle ? `@${embed.authorHandle}` : undefined;
  const monogram = extractAuthorMonogram(embed.authorName, embed.authorHandle);
  const paragraphs = embed.paragraphs ?? [];
  const textDir =
    embed.dir === 'rtl' || embed.dir === 'ltr' || embed.dir === 'auto' ? embed.dir : 'auto';

  const cardClasses = [
    'x-embed-card',
    compact ? 'x-embed-card--compact' : '',
    liveWidget ? 'x-embed-card--live' : '',
  ]
    .filter(Boolean)
    .join(' ');

  return (
    // oxlint-disable-next-line jsx-a11y/click-events-have-key-events, jsx-a11y/no-noninteractive-element-interactions -- the handler only keeps the click from reaching the editor line or card under it; it is not an action
    <article
      ref={containerRef}
      className={cardClasses}
      data-testid={testId ?? 'x-embed-card'}
      data-embed-index={embed.index}
      data-status-id={embed.statusId}
      data-source-kind={embed.sourceKind}
      data-live={liveWidget ? 'true' : 'false'}
      aria-label={t('xEmbedWidgetTitle')}
      onClick={(e) => e.stopPropagation()}
    >
      <header className="x-embed-card__head">
        <div className="x-embed-card__author">
          <span className="x-embed-card__avatar" aria-hidden="true">
            {monogram}
          </span>
          <div className="x-embed-card__identity">
            <span className="x-embed-card__name">{primaryName}</span>
            {secondaryHandle ? (
              <span className="x-embed-card__handle">{secondaryHandle}</span>
            ) : null}
          </div>
        </div>

        <div className="x-embed-card__head-actions">
          <XLogoGlyph />
          {onEditSource ? (
            <button
              type="button"
              className="rbv-quiet-pill x-embed-card__source-btn"
              data-testid="x-embed-edit-source"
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
        </div>
      </header>

      <div className="x-embed-card__body">
        {liveWidget && iframeUrl ? (
          <div className="x-embed-card__widget-wrap" data-testid="x-embed-widget-wrap">
            {!widgetLoaded ? (
              <div className="x-embed-card__loading" data-testid="x-embed-widget-loading">
                {t('xEmbedWidgetLoading')}
              </div>
            ) : null}
            <iframe
              ref={iframeRef}
              className="x-embed-card__iframe"
              data-testid="x-embed-iframe"
              title={t('xEmbedWidgetTitle')}
              src={iframeUrl}
              style={{ height: `${iframeHeight}px` }}
              scrolling="no"
              sandbox="allow-scripts allow-same-origin allow-popups allow-popups-to-escape-sandbox"
              referrerPolicy="no-referrer"
              loading="lazy"
              onLoad={() => setWidgetLoaded(true)}
            />
          </div>
        ) : paragraphs.length > 0 ? (
          <div
            className="x-embed-card__text"
            lang={embed.lang || undefined}
            dir={textDir}
          >
            {paragraphs.map((runs, pIdx) => (
              <p key={pIdx} className="x-embed-card__p">
                {runs.map((run, rIdx) => {
                  if (run.kind === 'break') {
                    return <br key={rIdx} />;
                  }
                  if (run.kind === 'link') {
                    if (isSafeExternalUrl(run.href)) {
                      return (
                        <a
                          key={rIdx}
                          className="x-embed-card__link"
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
          <div className="x-embed-card__text">
            {embed.caption ? (
              <p className="x-embed-card__p x-embed-card__caption">{embed.caption}</p>
            ) : null}
            <p className="x-embed-card__hint">{t('xEmbedUrlHint')}</p>
          </div>
        )}
      </div>

      <footer className="x-embed-card__foot">
        <span className="x-embed-card__date voice-meta">
          {embed.dateLabel || 'x.com'}
        </span>

        <div className="x-embed-card__foot-actions">
          {onSaveOffline && embed.sourceKind === 'markdownImage' && !blocked ? (
            <Button
              type="button"
              variant="ghost"
              size="sm"
              className="x-embed-card__widget-btn"
              data-testid="x-embed-save-offline"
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
            data-testid="x-embed-toggle-widget"
            aria-pressed={liveWidget}
            onClick={(e) => {
              e.stopPropagation();
              toggleLive();
            }}
          >
            {liveWidget ? t('xEmbedOfflineCard') : t('xEmbedLoadWidget')}
          </button>

          <a
            className="x-embed-card__open-link"
            data-testid="x-embed-open-link"
            href={safeCanonicalUrl}
            target="_blank"
            rel="noopener noreferrer"
            onClick={(e) => handleExternalClick(e, safeCanonicalUrl)}
          >
            <span>{t('xEmbedOpenOnX')}</span>
            <ExternalLink size={12} aria-hidden="true" />
          </a>
        </div>
      </footer>
    </article>
  );
}
