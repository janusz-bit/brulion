import { useEffect } from 'react';
import { markEncryptedTextUsed, showsEncryptedText, useAppStore } from '@/store/appStore';
import { encryptedTextOnScreen } from './encryptedTextOnScreen';

/** The longest wait between two questions: a timer stands still while the computer sleeps. */
const LONGEST_WAIT_MS = 30_000;
/** The shortest one, for an answer that did not come or came a moment too early. */
const SHORTEST_WAIT_MS = 250;
/**
 * How long a use may wait for the next question before the shell hears of it. Any other window, or
 * an agent, can ask in between, and the shell locks by what it knows.
 */
const TELL_USE_WITHIN_MS = 5_000;

/**
 * Locks the encrypted notes on time. The shell keeps the time (`encryptedNotesCheckInMs`) and
 * locks them when it is asked past it. So as long as a note is open, whichever window opened it,
 * this one asks when the time is over, and at once when it comes back to the front; and it tells of
 * what is typed and moved here while the text of such a note is on its screen. The answer to a lock
 * is `encryption.locked`. The shell then keeps the keys for the last saves a little longer and says
 * when to ask again, so that they go with that question, whatever else is asked or not.
 */
export function useEncryptedNotesLock(): void {
  const ready = useAppStore((s) => s.ready && !s.lockStatus.locked);
  const open = useAppStore(
    ({ lockStatus }) =>
      lockStatus.encryptedNotesOpen || lockStatus.encryptedNotesCheckInMs !== undefined,
  );
  // (A dependency of its own: a text that comes to the screen is asked about at once.)
  const shown = useAppStore(showsEncryptedText);
  // Another time set, here or in another window, is another moment to ask at.
  const minutes = useAppStore((s) => s.settings?.encryptionKeyTimeoutMinutes);
  const watching = ready && (open || shown);

  useEffect(() => {
    if (!watching) return;
    let timer: number | undefined;
    let stopped = false;
    let asking = false;
    let askedAt = 0;
    /** When to ask next, by the last answer. */
    let dueAt = Number.POSITIVE_INFINITY;
    /** Whether the shell knows of the last use here. */
    let told = true;

    const ask = async () => {
      window.clearTimeout(timer);
      asking = true;
      askedAt = performance.now();
      told = true;
      await useAppStore.getState().askEncryptedNotesLock();
      if (stopped) return;
      asking = false;
      const checkInMs = useAppStore.getState().lockStatus.encryptedNotesCheckInMs;
      dueAt =
        checkInMs === undefined
          ? Number.POSITIVE_INFINITY
          : performance.now() + Math.min(Math.max(checkInMs, SHORTEST_WAIT_MS), LONGEST_WAIT_MS);
      askInTime();
    };
    const askInTime = () => {
      window.clearTimeout(timer);
      // (Before the time is over: every window has the same moment to ask at.)
      const at = told
        ? dueAt
        : Math.min(askedAt + TELL_USE_WITHIN_MS, dueAt - SHORTEST_WAIT_MS);
      const wait = at - performance.now();
      if (wait <= 0) void ask();
      else if (Number.isFinite(wait)) timer = window.setTimeout(() => void ask(), wait);
    };
    const onFront = () => {
      if (document.visibilityState === 'visible') void ask();
    };
    const onUse = () => {
      if (!encryptedTextOnScreen()) return;
      markEncryptedTextUsed();
      told = false;
      if (!asking) askInTime();
    };

    void ask();
    // What counts as using an open note, besides opening and saving it.
    window.addEventListener('keydown', onUse, { capture: true, passive: true });
    window.addEventListener('pointerdown', onUse, { capture: true, passive: true });
    window.addEventListener('wheel', onUse, { capture: true, passive: true });
    window.addEventListener('touchmove', onUse, { capture: true, passive: true });
    window.addEventListener('focus', onFront);
    document.addEventListener('visibilitychange', onFront);
    return () => {
      stopped = true;
      window.clearTimeout(timer);
      window.removeEventListener('keydown', onUse, { capture: true });
      window.removeEventListener('pointerdown', onUse, { capture: true });
      window.removeEventListener('wheel', onUse, { capture: true });
      window.removeEventListener('touchmove', onUse, { capture: true });
      window.removeEventListener('focus', onFront);
      document.removeEventListener('visibilitychange', onFront);
    };
  }, [watching, shown, minutes]);
}
