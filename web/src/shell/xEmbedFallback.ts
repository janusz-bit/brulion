import { isSafeExternalUrl } from '@/rpc/nativeBridge';
import type { RichXEmbedBlock, RichXEmbedRun } from '@/rpc/protocol';

export interface ParsedXPostUrl {
  statusId: string;
  authorHandle?: string;
  canonicalUrl: string;
}

const MAX_OPEN_TAG_BYTES = 4096;
const MAX_EMBED_BYTES = 65_536;

const X_ALLOWED_HOSTS = new Set([
  'x.com',
  'www.x.com',
  'mobile.x.com',
  'twitter.com',
  'www.twitter.com',
  'mobile.twitter.com',
  'm.twitter.com',
  'fxtwitter.com',
  'vxtwitter.com',
  'fixupx.com',
]);

const X_ALLOWED_SUBPATHS = new Set([
  'photo',
  'video',
  'history',
  'analytics',
  'quotes',
  'retweets',
  'likes',
]);

const X_WIDGET_SCRIPT_SRCS = new Set([
  'https://platform.x.com/widgets.js',
  'http://platform.x.com/widgets.js',
  '//platform.x.com/widgets.js',
  'https://platform.twitter.com/widgets.js',
  'http://platform.twitter.com/widgets.js',
  '//platform.twitter.com/widgets.js',
]);

const NAMED_HTML_ENTITIES: Record<string, string> = {
  amp: '&',
  lt: '<',
  gt: '>',
  quot: '"',
  apos: "'",
  nbsp: '\u00a0',
  mdash: '\u2014',
  ndash: '\u2013',
  hellip: '\u2026',
  lsquo: '\u2018',
  rsquo: '\u2019',
  ldquo: '\u201c',
  rdquo: '\u201d',
  laquo: '\u00ab',
  raquo: '\u00bb',
  copy: '\u00a9',
  middot: '\u00b7',
};

const HANDLE_RE = /^[A-Za-z0-9_]{1,32}$/;
const STATUS_ID_RE = /^[0-9]{1,25}$/;
const LANG_RE = /^[A-Za-z0-9_-]{1,16}$/;

function stripAsciiPrefixIgnoreCase(s: string, prefix: string): string | null {
  if (s.length < prefix.length) return null;
  if (s.slice(0, prefix.length).toLowerCase() === prefix.toLowerCase()) {
    return s.slice(prefix.length);
  }
  return null;
}

function trimUpTo3Spaces(s: string): string {
  let i = 0;
  while (i < 3 && i < s.length && s.charCodeAt(i) === 0x20) {
    i += 1;
  }
  return s.slice(i);
}

/**
 * Parses an X / Twitter post status URL into its status ID, optional handle, and canonical
 * `https://x.com/...` URL. Returns `null` for non-status URLs or disallowed hosts/schemes.
 *
 * Parity with `rust/crates/brulion-markdown/src/xembed.rs::parse_x_post_url`:
 * - Only accepts raw `http://` or `https://` URLs (angle-bracket `<url>` syntax is stripped only
 *   in Markdown image destinations, not on raw URLs).
 * - Rejects authority with `@` credentials or `:port`.
 * - Enforces max 25 ASCII digits on `statusId` and whitelists subpaths after `/status/<id>`.
 */
export function parseXPostUrl(rawUrl: string): ParsedXPostUrl | null {
  const trimmed = rawUrl.trim();
  const rest =
    stripAsciiPrefixIgnoreCase(trimmed, 'https://') ??
    stripAsciiPrefixIgnoreCase(trimmed, 'http://');
  if (rest === null) return null;

  const slash = rest.indexOf('/');
  if (slash <= 0) return null;

  const authority = rest.slice(0, slash);
  // Reject credentials (`user@host`) or explicit `:port` in authority.
  if (authority.includes('@') || authority.includes(':')) {
    return null;
  }
  const host = authority.toLowerCase();
  if (!X_ALLOWED_HOSTS.has(host)) {
    return null;
  }

  const pathAndMore = rest.slice(slash + 1);
  let pathEnd = pathAndMore.length;
  const qIdx = pathAndMore.indexOf('?');
  const hIdx = pathAndMore.indexOf('#');
  if (qIdx >= 0 && qIdx < pathEnd) pathEnd = qIdx;
  if (hIdx >= 0 && hIdx < pathEnd) pathEnd = hIdx;

  const path = pathAndMore.slice(0, pathEnd).replace(/\/+$/, '');
  const segments = path.split('/').filter((s) => s.length > 0);

  let authorHandle: string | undefined;
  let idRaw: string | undefined;
  let tailStart = 0;

  if (
    segments.length >= 3 &&
    segments[0]!.toLowerCase() !== 'i' &&
    (segments[1]!.toLowerCase() === 'status' || segments[1]!.toLowerCase() === 'statuses')
  ) {
    if (!HANDLE_RE.test(segments[0]!)) return null;
    authorHandle = segments[0]!;
    idRaw = segments[2]!;
    tailStart = 3;
  } else if (
    segments.length >= 3 &&
    segments[0]!.toLowerCase() === 'i' &&
    (segments[1]!.toLowerCase() === 'status' || segments[1]!.toLowerCase() === 'statuses')
  ) {
    idRaw = segments[2]!;
    tailStart = 3;
  } else if (
    segments.length >= 4 &&
    segments[0]!.toLowerCase() === 'i' &&
    segments[1]!.toLowerCase() === 'web' &&
    (segments[2]!.toLowerCase() === 'status' || segments[2]!.toLowerCase() === 'statuses')
  ) {
    idRaw = segments[3]!;
    tailStart = 4;
  } else {
    return null;
  }

  if (!idRaw || !STATUS_ID_RE.test(idRaw)) {
    return null;
  }

  const nextSeg = segments[tailStart];
  if (nextSeg !== undefined && !X_ALLOWED_SUBPATHS.has(nextSeg.toLowerCase())) {
    return null;
  }

  const canonicalUrl = authorHandle
    ? `https://x.com/${authorHandle}/status/${idRaw}`
    : `https://x.com/i/status/${idRaw}`;

  return {
    statusId: idRaw,
    ...(authorHandle ? { authorHandle } : {}),
    canonicalUrl,
  };
}

