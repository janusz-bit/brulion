import { useCallback, useEffect, useRef, useState, type RefObject } from 'react';

export interface UseLazyEmbedAutoLoadOptions {
  /** Whether the user enabled device-local auto-loading for this embed provider. */
  enabled: boolean;
  /** Whether mounting any live iframe is currently forbidden (e.g. App Lock or locked `.mdenc` note). */
  blocked?: boolean;
  /** Stable identity of the current embed target (URL/ID). Changing it resets per-card state. */
  embedKey: string;
  /** Viewport preload margin passed to `IntersectionObserver`. */
  rootMargin?: string;
}

export interface UseLazyEmbedAutoLoadResult<T extends HTMLElement = HTMLElement> {
  /** Attach to the embed card root element so visibility is observed lazily. */
  containerRef: RefObject<T | null>;
  /** Whether the live third-party `<iframe>` should currently be mounted. */
  isLive: boolean;
  /** Toggles between live embed and offline card, overriding auto-load for this card. */
  toggleLive: () => void;
  /** Explicitly forces live or offline mode for this card until reset. */
  setLive: (live: boolean) => void;
}

type OverrideState = 'on' | 'off' | null;

/**
 * Reusable viewport-aware lazy auto-load hook for offline-first third-party embed cards
 * (X posts, YouTube videos, and future embed providers).
 *
 * Contract:
 * - Never reports `isLive === true` when `blocked` is true (App Lock / locked encrypted note).
 * - When `enabled` is false (default), stays offline unless the user clicks to load this card.
 * - When `enabled` is true, waits until the card intersects the viewport via `IntersectionObserver`
 *   (pair with `loading="lazy"` on the `<iframe>`).
 * - Turning `enabled` off immediately unmounts auto-loaded iframes (`override === null`).
 * - Per-card collapse (`override === 'off'`) overrides auto-load until clicked again.
 */
export function useLazyEmbedAutoLoad<T extends HTMLElement = HTMLElement>({
  enabled,
  blocked = false,
  embedKey,
  rootMargin = '200px 0px',
}: UseLazyEmbedAutoLoadOptions): UseLazyEmbedAutoLoadResult<T> {
  const containerRef = useRef<T | null>(null);
  const [trackedKey, setTrackedKey] = useState(embedKey);
  const [inView, setInView] = useState(false);
  const [override, setOverride] = useState<OverrideState>(null);

  if (trackedKey !== embedKey) {
    setTrackedKey(embedKey);
    setInView(false);
    setOverride(null);
  }

  useEffect(() => {
    if (blocked) {
      setInView(false);
      setOverride(null);
      return;
    }

    if (!enabled) {
      setInView(false);
      return;
    }

    if (override === 'off') {
      return;
    }

    if (typeof IntersectionObserver === 'undefined') {
      setInView(true);
      return;
    }

    const node = containerRef.current;
    if (!node) return;

    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting)) {
          setInView(true);
          observer.disconnect();
        }
      },
      { rootMargin },
    );

    observer.observe(node);
    return () => {
      observer.disconnect();
    };
  }, [enabled, blocked, embedKey, override, rootMargin]);

  const isLive = !blocked && (override === 'on' || (enabled && inView && override !== 'off'));

  const setLive = useCallback(
    (live: boolean) => {
      if (blocked && live) return;
      setOverride(live ? 'on' : 'off');
    },
    [blocked],
  );

  const toggleLive = useCallback(() => {
    if (blocked) return;
    setOverride((prev) => {
      const currentlyLive = prev === 'on' || (enabled && inView && prev !== 'off');
      return currentlyLive ? 'off' : 'on';
    });
  }, [blocked, enabled, inView]);

  return {
    containerRef,
    isLive,
    toggleLive,
    setLive,
  };
}
