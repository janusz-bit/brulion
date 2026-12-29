import { memo, useCallback, useEffect, useLayoutEffect, useRef, useState, type RefObject } from 'react';
import { createPortal } from 'react-dom';
import { BrulionIcon } from '@/components';
import { portalTarget } from '@/components/overlay/portalTarget';
import { useAnchoredPosition } from '@/components/overlay/useAnchoredPosition';
import { useI18n } from '@/i18n/useI18n';
import type { PageDetail, TreeListResult } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { useLatestWins } from '@/utils/latestWins';
import { useEncryptedTextOnScreen } from './encryptedTextOnScreen';
import { hasOpenPopup, onOverlayOpen } from './overlayStack';
import { getPageLookup, usePageLookupContext, type PageLookupIndex } from './pageLookup';

export interface LinkPreviewData {
  pageId: string;
  title: string;
  tags: string[];
  backlinksCount: number;
  lines: string[];
  /** An encrypted note: its text is shown while it is open, and never kept. */
  encrypted: boolean;
}

interface CachedPreviewEntry {
  data: LinkPreviewData;
  fetchedAt: number;
}

const HOVER_DELAY_MS = 250;
const CLOSE_GRACE_MS = 120;
const CACHE_TTL_MS = 30_000;
/** The preview's size until it is measured (`.link-hover-preview` is 300 px wide). */
const ESTIMATED_SIZE = { width: 300, height: 120 };

const previewCache = new Map<string, CachedPreviewEntry>();

export function clearLinkPreviewCache(): void {
  previewCache.clear();
}

function extractPreviewLines(page: PageDetail): string[] {
  const fromBlocks = page.blocks
    .map((block) => block.text.trim())
    .filter((line) => line.length > 0);
  if (fromBlocks.length > 0) {
    return fromBlocks.slice(0, 3);
  }
  return page.content
    .split('\n')
    .map((line) => line.replace(/^\s*[-*]\s+/, '').trim())
    .filter((line) => line.length > 0 && !line.startsWith('---'))
    .slice(0, 3);
}

/**
 * Whether a `[[wiki-link]]` target points at a page that does not exist in the notebook yet.
 * Matching is case- and diacritic-insensitive over page titles, ids and path stems (journal days
 * included), after dropping the `|alias`, `#heading` and `^block` parts. Unknown while the tree is
 * not loaded, so nothing is flagged then; same-page links (`[[#Heading]]`) and attachment targets
 * are never flagged.
 */
export function isUnresolvedWikiTarget(tree: TreeListResult | null, rawTarget: string): boolean {
  if (!tree) return false;
  return getPageLookup(tree).isUnresolvedWikiTarget(rawTarget);
}

export interface LinkHoverPreviewProps {
  target: string;
  label: string;
  onOpenLink?: (title: string) => void;
  /** Overrides the lookup in the page tree (a caller that already knows). */
  isUnresolved?: boolean;
  /** Pre-resolved target page id from a shared `PageLookupIndex` (avoids per-link lookup). */
  resolvedPageId?: string | null;
}

interface LinkHoverPreviewCardProps {
  pageId: string;
  anchorRef: RefObject<HTMLSpanElement | null>;
  onClose: () => void;
}

/**
 * Mounted lazily ONLY while a link's hover preview is open (at most 1 in the entire app),
 * keeping unhovered links free of store subscriptions, i18n hooks, and overlay listeners.
 */
