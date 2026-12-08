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

const registry: Array<() => Promise<void>> = [];

/**
 * Wraps a dynamic `import()` in `React.lazy` while exposing an explicit `preload()` hook.
 * Each wrapped component is registered so the shell can warm every deferred chunk
 * during idle time after first paint.
 */
export function lazyWithPreload<P extends object>(
  load: () => Promise<LoadedModule<P>>,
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
  registry.push(preload);

  return Object.assign(LazyComponent, {
    preload,
    isLoaded: () => loaded !== null,
  });
}

/**
 * Warms every registered lazy shell chunk. Failures are swallowed so a single
 * missing chunk never blocks the others (it will retry on real navigation).
 */
export function preloadLazyShellChunks(): Promise<void> {
  return Promise.all(registry.map((preload) => preload().catch(() => undefined))).then(
    () => undefined,
  );
}

/**
 * Schedules `preloadLazyShellChunks` once the main thread is idle after startup.
 * Returns a cancel function for effect cleanup.
 */
export function scheduleIdlePreload(delayMs = 1200): () => void {
  if (typeof window === 'undefined') return () => undefined;
  let idleHandle: number | null = null;
  const timer = window.setTimeout(() => {
    if (typeof window.requestIdleCallback === 'function') {
      idleHandle = window.requestIdleCallback(() => {
        void preloadLazyShellChunks();
      });
    } else {
      void preloadLazyShellChunks();
    }
  }, delayMs);
  return () => {
    window.clearTimeout(timer);
    if (idleHandle !== null && typeof window.cancelIdleCallback === 'function') {
      window.cancelIdleCallback(idleHandle);
    }
  };
}