/** Returns `true` when `rawUrl` points to a specific X / Twitter post status URL. */
export function isXPostStatusUrl(rawUrl: string): boolean {
  return parseXPostUrl(rawUrl) !== null;
}

function readTagAttributes(rawAttrs: string): Map<string, string> {
  const attrs = new Map<string, string>();
  const re = /([A-Za-z_:][A-Za-z0-9_.:-]*)(?:\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'=<>`]+)))?/g;
  let m: RegExpExecArray | null;
  while ((m = re.exec(rawAttrs)) !== null) {
    const key = m[1]!.toLowerCase();
    const val = m[2] ?? m[3] ?? m[4] ?? '';
    if (!attrs.has(key)) {
      attrs.set(key, decodeHtmlEntities(val));
    }
  }
  return attrs;
}

function hasXEmbedClass(attrs: Map<string, string>): boolean {
  const cls = attrs.get('class') ?? '';
  return cls.split(/\s+/).some((token) => {
    const lower = token.toLowerCase();
    return lower === 'twitter-tweet' || lower === 'twitter-video';
  });
}

/**
 * Matches a single opening HTML tag at the start of `s` (respecting quoted attribute values that
 * may contain `>`). Returns parsed attributes and the character index immediately after `>`.
 */
function parseOpeningTagAtStart(
  s: string,
  tagName: string,
): { attrs: Map<string, string>; end: number } | null {
  if (!s.startsWith('<')) return null;
  const afterName = stripAsciiPrefixIgnoreCase(s.slice(1), tagName);
  if (afterName === null || afterName.length === 0) return null;
  const nextCh = afterName[0]!;
  if (!/[\s>/]/.test(nextCh)) return null;

  const limit = Math.min(afterName.length, MAX_OPEN_TAG_BYTES);
  let quote: string | null = null;
  for (let i = 0; i < limit; i += 1) {
    const ch = afterName[i]!;
    if (quote !== null) {
      if (ch === quote) quote = null;
    } else if (ch === '"' || ch === "'") {
      quote = ch;
    } else if (ch === '>') {
      const rawAttrs = afterName.slice(0, i).replace(/\/$/, '');
      const totalConsumed = 1 + tagName.length + i + 1;
      return { attrs: readTagAttributes(rawAttrs), end: totalConsumed };
    }
  }
  return null;
}

/** Returns `true` when a line opens an official X / Twitter embed blockquote. */
export function isXEmbedBlockquoteOpen(line: string): boolean {
  const trimmed = trimUpTo3Spaces(line);
  const open = parseOpeningTagAtStart(trimmed, 'blockquote');
  return open !== null && hasXEmbedClass(open.attrs);
}

/** Returns `true` when a line is the companion X `widgets.js` script tag and nothing else. */
export function isXWidgetsScriptLine(line: string): boolean {
  const trimmed = line.trim();
  if (!trimmed || trimmed.length > MAX_OPEN_TAG_BYTES) return false;
  const open = parseOpeningTagAtStart(trimmed, 'script');
  if (!open) return false;
  const src = (open.attrs.get('src') ?? '').trim();
  if (!src) return false;
  if (!X_WIDGET_SCRIPT_SRCS.has(decodeHtmlEntities(src).trim().toLowerCase())) {
    return false;
  }
  const rest = trimmed.slice(open.end).trimStart();
  return /^<\/script\s*>$/i.test(rest);
}

/**
 * Decodes the exact 17 named HTML entities and valid numeric character references matching
 * `rust/crates/brulion-markdown/src/xembed.rs::decode_html_entities`.
 * Invalid code points (`0`, UTF-16 surrogates `0xD800..=0xDFFF`, `> 0x10FFFF`, or overlong
 * entities > 15 chars) are preserved verbatim.
 */
export function decodeHtmlEntities(input: string): string {
  if (!input.includes('&')) return input;
  let out = '';
  let cursor = 0;
  while (cursor < input.length) {
    const amp = input.indexOf('&', cursor);
    if (amp < 0) {
      out += input.slice(cursor);
      break;
    }
    out += input.slice(cursor, amp);
    const afterStart = amp + 1;
    const maxScan = Math.min(input.length, afterStart + 16);
    const semi = input.indexOf(';', afterStart);
    if (semi >= afterStart && semi < maxScan) {
      const entity = input.slice(afterStart, semi);
      const decoded = decodeSingleEntity(entity);
      if (decoded !== null) {
        out += decoded;
        cursor = semi + 1;
        continue;
      }
    }
    out += '&';
    cursor = afterStart;
  }
  return out;
}

function decodeSingleEntity(entity: string): string | null {
  if (entity.startsWith('#')) {
    const num = entity.slice(1);
    let code = Number.NaN;
    if (num.startsWith('x') || num.startsWith('X')) {
      const hex = num.slice(1);
      if (/^[0-9a-fA-F]+$/.test(hex)) {
        code = Number.parseInt(hex, 16);
      }
    } else if (/^[0-9]+$/.test(num)) {
      code = Number.parseInt(num, 10);
    }
    if (
      Number.isFinite(code) &&
      code > 0 &&
      code <= 0x10ffff &&
      !(code >= 0xd800 && code <= 0xdfff)
    ) {
      return String.fromCodePoint(code);
    }
    return null;
  }
  return Object.prototype.hasOwnProperty.call(NAMED_HTML_ENTITIES, entity)
    ? NAMED_HTML_ENTITIES[entity]!
    : null;
}

function sanitizeLang(raw: string | undefined): string | undefined {
  if (!raw) return undefined;
  const t = raw.trim();
  return LANG_RE.test(t) ? t : undefined;
}

function sanitizeDir(raw: string | undefined): string | undefined {
  if (!raw) return undefined;
  const low = raw.trim().toLowerCase();
  return low === 'ltr' || low === 'rtl' || low === 'auto' ? low : undefined;
}

function cleanDateLabel(label: string): string | undefined {
  const t = label.trim();
  if (!t || parseXPostUrl(t) !== null) return undefined;
  return t;
}

/**
 * Parses `"— Michael Helcig (@mhelcig)"` -> `{ authorName: "Michael Helcig", authorHandle: "mhelcig" }`
 * and standalone `"— @mhelcig"` -> `{ authorHandle: "mhelcig" }`, matching `xembed.rs::parse_attribution`.
 */
function parseAttribution(raw: string): { authorName?: string; authorHandle?: string } {
  let s = raw.trim();
  while (s.length > 0) {
    if (s.startsWith('\u2014') || s.startsWith('\u2013')) {
      s = s.slice(1).trimStart();
    } else if (s.startsWith('--')) {
      s = s.slice(2).trimStart();
    } else if (s.startsWith('-')) {
      s = s.slice(1).trimStart();
    } else {
      break;
    }
  }
  if (!s) return {};

  // Trailing `(@handle)` (last occurrence, so names containing parentheses keep working)
  const open = s.lastIndexOf('(@');
  if (open >= 0) {
    const after = s.slice(open + 2);
    const close = after.indexOf(')');
    if (close >= 0) {
      const candidate = after.slice(0, close).trim();
      if (HANDLE_RE.test(candidate)) {
        const namePart = s.slice(0, open).trim();
        return {
          ...(namePart ? { authorName: namePart } : {}),
          authorHandle: candidate,
        };
      }
    }
  }

  // Standalone `@handle`
  if (s.startsWith('@')) {
    const stripped = s.slice(1);
    if (HANDLE_RE.test(stripped)) {
      return { authorHandle: stripped };
    }
  }

  return { authorName: s };
}

function pushText(runs: RichXEmbedRun[], text: string): void {
  if (!text) return;
  const prev = runs[runs.length - 1];
  if (prev && prev.kind === 'text') {
    prev.text += text;
  } else {
    runs.push({ kind: 'text', text });
  }
}

function pushBreak(runs: RichXEmbedRun[]): void {
  if (runs.length > 0 && runs[runs.length - 1]!.kind !== 'break') {
    runs.push({ kind: 'break' });
  }
}

function trimRuns(runs: RichXEmbedRun[]): RichXEmbedRun[] {
  while (runs.length > 0 && runs[0]!.kind === 'break') {
    runs.shift();
  }
  while (runs.length > 0 && runs[runs.length - 1]!.kind === 'break') {
    runs.pop();
  }
  const first = runs[0];
  if (first && first.kind === 'text') {
    first.text = first.text.trimStart();
    if (!first.text) runs.shift();
  }
  const last = runs[runs.length - 1];
  if (last && last.kind === 'text') {
    last.text = last.text.trimEnd();
    if (!last.text) runs.pop();
  }
  return runs;
}

function countChar(s: string, ch: string): number {
  let n = 0;
  for (let i = 0; i < s.length; i += 1) {
    if (s[i] === ch) n += 1;
  }
  return n;
}

function stripTrailingUrlPunct(url: string): { clean: string; trailingLen: number } {
  let clean = url;
  while (clean.length > 0) {
    const last = clean[clean.length - 1]!;
    let drop = false;
    if (
      last === '.' ||
      last === ',' ||
      last === ';' ||
      last === ':' ||
      last === '!' ||
      last === '?'
    ) {
      drop = true;
    } else if (last === ')') {
      drop = countChar(clean, ')') > countChar(clean, '(');
    } else if (last === ']') {
      drop = countChar(clean, ']') > countChar(clean, '[');
    }
    if (drop) {
      clean = clean.slice(0, -1);
    } else {
      break;
    }
  }
  return { clean, trailingLen: url.length - clean.length };
}

function isAlphanumericChar(ch: string): boolean {
  return /[\p{L}\p{N}]/u.test(ch);
}

function pushLineWithAutolinks(runs: RichXEmbedRun[], line: string): void {
  let cursor = 0;
  while (cursor < line.length) {
    const rest = line.slice(cursor);
    const restLower = rest.toLowerCase();
    const nextHttps = restLower.indexOf('https://');
    const nextHttp = restLower.indexOf('http://');
    let rel = -1;
    if (nextHttps >= 0 && nextHttp >= 0) {
      rel = Math.min(nextHttps, nextHttp);
    } else if (nextHttps >= 0) {
      rel = nextHttps;
    } else if (nextHttp >= 0) {
      rel = nextHttp;
    }
    if (rel < 0) {
      pushText(runs, rest);
      break;
    }

    const urlStart = cursor + rel;
    if (urlStart > cursor) {
      const prevChars = Array.from(line.slice(0, urlStart));
      const prev = prevChars[prevChars.length - 1];
      if (prev && isAlphanumericChar(prev)) {
        const advance = urlStart + 4;
        pushText(runs, line.slice(cursor, advance));
        cursor = advance;
        continue;
      }
      pushText(runs, line.slice(cursor, urlStart));
    }

    const afterStart = line.slice(urlStart);
    const stopMatch = /[\s<>"']/.exec(afterStart);
    const rawEnd = stopMatch ? stopMatch.index : afterStart.length;
    const candidate = afterStart.slice(0, rawEnd);
    const { clean, trailingLen } = stripTrailingUrlPunct(candidate);
    if (isSafeExternalUrl(clean) && clean.length > 'https://'.length) {
      runs.push({ kind: 'link', label: clean, href: clean });
      if (trailingLen > 0) {
        pushText(runs, candidate.slice(candidate.length - trailingLen));
      }
    } else {
      pushText(runs, candidate);
    }
    cursor = urlStart + rawEnd;
  }
}

function pushDecodedTextWithAutolinks(runs: RichXEmbedRun[], raw: string): void {
  const decoded = decodeHtmlEntities(raw);
  const lines = decoded.split('\n');
  for (let i = 0; i < lines.length; i += 1) {
    if (i > 0) {
      pushBreak(runs);
    }
    pushLineWithAutolinks(runs, lines[i]!);
  }
}

function findClosingTag(html: string, from: number, tagName: string): { start: number; end: number } | null {
  const re = new RegExp(`</${tagName}\\s*>`, 'gi');
  re.lastIndex = from;
  const m = re.exec(html);
  if (!m) return null;
  return { start: m.index, end: m.index + m[0]!.length };
}

function matchAnyTagAt(s: string, pos: number): number | null {
  if (s.startsWith('<!--', pos)) {
    const end = s.indexOf('-->', pos + 4);
    return end >= 0 ? end + 3 - pos : null;
  }
  if (s[pos] !== '<') return null;
  let i = pos + 1;
  if (s[i] === '/') i += 1;
  if (i >= s.length || !/[A-Za-z]/.test(s[i]!)) return null;
  const limit = Math.min(s.length, pos + MAX_OPEN_TAG_BYTES);
  let quote: string | null = null;
  while (i < limit) {
    const ch = s[i]!;
    if (quote !== null) {
      if (ch === quote) quote = null;
    } else if (ch === '"' || ch === "'") {
      quote = ch;
    } else if (ch === '>') {
      return i + 1 - pos;
    }
    i += 1;
  }
  return null;
}

function stripTagsAndDecode(html: string): string {
  let raw = '';
  let i = 0;
  while (i < html.length) {
    if (html[i] === '<') {
      const tagLen = matchAnyTagAt(html, i);
      if (tagLen !== null) {
        i += tagLen;
        continue;
      }
    }
    raw += html[i]!;
    i += 1;
  }
  return decodeHtmlEntities(raw);
}

function tokenizeInlineHtml(html: string): RichXEmbedRun[] {
  const runs: RichXEmbedRun[] = [];
  let i = 0;
  let textStart = 0;

  while (i < html.length) {
    if (html[i] !== '<') {
      i += 1;
      continue;
    }
    if (i > textStart) {
      pushDecodedTextWithAutolinks(runs, html.slice(textStart, i));
    }

    const slice = html.slice(i);
    // `<br>` / `<br/>` / `<br />`
    const brMatch = /^<br\s*\/?>/i.exec(slice);
    if (brMatch) {
      pushBreak(runs);
      i += brMatch[0]!.length;
      textStart = i;
      continue;
    }

    // `<script>` / `<style>`: skip element + body completely
    const scriptOpen = parseOpeningTagAtStart(slice, 'script');
    if (scriptOpen) {
      const close = findClosingTag(html, i + scriptOpen.end, 'script');
      i = close ? close.end : html.length;
      textStart = i;
      continue;
    }
    const styleOpen = parseOpeningTagAtStart(slice, 'style');
    if (styleOpen) {
      const close = findClosingTag(html, i + styleOpen.end, 'style');
      i = close ? close.end : html.length;
      textStart = i;
      continue;
    }

    // `<a ...>label</a>`
    const aOpen = parseOpeningTagAtStart(slice, 'a');
    if (aOpen) {
      const close = findClosingTag(html, i + aOpen.end, 'a');
      if (close) {
        const rawLabel = stripTagsAndDecode(html.slice(i + aOpen.end, close.start));
        const href = (aOpen.attrs.get('href') ?? '').trim();
        const label = rawLabel.trim().length > 0 ? rawLabel : href;
        if (href && isSafeExternalUrl(href) && label.length > 0) {
          runs.push({ kind: 'link', label, href });
        } else if (label.length > 0) {
          pushText(runs, label);
        }
        i = close.end;
        textStart = i;
        continue;
      }
    }

    // Strip any other HTML tag while keeping inner text
    const tagLen = matchAnyTagAt(html, i);
    if (tagLen !== null) {
      i += tagLen;
      textStart = i;
      continue;
    }

    // Literal `<`
    textStart = i;
    i += 1;
  }

  if (textStart < html.length) {
    pushDecodedTextWithAutolinks(runs, html.slice(textStart));
  }

  return trimRuns(runs);
}

function parseParagraphRuns(innerHtml: string): RichXEmbedRun[][] {
  const normalized = innerHtml.replace(/\r\n?/g, '\n');
  const chunks: string[] = [];
  let current = '';
  for (const line of normalized.split('\n')) {
    if (line.trim().length === 0) {
      if (current.trim().length > 0) {
        chunks.push(current);
        current = '';
      }
    } else {
      if (current.length > 0) current += '\n';
      current += line;
    }
  }
  if (current.trim().length > 0) {
    chunks.push(current);
  }

  const paragraphs: RichXEmbedRun[][] = [];
  for (const chunk of chunks) {
    const runs = tokenizeInlineHtml(chunk);
    if (runs.length > 0) {
      paragraphs.push(runs);
    }
  }
  return paragraphs;
}

function findNextOpeningTag(
  html: string,
  from: number,
  tagName: string,
): { start: number; attrs: Map<string, string>; bodyStart: number } | null {
  let cursor = from;
  while (cursor < html.length) {
    const lt = html.indexOf('<', cursor);
    if (lt < 0) return null;
    const parsed = parseOpeningTagAtStart(html.slice(lt), tagName);
    if (parsed) {
      return { start: lt, attrs: parsed.attrs, bodyStart: lt + parsed.end };
    }
    cursor = lt + 1;
  }
  return null;
}

interface AnchorHit {
  start: number;
  href: string;
  label: string;
}

function collectAnchorLinks(html: string): AnchorHit[] {
  const out: AnchorHit[] = [];
  let cursor = 0;
  while (cursor < html.length) {
    const open = findNextOpeningTag(html, cursor, 'a');
    if (!open) break;
    const close = findClosingTag(html, open.bodyStart, 'a');
    if (!close) {
      cursor = open.bodyStart;
      continue;
    }
    const href = (open.attrs.get('href') ?? '').trim();
    const label = stripTagsAndDecode(html.slice(open.bodyStart, close.start));
    out.push({ start: open.start, href, label });
    cursor = close.end;
  }
  return out;
}

function parseHtmlEmbedFallback(trimmed: string, index: number): RichXEmbedBlock | null {
  if (!trimmed || trimmed.length > MAX_EMBED_BYTES) return null;

  const bqOpen = parseOpeningTagAtStart(trimmed, 'blockquote');
  if (!bqOpen || !hasXEmbedClass(bqOpen.attrs)) return null;

  const closeBq = findClosingTag(trimmed, bqOpen.end, 'blockquote');
  if (!closeBq) return null;

  const trailing = trimmed.slice(closeBq.end).trim();
  if (trailing && !isXWidgetsScriptLine(trailing)) {
    return null;
  }

  const bqAttrs = bqOpen.attrs;
  const inner = trimmed.slice(bqOpen.end, closeBq.start);

  const themeRaw = bqAttrs.get('data-theme')?.trim().toLowerCase();
  const themeHint = themeRaw === 'dark' || themeRaw === 'light' ? themeRaw : undefined;
  const hideThread =
    bqAttrs.get('data-conversation')?.trim().toLowerCase() === 'none' ? true : undefined;
  const hideCards =
    bqAttrs.get('data-cards')?.trim().toLowerCase() === 'hidden' ? true : undefined;
  let lang = sanitizeLang(bqAttrs.get('data-lang'));
  let dir: string | undefined;

  // Iterate ALL `<p ...>...</p>` blocks and collect everything outside `<p>` as `tailHtml`.
  const paragraphs: RichXEmbedRun[][] = [];
  let tailHtml = '';
  let cursor = 0;
  while (cursor < inner.length) {
    const pOpen = findNextOpeningTag(inner, cursor, 'p');
    if (!pOpen) {
      tailHtml += inner.slice(cursor);
      break;
    }
    tailHtml += inner.slice(cursor, pOpen.start);
    if (!lang) {
      lang = sanitizeLang(pOpen.attrs.get('lang'));
    }
    if (!dir) {
      dir = sanitizeDir(pOpen.attrs.get('dir'));
    }
    const pClose = findClosingTag(inner, pOpen.bodyStart, 'p');
    const pBody = inner.slice(pOpen.bodyStart, pClose ? pClose.start : inner.length);
    paragraphs.push(...parseParagraphRuns(pBody));
    cursor = pClose ? pClose.end : inner.length;
  }

  // Locate canonical status link (prefer last matching link in `tailHtml`, fallback to all of `inner`)
  const tailLinks = collectAnchorLinks(tailHtml);
  let matchedLink: { parsed: ParsedXPostUrl; label: string; start: number } | undefined;
  for (let i = tailLinks.length - 1; i >= 0; i -= 1) {
    const link = tailLinks[i]!;
    const parsed = parseXPostUrl(link.href);
    if (parsed) {
      matchedLink = { parsed, label: link.label, start: link.start };
      break;
    }
  }

  let statusParsed: ParsedXPostUrl | undefined;
  let dateLabel: string | undefined;
  let attributionPrefix = '';

  if (matchedLink) {
    statusParsed = matchedLink.parsed;
    dateLabel = cleanDateLabel(matchedLink.label);
    attributionPrefix = stripTagsAndDecode(tailHtml.slice(0, matchedLink.start));
  } else {
    const allLinks = collectAnchorLinks(inner);
    for (let i = allLinks.length - 1; i >= 0; i -= 1) {
      const link = allLinks[i]!;
      const parsed = parseXPostUrl(link.href);
      if (parsed) {
        statusParsed = parsed;
        dateLabel = cleanDateLabel(link.label);
        break;
      }
    }
    if (!statusParsed) return null;
    attributionPrefix = stripTagsAndDecode(tailHtml);
  }

  const { authorName, authorHandle: parsedHandle } = parseAttribution(attributionPrefix);
  const authorHandle = parsedHandle ?? statusParsed.authorHandle;

  return {
    index,
    startLine: 0,
    source: trimmed,
    sourceKind: 'html',
    statusId: statusParsed.statusId,
    url: statusParsed.canonicalUrl,
    ...(authorName ? { authorName } : {}),
    ...(authorHandle ? { authorHandle } : {}),
    ...(dateLabel ? { dateLabel } : {}),
    ...(lang ? { lang } : {}),
    ...(dir ? { dir } : {}),
    ...(themeHint ? { themeHint } : {}),
    ...(hideCards ? { hideCards } : {}),
    ...(hideThread ? { hideThread } : {}),
    ...(paragraphs.length > 0 ? { paragraphs } : {}),
  };
}

function parsePositivePx(raw: string): number | null {
  const s = raw.trim();
  if (!s || s.length > 5 || !/^[0-9]+$/.test(s)) return null;
  const val = Number.parseInt(s, 10);
  return val >= 1 && val <= 16_384 ? val : null;
}

function parseDimToken(token: string): boolean {
  const trimmed = token.trim();
  if (parsePositivePx(trimmed) !== null) return true;
  const xIdx = trimmed.toLowerCase().indexOf('x');
  const sepIdx = xIdx >= 0 ? xIdx : trimmed.indexOf('×');
  if (sepIdx > 0) {
    const w = parsePositivePx(trimmed.slice(0, sepIdx));
    const h = parsePositivePx(trimmed.slice(sepIdx + 1));
    return w !== null && h !== null;
  }
  return false;
}

/** Strips Obsidian `|width` / `|widthxheight` sizing suffix from embed alt/caption text. */
function cleanEmbedCaption(raw: string): string | undefined {
  const trimmed = raw.trim();
  if (!trimmed) return undefined;
  if (parseDimToken(trimmed)) return undefined;
  const pipeIdx = trimmed.lastIndexOf('|');
  if (pipeIdx >= 0 && parseDimToken(trimmed.slice(pipeIdx + 1))) {
    const left = trimmed.slice(0, pipeIdx).trim();
    return left || undefined;
  }
  return trimmed;
}

function findUnescapedCloseBracket(s: string, start: number): number {
  let i = start;
  while (i < s.length) {
    const ch = s[i]!;
    if (ch === '\\') {
      i += 2;
    } else if (ch === ']') {
      return i;
    } else if (ch === '[') {
      return -1;
    } else {
      i += 1;
    }
  }
  return -1;
}

function isMdTitle(tail: string): boolean {
  return (
    tail.length >= 2 &&
    ((tail.startsWith('"') && tail.endsWith('"')) ||
      (tail.startsWith("'") && tail.endsWith("'")) ||
      (tail.startsWith('(') && tail.endsWith(')')))
  );
}

function extractMdImageUrl(dest: string): string | null {
  if (dest.startsWith('<')) {
    const end = dest.indexOf('>', 1);
    if (end < 0) return null;
    const url = dest.slice(1, end).trim();
    const tail = dest.slice(end + 1).trim();
    if (!tail || isMdTitle(tail)) {
      return url;
    }
    return null;
  }
  const wsMatch = /\s/.exec(dest);
  const split = wsMatch ? wsMatch.index : dest.length;
  const url = dest.slice(0, split);
  const tail = dest.slice(split).trim();
  if (!tail || isMdTitle(tail)) {
    return url;
  }
  return null;
}

function parseMarkdownEmbedFallback(trimmed: string, index: number): RichXEmbedBlock | null {
  if (!trimmed || trimmed.includes('\n') || trimmed.length > MAX_OPEN_TAG_BYTES) return null;

  // 1. Wiki-embed `![[https://x.com/.../status/...(|caption)]]`
  if (trimmed.startsWith('![[') && trimmed.endsWith(']]') && trimmed.length > 5) {
    const inner = trimmed.slice(3, -2);
    if (inner.includes(']]') || inner.includes('[[')) return null;
    const pipe = inner.indexOf('|');
    const rawUrl = (pipe >= 0 ? inner.slice(0, pipe) : inner).trim();
    const rawDisplay = (pipe >= 0 ? inner.slice(pipe + 1) : '').trim();
    const parsed = parseXPostUrl(rawUrl);
    if (!parsed) return null;
    const caption = cleanEmbedCaption(rawDisplay);
    return {
      index,
      startLine: 0,
      source: trimmed,
      sourceKind: 'markdownImage',
      statusId: parsed.statusId,
      url: parsed.canonicalUrl,
      ...(parsed.authorHandle ? { authorHandle: parsed.authorHandle } : {}),
      ...(caption ? { caption } : {}),
    };
  }

  // 2. Markdown image `![alt](url)`, `![alt](<url>)`, or `![alt](url "title")`
  if (!trimmed.startsWith('![') || !trimmed.endsWith(')')) return null;
  const closeBracket = findUnescapedCloseBracket(trimmed, 2);
  if (closeBracket < 0) return null;
  const alt = trimmed.slice(2, closeBracket);
  if (trimmed[closeBracket + 1] !== '(') return null;
  const destInner = trimmed.slice(closeBracket + 2, -1).trim();
  if (!destInner) return null;
  const rawUrl = extractMdImageUrl(destInner);
  if (!rawUrl) return null;
  const parsed = parseXPostUrl(rawUrl);
  if (!parsed) return null;
  const caption = cleanEmbedCaption(alt);

  return {
    index,
    startLine: 0,
    source: trimmed,
    sourceKind: 'markdownImage',
    statusId: parsed.statusId,
    url: parsed.canonicalUrl,
    ...(parsed.authorHandle ? { authorHandle: parsed.authorHandle } : {}),
    ...(caption ? { caption } : {}),
  };
}

/**
 * Parses either an official X HTML embed (`<blockquote class="twitter-tweet">...` + optional
 * `widgets.js`) or an Obsidian-style standalone X embed (`![](https://x.com/...)` /
 * `![[https://x.com/...]]`) into a `RichXEmbedBlock` without executing HTML or touching the network.
 */
export function parseXEmbedFallback(rawText: string, index = 0): RichXEmbedBlock | null {
  const trimmed = rawText.replace(/\r\n?/g, '\n').trim();
  if (!trimmed) return null;
  if (trimmed.startsWith('<')) {
    return parseHtmlEmbedFallback(trimmed, index);
  }
  if (trimmed.startsWith('![')) {
    return parseMarkdownEmbedFallback(trimmed, index);
  }
  return null;
}

/**
 * Sanitizes an X widget `embedId` to match `platform.twitter.com/embed/Tweet.html`'s
 * strict `/^[a-zA-Z0-9-]+$/` validator (no underscores — React 19 `useId()` emits `_r_0_`,
 * which otherwise causes `Tweet.html` to fall back to `"embed-0"` and breaks `id`-based
 * resize matching).
 */
export function sanitizeXWidgetEmbedId(rawEmbedId: string, statusId: string): string {
  const cleaned = rawEmbedId
    .replace(/[^A-Za-z0-9-]+/g, '-')
    .replace(/-{2,}/g, '-')
    .replace(/^-+|-+$/g, '');
  if (cleaned) return cleaned;
  const cleanStatus = statusId.replace(/[^0-9]+/g, '') || '0';
  return `brulion-x-${cleanStatus}`;
}

/** Builds a clean `https://platform.twitter.com/embed/Tweet.html` URL for the opt-in live iframe. */
export function buildXWidgetIframeUrl(
  embed: RichXEmbedBlock,
  options: { dark: boolean; language: string; embedId: string },
): string {
  const embedId = sanitizeXWidgetEmbedId(options.embedId, embed.statusId);
  const params = new URLSearchParams({
    dnt: 'true',
    embedId,
    frame: 'false',
    hideCard: embed.hideCards ? 'true' : 'false',
    hideThread: embed.hideThread ? 'true' : 'false',
    id: embed.statusId,
    lang: embed.lang || options.language || 'en',
    theme: options.dark ? 'dark' : 'light',
  });
  return `https://platform.twitter.com/embed/Tweet.html?${params.toString()}`;
}

/** Extracts a 1-2 character monogram for the offline author avatar circle. */
export function extractAuthorMonogram(authorName?: string, authorHandle?: string): string {
  const name = (authorName ?? '').trim();
  if (name) {
    const words = name.split(/\s+/).filter(Boolean);
    const firstChar = (w: string) => Array.from(w)[0]?.toUpperCase() ?? '';
    if (words.length >= 2) {
      return `${firstChar(words[0]!)}${firstChar(words[words.length - 1]!)}`;
    }
    const chars = Array.from(words[0] ?? '');
    return chars.slice(0, 2).join('').toUpperCase() || 'X';
  }
  const handle = (authorHandle ?? '').replace(/^@/, '').trim();
  if (handle) {
    return Array.from(handle)[0]?.toUpperCase() ?? 'X';
  }
  return 'X';
}

function escapeXMarkdownAlt(text: string): string {
  return text.replace(/[\r\n]+/g, ' ').replace(/([[\]])/g, '\\$1').trim();
}

/**
 * Converts user input from the `/x` slash picker (an X/Twitter status URL, an Obsidian
 * `![](https://x.com/...)` embed, or a pasted official `<blockquote class="twitter-tweet">` HTML
 * snippet) + optional caption into clean, validated Markdown/HTML to insert into the note.
 */
export function buildXEmbedMarkdownSnippet(
  rawInput: string,
  customCaption?: string,
): { markdown: string; embed: RichXEmbedBlock } | null {
  const trimmed = rawInput.replace(/\r\n?/g, '\n').trim();
  if (!trimmed) return null;

  // 1. Official HTML embed snippet (`<blockquote class="twitter-tweet">...`) — preserve the
  //    verified blockquote verbatim (stripping any companion widgets.js `<script>` tag) so
  //    offline post text, author attribution, and links stay in the note without script clutter.
  if (trimmed.startsWith('<')) {
    const htmlEmbed = parseXEmbedFallback(trimmed, 0);
    if (!htmlEmbed || htmlEmbed.sourceKind !== 'html') return null;
    const bqOpen = parseOpeningTagAtStart(trimmed, 'blockquote');
    const closeBq = bqOpen ? findClosingTag(trimmed, bqOpen.end, 'blockquote') : null;
    const cleanHtml = closeBq ? trimmed.slice(0, closeBq.end) : htmlEmbed.source;
    const cleanEmbed = parseXEmbedFallback(cleanHtml, 0) ?? htmlEmbed;
    return { markdown: cleanHtml, embed: cleanEmbed };
  }

  // 2. Direct URL or existing Obsidian embed syntax
  let parsed = parseXPostUrl(trimmed);
  let fallbackCaption: string | undefined;
  if (!parsed) {
    const mdEmbed = parseXEmbedFallback(trimmed, 0);
    if (!mdEmbed) return null;
    parsed = parseXPostUrl(mdEmbed.url);
    if (!parsed) return null;
    fallbackCaption = mdEmbed.caption;
  }

  const cleanedCustom = (customCaption ?? '').replace(/[\r\n]+/g, ' ').trim();
  const finalCaption = cleanedCustom || fallbackCaption;
  const alt = finalCaption ? escapeXMarkdownAlt(finalCaption) : '';
  const markdown = `![${alt}](${parsed.canonicalUrl})`;
  const embed = parseXEmbedFallback(markdown, 0);
  if (!embed) return null;
  return { markdown, embed };
}