function LinkHoverPreviewCard({ pageId, anchorRef, onClose }: LinkHoverPreviewCardProps) {
  const { t, tp } = useI18n();
  const encryptionLockRevision = useAppStore((s) => s.encryptionLockRevision);
  const lockRevisionRef = useRef(encryptionLockRevision);
  const previewRef = useRef<HTMLSpanElement | null>(null);
  const mountedRef = useRef(true);
  const previews = useLatestWins();

  const [loading, setLoading] = useState(true);
  const [preview, setPreview] = useState<LinkPreviewData | null>(null);

  useEncryptedTextOnScreen(preview?.encrypted && preview.lines.length > 0 ? [preview.pageId] : []);

  const position = useAnchoredPosition(previewRef, { ref: anchorRef }, true, ESTIMATED_SIZE);

  // Encrypted notes were locked: neither the preview of one nor one on its way is shown.
  useEffect(() => {
    if (encryptionLockRevision === lockRevisionRef.current) return;
    lockRevisionRef.current = encryptionLockRevision;
    if (preview !== null && !preview.encrypted) return;
    previews.invalidate();
    setPreview(null);
    onClose();
  }, [encryptionLockRevision, preview, previews, onClose]);

  // Attach Escape handler synchronously on commit so Escape works immediately once visible.
  useLayoutEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        onClose();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [onClose]);

  useEffect(() => {
    mountedRef.current = true;
    const { client, vaultPath } = useAppStore.getState();
    if (!client) {
      onClose();
      return () => {
        mountedRef.current = false;
      };
    }

    const ticket = previews.begin();
    const cacheKey = `${vaultPath}::${pageId}`;
    const cached = previewCache.get(cacheKey);
    if (cached && Date.now() - cached.fetchedAt < CACHE_TTL_MS) {
      setPreview(cached.data);
      setLoading(false);
      return () => {
        mountedRef.current = false;
        previews.invalidate();
      };
    }

    setLoading(true);
    void (async () => {
      try {
        const [page, backlinks] = await Promise.all([
          client.call('page.read', { pageId }),
          client.call('page.backlinks', { pageId }).catch(() => ({ linked: [], unlinked: [] })),
        ]);
        const data: LinkPreviewData = {
          pageId: page.id,
          title: page.title,
          tags: page.tags,
          backlinksCount: backlinks.linked.length,
          lines: extractPreviewLines(page),
          encrypted: Boolean(page.encrypted),
        };
        if (!data.encrypted) previewCache.set(cacheKey, { data, fetchedAt: Date.now() });
        if (mountedRef.current && ticket.isCurrent()) {
          setPreview(data);
          setLoading(false);
        }
      } catch {
        if (mountedRef.current && ticket.isCurrent()) {
          setLoading(false);
          onClose();
        }
      }
    })();

    return () => {
      mountedRef.current = false;
      previews.invalidate();
    };
  }, [pageId, previews, onClose]);

  const card = (
    // oxlint-disable-next-line jsx-a11y/click-events-have-key-events, jsx-a11y/no-noninteractive-element-interactions -- the handler only keeps the click from reaching the editor line or card under it; it is not an action
    <span
      ref={previewRef}
      role="tooltip"
      className="link-hover-preview"
      data-testid="link-hover-preview"
      style={position ?? { left: -9999, top: -9999, visibility: 'hidden' }}
      onClick={(e) => e.stopPropagation()}
    >
      {loading && !preview ? (
        <span className="link-hover-preview__empty">{t('linkPreviewLoading')}</span>
      ) : preview ? (
        <>
          <span className="link-hover-preview__head">
            <BrulionIcon name="file-text" size={14} />
            <span>{preview.title}</span>
          </span>
          <span className="link-hover-preview__meta">
            <span className="link-hover-preview__backlinks">
              <BrulionIcon name="link" size={12} />
              <span>{tp('pageBacklinksCount', preview.backlinksCount)}</span>
            </span>
            {preview.tags.slice(0, 4).map((tag) => (
              <span key={tag} className="link-hover-preview__tag">
                #{tag}
              </span>
            ))}
          </span>
          {preview.lines.length > 0 ? (
            <span className="link-hover-preview__lines">
              {preview.lines.map((line, index) => (
                <span key={index} className="link-hover-preview__line">
                  {line}
                </span>
              ))}
            </span>
          ) : (
            <span className="link-hover-preview__empty">{t('linkPreviewEmpty')}</span>
          )}
        </>
      ) : null}
    </span>
  );
  const host = portalTarget(anchorRef.current);
  return host ? createPortal(card, host) : null;
}

interface LinkHoverPreviewInnerProps {
  target: string;
  label: string;
  onOpenLink?: (title: string) => void;
  unresolved: boolean;
  pageId: string | null;
}

