import { useEffect } from 'react';
import { useAppStore } from '@/store/appStore';

/** The shell counts minutes: it need not hear of every key. */
const TELL_USE_EVERY_MS = 30_000;

/**
 * Tells the shell that the app is being used, so that it does not lock for being idle. Every
 * window tells it: who writes in a note's own window uses the app as much as in the main one.
 */
export function useAppLockActivity(enabled: boolean): void {
  const watching = useAppStore((s) => s.ready && !s.lockStatus.locked) && enabled;
  const reportLockActivity = useAppStore((s) => s.reportLockActivity);

  useEffect(() => {
    if (!watching) return;
    let toldAt = 0;
    const onUse = () => {
      const now = Date.now();
      if (now - toldAt < TELL_USE_EVERY_MS) return;
      toldAt = now;
      void reportLockActivity('activity');
    };
    window.addEventListener('pointerdown', onUse, { passive: true });
    window.addEventListener('keydown', onUse, { passive: true });
    return () => {
      window.removeEventListener('pointerdown', onUse);
      window.removeEventListener('keydown', onUse);
    };
  }, [watching, reportLockActivity]);
}
