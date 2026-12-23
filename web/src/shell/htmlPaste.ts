/**
 * Rich-text paste: text copied from a browser, an office suite or a mail client arrives as
 * `text/html` beside its `text/plain`. The editor pastes the plain text at once (as a plain paste
 * would) and asks the shell (`editor.pasteHtml`, Rust's converter: links only to http, https and
 * mailto, pictures only from absolute http(s) addresses, never raw HTML) for its Markdown, which
 * then takes the plain text's place. Ctrl/Cmd+Shift+V pastes the plain text alone.
 *
 * Pure helpers here; `BlockItem` and `BlockOutliner`'s add-a-block row use them.
 */
import type { EditorPasteHtmlResult } from '@/rpc/protocol';
import { extractImageFilesFromDataTransfer } from './insertVaultImage';

/** The most HTML (and plain text) the shell converts, in UTF-8 bytes (`MAX_PASTE_HTML_BYTES`). */
export const MAX_PASTE_HTML_BYTES = 4 * 1024 * 1024;

/** How long a Ctrl/Cmd+Shift+V waits for its paste event. */
export const PLAIN_PASTE_ARM_MS = 1000;

export interface HtmlPaste {
  html: string;
  /** The clipboard's plain text, line breaks as `\n`. */
  text: string;
}

/**
 * The HTML and plain text of a paste to convert; null when the paste is not one: no clipboard
 * data, image files on it (the picture paste takes it), no `text/html`, or HTML of blanks only.
 */
export function readHtmlPaste(data: DataTransfer | null | undefined): HtmlPaste | null {
  if (!data || typeof data.getData !== 'function') return null;
  if (extractImageFilesFromDataTransfer(data).length > 0) return null;
  const html = data.getData('text/html');
  if (!html || html.trim().length === 0) return null;
  const text = data.getData('text/plain').replace(/\r\n?/g, '\n');
  return { html, text };
}

/**
 * The plain text of a paste that the editor's block rules place (`pasteMarkdown`), or null when
 * the browser's own paste does it. The paste carries no `text/html` — the clipboard of a
 * terminal, a code editor, Source mode — or the paste is a plain one (Ctrl/Cmd+Shift+V: the HTML
 * is ignored, `plain`); has no image files; and `needsBlockPaste` holds for its text: it has
 * several lines, or starts like a list item, heading, quote, fence or table. One line of
 * ordinary text goes in as a paste always did.
 *
 * Plain text is not turned into formatting (`**a**` stays as typed). Block structure is the
 * editor's, though: a list pasted as it stands into a list item would be written as `- - a`, and
 * read back as another list.
 */
export function readPlainBlockPaste(
  data: DataTransfer | null | undefined,
  plain: boolean,
): string | null {
  const text = plainPasteText(data, plain);
  return text === null ? null : plainBlockMarkdown(text);
}

/**
 * The plain text of a paste that is the paste of plain text — no image files, and no
 * `text/html` unless it is a plain paste (`plain`) — with its line breaks as `\n`; null for none
 * or blanks only.
 */
function plainPasteText(data: DataTransfer | null | undefined, plain: boolean): string | null {
  if (!data || typeof data.getData !== 'function') return null;
  if (extractImageFilesFromDataTransfer(data).length > 0) return null;
  if (!plain && data.getData('text/html').trim().length > 0) return null;
  const text = data.getData('text/plain').replace(/\r\n?/g, '\n');
  return text.trim().length === 0 ? null : text;
}

/**
 * Whether the editor's block rules place `text` (the clipboard's plain text, line breaks as `\n`):
 * it needs them (`needsBlockPaste`) and is no larger than the shell converts. Null when the
 * browser's own paste does it.
 */
export function plainBlockMarkdown(text: string): string | null {
  if (text.trim().length === 0 || text.length > MAX_PASTE_HTML_BYTES) return null;
  return needsBlockPaste(text) ? text : null;
}

/**
 * A plain-text paste that needs the block rules but is more than the shell converts: the
 * browser's own paste takes it, and the person is told (`pasteHtmlTooLarge`).
 */