function LinkHoverPreviewInner({
  target,
  label,
  onOpenLink,
  unresolved,
  pageId,
}: LinkHoverPreviewInnerProps) {
  const [openPageId, setOpenPageId] = useState<string | null>(null);
  const openTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const closeTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const anchorRef = useRef<HTMLSpanElement | null>(null);
  const stopWatchingRef = useRef<(() => void) | null>(null);

  const clearTimers = useCallback(() => {
    if (openTimerRef.current !== null) {
      clearTimeout(openTimerRef.current);
      openTimerRef.current = null;
    }
    if (closeTimerRef.current !== null) {
      clearTimeout(closeTimerRef.current);
      closeTimerRef.current = null;
    }
  }, []);

  const stopWatching = useCallback(() => {
    stopWatchingRef.current?.();
    stopWatchingRef.current = null;
  }, []);

  const closeImmediately = useCallback(() => {
    clearTimers();
    stopWatching();
    setOpenPageId(null);
  }, [clearTimers, stopWatching]);

  useEffect(() => {
    return () => {
      clearTimers();
      stopWatching();
    };
  }, [clearTimers, stopWatching]);

  const handleMouseEnter = () => {
    if (closeTimerRef.current !== null) {
      clearTimeout(closeTimerRef.current);
      closeTimerRef.current = null;
    }
    if (!pageId || !useAppStore.getState().client) {
      return;
    }
    if (openPageId !== null) return;
    // From here until it closes: what opens during the hover's delay keeps the preview away too.
    stopWatching();
    stopWatchingRef.current = onOverlayOpen(closeImmediately);
    const targetPageId = pageId;
    openTimerRef.current = setTimeout(() => {
      openTimerRef.current = null;
      if (hasOpenPopup()) return;
      setOpenPageId(targetPageId);
    }, HOVER_DELAY_MS);
  };

  const handleMouseLeave = () => {
    if (openTimerRef.current !== null) {
      clearTimeout(openTimerRef.current);
      openTimerRef.current = null;
    }
    closeTimerRef.current = setTimeout(() => {
      closeTimerRef.current = null;
      closeImmediately();
    }, CLOSE_GRACE_MS);
  };

  return (
    <span
      ref={anchorRef}
      className="inline-link-anchor"
      onMouseEnter={handleMouseEnter}
      onMouseLeave={handleMouseLeave}
      onContextMenu={closeImmediately}
    >
      <button
        type="button"
        className={
          unresolved ? 'inline-link wiki-link wiki-link--unresolved' : 'inline-link wiki-link'
        }
        data-unresolved={unresolved ? 'true' : undefined}
        onClick={(e) => {
          e.stopPropagation();
          closeImmediately();
          onOpenLink?.(target);
        }}
      >
        {label || target}
      </button>

      {openPageId !== null ? (
        <LinkHoverPreviewCard
          pageId={openPageId}
          anchorRef={anchorRef}
          onClose={closeImmediately}
        />
      ) : null}
    </span>
  );
}

function LinkHoverPreviewWithLookup({
  target,
  label,
  onOpenLink,
  isUnresolved,
  resolvedPageId,
  pageLookup,
}: LinkHoverPreviewProps & { pageLookup: PageLookupIndex }) {
  const unresolved = isUnresolved ?? pageLookup.isUnresolvedWikiTarget(target);
  const pageId =
    resolvedPageId !== undefined ? resolvedPageId : (pageLookup.resolveWikilink(target)?.id ?? null);
  return (
    <LinkHoverPreviewInner
      target={target}
      label={label}
      onOpenLink={onOpenLink}
      unresolved={unresolved}
      pageId={pageId}
    />
  );
}

function LinkHoverPreviewWithStoreTree(props: LinkHoverPreviewProps) {
  const tree = useAppStore((s) => s.tree);
  return <LinkHoverPreviewWithLookup {...props} pageLookup={getPageLookup(tree)} />;
}

/**
 * Renders a clickable `[[Page]]` wiki-link button with a delayed (~250ms) hover preview popover
 * backed by an in-memory cache and `page.read` / `page.backlinks` RPC calls. The preview is drawn
 * out of the text column and inside the window, and gives way to everything else that opens: a menu
 * or a dialog closes it, and none opens while a menu is open.
 */
export const LinkHoverPreview = memo(function LinkHoverPreview(props: LinkHoverPreviewProps) {
  if (props.isUnresolved !== undefined && props.resolvedPageId !== undefined) {
    return (
      <LinkHoverPreviewInner
        target={props.target}
        label={props.label}
        onOpenLink={props.onOpenLink}
        unresolved={props.isUnresolved}
        pageId={props.resolvedPageId}
      />
    );
  }
  const ctxLookup = usePageLookupContext();
  if (ctxLookup !== undefined) {
    return <LinkHoverPreviewWithLookup {...props} pageLookup={ctxLookup} />;
  }
  return <LinkHoverPreviewWithStoreTree {...props} />;
});
