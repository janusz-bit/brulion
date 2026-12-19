import { isSafeExternalUrl } from '@/rpc/nativeBridge';
import type { RichXEmbedBlock, RichXEmbedRun } from '@/rpc/protocol';

export interface ParsedXPostUrl {
  statusId: string;
  authorHandle?: string;
  canonicalUrl: string;
}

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

const X_WIDGET_SCRIPT_HOSTS = new Set(['platform.x.com', 'platform.twitter.com']);

const HANDLE_RE = /^[A-Za-z0-9_]{1,32}$/;
const STATUS_ID_RE = /^[0-9]{1,32}$/;

/**
 * Parses an X / Twitter post status URL into its status ID, optional handle, and canonical
 * `https://x.com/...` URL. Returns `null` for non-status URLs or disallowed hosts/schemes.
 */
export function parseXPostUrl(rawUrl: string): ParsedXPostUrl | null {
  let candidate = rawUrl.trim();
  if (candidate.startsWith('<') && candidate.endsWith('>') && candidate.length > 2) {
    candidate = candidate.slice(1, -1).trim();
  }
  if (!candidate) return null;
  let parsed: URL;
  try {
    parsed = new URL(candidate);
  } catch {
    return null;
  }
  if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') {
    return null;
  }
  const host = parsed.hostname.toLowerCase();
  if (!X_ALLOWED_HOSTS.has(host)) {
    return null;
  }
  const segments = parsed.pathname
    .split('/')
    .map((s) => s.trim())
    .filter(Boolean);

  // `/i/web/status/<id>` or `/i/status/<id>`
  if (
    segments.length >= 4 &&
    segments[0]!.toLowerCase() === 'i' &&
    segments[1]!.toLowerCase() === 'web' &&
    (segments[2]!.toLowerCase() === 'status' || segments[2]!.toLowerCase() === 'statuses') &&
    STATUS_ID_RE.test(segments[3]!)
  ) {
    const statusId = segments[3]!;
    return {
      statusId,
      canonicalUrl: `https://x.com/i/status/${statusId}`,
    };
  }
  if (
    segments.length >= 3 &&
    segments[0]!.toLowerCase() === 'i' &&
    (segments[1]!.toLowerCase() === 'status' || segments[1]!.toLowerCase() === 'statuses') &&
    STATUS_ID_RE.test(segments[2]!)
  ) {
    const statusId = segments[2]!;
    return {
      statusId,
      canonicalUrl: `https://x.com/i/status/${statusId}`,
    };
  }
  // `/<handle>/status/<id>` or `/<handle>/statuses/<id>`
  if (
    segments.length >= 3 &&
    HANDLE_RE.test(segments[0]!) &&
    (segments[1]!.toLowerCase() === 'status' || segments[1]!.toLowerCase() === 'statuses') &&
    STATUS_ID_RE.test(segments[2]!)
  ) {
    const authorHandle = segments[0]!;
    const statusId = segments[2]!;
    return {
      statusId,
      authorHandle,
      canonicalUrl: `https://x.com/${authorHandle}/status/${statusId}`,
    };
  }
  return null;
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

/** Returns `true` when a line opens an official X / Twitter embed blockquote. */
export function isXEmbedBlockquoteOpen(line: string): boolean {
  const trimmed = line.trimStart();
  const match = /^<blockquote\b([^>]*)>/i.exec(trimmed);
  if (!match) return false;
  const attrs = readTagAttributes(match[1] ?? '');
  const cls = attrs.get('class') ?? '';
  return cls
    .split(/\s+/)
    .some((token) => {
      const lower = token.toLowerCase();
      return lower === 'twitter-tweet' || lower === 'twitter-video';
    });
}

/** Returns `true` when a line is the companion X `widgets.js` script tag and nothing else. */
export function isXWidgetsScriptLine(line: string): boolean {
  const trimmed = line.trim();
  const match = /^<script\b([^>]*)>\s*<\/script>$/i.exec(trimmed);
  if (!match) return false;
  const attrs = readTagAttributes(match[1] ?? '');
  const src = (attrs.get('src') ?? '').trim();
  if (!src) return false;
  try {
    const parsed = new URL(src);
    if (parsed.protocol !== 'https:' && parsed.protocol !== 'http:') return false;
    return X_WIDGET_SCRIPT_HOSTS.has(parsed.hostname.toLowerCase()) && parsed.pathname === '/widgets.js';
  } catch {
    return false;
  }
}

