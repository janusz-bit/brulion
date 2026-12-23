import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { BrulionIcon } from '@/components';
import { portalTarget } from '@/components/overlay/portalTarget';
import { useAnchoredPosition } from '@/components/overlay/useAnchoredPosition';
import { useI18n } from '@/i18n/useI18n';
import type { PageDetail, TreeListResult } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { useLatestWins } from '@/utils/latestWins';
import { useEncryptedTextOnScreen } from './encryptedTextOnScreen';
import { NON_NOTE_FILE_RE, resolvePageByWikilink, wikiLinkPagePart } from './fuzzy';
import { hasOpenPopup, onOverlayOpen } from './overlayStack';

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
  const pagePart = wikiLinkPagePart(rawTarget);
  if (!pagePart || NON_NOTE_FILE_RE.test(pagePart)) return false;
  const pages = tree.folders.flatMap((folder) => folder.pages);
  return resolvePageByWikilink(pages, pagePart) === undefined;
}

export interface LinkHoverPreviewProps {
  target: string;
  label: string;
  onOpenLink?: (title: string) => void;
  /** Overrides the lookup in the page tree (a caller that already knows). */
  isUnresolved?: boolean;
}

/**
 * Renders a clickable `[[Page]]` wiki-link button with a delayed (~250ms) hover preview popover
 * backed by an in-memory cache and `page.read` / `page.backlinks` RPC calls. The preview is drawn
 * out of the text column and inside the window, and gives way to everything else that opens: a menu or
 * a dialog closes it, and none opens while a menu is open.
 */
export function LinkHoverPreview({
  target,
  label,
  onOpenLink,
  isUnresolved,
}: LinkHoverPreviewProps) {
  const { t, tp } = useI18n();
  const client = useAppStore((s) => s.client);
  const tree = useAppStore((s) => s.tree);
  const vaultPath = useAppStore((s) => s.vaultPath);

  const unresolved = useMemo(
    () => isUnresolved ?? isUnresolvedWikiTarget(tree, target),
    [isUnresolved, tree, target],
  );

  const [open, setOpen] = useState(false);
  const [loading, setLoading] = useState(false);
  const [preview, setPreview] = useState<LinkPreviewData | null>(null);

  const openTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const closeTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const mountedRef = useRef(true);
  const anchorRef = useRef<HTMLSpanElement | null>(null);
  const previewRef = useRef<HTMLSpanElement | null>(null);
  const stopWatchingRef = useRef<(() => void) | null>(null);
  const encryptionLockRevision = useAppStore((s) => s.encryptionLockRevision);
  const lockRevisionRef = useRef(encryptionLockRevision);
  const previews = useLatestWins();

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

  useEncryptedTextOnScreen(open && preview?.encrypted && preview.lines.length > 0 ? [preview.pageId] : []);

  const closeImmediately = useCallback(() => {
    previews.invalidate();
    clearTimers();
    stopWatching();
    setOpen(false);
    setLoading(false);
  }, [clearTimers, previews, stopWatching]);

  // Encrypted notes were locked: neither the preview of one nor one on its way is shown.
  useEffect(() => {
    if (encryptionLockRevision === lockRevisionRef.current) return;
    lockRevisionRef.current = encryptionLockRevision;
    if (preview !== null && !preview.encrypted) return;
    closeImmediately();
    setPreview(null);
  }, [encryptionLockRevision, preview, closeImmediately]);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      clearTimers();
      stopWatching();
    };
  }, [clearTimers, stopWatching]);

  const position = useAnchoredPosition(previewRef, { ref: anchorRef }, open, ESTIMATED_SIZE);

  // Attach Escape handler synchronously on commit so Escape works immediately once visible.
  useLayoutEffect(() => {
    if (!open) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        closeImmediately();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [open, closeImmediately]);

  const resolvePageId = useCallback((): string | null => {
    const pages = tree?.folders.flatMap((folder) => folder.pages) ?? [];
    const match = resolvePageByWikilink(pages, target);
    return match?.id ?? null;
  }, [tree, target]);

  const loadPreview = useCallback(async () => {
    if (!client) return;
    const pageId = resolvePageId();
    if (!pageId) return;

    const ticket = previews.begin();

    const cacheKey = `${vaultPath}::${pageId}`;
    const cached = previewCache.get(cacheKey);
    if (cached && Date.now() - cached.fetchedAt < CACHE_TTL_MS) {
      if (mountedRef.current && ticket.isCurrent()) {
        setPreview(cached.data);
        setLoading(false);
        setOpen(true);
      }
      return;
    }

    if (mountedRef.current && ticket.isCurrent()) {
      setLoading(true);
      setOpen(true);
    }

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
        setOpen(false);
      }
    }
  }, [client, previews, resolvePageId, vaultPath]);

  const handleMouseEnter = () => {
    if (closeTimerRef.current !== null) {
      clearTimeout(closeTimerRef.current);
      closeTimerRef.current = null;
    }
    if (!client || !resolvePageId()) {
      return;
    }
    if (open) return;
    // From here until it closes: what opens during the hover's delay keeps the preview away too.
    stopWatching();
    stopWatchingRef.current = onOverlayOpen(closeImmediately);
    openTimerRef.current = setTimeout(() => {
      openTimerRef.current = null;
      if (hasOpenPopup()) return;
      void loadPreview();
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

  const card = open ? (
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
  ) : null;
  const host = card ? portalTarget(anchorRef.current) : null;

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
        className={unresolved ? 'inline-link wiki-link wiki-link--unresolved' : 'inline-link wiki-link'}
        data-unresolved={unresolved ? 'true' : undefined}
        onClick={(e) => {
          e.stopPropagation();
          closeImmediately();
          onOpenLink?.(target);
        }}
      >
        {label || target}
      </button>

      {card && host ? createPortal(card, host) : null}
    </span>
  );
}
