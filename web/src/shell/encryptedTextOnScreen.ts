import { useEffect } from 'react';

/**
 * Which notes' decrypted text is on this window's screen now. Typing and moving count as a use of
 * the open encrypted notes only while it is (`useEncryptedNotesLock`), and only then can something
 * typed into them wait to be saved when they lock.
 *
 * The parts of the window that draw such a text say so here. The store cannot tell: it keeps the
 * open page while the calendar is shown, and the split pane keeps its passages itself.
 */
const shown = new Map<symbol, readonly string[]>();

/** Says, while the caller is on the screen, that it draws the decrypted text of these notes. */
export function useEncryptedTextOnScreen(pageIds: readonly string[]): void {
  const key = pageIds.join('\u0000');
  useEffect(() => {
    if (!key) return;
    const id = Symbol('encrypted text');
    shown.set(id, key.split('\u0000'));
    return () => {
      shown.delete(id);
    };
  }, [key]);
}

/** The same, for a list that draws the text of some of its rows. */
export function EncryptedTextOnScreen({ pageId }: { pageId: string }): null {
  useEncryptedTextOnScreen([pageId]);
  return null;
}

/** Whether the text of an encrypted note (`pageId`: of this one) is on the screen. */
export function encryptedTextOnScreen(pageId?: string): boolean {
  for (const pageIds of shown.values()) {
    if (pageId === undefined || pageIds.includes(pageId)) return true;
  }
  return false;
}
