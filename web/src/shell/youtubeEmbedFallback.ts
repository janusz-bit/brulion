import type { RichYouTubeEmbedBlock } from '@/rpc/protocol';
import { decodeHtmlEntities } from './xEmbedFallback';

export interface ParsedYouTubeUrl {
  videoId: string;
  startSeconds?: number;
  playlistId?: string;
  isShorts: boolean;
  canonicalUrl: string;
  embedUrl: string;
}

const MAX_OPEN_TAG_BYTES = 4096;
const MAX_EMBED_BYTES = 8192;
const MAX_START_SECONDS = 86_400;

const YT_STANDARD_HOSTS = new Set([
  'youtube.com',
  'www.youtube.com',
  'm.youtube.com',
  'music.youtube.com',
]);

const YT_NOCOOKIE_HOSTS = new Set([
  'youtube-nocookie.com',
  'www.youtube-nocookie.com',
]);

const YT_SHORT_HOSTS = new Set(['youtu.be', 'www.youtu.be']);

const VIDEO_ID_RE = /^[A-Za-z0-9_-]{11}$/;
const PLAYLIST_ID_RE = /^[A-Za-z0-9_-]{2,64}$/;

function stripAsciiPrefixIgnoreCase(s: string, prefix: string): string | null {
  if (s.length < prefix.length) return null;
  if (s.slice(0, prefix.length).toLowerCase() === prefix.toLowerCase()) {
    return s.slice(prefix.length);
  }
  return null;
}

function findQueryParam(query: string, key: string): string | undefined {
  const target = key.toLowerCase();
  for (const pair of query.split('&')) {
    const eq = pair.indexOf('=');
    if (eq <= 0) continue;
    const k = pair.slice(0, eq).toLowerCase();
    const v = pair.slice(eq + 1);
    if (k === target && v.length > 0) {
      return v;
    }
  }
  return undefined;
}

/**
 * Parses a YouTube start offset (`83`, `83s`, `1m23s`, `1h2m3s`, `1:23`, `1:02:03`) into seconds.
 * Parity with `rust/crates/brulion-markdown/src/youtubeembed.rs::parse_youtube_timestamp`.
 */
export function parseYouTubeTimestamp(raw: string): number | undefined {
  const trimmed = raw.trim();
  if (!trimmed || trimmed.length > 24) return undefined;

  const plainDigits = trimmed.endsWith('s') || trimmed.endsWith('S') ? trimmed.slice(0, -1) : trimmed;
  if (/^[0-9]+$/.test(plainDigits)) {
    const secs = Number.parseInt(plainDigits, 10);
    return Number.isFinite(secs) && secs >= 1 && secs <= MAX_START_SECONDS ? secs : undefined;
  }

  if (trimmed.includes(':')) {
    const parts = trimmed.split(':');
    if (parts.length === 2 && parts.every((p) => /^[0-9]+$/.test(p))) {
      const mins = Number.parseInt(parts[0]!, 10);
      const sec = Number.parseInt(parts[1]!, 10);
      if (sec >= 60) return undefined;
      const total = mins * 60 + sec;
      return total >= 1 && total <= MAX_START_SECONDS ? total : undefined;
    }
    if (parts.length === 3 && parts.every((p) => /^[0-9]+$/.test(p))) {
      const hrs = Number.parseInt(parts[0]!, 10);
      const mins = Number.parseInt(parts[1]!, 10);
      const sec = Number.parseInt(parts[2]!, 10);
      if (mins >= 60 || sec >= 60) return undefined;
      const total = hrs * 3600 + mins * 60 + sec;
      return total >= 1 && total <= MAX_START_SECONDS ? total : undefined;
    }
    return undefined;
  }

  let i = 0;
  let total = 0;
  let lastRank = 0;
  while (i < trimmed.length) {
    const numStart = i;
    while (i < trimmed.length && /[0-9]/.test(trimmed[i]!)) {
      i += 1;
    }
    if (i === numStart || i >= trimmed.length) return undefined;
    const val = Number.parseInt(trimmed.slice(numStart, i), 10);
    const unit = trimmed[i]!.toLowerCase();
    let rank = 0;
    let mult = 0;
    if (unit === 'h') {
      rank = 1;
      mult = 3600;
    } else if (unit === 'm') {
      rank = 2;
      mult = 60;
    } else if (unit === 's') {
      rank = 3;
      mult = 1;
    } else {
      return undefined;
    }
    if (rank <= lastRank) return undefined;
    lastRank = rank;
    total += val * mult;
    if (!Number.isFinite(total) || total > MAX_START_SECONDS) return undefined;
    i += 1;
  }
  return total >= 1 && total <= MAX_START_SECONDS ? total : undefined;
}

