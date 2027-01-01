import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type RefObject } from 'react';
import { scrollPane } from '@/views/keepRowAboveCard';

export type VirtualSegment =
  | { kind: 'spacer'; key: string; height: number }
  | { kind: 'items'; start: number; end: number };

export interface UseVirtualListOptions {
  /** Total item count in the full ordered list. */
  count: number;
  /** Stable unique key for item at `index` (preserves measured heights across edits/filters). */
  getKey: (index: number) => string;
  /** Estimated height in px for items that have not been laid out & measured yet. */
  estimatedItemHeight: number;
  /** Number of extra items to keep mounted above and below the visible viewport. */
  overscan?: number;
  /** Only activate windowing when `count > threshold` and the scroll container has height > 0. */
  threshold?: number;
  /** Indices that must remain mounted even when outside the visible window (focused/dragged/active find). */
  pinnedIndices?: readonly number[];
  /** Attribute on direct child elements holding the logical item index. */
  indexAttr?: string;
}

export interface UseVirtualListResult {
  /** True when windowing is actively limiting mounted rows. */
  virtualized: boolean;
  /** Ordered non-overlapping spacer/item segments covering `[0, count)`. */
  segments: VirtualSegment[];
  /** Total estimated+measured list height in px. */
  totalHeight: number;
  /** First index of the primary visible+overscan window (inclusive). */
  startIndex: number;
  /** Last index of the primary visible+overscan window (exclusive). */
  endIndex: number;
  /** Ensure item at `index` is scrolled into view and mounted immediately. */
  scrollToIndex: (index: number, align?: 'nearest' | 'center' | 'start') => void;
}

export const DEFAULT_VIRTUAL_THRESHOLD = 200;

interface OffsetIndex {
  prefix: Float64Array;
  total: number;
}

function buildPrefixSums(
  count: number,
  getKey: (index: number) => string,
  heights: Map<string, number>,
  estimatedItemHeight: number,
): OffsetIndex {
  const prefix = new Float64Array(count + 1);
  let acc = 0;
  for (let i = 0; i < count; i += 1) {
    const measured = heights.get(getKey(i));
    acc += measured !== undefined && measured > 0 ? measured : estimatedItemHeight;
    prefix[i + 1] = acc;
  }
  return { prefix, total: acc };
}

/** First index whose bottom offset is strictly greater than `offset`. */
function findStartIndex(prefix: Float64Array, count: number, offset: number): number {
  if (count <= 0 || offset <= 0) return 0;
  let lo = 0;
  let hi = count - 1;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (prefix[mid + 1]! <= offset) lo = mid + 1;
    else hi = mid;
  }
  return lo;
}

/** First index whose top offset is >= `offset` (exclusive end). */
function findEndIndex(prefix: Float64Array, count: number, offset: number): number {
  if (count <= 0) return 0;
  if (offset <= 0) return 1;
  let lo = 0;
  let hi = count;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (prefix[mid]! < offset) lo = mid + 1;
    else hi = mid;
  }
  return Math.max(1, Math.min(count, lo));
}

function listOffsetInsideScroller(listEl: HTMLElement, scroller: HTMLElement): number {
  const scrollerRect = scroller.getBoundingClientRect();
  const listRect = listEl.getBoundingClientRect();
  // In jsdom both rects are 0×0, so this yields 0 cleanly.
  if (scrollerRect.height === 0 && listRect.height === 0) return 0;
  return Math.max(0, listRect.top - scrollerRect.top + scroller.scrollTop);
}

/**
 * Merges `[windowStart, windowEnd)` and sorted `pinnedIndices` into ordered,
 * non-overlapping spacer/item segments so DOM order and adjacent-sibling CSS stay exact.
 */
