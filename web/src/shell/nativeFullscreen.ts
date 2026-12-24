import { useEffect, useSyncExternalStore } from 'react';
import { diagLogEvent, normalizeRpcError } from '@/rpc';

function watch(onChange: () => void): () => void {
  document.addEventListener('fullscreenchange', onChange);
  return () => document.removeEventListener('fullscreenchange', onChange);
}

// (An engine without this full screen has no such property at all.)
const isShown = () => Boolean(document.fullscreenElement);

async function leave(): Promise<void> {
  if (!isShown()) return;
  try {
    await document.exitFullscreen();
  } catch (err) {
    // Something may still lie over the lock screen, or over the question.
    const reason = normalizeRpcError(err).message;
    void diagLogEvent('app', 'warning', `the full screen was not left: ${reason}`);
  }
}

/** Whether something is in the browser's full screen. Nothing outside it can have the focus then. */
export function useNativeFullscreen(): boolean {
  return useSyncExternalStore(watch, isShown);
}

/**
 * Keeps every element out of the browser's full screen while `isForbidden`. What is shown there (a
 * video, an embedded player) lies in the top layer, over every level of the stacking scale: over the
 * lock screen, and over a question that has to be answered. A request on its way when the lock comes
 * is granted later, so the change is heard too.
 */
export function useNoNativeFullscreen(isForbidden: boolean): void {
  useEffect(() => {
    if (!isForbidden) return;
    const onChange = () => void leave();
    onChange();
    return watch(onChange);
  }, [isForbidden]);
}