/** Formats a start offset in seconds as `m:ss` or `h:mm:ss`. */
export function formatYouTubeTimestamp(totalSeconds: number): string {
  const clamped = Math.max(0, Math.floor(totalSeconds));
  const hours = Math.floor(clamped / 3600);
  const minutes = Math.floor((clamped % 3600) / 60);
  const seconds = clamped % 60;
  const ss = String(seconds).padStart(2, '0');
  if (hours > 0) {
    return `${hours}:${String(minutes).padStart(2, '0')}:${ss}`;
  }
  return `${minutes}:${ss}`;
}

export function buildCanonicalYouTubeWatchUrl(
  videoId: string,
  startSeconds?: number,
  playlistId?: string,
  isShorts?: boolean,
): string {
  if (isShorts) {
    let url = `https://www.youtube.com/shorts/${videoId}`;
    const sep = '?';
    let hasQuery = false;
    if (startSeconds && startSeconds > 0) {
      url += `${sep}t=${Math.floor(startSeconds)}s`;
      hasQuery = true;
    }
    if (playlistId && PLAYLIST_ID_RE.test(playlistId)) {
      url += `${hasQuery ? '&' : '?'}list=${playlistId}`;
    }
    return url;
  }
  let url = `https://www.youtube.com/watch?v=${videoId}`;
  if (startSeconds && startSeconds > 0) {
    url += `&t=${Math.floor(startSeconds)}s`;
  }
  if (playlistId && PLAYLIST_ID_RE.test(playlistId)) {
    url += `&list=${playlistId}`;
  }
  return url;
}

export function buildYouTubeEmbedIframeUrl(
  videoId: string,
  options?: { startSeconds?: number; playlistId?: string; autoplay?: boolean },
): string {
  const params = new URLSearchParams({ rel: '0' });
  if (options?.startSeconds && options.startSeconds > 0) {
    params.set('start', String(Math.floor(options.startSeconds)));
  }
  if (options?.playlistId && PLAYLIST_ID_RE.test(options.playlistId)) {
    params.set('list', options.playlistId);
  }
  if (options?.autoplay) {
    params.set('autoplay', '1');
  }
  return `https://www.youtube-nocookie.com/embed/${videoId}?${params.toString()}`;
}

/**
 * Parses an official YouTube video URL into its validated 11-char video ID, optional start offset,
 * optional playlist ID, and canonical watch + `youtube-nocookie.com` embed URLs.
 *
 * Parity with `rust/crates/brulion-markdown/src/youtubeembed.rs::parse_youtube_url`.
 */