export function buildVirtualSegments(
  count: number,
  windowStart: number,
  windowEnd: number,
  pinnedIndices: readonly number[],
  prefix: Float64Array,
): VirtualSegment[] {
  if (count <= 0) return [];
  const ranges: Array<[number, number]> = [];
  if (windowEnd > windowStart) {
    ranges.push([Math.max(0, windowStart), Math.min(count, windowEnd)]);
  }
  for (const idx of pinnedIndices) {
    if (idx >= 0 && idx < count) {
      ranges.push([idx, idx + 1]);
    }
  }
  if (ranges.length === 0) return [];
  ranges.sort((a, b) => a[0] - b[0] || a[1] - b[1]);

  const merged: Array<[number, number]> = [ranges[0]!];
  for (let i = 1; i < ranges.length; i += 1) {
    const next = ranges[i]!;
    const prev = merged[merged.length - 1]!;
    if (next[0] <= prev[1]) {
      if (next[1] > prev[1]) prev[1] = next[1];
    } else {
      merged.push(next);
    }
  }

  const segments: VirtualSegment[] = [];
  let cursor = 0;
  for (const [start, end] of merged) {
    if (start > cursor) {
      const height = Math.round(prefix[start]! - prefix[cursor]!);
      if (height > 0) {
        segments.push({ kind: 'spacer', key: `sp-${cursor}-${start}`, height });
      }
    }
    segments.push({ kind: 'items', start, end });
    cursor = end;
  }
  if (cursor < count) {
    const height = Math.round(prefix[count]! - prefix[cursor]!);
    if (height > 0) {
      segments.push({ kind: 'spacer', key: `sp-${cursor}-${count}`, height });
    }
  }
  return segments;
}

interface WindowState {
  start: number;
  end: number;
  height: number;
}

function computeRawVisibleRange(
  relScrollTop: number,
  height: number,
  prefix: Float64Array,
  count: number,
  estimatedItemHeight: number,
): { rawStart: number; rawEnd: number } {
  if (count <= 0 || height <= 0) return { rawStart: 0, rawEnd: 0 };
  if (prefix.length === count + 1) {
    return {
      rawStart: findStartIndex(prefix, count, relScrollTop),
      rawEnd: findEndIndex(prefix, count, relScrollTop + height),
    };
  }
  const itemH = Math.max(1, estimatedItemHeight);
  const rawStart = Math.max(0, Math.min(count - 1, Math.floor(relScrollTop / itemH)));
  const rawEnd = Math.max(1, Math.min(count, Math.ceil((relScrollTop + height) / itemH)));
  return { rawStart, rawEnd };
}

/**
 * Zero-dependency variable-height windowing hook backed by cached item measurements.
 * Automatically stays inactive (rendering all items directly with zero spacers) when
 * `count <= threshold` or when the scroll container has `clientHeight === 0` (e.g. default jsdom).
 *
 * Uses range hysteresis so smooth wheel scrolling inside the overscan buffer performs zero DOM
 * layout reads (`getBoundingClientRect`), zero React re-renders, and zero `offsetHeight`
 * measurements until the visible viewport approaches the edge of the mounted slice.
 */