export function isTooLargePlainBlockPaste(
  data: DataTransfer | null | undefined,
  plain: boolean,
): boolean {
  const text = plainPasteText(data, plain);
  return text !== null && text.length > MAX_PASTE_HTML_BYTES && needsBlockPaste(text);
}

interface KeyLike {
  key: string;
  code?: string;
  ctrlKey: boolean;
  metaKey: boolean;
  shiftKey: boolean;
  altKey: boolean;
}

/**
 * Ctrl+Shift+V, Cmd+Shift+V or Cmd+Option+Shift+V: paste as plain text. The key is read from
 * `key` (Dvorak's Ctrl+Shift+K is no V, wherever the key sits); `code` only when `key` is no Latin
 * letter (Cyrillic and Greek layouts give "М", "Ω": the V key is meant).
 */
export function isPlainPasteKey(event: KeyLike): boolean {
  if (!event.shiftKey || !(event.ctrlKey || event.metaKey)) return false;
  // Ctrl+Alt is AltGr on Windows and Linux: a character, not a shortcut.
  if (event.altKey && !event.metaKey) return false;
  const key = event.key.toLowerCase();
  if (key === 'v') return true;
  return event.code === 'KeyV' && !/^[a-z]$/.test(key);
}

/**
 * Set by the plain-paste key, taken by the paste event that follows it. It runs out on its own,
 * so a key the engine never turned into a paste does not make a later paste plain.
 */
export class PlainPasteArm {
  private until = 0;

  constructor(private readonly now: () => number = () => Date.now()) {}

  arm(): void {
    this.until = this.now() + PLAIN_PASTE_ARM_MS;
  }

  /** Whether it is armed now (it stays armed). */
  get armed(): boolean {
    return this.until > this.now();
  }

  /** Whether it was armed; disarmed afterwards either way. */
  consume(): boolean {
    const was = this.armed;
    this.until = 0;
    return was;
  }
}

/** What came of asking the shell for a paste's Markdown. */
export type HtmlPasteAnswer =
  | { kind: 'result'; result: EditorPasteHtmlResult }
  | { kind: 'tooLarge' }
  | { kind: 'failed'; error: unknown };

/**
 * Asks `convert` (`editor.pasteHtml`) for the Markdown of a paste. More than
 * `MAX_PASTE_HTML_BYTES` UTF-16 units is never asked about: a UTF-16 length is never more than
 * the UTF-8 byte length, so nothing the shell would take is refused here.
 */
export async function requestHtmlPaste(
  convert: (html: string, text: string) => Promise<EditorPasteHtmlResult>,
  html: string,
  text: string,
): Promise<HtmlPasteAnswer> {
  if (html.length > MAX_PASTE_HTML_BYTES || text.length > MAX_PASTE_HTML_BYTES) {
    return { kind: 'tooLarge' };
  }
  try {
    const result = await convert(html, text);
    return result.outcome === 'tooLarge' ? { kind: 'tooLarge' } : { kind: 'result', result };
  } catch (error) {
    return { kind: 'failed', error };
  }
}

const BLOCK_START = /^[ \t]*(?:[-*+][ \t]|\d{1,9}[.)][ \t]|#{1,6}[ \t]|>|```|~~~|\||\$\$)/;

/**
 * Whether converted Markdown needs the editor's block rules (`pasteMarkdown`: several blocks,
 * a list item's marker) rather than going into the text as it is: more than one line, or a line
 * that starts a block. (The converter escapes text that would start one: `\- `, `2025\.`.)
 */
export function needsBlockPaste(markdown: string): boolean {
  return markdown.includes('\n') || BLOCK_START.test(markdown);
}

/**
 * How many spaces and tabs the plain text starts and ends with. HTML drops the spaces at a
 * paragraph's edges, so the Markdown lacks them: they stay around it (`a` pasted after "Notatka:"
 * as " a" stays " a"). Line breaks are not kept: they are the Markdown's to give.
 */
export function plainEdges(plain: string): { lead: number; trail: number } {
  const lead = /^[ \t]*/.exec(plain)?.[0].length ?? 0;
  if (lead === plain.length) return { lead, trail: 0 };
  const trail = /[ \t]*$/.exec(plain)?.[0].length ?? 0;
  return { lead, trail };
}
