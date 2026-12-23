import type { KeyboardEvent } from 'react';
import { readCurrentViewport } from './useViewport';

/**
 * Whether this Enter sends what a chat composer holds. In the phone's shell it starts a new line
 * and the button sends: a phone's keyboard has no Shift+Enter, and the page cannot tell a hardware
 * keyboard from it. Ctrl/Cmd+Enter, which only a hardware keyboard has, sends everywhere.
 * An Enter that confirms an IME candidate is the caller's to leave alone.
 */
export function enterSends(event: KeyboardEvent): boolean {
  if (event.key !== 'Enter' || event.shiftKey) return false;
  return event.ctrlKey || event.metaKey || !readCurrentViewport().usesPill;
}
