import { lazy, type ComponentType, type LazyExoticComponent } from 'react';

/**
 * Lazily loaded shell component that can be warmed up ahead of time.
 *
 * Once `preload()` has resolved, the component renders synchronously on first mount
 * (no Suspense flash), because the lazy factory hands React a synchronous thenable.
 */
export type PreloadableComponent<P extends object> = LazyExoticComponent<ComponentType<P>> & {
  preload: () => Promise<void>;
  isLoaded: () => boolean;
};

interface LoadedModule<P extends object> {
  default: ComponentType<P>;
}

interface RegistryEntry {
  preload: () => Promise<void>;
  /** A chunk of a bottom-bar view: warmed even on a phone, where the rest waits for a tap. */
  warm: boolean;
}

const registry: RegistryEntry[] = [];

export interface LazyOptions {
  /** The chunk belongs to a view the phone's bottom bar leads to (warmed gently on a phone). */
  warm?: boolean;
}

/**
 * Wraps a dynamic `import()` in `React.lazy` while exposing an explicit `preload()` hook.
 * Each wrapped component is registered so the shell can warm the deferred chunks
 * during idle time after first paint, one at a time (`scheduleIdlePreload`).
 */
export function lazyWithPreload<P extends object>(
  load: () => Promise<LoadedModule<P>>,
  options: LazyOptions = {},
): PreloadableComponent<P> {
  let loaded: LoadedModule<P> | null = null;
  let pending: Promise<LoadedModule<P>> | null = null;

  const ensureLoaded = (): Promise<LoadedModule<P>> => {
    if (!pending) {
      pending = load().then(
        (mod) => {
          loaded = mod;
          return mod;
        },
        (error: unknown) => {
          // Allow a later retry (e.g. transient network failure on web builds).
          pending = null;
          throw error;
        },
      );
    }
    return pending;
  };

  const LazyComponent = lazy<ComponentType<P>>(() => {
    const ready = loaded;
    if (ready) {
      // Synchronous thenable: React resolves the lazy payload in the same render.
      // It is only ever handed to React.lazy (never awaited), so the thenable is intentional.
      const syncThenable = {
        // oxlint-disable-next-line unicorn/no-thenable
        then(onFulfilled: (value: LoadedModule<P>) => unknown) {
          onFulfilled(ready);
        },
      };
      return syncThenable as unknown as Promise<LoadedModule<P>>;
    }
    return ensureLoaded();
  });

  const preload = () => ensureLoaded().then(() => undefined);
  registry.push({ preload, warm: options.warm === true });

  return Object.assign(LazyComponent, {
    preload,
    isLoaded: () => loaded !== null,
  });
}

/**
 * Warms every registered lazy shell chunk at once. Failures are swallowed so a single
 * missing chunk never blocks the others (it will retry on real navigation).
 */
export function preloadLazyShellChunks(): Promise<void> {
  return Promise.all(registry.map((entry) => entry.preload().catch(() => undefined))).then(
    () => undefined,
  );
}

/** Pause between two warmed chunks: the main thread parses one before the next starts. */
const PRELOAD_GAP_MS = 120;
/** The same on a phone, where a parse competes with scrolling for a slower CPU. */
const GENTLE_PRELOAD_GAP_MS = 400;

export interface IdlePreloadOptions {
  /**
   * A phone (the pill bar or an Android WebView): only the chunks of the bottom bar's views are
   * warmed, and with longer pauses; the others load when their view is opened.
   */
  gentle?: boolean;
}

/**
 * Schedules the warming of the deferred chunks once the main thread is idle after startup.
 * The chunks are loaded one per idle slice — never all at once, which would parse every one of
 * them in a single burst right as the user starts scrolling. Returns a cancel function for
 * effect cleanup.
 */
export function scheduleIdlePreload(
  delayMs = 1200,
  options: IdlePreloadOptions = {},
): () => void {
  if (typeof window === 'undefined') return () => undefined;
  const gap = options.gentle ? GENTLE_PRELOAD_GAP_MS : PRELOAD_GAP_MS;
  let cancelled = false;
  let timer: number | null = null;
  let idleHandle: number | null = null;
  let next = 0;

  const queue = () => registry.filter((entry) => !options.gentle || entry.warm);

  const whenIdle = (run: () => void) => {
    if (typeof window.requestIdleCallback === 'function') {
      idleHandle = window.requestIdleCallback(
        () => {
          idleHandle = null;
          run();
        },
        { timeout: 2000 },
      );
    } else {
      run();
    }
  };

  const step = () => {
    if (cancelled) return;
    const entries = queue();
    const entry = entries[next];
    if (!entry) return;
    next += 1;
    void entry
      .preload()
      .catch(() => undefined)
      .then(() => {
        if (cancelled || next >= entries.length) return;
        timer = window.setTimeout(() => {
          timer = null;
          whenIdle(step);
        }, gap);
      });
  };

  timer = window.setTimeout(() => {
    timer = null;
    whenIdle(step);
  }, delayMs);

  return () => {
    cancelled = true;
    if (timer !== null) window.clearTimeout(timer);
    if (idleHandle !== null && typeof window.cancelIdleCallback === 'function') {
      window.cancelIdleCallback(idleHandle);
    }
  };
}