export function useVirtualList(
  listRef: RefObject<HTMLElement | null>,
  {
    count,
    getKey,
    estimatedItemHeight,
    overscan = 14,
    threshold = DEFAULT_VIRTUAL_THRESHOLD,
    pinnedIndices = [],
    indexAttr = 'data-virtual-index',
  }: UseVirtualListOptions,
): UseVirtualListResult {
  const heightsRef = useRef<Map<string, number>>(new Map());
  const scrollerRef = useRef<HTMLElement | null>(null);
  const listOffsetRef = useRef(0);
  const [measureVersion, setMeasureVersion] = useState(0);
  const [windowState, setWindowState] = useState<WindowState>({
    start: 0,
    end: 0,
    height: 0,
  });
  const windowStateRef = useRef<WindowState>(windowState);
  windowStateRef.current = windowState;

  const [forcedRange, setForcedRange] = useState<{ start: number; end: number } | null>(null);
  const forcedRangeRef = useRef<{ start: number; end: number } | null>(forcedRange);
  forcedRangeRef.current = forcedRange;

  const getKeyRef = useRef(getKey);
  getKeyRef.current = getKey;

  const shouldConsider = count > threshold;
  const virtualized = shouldConsider && windowState.height > 0;

  const offsetIndex = useMemo(
    () =>
      virtualized
        ? buildPrefixSums(count, getKeyRef.current, heightsRef.current, estimatedItemHeight)
        : { prefix: new Float64Array(0), total: 0 },
    // measureVersion forces recomputation when DOM row measurements change.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [virtualized, count, estimatedItemHeight, measureVersion],
  );
  const offsetIndexRef = useRef<OffsetIndex>(offsetIndex);
  offsetIndexRef.current = offsetIndex;

  const pinnedKey = pinnedIndices.length === 0 ? '' : pinnedIndices.join(',');
  const pinnedRef = useRef<readonly number[]>(pinnedIndices);
  pinnedRef.current = pinnedIndices;

  const syncWindow = useCallback(
    (forceRefreshOffset: boolean, useHysteresis: boolean) => {
      const listEl = listRef.current;
      if (!listEl) return;
      const scroller =
        scrollerRef.current && scrollerRef.current.isConnected
          ? scrollerRef.current
          : scrollPane(listEl);
      scrollerRef.current = scroller;
      if (!scroller) {
        const cur = windowStateRef.current;
        if (cur.height !== 0 || cur.start !== 0 || cur.end !== 0) {
          const reset = { start: 0, end: 0, height: 0 };
          windowStateRef.current = reset;
          setWindowState(reset);
        }
        return;
      }
      const height = scroller.clientHeight;
      if (height <= 0) {
        const cur = windowStateRef.current;
        if (cur.height !== 0) {
          const reset = { start: 0, end: 0, height: 0 };
          windowStateRef.current = reset;
          setWindowState(reset);
        }
        return;
      }

      if (forceRefreshOffset) {
        listOffsetRef.current = listOffsetInsideScroller(listEl, scroller);
      }

      const prefix = offsetIndexRef.current.prefix;
      let relScrollTop = Math.max(0, scroller.scrollTop - listOffsetRef.current);
      let { rawStart, rawEnd } = computeRawVisibleRange(
        relScrollTop,
        height,
        prefix,
        count,
        estimatedItemHeight,
      );

      const cur = windowStateRef.current;
      if (useHysteresis && cur.height === height && cur.end > cur.start && cur.end <= count) {
        const margin = Math.max(1, Math.floor(overscan / 3));
        const safeTop = cur.start === 0 || rawStart >= cur.start + margin;
        const safeBottom = cur.end === count || rawEnd <= cur.end - margin;
        if (safeTop && safeBottom) {
          return;
        }
        // Only re-read list geometry when the window actually shifts (keeps multi-section
        // streams like JournalView accurate without reading getBoundingClientRect() per scroll tick).
        if (!forceRefreshOffset) {
          listOffsetRef.current = listOffsetInsideScroller(listEl, scroller);
          relScrollTop = Math.max(0, scroller.scrollTop - listOffsetRef.current);
          ({ rawStart, rawEnd } = computeRawVisibleRange(
            relScrollTop,
            height,
            prefix,
            count,
            estimatedItemHeight,
          ));
        }
      }

      const nextStart = Math.max(0, rawStart - overscan);
      const nextEnd = Math.min(count, rawEnd + overscan);
      if (forcedRangeRef.current !== null) {
        forcedRangeRef.current = null;
        setForcedRange(null);
      }
      if (cur.start !== nextStart || cur.end !== nextEnd || cur.height !== height) {
        const next = { start: nextStart, end: nextEnd, height };
        windowStateRef.current = next;
        setWindowState(next);
      }
    },
    [listRef, count, estimatedItemHeight, overscan],
  );

  useLayoutEffect(() => {
    if (!shouldConsider) return;
    syncWindow(true, false);
  }, [shouldConsider, count, measureVersion, syncWindow]);

  useEffect(() => {
    if (!shouldConsider) return undefined;
    const listEl = listRef.current;
    if (!listEl) return undefined;
    const scroller = scrollPane(listEl);
    scrollerRef.current = scroller;
    if (!scroller) return undefined;
    listOffsetRef.current = listOffsetInsideScroller(listEl, scroller);

    let rafId: number | null = null;
    const scheduleResizeSync = () => {
      if (rafId !== null) return;
      rafId = window.requestAnimationFrame(() => {
        rafId = null;
        syncWindow(true, false);
      });
    };

    const onScroll = () => {
      syncWindow(false, true);
    };

    scroller.addEventListener('scroll', onScroll, { passive: true });
    let ro: ResizeObserver | null = null;
    if (typeof ResizeObserver === 'function') {
      ro = new ResizeObserver(scheduleResizeSync);
      ro.observe(scroller);
    }
    window.addEventListener('resize', scheduleResizeSync, { passive: true });

    return () => {
      if (rafId !== null) window.cancelAnimationFrame(rafId);
      scroller.removeEventListener('scroll', onScroll);
      ro?.disconnect();
      window.removeEventListener('resize', scheduleResizeSync);
    };
  }, [shouldConsider, listRef, syncWindow]);

  const { startIndex, endIndex, segments } = useMemo(() => {
    if (!virtualized) {
      return {
        startIndex: 0,
        endIndex: count,
        segments: count > 0 ? [{ kind: 'items' as const, start: 0, end: count }] : [],
      };
    }
    let start = Math.max(0, Math.min(count, windowState.start));
    let end = Math.max(start, Math.min(count, windowState.end));
    if (forcedRange) {
      start = Math.max(0, Math.min(start, forcedRange.start));
      end = Math.min(count, Math.max(end, forcedRange.end));
    }
    return {
      startIndex: start,
      endIndex: end,
      segments: buildVirtualSegments(count, start, end, pinnedRef.current, offsetIndex.prefix),
    };
    // pinnedKey tracks logical pinnedIndices content to avoid rebuilding segments on identical arrays.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [virtualized, count, offsetIndex.prefix, windowState.start, windowState.end, forcedRange, pinnedKey]);

  // Measure mounted rows ONLY when the mounted range, pinned items, or list length actually change
  // (never on unrelated parent re-renders or in-buffer scroll frames).
  useLayoutEffect(() => {
    if (!virtualized) return;
    const listEl = listRef.current;
    if (!listEl) return;
    let changed = false;
    const heights = heightsRef.current;
    const children = listEl.children;
    for (let i = 0; i < children.length; i += 1) {
      const child = children[i] as HTMLElement;
      const attr = child.getAttribute(indexAttr);
      if (attr === null) continue;
      const idx = Number(attr);
      if (!Number.isInteger(idx) || idx < 0 || idx >= count) continue;
      const measured = child.offsetHeight;
      if (measured > 0) {
        const key = getKeyRef.current(idx);
        const prev = heights.get(key);
        if (prev === undefined || Math.abs(prev - measured) >= 1) {
          heights.set(key, measured);
          changed = true;
        }
      }
    }
    // Prune stale keys only if map grows significantly beyond current list size
    if (heights.size > count * 2 + 200) {
      const alive = new Set<string>();
      for (let i = 0; i < count; i += 1) alive.add(getKeyRef.current(i));
      for (const k of heights.keys()) {
        if (!alive.has(k)) heights.delete(k);
      }
    }
    if (changed) {
      setMeasureVersion((v) => v + 1);
    }
  }, [virtualized, count, startIndex, endIndex, pinnedKey, indexAttr, listRef]);

  const scrollToIndex = useCallback(
    (index: number, align: 'nearest' | 'center' | 'start' = 'nearest') => {
      if (index < 0 || index >= count) return;
      const listEl = listRef.current;
      if (!listEl) return;
      const scroller = scrollerRef.current ?? scrollPane(listEl);
      scrollerRef.current = scroller;
      if (!scroller || !virtualized) return;

      const { prefix } = offsetIndex;
      const itemTop = prefix[index] ?? index * estimatedItemHeight;
      const itemBottom = prefix[index + 1] ?? itemTop + estimatedItemHeight;
      const itemHeight = itemBottom - itemTop;
      const viewHeight = scroller.clientHeight;
      const listOffset = listOffsetInsideScroller(listEl, scroller);
      listOffsetRef.current = listOffset;
      const currentTop = Math.max(0, scroller.scrollTop - listOffset);

      let nextRelTop = currentTop;
      if (align === 'start') {
        nextRelTop = itemTop;
      } else if (align === 'center') {
        nextRelTop = Math.max(0, itemTop - (viewHeight - itemHeight) / 2);
      } else {
        if (itemTop < currentTop) nextRelTop = itemTop;
        else if (itemBottom > currentTop + viewHeight) nextRelTop = itemBottom - viewHeight;
      }

      if (Math.abs(nextRelTop - currentTop) >= 1) {
        scroller.scrollTop = listOffset + nextRelTop;
      }
      const { rawStart, rawEnd } = computeRawVisibleRange(
        nextRelTop,
        viewHeight,
        prefix,
        count,
        estimatedItemHeight,
      );
      const nextWindow: WindowState = {
        start: Math.max(0, rawStart - overscan),
        end: Math.min(count, rawEnd + overscan),
        height: viewHeight,
      };
      windowStateRef.current = nextWindow;
      setWindowState(nextWindow);
      const forced = {
        start: Math.max(0, index - overscan),
        end: Math.min(count, index + overscan + 1),
      };
      forcedRangeRef.current = forced;
      setForcedRange(forced);
    },
    [count, listRef, virtualized, offsetIndex, estimatedItemHeight, overscan],
  );

  return {
    virtualized,
    segments,
    totalHeight: offsetIndex.total,
    startIndex,
    endIndex,
    scrollToIndex,
  };
}
