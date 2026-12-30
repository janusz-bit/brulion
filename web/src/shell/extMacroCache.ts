import { useEffect, useState } from 'react';

export const MAX_EXT_MACROS_PER_PAGE = 200;
export const MAX_EXT_MACRO_CACHE_ENTRIES = 1000;
export const EXT_MACRO_CONCURRENCY = 4;
export const EXT_MACRO_CHUNK_SIZE = 8;

export type ExtMacroEvalState = 'ok' | 'off' | 'approval' | 'error' | 'unknown';

export interface ExtMacroEvalOutput {
  ok: boolean;
  expanded: string;
  state: string;
  error?: string;
}

export interface ExtMacroCacheEntry {
  state: 'loading' | 'resolved' | 'off' | 'pending' | 'error' | 'unknown';
  text: string;
  error?: string;
  revision: number;
  lastUsed: number;
}

export interface ExtMacroRequest {
  cacheKey: string;
  pageKey: string;
  source: string;
  pagePath?: string;
  revision: number;
  run: () => Promise<ExtMacroEvalOutput>;
}

type Listener = () => void;

function mapEvalState(raw: ExtMacroEvalOutput): Pick<ExtMacroCacheEntry, 'state' | 'text' | 'error'> {
  if (raw.ok) {
    return { state: 'resolved', text: raw.expanded || '—' };
  }
  switch (raw.state) {
    case 'off':
      return { state: 'off', text: '', ...(raw.error ? { error: raw.error } : {}) };
    case 'approval':
    case 'pending':
      return { state: 'pending', text: '', ...(raw.error ? { error: raw.error } : {}) };
    case 'unknown':
      return { state: 'unknown', text: '', ...(raw.error ? { error: raw.error } : {}) };
    default:
      return {
        state: 'error',
        text: '',
        ...(raw.error ? { error: raw.error } : {}),
      };
  }
}

export interface ExtMacroSchedulerOptions {
  maxPerPage?: number;
  maxEntries?: number;
  concurrency?: number;
  chunkSize?: number;
  schedule?: (cb: () => void) => void;
}

/**
 * Bounded, chunked async cache/scheduler for `{{ext:id/name args}}` macro chips.
 *
 * - Never blocks the first frame: requests are drained asynchronously in small chunks.
 * - Caps distinct macros per page (`MAX_EXT_MACROS_PER_PAGE = 200`) and total cache entries.
 * - Deduplicates identical in-flight evaluations.
 * - Keeps stale resolved text visible while re-evaluating after a vault/extension revision bump.
 */
export class ExtMacroScheduler {
  private readonly maxPerPage: number;
  private readonly maxEntries: number;
  private readonly concurrency: number;
  private readonly chunkSize: number;
  private readonly scheduleFn: (cb: () => void) => void;

  private entries = new Map<string, ExtMacroCacheEntry>();
  private pageMacros = new Map<string, Set<string>>();
  private listeners = new Map<string, Set<Listener>>();
  private queue: ExtMacroRequest[] = [];
  private queuedKeys = new Set<string>();
  private inFlight = new Map<string, number>();
  private activeCount = 0;
  private drainScheduled = false;
  private tick = 0;
  private generation = 0;

  constructor(options: ExtMacroSchedulerOptions = {}) {
    this.maxPerPage = options.maxPerPage ?? MAX_EXT_MACROS_PER_PAGE;
    this.maxEntries = options.maxEntries ?? MAX_EXT_MACRO_CACHE_ENTRIES;
    this.concurrency = options.concurrency ?? EXT_MACRO_CONCURRENCY;
    this.chunkSize = options.chunkSize ?? EXT_MACRO_CHUNK_SIZE;
    this.scheduleFn =
      options.schedule ??
      ((cb) => {
        setTimeout(cb, 0);
      });
  }

  get(cacheKey: string): ExtMacroCacheEntry | undefined {
    const entry = this.entries.get(cacheKey);
    if (entry) entry.lastUsed = ++this.tick;
    return entry;
  }

  subscribe(cacheKey: string, listener: Listener): () => void {
    let set = this.listeners.get(cacheKey);
    if (!set) {
      set = new Set();
      this.listeners.set(cacheKey, set);
    }
    set.add(listener);
    return () => {
      const current = this.listeners.get(cacheKey);
      if (!current) return;
      current.delete(listener);
      if (current.size === 0) this.listeners.delete(cacheKey);
    };
  }

  clear(): void {
    this.generation += 1;
    this.entries.clear();
    this.pageMacros.clear();
    this.queue = [];
    this.queuedKeys.clear();
    this.inFlight.clear();
    this.activeCount = 0;
    this.drainScheduled = false;
    for (const set of this.listeners.values()) {
      for (const listener of set) listener();
    }
  }

