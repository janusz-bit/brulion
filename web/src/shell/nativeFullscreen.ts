import { useEffect } from 'react';

function leave(): void {
  if (document.fullscreenElement) void document.exitFullscreen?.().catch(() => {});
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
    leave();
    document.addEventListener('fullscreenchange', leave);
    return () => document.removeEventListener('fullscreenchange', leave);
  }, [isForbidden]);
}
