import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { BrulionIcon } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { PageDetail, TreeListResult } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { resolvePageByWikilink } from './fuzzy';

export interface LinkPreviewData {
  pageId: string;
  title: string;
  tags: string[];
  backlinksCount: number;
  lines: string[];
}

interface CachedPreviewEntry {
  data: LinkPreviewData;
  fetchedAt: number;
}

const HOVER_DELAY_MS = 250;
const CLOSE_GRACE_MS = 120;
const CACHE_TTL_MS = 30_000;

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

/** A file target that is not a note (`[[scan.pdf]]`, `[[photo.png]]`): never in the page tree. */
const NON_NOTE_FILE_RE = /\.(?!md$)[a-z][a-z0-9]{1,4}$/i;

/**
 * Whether a `[[wiki-link]]` target points at a page that does not exist in the notebook yet.
 * Matching is case- and diacritic-insensitive over page titles, ids and path stems (journal days
 * included), after dropping the `|alias`, `#heading` and `^block` parts. Unknown while the tree is
 * not loaded, so nothing is flagged then; same-page links (`[[#Heading]]`) and attachment targets
 * are never flagged.
 */
export function isUnresolvedWikiTarget(tree: TreeListResult | null, rawTarget: string): boolean {
  if (!tree) return false;
  const withoutAlias = rawTarget.split('|')[0] ?? rawTarget;
  const pagePart = ((withoutAlias.split('#')[0] ?? '').split('^')[0] ?? '').replace(/\\$/, '').trim();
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
 * backed by an in-memory cache and `page.read` / `page.backlinks` RPC calls.
 */
export function LinkHoverPreview({
  target,
  label,
  onOpenLink,
  isUnresolved,
}: LinkHoverPreviewProps) {
  const { t } = useI18n();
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
  const requestSeqRef = useRef(0);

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

  const closeImmediately = useCallback(() => {
    requestSeqRef.current += 1;
    clearTimers();
    setOpen(false);
    setLoading(false);
  }, [clearTimers]);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      requestSeqRef.current += 1;
      clearTimers();
    };
  }, [clearTimers]);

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

    const seq = ++requestSeqRef.current;

    const cacheKey = `${vaultPath}::${pageId}`;
    const cached = previewCache.get(cacheKey);
    if (cached && Date.now() - cached.fetchedAt < CACHE_TTL_MS) {
      if (mountedRef.current && seq === requestSeqRef.current) {
        setPreview(cached.data);
        setLoading(false);
        setOpen(true);
      }
      return;
    }

    if (mountedRef.current && seq === requestSeqRef.current) {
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
      };
      previewCache.set(cacheKey, { data, fetchedAt: Date.now() });
      if (mountedRef.current && seq === requestSeqRef.current) {
        setPreview(data);
        setLoading(false);
      }
    } catch {
      if (mountedRef.current && seq === requestSeqRef.current) {
        setLoading(false);
        setOpen(false);
      }
    }
  }, [client, resolvePageId, vaultPath]);

  const handleMouseEnter = () => {
    if (closeTimerRef.current !== null) {
      clearTimeout(closeTimerRef.current);
      closeTimerRef.current = null;
    }
    if (!client || !resolvePageId()) {
      return;
    }
    if (open) return;
    openTimerRef.current = setTimeout(() => {
      openTimerRef.current = null;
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
      if (mountedRef.current) {
        setOpen(false);
      }
    }, CLOSE_GRACE_MS);
  };

  return (
    <span
      className="inline-link-anchor"
      onMouseEnter={handleMouseEnter}
      onMouseLeave={handleMouseLeave}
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

      {open ? (
        <span
          role="tooltip"
          className="link-hover-preview"
          data-testid="link-hover-preview"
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
                  <span>{t('pageBacklinksCount', { count: preview.backlinksCount })}</span>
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
      ) : null}
    </span>
  );
}
