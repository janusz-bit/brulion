import { useEffect, useRef, useState } from 'react';
import type { JournalDay, PageRichBlocksResult } from '@/rpc';

/**
 * Text that may hold rich content the backend evaluates per page (`page.richBlocks`): fenced
 * blocks (calc, tables of queries, charts, Mermaid…), embeds (including X posts), inline
 * calculations (`` `= …` ``), GFM table rows and display math. A day without any of these needs
 * no extra call.
 */
const RICH_HINT =
  /```|~~~|!\[\[|`\s*=|^\s*\|.*\|\s*$|\$\$|<blockquote\b|<iframe\b|\{\{\s*video\s+|!\[[^\]\n]*\]\(\s*<?https?:\/\/(?:[\w-]+\.)?(?:(?:x|twitter|fxtwitter|vxtwitter|fixupx|youtube|youtube-nocookie|vimeo|soundcloud|loom|reddit|figma)\.com|youtu\.be|open\.spotify\.com|bsky\.app|codepen\.io)\//im;

function hashText(text: string): string {
  let h = 0x811c9dc5;
  for (let i = 0; i < text.length; i += 1) {
    h ^= text.charCodeAt(i);
    h = Math.imul(h, 0x01000193);
  }
  return (h >>> 0).toString(36);
}

/** A signature of the day's text when it has rich content, else `null` (nothing to fetch). */
export function journalDayRichSignature(day: Pick<JournalDay, 'blocks'>): string | null {
  const text = day.blocks.map((b) => b.text).join('\n');
  if (!RICH_HINT.test(text)) return null;
  return `${text.length}:${hashText(text)}`;
}

/**
 * The rich blocks (calc results, table formulas, embeds…) of every journal day shown, keyed by
 * page id. Only days with rich content are fetched, and a day is fetched again only when its
 * text changed, so typing in one day does not reload the others.
 */
export function useJournalRichBlocks(
  days: Pick<JournalDay, 'pageId' | 'blocks'>[],
  fetchRichBlocks: (pageId: string) => Promise<PageRichBlocksResult | null>,
): Record<string, PageRichBlocksResult> {
  const [byPage, setByPage] = useState<Record<string, PageRichBlocksResult>>({});
  const cacheRef = useRef(new Map<string, { sig: string; result: PageRichBlocksResult | null }>());

  const wanted = days
    .map((day) => ({ pageId: day.pageId, sig: journalDayRichSignature(day) }))
    .filter((entry): entry is { pageId: string; sig: string } => entry.sig !== null);
  const key = wanted.map((entry) => `${entry.pageId}\u0000${entry.sig}`).join('\u0001');

  useEffect(() => {
    let cancelled = false;
    const cache = cacheRef.current;
    const entries = key
      ? key.split('\u0001').map((part) => {
          const [pageId, sig] = part.split('\u0000') as [string, string];
          return { pageId, sig };
        })
      : [];
    void Promise.all(
      entries.map(async ({ pageId, sig }) => {
        const cached = cache.get(pageId);
        if (cached && cached.sig === sig) return [pageId, cached.result] as const;
        const result = await fetchRichBlocks(pageId);
        cache.set(pageId, { sig, result });
        return [pageId, result] as const;
      }),
    ).then((results) => {
      if (cancelled) return;
      const next: Record<string, PageRichBlocksResult> = {};
      for (const [pageId, result] of results) {
        if (result) next[pageId] = result;
      }
      setByPage((prev) => {
        const prevKeys = Object.keys(prev);
        const nextKeys = Object.keys(next);
        if (
          prevKeys.length === nextKeys.length &&
          nextKeys.every((k) => prev[k] === next[k])
        ) {
          return prev;
        }
        return next;
      });
    });
    return () => {
      cancelled = true;
    };
  }, [key, fetchRichBlocks]);

  return byPage;
}