export function parseYouTubeUrl(rawUrl: string): ParsedYouTubeUrl | null {
  const trimmed = rawUrl.trim();
  if (!trimmed || trimmed.length > MAX_OPEN_TAG_BYTES || /\s/.test(trimmed)) return null;

  const rest =
    stripAsciiPrefixIgnoreCase(trimmed, 'https://') ??
    stripAsciiPrefixIgnoreCase(trimmed, 'http://');
  if (rest === null) return null;

  const slash = rest.indexOf('/');
  if (slash <= 0) return null;

  const authority = rest.slice(0, slash);
  if (authority.includes('@') || authority.includes(':')) return null;
  const host = authority.toLowerCase();

  const isShort = YT_SHORT_HOSTS.has(host);
  const isNocookie = YT_NOCOOKIE_HOSTS.has(host);
  const isStandard = YT_STANDARD_HOSTS.has(host);
  if (!isShort && !isNocookie && !isStandard) return null;

  const pathAndMore = rest.slice(slash + 1);
  const hashIdx = pathAndMore.indexOf('#');
  const beforeFrag = hashIdx >= 0 ? pathAndMore.slice(0, hashIdx) : pathAndMore;
  const fragment = hashIdx >= 0 ? pathAndMore.slice(hashIdx + 1) : undefined;
  const qIdx = beforeFrag.indexOf('?');
  const rawPath = qIdx >= 0 ? beforeFrag.slice(0, qIdx) : beforeFrag;
  const query = qIdx >= 0 ? beforeFrag.slice(qIdx + 1) : undefined;

  const path = rawPath.replace(/\/+$/, '');
  const segments = path.split('/').filter((s) => s.length > 0);

  let videoIdRaw: string | undefined;
  let isShorts = false;

  if (isShort) {
    if (segments.length !== 1) return null;
    videoIdRaw = segments[0];
  } else if (isNocookie) {
    if (segments.length !== 2 || segments[0]!.toLowerCase() !== 'embed') return null;
    videoIdRaw = segments[1];
  } else if (segments.length === 1 && segments[0]!.toLowerCase() === 'watch') {
    videoIdRaw = query ? findQueryParam(query, 'v') : undefined;
  } else if (segments.length === 2) {
    const kind = segments[0]!.toLowerCase();
    if (kind === 'embed' || kind === 'live' || kind === 'v') {
      videoIdRaw = segments[1];
    } else if (kind === 'shorts') {
      videoIdRaw = segments[1];
      isShorts = true;
    } else {
      return null;
    }
  } else {
    return null;
  }

  if (!videoIdRaw || !VIDEO_ID_RE.test(videoIdRaw)) return null;

  const startRaw =
    (query
      ? (findQueryParam(query, 't') ??
        findQueryParam(query, 'start') ??
        findQueryParam(query, 'time_continue'))
      : undefined) ??
    (fragment ? (findQueryParam(fragment, 't') ?? findQueryParam(fragment, 'start')) : undefined);
  const startSeconds = startRaw ? parseYouTubeTimestamp(startRaw) : undefined;

  const rawList = query ? findQueryParam(query, 'list') : undefined;
  const playlistId = rawList && PLAYLIST_ID_RE.test(rawList) ? rawList : undefined;

  return {
    videoId: videoIdRaw,
    ...(startSeconds !== undefined ? { startSeconds } : {}),
    ...(playlistId ? { playlistId } : {}),
    isShorts,
    canonicalUrl: buildCanonicalYouTubeWatchUrl(videoIdRaw, startSeconds, playlistId, isShorts),
    embedUrl: buildYouTubeEmbedIframeUrl(videoIdRaw, { startSeconds, playlistId }),
  };
}

/** True when `rawUrl` is a valid YouTube video URL. */
export function isYouTubeUrl(rawUrl: string): boolean {
  return parseYouTubeUrl(rawUrl) !== null;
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
    return (
      parsePositivePx(trimmed.slice(0, sepIdx)) !== null &&
      parsePositivePx(trimmed.slice(sepIdx + 1)) !== null
    );
  }
  return false;
}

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
    return !tail || isMdTitle(tail) ? url : null;
  }
  const wsMatch = /\s/.exec(dest);
  const split = wsMatch ? wsMatch.index : dest.length;
  const url = dest.slice(0, split);
  const tail = dest.slice(split).trim();
  return !tail || isMdTitle(tail) ? url : null;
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

function parseIframeOpeningTag(
  s: string,
): { attrs: Map<string, string>; end: number; selfClosing: boolean } | null {
  if (!s.startsWith('<')) return null;
  const afterName = stripAsciiPrefixIgnoreCase(s.slice(1), 'iframe');
  if (afterName === null || afterName.length === 0) return null;
  if (!/[\s>/]/.test(afterName[0]!)) return null;

  const limit = Math.min(afterName.length, MAX_OPEN_TAG_BYTES);
  let quote: string | null = null;
  for (let i = 0; i < limit; i += 1) {
    const ch = afterName[i]!;
    if (quote !== null) {
      if (ch === quote) quote = null;
    } else if (ch === '"' || ch === "'") {
      quote = ch;
    } else if (ch === '>') {
      const beforeGt = afterName.slice(0, i);
      const selfClosing = beforeGt.endsWith('/');
      const rawAttrs = selfClosing ? beforeGt.slice(0, -1) : beforeGt;
      return { attrs: readTagAttributes(rawAttrs), end: 1 + 6 + i + 1, selfClosing };
    }
  }
  return null;
}

