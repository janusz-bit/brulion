/**
 * "@" and a path in a message to an agent (docs/CODE-FILES.md "@-mentions"). The rules are those of
 * `brulion-codefiles` (`mention_at`, `with_mention`, `mentioned_paths`), which reads the message
 * when it is sent; they are here too because the field asks them at every key.
 */

/** The "@" being written at the caret: where it stands and what follows it so far. */
export interface FileMentionAt {
  start: number;
  query: string;
}

/** One UTF-16 unit a plain path is made of (half of an emoji is none). */
function isPathUnit(unit: string): boolean {
  return /^[\p{L}\p{N}\p{M}\-_./+~]$/u.test(unit);
}

export function fileMentionAt(text: string, caret: number): FileMentionAt | null {
  let from = caret;
  while (from > 0 && isPathUnit(text[from - 1]!)) from -= 1;
  const start = from - 1;
  if (start < 0 || text[start] !== '@') return null;
  if (start > 0 && !/[\s([]/.test(text[start - 1]!)) return null;
  return { start, query: text.slice(from, caret) };
}

/**
 * A path as a message names it: `@src/main.rs`, a folder with "/" after it, and in quotes when it
 * holds a space or another character that would end it (`@"docs/a b.md"`).
 */
export function fileMentionToken(path: string, isFolder = false): string {
  const full = isFolder ? `${path}/` : path;
  const plain = full.split('').every(isPathUnit) && !full.endsWith('.');
  return plain ? `@${full}` : `@"${full}"`;
}

/** `text` with the mention being written at `caret` replaced by the path and a space. */
export function insertFileMention(
  text: string,
  caret: number,
  path: string,
  isFolder: boolean,
): { text: string; caret: number } | null {
  const at = fileMentionAt(text, caret);
  if (!at) return null;
  let end = caret;
  while (end < text.length && isPathUnit(text[end]!)) end += 1;
  const token = fileMentionToken(path, isFolder);
  const rest = text.slice(end);
  return {
    text: `${text.slice(0, at.start)}${token}${rest.startsWith(' ') ? '' : ' '}${rest}`,
    caret: at.start + token.length + 1,
  };
}