export function decodeHtmlEntities(input: string): string {
  if (!input.includes('&')) return input;
  return input.replace(/&(#x[0-9a-fA-F]+|#[0-9]+|[A-Za-z]+);/g, (full, body: string) => {
    if (body.startsWith('#x') || body.startsWith('#X')) {
      const cp = Number.parseInt(body.slice(2), 16);
      if (Number.isFinite(cp) && cp > 0 && cp <= 0x10ffff && !(cp >= 0xd800 && cp <= 0xdfff)) {
        return String.fromCodePoint(cp);
      }
      return full;
    }
    if (body.startsWith('#')) {
      const cp = Number.parseInt(body.slice(1), 10);
      if (Number.isFinite(cp) && cp > 0 && cp <= 0x10ffff && !(cp >= 0xd800 && cp <= 0xdfff)) {
        return String.fromCodePoint(cp);
      }
      return full;
    }
    switch (body.toLowerCase()) {
      case 'amp':
        return '&';
      case 'lt':
        return '<';
      case 'gt':
        return '>';
      case 'quot':
        return '"';
      case 'apos':
        return "'";
      case 'nbsp':
        return '\u00a0';
      case 'mdash':
        return '—';
      case 'ndash':
        return '–';
      case 'hellip':
        return '…';
      case 'ldquo':
        return '“';
      case 'rdquo':
        return '”';
      case 'lsquo':
        return '‘';
      case 'rsquo':
        return '’';
      default:
        return full;
    }
  });
}

function pushTextWithAutolinks(runs: RichXEmbedRun[], rawText: string): void {
  if (!rawText) return;
  const urlRe = /https?:\/\/[^\s<>]+/g;
  let last = 0;
  let match: RegExpExecArray | null;
  while ((match = urlRe.exec(rawText)) !== null) {
    if (match.index > last) {
      runs.push({ kind: 'text', text: rawText.slice(last, match.index) });
    }
    let href = match[0]!;
    let trailing = '';
    while (href.length > 0 && /[.,!?;:)\]]$/.test(href)) {
      trailing = href.slice(-1) + trailing;
      href = href.slice(0, -1);
    }
    if (isSafeExternalUrl(href)) {
      runs.push({ kind: 'link', label: href, href });
    } else {
      runs.push({ kind: 'text', text: href });
    }
    if (trailing) {
      runs.push({ kind: 'text', text: trailing });
    }
    last = match.index + match[0]!.length;
  }
  if (last < rawText.length) {
    runs.push({ kind: 'text', text: rawText.slice(last) });
  }
}

function parseParagraphRuns(innerHtml: string): RichXEmbedRun[][] {
  // Strip any embedded script/style elements completely before tokenizing safe text/a/br.
  const stripped = innerHtml
    .replace(/<(script|style)\b[^>]*>[\s\S]*?<\/\1>/gi, '')
    .replace(/\r\n?/g, '\n');

  const chunks = stripped.split(/\n[ \t]*\n+/);
  const paragraphs: RichXEmbedRun[][] = [];

  for (const chunk of chunks) {
    const runs: RichXEmbedRun[] = [];
    const tokenRe = /<br\s*\/?>|<a\b([^>]*)>([\s\S]*?)<\/a>|<[^>]+>/gi;
    let cursor = 0;
    let m: RegExpExecArray | null;
    while ((m = tokenRe.exec(chunk)) !== null) {
      if (m.index > cursor) {
        const plain = decodeHtmlEntities(chunk.slice(cursor, m.index));
        pushTextWithAutolinks(runs, plain);
      }
      const tag = m[0]!;
      if (/^<br\b/i.test(tag)) {
        runs.push({ kind: 'break' });
      } else if (/^<a\b/i.test(tag)) {
        const attrs = readTagAttributes(m[1] ?? '');
        const href = (attrs.get('href') ?? '').trim();
        const label = decodeHtmlEntities((m[2] ?? '').replace(/<[^>]+>/g, '')).trim();
        if (href && isSafeExternalUrl(href)) {
          runs.push({ kind: 'link', label: label || href, href });
        } else if (label) {
          runs.push({ kind: 'text', text: label });
        }
      }
      cursor = m.index + tag.length;
    }
    if (cursor < chunk.length) {
      const plain = decodeHtmlEntities(chunk.slice(cursor));
      pushTextWithAutolinks(runs, plain);
    }
    const hasContent = runs.some(
      (r) => r.kind === 'link' || (r.kind === 'text' && r.text.trim().length > 0),
    );
    if (hasContent) {
      paragraphs.push(runs);
    }
  }
  return paragraphs;
}