function parseYouTubeHtmlFallback(trimmed: string, index: number): RichYouTubeEmbedBlock | null {
  if (!trimmed || trimmed.length > MAX_EMBED_BYTES) return null;
  const open = parseIframeOpeningTag(trimmed);
  if (!open) return null;

  const tail = trimmed.slice(open.end).trim();
  if (!tail) {
    if (!open.selfClosing) return null;
  } else {
    if (open.selfClosing) return null;
    const closeMatch = /<\/iframe\s*>/i.exec(tail);
    if (!closeMatch) return null;
    const inside = tail.slice(0, closeMatch.index);
    const afterClose = tail.slice(closeMatch.index + closeMatch[0]!.length).trim();
    if (inside.includes('<') || afterClose.length > 0) return null;
  }

  const rawSrc = (open.attrs.get('src') ?? '').trim();
  if (!rawSrc) return null;
  const normalizedSrc = rawSrc.startsWith('//') ? `https:${rawSrc}` : rawSrc;
  const parsed = parseYouTubeUrl(normalizedSrc);
  if (!parsed) return null;

  const rawTitle = (open.attrs.get('title') ?? '').trim();
  const caption =
    rawTitle && rawTitle.toLowerCase() !== 'youtube video player' ? rawTitle : undefined;

  return {
    index,
    startLine: 0,
    source: trimmed,
    sourceKind: 'html',
    videoId: parsed.videoId,
    url: parsed.canonicalUrl,
    embedUrl: parsed.embedUrl,
    ...(caption ? { caption } : {}),
    ...(parsed.startSeconds !== undefined ? { startSeconds: parsed.startSeconds } : {}),
    ...(parsed.playlistId ? { playlistId: parsed.playlistId } : {}),
    ...(parsed.isShorts ? { isShorts: true } : {}),
  };
}

function parseYouTubeMarkdownFallback(trimmed: string, index: number): RichYouTubeEmbedBlock | null {
  if (!trimmed || trimmed.includes('\n') || trimmed.length > MAX_OPEN_TAG_BYTES) return null;

  if (trimmed.startsWith('![[') && trimmed.endsWith(']]') && trimmed.length > 5) {
    const inner = trimmed.slice(3, -2);
    if (inner.includes(']]') || inner.includes('[[')) return null;
    const pipe = inner.indexOf('|');
    const rawUrl = (pipe >= 0 ? inner.slice(0, pipe) : inner).trim();
    const rawDisplay = (pipe >= 0 ? inner.slice(pipe + 1) : '').trim();
    const parsed = parseYouTubeUrl(rawUrl);
    if (!parsed) return null;
    const caption = cleanEmbedCaption(rawDisplay);
    return {
      index,
      startLine: 0,
      source: trimmed,
      sourceKind: 'markdownImage',
      videoId: parsed.videoId,
      url: parsed.canonicalUrl,
      embedUrl: parsed.embedUrl,
      ...(caption ? { caption } : {}),
      ...(parsed.startSeconds !== undefined ? { startSeconds: parsed.startSeconds } : {}),
      ...(parsed.playlistId ? { playlistId: parsed.playlistId } : {}),
      ...(parsed.isShorts ? { isShorts: true } : {}),
    };
  }

  if (!trimmed.startsWith('![') || !trimmed.endsWith(')')) return null;
  const closeBracket = findUnescapedCloseBracket(trimmed, 2);
  if (closeBracket < 0) return null;
  const alt = trimmed.slice(2, closeBracket);
  if (trimmed[closeBracket + 1] !== '(') return null;
  const destInner = trimmed.slice(closeBracket + 2, -1).trim();
  if (!destInner) return null;
  const rawUrl = extractMdImageUrl(destInner);
  if (!rawUrl) return null;
  const parsed = parseYouTubeUrl(rawUrl);
  if (!parsed) return null;
  const caption = cleanEmbedCaption(alt);

  return {
    index,
    startLine: 0,
    source: trimmed,
    sourceKind: 'markdownImage',
    videoId: parsed.videoId,
    url: parsed.canonicalUrl,
    embedUrl: parsed.embedUrl,
    ...(caption ? { caption } : {}),
    ...(parsed.startSeconds !== undefined ? { startSeconds: parsed.startSeconds } : {}),
    ...(parsed.playlistId ? { playlistId: parsed.playlistId } : {}),
    ...(parsed.isShorts ? { isShorts: true } : {}),
  };
}