  request(req: ExtMacroRequest): ExtMacroCacheEntry {
    let pageSet = this.pageMacros.get(req.pageKey);
    if (!pageSet) {
      pageSet = new Set();
      this.pageMacros.set(req.pageKey, pageSet);
    }
    if (!pageSet.has(req.cacheKey)) {
      if (pageSet.size >= this.maxPerPage) {
        const overflow: ExtMacroCacheEntry = {
          state: 'error',
          text: '',
          error: `more than ${this.maxPerPage} macros on this page`,
          revision: req.revision,
          lastUsed: ++this.tick,
        };
        this.entries.set(req.cacheKey, overflow);
        return overflow;
      }
      pageSet.add(req.cacheKey);
    }

    const existing = this.entries.get(req.cacheKey);
    if (existing && existing.revision === req.revision) {
      existing.lastUsed = ++this.tick;
      return existing;
    }

    // Stale-while-revalidate: preserve existing text/state while refreshing at the new revision.
    const nextEntry: ExtMacroCacheEntry = existing
      ? { ...existing, lastUsed: ++this.tick }
      : { state: 'loading', text: '', revision: -1, lastUsed: ++this.tick };
    this.entries.set(req.cacheKey, nextEntry);
    this.prune();

    const inFlightRev = this.inFlight.get(req.cacheKey);
    if (inFlightRev !== req.revision && !this.queuedKeys.has(`${req.cacheKey}\0${req.revision}`)) {
      const qKey = `${req.cacheKey}\0${req.revision}`;
      this.queuedKeys.add(qKey);
      this.queue.push(req);
      this.scheduleDrain();
    }

    return nextEntry;
  }

  private scheduleDrain(): void {
    if (this.drainScheduled || this.queue.length === 0) return;
    this.drainScheduled = true;
    this.scheduleFn(() => {
      this.drainScheduled = false;
      this.drainChunk();
    });
  }

  private drainChunk(): void {
    let started = 0;
    while (
      this.queue.length > 0 &&
      this.activeCount < this.concurrency &&
      started < this.chunkSize
    ) {
      const req = this.queue.shift()!;
      this.queuedKeys.delete(`${req.cacheKey}\0${req.revision}`);
      const existing = this.entries.get(req.cacheKey);
      if (existing && existing.revision === req.revision) continue;

      const gen = this.generation;
      this.activeCount += 1;
      this.inFlight.set(req.cacheKey, req.revision);
      started += 1;

      Promise.resolve()
        .then(() => req.run())
        .then(
          (res) => {
            if (gen !== this.generation) return;
            const mapped = mapEvalState(res);
            this.entries.set(req.cacheKey, {
              ...mapped,
              revision: req.revision,
              lastUsed: ++this.tick,
            });
            this.notify(req.cacheKey);
          },
          (err) => {
            if (gen !== this.generation) return;
            this.entries.set(req.cacheKey, {
              state: 'error',
              text: '',
              error: err instanceof Error ? err.message : String(err),
              revision: req.revision,
              lastUsed: ++this.tick,
            });
            this.notify(req.cacheKey);
          },
        )
        .finally(() => {
          if (gen !== this.generation) return;
          this.activeCount = Math.max(0, this.activeCount - 1);
          if (this.inFlight.get(req.cacheKey) === req.revision) {
            this.inFlight.delete(req.cacheKey);
          }
          this.scheduleDrain();
        });
    }

    if (this.queue.length > 0 && this.activeCount < this.concurrency) {
      this.scheduleDrain();
    }
  }

  private notify(cacheKey: string): void {
    const set = this.listeners.get(cacheKey);
    if (!set) return;
    for (const listener of set) listener();
  }

  private prune(): void {
    if (this.entries.size <= this.maxEntries) return;
    const sorted = Array.from(this.entries.entries()).sort(
      (a, b) => a[1].lastUsed - b[1].lastUsed,
    );
    const removeCount = this.entries.size - this.maxEntries;
    for (let i = 0; i < removeCount; i += 1) {
      const key = sorted[i]?.[0];
      if (!key) continue;
      this.entries.delete(key);
      for (const set of this.pageMacros.values()) set.delete(key);
    }
  }
}

export const sharedExtMacroCache = new ExtMacroScheduler();

export function clearExtMacroCache(): void {
  sharedExtMacroCache.clear();
}

export function useExtMacroValue(opts: {
  enabled: boolean;
  token: string;
  vaultPath: string;
  pagePath: string;
  revision: number;
  evaluate: () => Promise<ExtMacroEvalOutput>;
  cache?: ExtMacroScheduler;
}): ExtMacroCacheEntry | null {
  const { enabled, token, vaultPath, pagePath, revision, evaluate, cache = sharedExtMacroCache } =
    opts;
  const pageKey = `${vaultPath}\0${pagePath}`;
  const cacheKey = `${pageKey}\0${token}`;

  const [, bump] = useState(0);

  useEffect(() => {
    if (!enabled) return;
    const unsub = cache.subscribe(cacheKey, () => bump((n) => n + 1));
    cache.request({
      cacheKey,
      pageKey,
      source: token,
      pagePath: pagePath || undefined,
      revision,
      run: evaluate,
    });
    return unsub;
    // `evaluate` intentionally omitted: callers recreate inline closures on every render;
    // `cacheKey` + `revision` + `enabled` define when evaluation must run.
    // oxlint-disable-next-line react-hooks/exhaustive-deps
  }, [cache, cacheKey, enabled, pageKey, pagePath, revision, token]);

  if (!enabled) return null;
  return cache.get(cacheKey) ?? { state: 'loading', text: '', revision: -1, lastUsed: 0 };
}