function parseHtmlEmbedFallback(trimmed: string, index: number): RichXEmbedBlock | null {
  const firstLine = trimmed.split('\n')[0] ?? '';
  if (!isXEmbedBlockquoteOpen(firstLine)) return null;

  const openMatch = /^<blockquote\b([^>]*)>/i.exec(trimmed);
  if (!openMatch) return null;
  const closeIdx = trimmed.toLowerCase().indexOf('</blockquote>', openMatch[0]!.length);
  if (closeIdx < 0) return null;

  const afterClose = trimmed.slice(closeIdx + '</blockquote>'.length).trim();
  if (afterClose) {
    const trailingLines = afterClose
      .split('\n')
      .map((l) => l.trim())
      .filter(Boolean);
    if (trailingLines.some((line) => !isXWidgetsScriptLine(line))) {
      return null;
    }
  }

  const bqAttrs = readTagAttributes(openMatch[1] ?? '');
  const inner = trimmed.slice(openMatch[0]!.length, closeIdx);

  // Extract optional <p ...>...</p>
  let lang: string | undefined;
  let dir: string | undefined;
  let paragraphs: RichXEmbedRun[][] = [];
  let footer = inner;

  const pMatch = /<p\b([^>]*)>([\s\S]*?)<\/p>/i.exec(inner);
  if (pMatch) {
    const pAttrs = readTagAttributes(pMatch[1] ?? '');
    const rawLang = pAttrs.get('lang')?.trim();
    const rawDir = pAttrs.get('dir')?.trim().toLowerCase();
    if (rawLang && /^[A-Za-z0-9-]{2,16}$/.test(rawLang)) lang = rawLang;
    if (rawDir === 'ltr' || rawDir === 'rtl' || rawDir === 'auto') dir = rawDir;
    paragraphs = parseParagraphRuns(pMatch[2] ?? '');
    footer = inner.slice(pMatch.index + pMatch[0]!.length);
  }

  // Find status link (last matching X status link in footer, fallback to whole inner HTML)
  const linkRe = /<a\b([^>]*)>([\s\S]*?)<\/a>/gi;
  let statusParsed: ParsedXPostUrl | null = null;
  let dateLabel: string | undefined;
  let statusLinkStart = -1;

  for (const searchIn of [footer, inner]) {
    let lm: RegExpExecArray | null;
    linkRe.lastIndex = 0;
    while ((lm = linkRe.exec(searchIn)) !== null) {
      const attrs = readTagAttributes(lm[1] ?? '');
      const href = attrs.get('href') ?? '';
      const parsed = parseXPostUrl(href);
      if (parsed) {
        statusParsed = parsed;
        const labelText = decodeHtmlEntities((lm[2] ?? '').replace(/<[^>]+>/g, '')).trim();
        dateLabel = labelText || undefined;
        if (searchIn === footer) {
          statusLinkStart = lm.index;
        }
      }
    }
    if (statusParsed) break;
  }
  if (!statusParsed) return null;

  // Parse author name & handle from footer text before the status link: `— Michael Helcig (@mhelcig)`
  let authorName: string | undefined;
  let authorHandle: string | undefined = statusParsed.authorHandle;
  const authorRegion = (statusLinkStart >= 0 ? footer.slice(0, statusLinkStart) : footer)
    .replace(/<[^>]+>/g, ' ');
  const decodedAuthor = decodeHtmlEntities(authorRegion)
    .replace(/^[\s—–-]+/, '')
    .trim();
  if (decodedAuthor) {
    const handleMatch = /\(@([A-Za-z0-9_]{1,32})\)\s*$/.exec(decodedAuthor);
    if (handleMatch) {
      authorHandle = handleMatch[1]!;
      const namePart = decodedAuthor.slice(0, handleMatch.index).trim();
      if (namePart) authorName = namePart;
    } else {
      authorName = decodedAuthor;
    }
  }

  const themeRaw = bqAttrs.get('data-theme')?.trim().toLowerCase();
  const themeHint = themeRaw === 'dark' || themeRaw === 'light' ? themeRaw : undefined;
  const hideCards = bqAttrs.get('data-cards')?.trim().toLowerCase() === 'hidden' ? true : undefined;
  const hideThread =
    bqAttrs.get('data-conversation')?.trim().toLowerCase() === 'none' ? true : undefined;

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

function parseMarkdownEmbedFallback(trimmed: string, index: number): RichXEmbedBlock | null {
  if (trimmed.includes('\n')) return null;

  // `![caption](url)` or `![caption](<url>)`
  const mdMatch = /^!\[([^\]\n]*)\]\(\s*(?:<([^>\n]+)>|([^\s)]+))\s*\)$/.exec(trimmed);
  if (mdMatch) {
    const caption = (mdMatch[1] ?? '').trim() || undefined;
    const rawUrl = (mdMatch[2] ?? mdMatch[3] ?? '').trim();
    const parsed = parseXPostUrl(rawUrl);
    if (!parsed) return null;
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

  // `![[url]]` or `![[url|caption]]`
  const wikiMatch = /^!\[\[([^\]\n]+)\]\]$/.exec(trimmed);
  if (wikiMatch) {
    const inner = wikiMatch[1]!;
    const pipe = inner.indexOf('|');
    const rawUrl = (pipe >= 0 ? inner.slice(0, pipe) : inner).trim();
    const caption = (pipe >= 0 ? inner.slice(pipe + 1) : '').trim() || undefined;
    const parsed = parseXPostUrl(rawUrl);
    if (!parsed) return null;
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

  return null;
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

/** Builds a clean `https://platform.twitter.com/embed/Tweet.html` URL for the opt-in live iframe. */
export function buildXWidgetIframeUrl(
  embed: RichXEmbedBlock,
  options: { dark: boolean; language: string; embedId: string },
): string {
  const params = new URLSearchParams({
    dnt: 'true',
    embedId: options.embedId,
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
