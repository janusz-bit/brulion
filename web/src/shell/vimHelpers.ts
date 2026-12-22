import type { KeyboardEvent as ReactKeyboardEvent } from 'react';
import type { VimPositionDto } from '@/rpc';
import { isPrintableSplitKey } from './splitKeystrokeBuffer';

/**
 * Converts a UTF-16 flat selection offset in `text` into a 0-based `{ line, column }` position.
 */
export function offsetToVimPosition(text: string, offset: number): VimPositionDto {
  const clamped = Math.max(0, Math.min(text.length, offset));
  let line = 0;
  let lineStart = 0;
  for (let i = 0; i < clamped; i += 1) {
    if (text.charCodeAt(i) === 10) {
      line += 1;
      lineStart = i + 1;
    }
  }
  return { line, column: clamped - lineStart };
}

/**
 * Converts a 0-based `{ line, column }` position back into a UTF-16 flat selection offset in `text`.
 */
export function vimPositionToOffset(text: string, pos: VimPositionDto): number {
  const lines = text.split('\n');
  if (lines.length === 0) return 0;
  const lineIdx = Math.max(0, Math.min(lines.length - 1, pos.line));
  let offset = 0;
  for (let i = 0; i < lineIdx; i += 1) {
    offset += lines[i]!.length + 1;
  }
  const lineLen = lines[lineIdx]!.length;
  return offset + Math.max(0, Math.min(lineLen, pos.column));
}

const IGNORED_MODIFIER_KEYS = new Set([
  'Shift',
  'Control',
  'Alt',
  'AltGraph',
  'Meta',
  'CapsLock',
  'Dead',
  'Compose',
  'Process',
]);

const GLOBAL_APP_CTRL_KEYS = new Set(['k', 'o', 'n', 'j', '/', '\\']);

/**
 * Maps a DOM keyboard event to a key string for `vim.feed`, returning `null` if the event
 * should NOT be intercepted by the Vim engine (pure modifiers, global app shortcuts, or normal
 * character typing while in Insert mode).
 */
export function mapKeyboardEventToVimKey(
  event: ReactKeyboardEvent<HTMLTextAreaElement>,
  currentMode: string,
): string | null {
  if (IGNORED_MODIFIER_KEYS.has(event.key)) {
    return null;
  }

  const lower = event.key.toLowerCase();
  if (event.metaKey) {
    return null;
  }
  // (AltGr is Control and Alt on Windows: the `\` it types on a German keyboard is no shortcut.)
  if (event.ctrlKey && GLOBAL_APP_CTRL_KEYS.has(lower) && !isPrintableSplitKey(event)) {
    return null;
  }

  // In Insert mode, let native typing flow smoothly and only route Escape / Ctrl+[ through Vim.
  if (currentMode === 'insert') {
    if (event.key === 'Escape') {
      return 'Escape';
    }
    if (event.ctrlKey && event.key === '[') {
      return 'Escape';
    }
    return null;
  }

  return event.key;
}