function parseYouTubeMacroFallback(trimmed: string, index: number): RichYouTubeEmbedBlock | null {
  if (!trimmed || trimmed.includes('\n') || trimmed.length > MAX_OPEN_TAG_BYTES) return null;
  if (!trimmed.startsWith('{{') || !trimmed.endsWith('}}') || trimmed.length <= 4) return null;
  const inner = trimmed.slice(2, -2).trim();
  const afterHead = stripAsciiPrefixIgnoreCase(inner, 'video');
  if (afterHead === null || afterHead.length === 0 || !/\s/.test(afterHead[0]!)) return null;
  const rawUrl = afterHead.trim();
  if (!rawUrl || /\s/.test(rawUrl)) return null;
  const parsed = parseYouTubeUrl(rawUrl);
  if (!parsed) return null;
  return {
    index,
    startLine: 0,
    source: trimmed,
    sourceKind: 'macro',
    videoId: parsed.videoId,
    url: parsed.canonicalUrl,
    embedUrl: parsed.embedUrl,
    ...(parsed.startSeconds !== undefined ? { startSeconds: parsed.startSeconds } : {}),
    ...(parsed.playlistId ? { playlistId: parsed.playlistId } : {}),
    ...(parsed.isShorts ? { isShorts: true } : {}),
  };
}

/**
 * Parses a YouTube embed from official `<iframe>` HTML, Obsidian Markdown/wiki embed, or
 * Logseq `{{video url}}` syntax without executing HTML or making network requests.
 */
export function parseYouTubeEmbedFallback(rawText: string, index = 0): RichYouTubeEmbedBlock | null {
  const trimmed = rawText.replace(/\r\n?/g, '\n').trim();
  if (!trimmed) return null;
  if (trimmed.startsWith('<')) return parseYouTubeHtmlFallback(trimmed, index);
  if (trimmed.startsWith('![')) return parseYouTubeMarkdownFallback(trimmed, index);
  if (trimmed.startsWith('{{')) return parseYouTubeMacroFallback(trimmed, index);
  return null;
}

function escapeMarkdownAlt(text: string): string {
  return text.replace(/[\r\n]+/g, ' ').replace(/([[\]])/g, '\\$1').trim();
}

/**
 * Converts user input from the `/youtube` slash picker (either a YouTube URL or a pasted
 * official `<iframe>` snippet) + optional caption into clean Obsidian-compatible Markdown.
 */
export function buildYouTubeMarkdownSnippet(
  rawInput: string,
  customCaption?: string,
): { markdown: string; parsed: ParsedYouTubeUrl; caption?: string } | null {
  const trimmed = rawInput.trim();
  if (!trimmed) return null;

  let parsed = parseYouTubeUrl(trimmed);
  let fallbackCaption: string | undefined;

  if (!parsed) {
    const embed = parseYouTubeEmbedFallback(trimmed, 0);
    if (!embed) return null;
    parsed = parseYouTubeUrl(embed.url);
    if (!parsed) return null;
    fallbackCaption = embed.caption;
  }

  const cleanedCustom = (customCaption ?? '').replace(/[\r\n]+/g, ' ').trim();
  const finalCaption = cleanedCustom || fallbackCaption;
  const alt = finalCaption ? escapeMarkdownAlt(finalCaption) : '';
  const markdown = `![${alt}](${parsed.canonicalUrl})`;
  return {
    markdown,
    parsed,
    ...(finalCaption ? { caption: finalCaption } : {}),
  };
}
