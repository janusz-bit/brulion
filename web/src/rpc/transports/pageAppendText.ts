/**
 * The mock transport's copy of Rust's `brulion-app-shell` `page_append` module (`page.append`,
 * `page.unappend`, `page.write`'s `baseContent`), so tests in the browser see the same texts.
 */

function noteEol(content: string): string {
  const i = content.indexOf('\n');
  return i > 0 && content[i - 1] === '\r' ? '\r\n' : '\n';
}

function isEmptyBullet(line: string): boolean {
  const t = line.trim();
  return t === '-' || t === '*' || t === '+';
}

export interface AppendedText {
  content: string;
  appended: string;
  replaced: string;
}

export function appendText(content: string, text: string, blankLine: boolean): AppendedText {
  const eol = noteEol(content);
  let keep = content.trimEnd();
  if (!blankLine) {
    const lastStart = keep.lastIndexOf('\n') + 1;
    if (isEmptyBullet(keep.slice(lastStart))) keep = keep.slice(0, lastStart).trimEnd();
  }
  const body = text
    .replace(/\r\n/g, '\n')
    .replace(/[\r\n]+$/, '')
    .replace(/\n/g, eol);
  let appended = '';
  if (keep) appended += blankLine ? eol + eol : eol;
  appended += body + eol;
  return { content: keep + appended, appended, replaced: content.slice(keep.length) };
}

export function removeAppended(current: string, appended: string, replaced: string): string | null {
  if (!appended) return null;
  let at = current.lastIndexOf(appended);
  let removed = appended;
  let put = replaced;
  if (at < 0) {
    const eol = noteEol(current);
    const convert = (s: string) => s.replace(/\r\n/g, '\n').replace(/\n/g, eol);
    removed = convert(appended);
    put = convert(replaced);
    at = current.lastIndexOf(removed);
    if (at < 0) return null;
  }
  const before = current.slice(0, at);
  const after = current.slice(at + removed.length);
  if (!after) return before + put;
  const separator = removed.slice(0, removed.length - removed.replace(/^[\r\n]+/, '').length);
  return before + separator + after.replace(/^[\r\n]+/, '');
}

export function sameNoteText(a: string, b: string): boolean {
  return a === b || a.replace(/\r\n/g, '\n') === b.replace(/\r\n/g, '\n');
}
