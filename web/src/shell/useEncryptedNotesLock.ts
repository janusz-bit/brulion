import { useEffect } from 'react';
import { markEncryptedTextUsed, showsEncryptedText, useAppStore } from '@/store/appStore';

/** The longest wait between two questions: a timer stands still while the computer sleeps. */
const LONGEST_WAIT_MS = 30_000;
/** The shortest one, for an answer that did not come or came a moment too early. */
const SHORTEST_WAIT_MS = 250;

/** What counts as using an open note, besides opening and saving it. */
const USES = ['keydown', 'pointerdown', 'wheel', 'touchmove'] as const;

/**
 * Locks the encrypted notes on time. The shell keeps the time (`encryptedNotesCheckInMs`) and
 * locks them when it is asked past it; so while it has one to keep, or this window shows an
 * encrypted text, the window asks when it is over, tells of what is typed and moved here, and asks
 * at once when it comes back to the front. The answer to a lock is `encryption.locked`.
 */
export function useEncryptedNotesLock(): void {
  const open = useAppStore((s) => s.ready && !s.lockStatus.locked);
  const hasTime = useAppStore((s) => s.lockStatus.encryptedNotesCheckInMs !== undefined);
  // (A dependency of its own: a text that comes to the screen is asked about at once.)
  const shown = useAppStore(showsEncryptedText);
  const watching = open && (shown || hasTime);

  useEffect(() => {
    if (!watching) return;
    let timer: number | undefined;
    let stopped = false;

    const ask = async () => {
      window.clearTimeout(timer);
      await useAppStore.getState().reportLockActivity('tick');
      window.clearTimeout(timer);
      const checkInMs = useAppStore.getState().lockStatus.encryptedNotesCheckInMs;
      if (stopped || checkInMs === undefined) return;
      timer = window.setTimeout(
        () => void ask(),
        Math.min(Math.max(checkInMs, SHORTEST_WAIT_MS), LONGEST_WAIT_MS),
      );
    };
    const onFront = () => {
      if (document.visibilityState === 'visible') void ask();
    };

    void ask();
    for (const use of USES) {
      window.addEventListener(use, markEncryptedTextUsed, { capture: true, passive: true });
    }
    window.addEventListener('focus', onFront);
    document.addEventListener('visibilitychange', onFront);
    return () => {
      stopped = true;
      window.clearTimeout(timer);
      for (const use of USES) {
        window.removeEventListener(use, markEncryptedTextUsed, { capture: true });
      }
      window.removeEventListener('focus', onFront);
      document.removeEventListener('visibilitychange', onFront);
    };
  }, [watching, shown]);
}
