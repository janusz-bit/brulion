import type {
  RichMediaEmbedBlock,
  RichMediaEmbedProvider,
} from '@/rpc/protocol';
import { decodeHtmlEntities } from './xEmbedFallback';
import { parseYouTubeTimestamp } from './youtubeEmbedFallback';

export interface ParsedMediaEmbedUrl {
  provider: RichMediaEmbedProvider;
  itemId: string;
  resourceKind: string;
  startSeconds?: number;
  canonicalUrl: string;
  embedUrl: string;
}

const MAX_OPEN_TAG_BYTES = 4096;
const MAX_EMBED_BYTES = 8192;
const MAX_SOUNDCLOUD_SLUG_LEN = 128;

const VIMEO_WEB_HOSTS = new Set(['vimeo.com', 'www.vimeo.com']);
const LOOM_HOSTS = new Set(['loom.com', 'www.loom.com']);
const SOUNDCLOUD_WEB_HOSTS = new Set(['soundcloud.com', 'www.soundcloud.com', 'm.soundcloud.com']);

const SOUNDCLOUD_RESERVED_ROOTS = new Set([
  'discover',
  'search',
  'stream',
  'upload',
  'settings',
  'pages',
  'you',
  'charts',
  'stations',
  'people',
  'messages',
  'notifications',
  'signin',
  'signup',
  'logout',
  'jobs',
  'imprint',
  'terms-of-use',
  'mobile',
  'pro',
  'go',
  'creators',
]);

const SOUNDCLOUD_RESERVED_TABS = new Set([
  'likes',
  'tracks',
  'albums',
  'sets',
  'reposts',
  'followers',
  'following',
  'popular-tracks',
  'comments',
  'recommended',
]);

const GENERIC_PLAYER_TITLES = new Set([
  'vimeo video player',
  'spotify embed',
  'spotify',
  'soundcloud',
  'soundcloud player',
  'loom video player',
]);

const NONZERO_DIGITS_RE = /^[0-9]{1,20}$/;
const HEX_6_32_RE = /^[0-9A-Fa-f]{6,32}$/;
const HEX_32_RE = /^[0-9A-Fa-f]{32}$/;
const SPOTIFY_ID_RE = /^[A-Za-z0-9]{22}$/;
const SOUNDCLOUD_SLUG_RE = /^[A-Za-z0-9_-]+$/;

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

function hasControlChar(s: string): boolean {
  for (let i = 0; i < s.length; i += 1) {
    const code = s.charCodeAt(i);
    if (code < 0x20 || code === 0x7f) return true;
  }
  return false;
}

interface SplitUrl {
  host: string;
  segments: string[];
  query?: string;
  fragment?: string;
}

function splitHttpUrl(raw: string): SplitUrl | null {
  const trimmed = raw.trim();
  if (!trimmed || trimmed.length > MAX_OPEN_TAG_BYTES || /\s/.test(trimmed) || hasControlChar(trimmed)) {
    return null;
  }

  const rest =
    stripAsciiPrefixIgnoreCase(trimmed, 'https://') ??
    stripAsciiPrefixIgnoreCase(trimmed, 'http://');
  if (rest === null) return null;

  const slash = rest.indexOf('/');
  if (slash <= 0) return null;

  const authority = rest.slice(0, slash);
  // Reject empty authority, userinfo credentials (`user@host`), explicit `:port`, or backslash.
  if (!authority || authority.includes('@') || authority.includes(':') || authority.includes('\\')) {
    return null;
  }
  const host = authority.toLowerCase();

  const pathAndMore = rest.slice(slash + 1);
  const hashIdx = pathAndMore.indexOf('#');
  const beforeFrag = hashIdx >= 0 ? pathAndMore.slice(0, hashIdx) : pathAndMore;
  const fragment = hashIdx >= 0 ? pathAndMore.slice(hashIdx + 1) : undefined;
  const qIdx = beforeFrag.indexOf('?');
  const rawPath = qIdx >= 0 ? beforeFrag.slice(0, qIdx) : beforeFrag;
  const query = qIdx >= 0 ? beforeFrag.slice(qIdx + 1) : undefined;

  if (rawPath.includes('\\')) return null;
  const path = rawPath.replace(/\/+$/, '');
  if (!path) return null;
  const segments = path.split('/');
  if (segments.some((seg) => seg.length === 0)) return null;

  return { host, segments, query, fragment };
}

function isNonzeroDigits(s: string): boolean {
  return NONZERO_DIGITS_RE.test(s) && /[1-9]/.test(s);
}

function percentEncodeComponent(input: string): string {
  return encodeURIComponent(input).replace(/[!'()*]/g, (c) =>
    `%${c.charCodeAt(0).toString(16).toUpperCase()}`,
  );
}

function percentDecodeStrict(input: string): string | null {
  if (!input || input.length > MAX_OPEN_TAG_BYTES) return null;
  try {
    const decoded = decodeURIComponent(input);
    if (hasControlChar(decoded)) return null;
    return decoded;
  } catch {
    return null;
  }
}

export function getMediaProviderDisplayName(provider: RichMediaEmbedProvider): string {
  switch (provider) {
    case 'vimeo':
      return 'Vimeo';
    case 'spotify':
      return 'Spotify';
    case 'soundcloud':
      return 'SoundCloud';
    case 'loom':
      return 'Loom';
  }
}

export function getMediaProviderHost(provider: RichMediaEmbedProvider): string {
  switch (provider) {
    case 'vimeo':
      return 'vimeo.com';
    case 'spotify':
      return 'open.spotify.com';
    case 'soundcloud':
      return 'soundcloud.com';
    case 'loom':
      return 'loom.com';
  }
}

export function isMediaProviderAudio(provider: RichMediaEmbedProvider): boolean {
  return provider === 'spotify' || provider === 'soundcloud';
}

export function isSoundCloudApiEmbedUrl(url: string): boolean {
  const lower = url.toLowerCase();
  return (
    lower.startsWith('https://w.soundcloud.com/player/?') &&
    (lower.includes('api.soundcloud.com%2f') || lower.includes('api.soundcloud.com/'))
  );
}

// ---- Vimeo --------------------------------------------------------------------------------------

/**
 * Parses a Vimeo video URL (`vimeo.com/<id>`, `vimeo.com/<id>/<hash>`, `vimeo.com/video/<id>`,
 * `vimeo.com/manage/videos/<id>[/<hash>]`, or `player.vimeo.com/video/<id>`).
 * Always emits `dnt=1` and never `autoplay=1`.
 * Parity with `rust/crates/brulion-markdown/src/mediaembed.rs::parse_vimeo_url`.
 */
export function parseVimeoUrl(raw: string): ParsedMediaEmbedUrl | null {
  const url = splitHttpUrl(raw);
  if (!url) return null;
  const isPlayer = url.host === 'player.vimeo.com';
  const isWeb = VIMEO_WEB_HOSTS.has(url.host);
  if (!isPlayer && !isWeb) return null;

  let idRaw: string | undefined;
  let pathHash: string | undefined;
  const segs = url.segments;

  if (isPlayer) {
    if (segs.length === 2 && segs[0]!.toLowerCase() === 'video') {
      idRaw = segs[1];
    } else {
      return null;
    }
  } else if (segs.length === 1) {
    idRaw = segs[0];
  } else if (segs.length === 2 && segs[0]!.toLowerCase() === 'video') {
    idRaw = segs[1];
  } else if (segs.length === 2) {
    idRaw = segs[0];
    pathHash = segs[1];
  } else if (
    segs.length === 3 &&
    segs[0]!.toLowerCase() === 'manage' &&
    segs[1]!.toLowerCase() === 'videos'
  ) {
    idRaw = segs[2];
  } else if (
    segs.length === 4 &&
    segs[0]!.toLowerCase() === 'manage' &&
    segs[1]!.toLowerCase() === 'videos'
  ) {
    idRaw = segs[2];
    pathHash = segs[3];
  } else {
    return null;
  }

  if (!idRaw || !isNonzeroDigits(idRaw)) return null;

  let privacyHash: string | undefined;
  if (pathHash !== undefined) {
    if (!HEX_6_32_RE.test(pathHash)) return null;
    privacyHash = pathHash.toLowerCase();
  } else if (url.query) {
    const qHash = findQueryParam(url.query, 'h');
    if (qHash && HEX_6_32_RE.test(qHash)) {
      privacyHash = qHash.toLowerCase();
    }
  }

  const startRaw =
    (url.fragment ? findQueryParam(url.fragment, 't') : undefined) ??
    (url.query ? findQueryParam(url.query, 't') : undefined);
  const startSeconds = startRaw ? parseYouTubeTimestamp(startRaw) : undefined;

  let canonicalUrl = `https://vimeo.com/${idRaw}`;
  if (privacyHash) canonicalUrl += `/${privacyHash}`;
  if (startSeconds !== undefined) canonicalUrl += `#t=${startSeconds}s`;

  let embedUrl = `https://player.vimeo.com/video/${idRaw}?`;
  if (privacyHash) embedUrl += `h=${privacyHash}&`;
  embedUrl += 'dnt=1';
  if (startSeconds !== undefined) embedUrl += `#t=${startSeconds}s`;

  return {
    provider: 'vimeo',
    itemId: idRaw,
    resourceKind: 'video',
    ...(startSeconds !== undefined ? { startSeconds } : {}),
    canonicalUrl,
    embedUrl,
  };
}

// ---- Spotify ------------------------------------------------------------------------------------

function isSpotifyIntlSegment(s: string): boolean {
  const rest = stripAsciiPrefixIgnoreCase(s, 'intl-');
  if (rest === null) return false;
  return (
    rest.length >= 2 &&
    rest.length <= 12 &&
    !rest.startsWith('-') &&
    !rest.endsWith('-') &&
    /^[A-Za-z0-9-]+$/.test(rest)
  );
}

/**
 * Parses a Spotify URL (`open.spotify.com/{track,album,playlist,episode,show}/<id>`, optional
 * `/intl-xx/` prefix, `/embed/<kind>/<id>`, or `/embed-podcast/{episode,show}/<id>`).
 * Parity with `rust/crates/brulion-markdown/src/mediaembed.rs::parse_spotify_url`.
 */
export function parseSpotifyUrl(raw: string): ParsedMediaEmbedUrl | null {
  const url = splitHttpUrl(raw);
  if (!url || url.host !== 'open.spotify.com') return null;

  const segs = url.segments;
  let kindRaw: string | undefined;
  let idRaw: string | undefined;
  let podcastOnly = false;

  if (segs.length === 2) {
    [kindRaw, idRaw] = segs;
  } else if (segs.length === 3 && segs[0]!.toLowerCase() === 'embed') {
    [, kindRaw, idRaw] = segs;
  } else if (segs.length === 3 && segs[0]!.toLowerCase() === 'embed-podcast') {
    [, kindRaw, idRaw] = segs;
    podcastOnly = true;
  } else if (segs.length === 3 && isSpotifyIntlSegment(segs[0]!)) {
    [, kindRaw, idRaw] = segs;
  } else {
    return null;
  }

  const kind = kindRaw!.toLowerCase();
  const allowed = podcastOnly
    ? kind === 'episode' || kind === 'show'
    : kind === 'track' ||
      kind === 'album' ||
      kind === 'playlist' ||
      kind === 'episode' ||
      kind === 'show';
  if (!allowed || !idRaw || !SPOTIFY_ID_RE.test(idRaw)) return null;

  const startRaw = url.query ? findQueryParam(url.query, 't') : undefined;
  const startSeconds = startRaw ? parseYouTubeTimestamp(startRaw) : undefined;
  const suffix = startSeconds !== undefined ? `?t=${startSeconds}` : '';

  return {
    provider: 'spotify',
    itemId: idRaw,
    resourceKind: kind,
    ...(startSeconds !== undefined ? { startSeconds } : {}),
    canonicalUrl: `https://open.spotify.com/${kind}/${idRaw}${suffix}`,
    embedUrl: `https://open.spotify.com/embed/${kind}/${idRaw}${suffix}`,
  };
}

// ---- SoundCloud ---------------------------------------------------------------------------------

function isValidSoundCloudSlug(s: string): boolean {
  return (
    s.length > 0 &&
    s.length <= MAX_SOUNDCLOUD_SLUG_LEN &&
    SOUNDCLOUD_SLUG_RE.test(s) &&
    /[A-Za-z0-9]/.test(s)
  );
}

function parseSoundCloudWebPath(segments: string[]): ParsedMediaEmbedUrl | null {
  let resourceKind: string;
  let itemId: string;

  if (segments.length === 2) {
    const [user, track] = segments as [string, string];
    if (
      !isValidSoundCloudSlug(user) ||
      SOUNDCLOUD_RESERVED_ROOTS.has(user.toLowerCase()) ||
      !isValidSoundCloudSlug(track) ||
      SOUNDCLOUD_RESERVED_TABS.has(track.toLowerCase())
    ) {
      return null;
    }
    resourceKind = 'track';
    itemId = `${user}/${track}`;
  } else if (segments.length === 3 && segments[1]!.toLowerCase() === 'sets') {
    const [user, , setSlug] = segments as [string, string, string];
    if (
      !isValidSoundCloudSlug(user) ||
      SOUNDCLOUD_RESERVED_ROOTS.has(user.toLowerCase()) ||
      !isValidSoundCloudSlug(setSlug)
    ) {
      return null;
    }
    resourceKind = 'set';
    itemId = `${user}/sets/${setSlug}`;
  } else {
    return null;
  }

  const canonicalUrl = `https://soundcloud.com/${itemId}`;
  const embedUrl = `https://w.soundcloud.com/player/?url=${percentEncodeComponent(canonicalUrl)}&auto_play=false`;
  return {
    provider: 'soundcloud',
    itemId,
    resourceKind,
    canonicalUrl,
    embedUrl,
  };
}

function parseSoundCloudInnerTarget(rawInner: string): ParsedMediaEmbedUrl | null {
  const inner = splitHttpUrl(rawInner);
  if (!inner) return null;
  if (SOUNDCLOUD_WEB_HOSTS.has(inner.host)) {
    return parseSoundCloudWebPath(inner.segments);
  }
  if (inner.host === 'api.soundcloud.com' && inner.segments.length === 2) {
    const [seg, idRaw] = inner.segments as [string, string];
    const segLower = seg.toLowerCase();
    let prefix: string;
    let resourceKind: string;
    if (segLower === 'tracks') {
      prefix = 'tracks';
      resourceKind = 'track';
    } else if (segLower === 'playlists') {
      prefix = 'playlists';
      resourceKind = 'set';
    } else {
      return null;
    }
    if (!isNonzeroDigits(idRaw)) return null;
    const itemId = `${prefix}/${idRaw}`;
    const targetApiUrl = `https://api.soundcloud.com/${itemId}`;
    const embedUrl = `https://w.soundcloud.com/player/?url=${percentEncodeComponent(targetApiUrl)}&auto_play=false`;
    return {
      provider: 'soundcloud',
      itemId,
      resourceKind,
      canonicalUrl: embedUrl,
      embedUrl,
    };
  }
  return null;
}

/**
 * Parses a SoundCloud track/set URL or `w.soundcloud.com/player/?url=...` URL.
 * Always forces `auto_play=false` and decodes the inner `url` parameter once.
 * Parity with `rust/crates/brulion-markdown/src/mediaembed.rs::parse_soundcloud_url`.
 */
export function parseSoundCloudUrl(raw: string): ParsedMediaEmbedUrl | null {
  const url = splitHttpUrl(raw);
  if (!url) return null;
  if (SOUNDCLOUD_WEB_HOSTS.has(url.host)) {
    return parseSoundCloudWebPath(url.segments);
  }
  if (
    url.host === 'w.soundcloud.com' &&
    url.segments.length === 1 &&
    url.segments[0]!.toLowerCase() === 'player'
  ) {
    const encodedTarget = url.query ? findQueryParam(url.query, 'url') : undefined;
    if (!encodedTarget) return null;
    const decodedTarget = percentDecodeStrict(encodedTarget);
    if (!decodedTarget) return null;
    return parseSoundCloudInnerTarget(decodedTarget);
  }
  return null;
}

// ---- Loom ---------------------------------------------------------------------------------------

/**
 * Parses a Loom video URL (`loom.com/share/<32-hex>` or `loom.com/embed/<32-hex>`).
 * Parity with `rust/crates/brulion-markdown/src/mediaembed.rs::parse_loom_url`.
 */
export function parseLoomUrl(raw: string): ParsedMediaEmbedUrl | null {
  const url = splitHttpUrl(raw);
  if (!url || !LOOM_HOSTS.has(url.host)) return null;
  if (url.segments.length !== 2) return null;

  const [kind, idRaw] = url.segments as [string, string];
  const kindLower = kind.toLowerCase();
  if (kindLower !== 'share' && kindLower !== 'embed') return null;
  if (!HEX_32_RE.test(idRaw)) return null;
  const itemId = idRaw.toLowerCase();

  const startRaw =
    (url.query ? findQueryParam(url.query, 't') : undefined) ??
    (url.fragment ? findQueryParam(url.fragment, 't') : undefined);
  const startSeconds = startRaw ? parseYouTubeTimestamp(startRaw) : undefined;
  const suffix = startSeconds !== undefined ? `?t=${startSeconds}` : '';

  return {
    provider: 'loom',
    itemId,
    resourceKind: 'video',
    ...(startSeconds !== undefined ? { startSeconds } : {}),
    canonicalUrl: `https://www.loom.com/share/${itemId}${suffix}`,
    embedUrl: `https://www.loom.com/embed/${itemId}${suffix}`,
  };
}

// ---- Unified dispatch ---------------------------------------------------------------------------

/** Parses a URL for any of the four supported media embed providers. */
export function parseMediaEmbedUrl(raw: string): ParsedMediaEmbedUrl | null {
  return (
    parseVimeoUrl(raw) ??
    parseSpotifyUrl(raw) ??
    parseSoundCloudUrl(raw) ??
    parseLoomUrl(raw)
  );
}

/** True when `raw` is a valid Vimeo, Spotify, SoundCloud, or Loom embed URL. */
export function isMediaEmbedUrl(raw: string): boolean {
  return parseMediaEmbedUrl(raw) !== null;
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

function readTagAttributes(rawAttrs: string): { attrs: Map<string, string>; srcCount: number } {
  const attrs = new Map<string, string>();
  let srcCount = 0;
  const re = /([A-Za-z_:][A-Za-z0-9_.:-]*)(?:\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'=<>`]+)))?/g;
  let m: RegExpExecArray | null;
  while ((m = re.exec(rawAttrs)) !== null) {
    const key = m[1]!.toLowerCase();
    if (key === 'src') srcCount += 1;
    const val = m[2] ?? m[3] ?? m[4] ?? '';
    if (!attrs.has(key)) {
      attrs.set(key, decodeHtmlEntities(val));
    }
  }
  return { attrs, srcCount };
}

function parseIframeOpeningTag(
  s: string,
): { attrs: Map<string, string>; srcCount: number; end: number; selfClosing: boolean } | null {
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
      const { attrs, srcCount } = readTagAttributes(rawAttrs);
      return { attrs, srcCount, end: 1 + 6 + i + 1, selfClosing };
    }
  }
  return null;
}

function parseMediaHtmlFallback(trimmed: string, index: number): RichMediaEmbedBlock | null {
  if (!trimmed || trimmed.length > MAX_EMBED_BYTES) return null;
  const open = parseIframeOpeningTag(trimmed);
  if (!open || open.srcCount !== 1) return null;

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
  const parsed = parseMediaEmbedUrl(normalizedSrc);
  if (!parsed) return null;

  const rawTitle = (open.attrs.get('title') ?? '').trim();
  const caption =
    rawTitle && !GENERIC_PLAYER_TITLES.has(rawTitle.toLowerCase()) ? rawTitle : undefined;

  return {
    index,
    startLine: 0,
    source: trimmed,
    sourceKind: 'html',
    provider: parsed.provider,
    itemId: parsed.itemId,
    resourceKind: parsed.resourceKind,
    url: parsed.canonicalUrl,
    embedUrl: parsed.embedUrl,
    ...(caption ? { caption } : {}),
    ...(parsed.startSeconds !== undefined ? { startSeconds: parsed.startSeconds } : {}),
  };
}

function parseMediaMarkdownFallback(trimmed: string, index: number): RichMediaEmbedBlock | null {
  if (!trimmed || trimmed.includes('\n') || trimmed.length > MAX_OPEN_TAG_BYTES) return null;

  if (trimmed.startsWith('![[') && trimmed.endsWith(']]') && trimmed.length > 5) {
    const inner = trimmed.slice(3, -2);
    if (inner.includes(']]') || inner.includes('[[')) return null;
    const pipe = inner.indexOf('|');
    const rawUrl = (pipe >= 0 ? inner.slice(0, pipe) : inner).trim();
    const rawDisplay = (pipe >= 0 ? inner.slice(pipe + 1) : '').trim();
    const parsed = parseMediaEmbedUrl(rawUrl);
    if (!parsed) return null;
    const caption = cleanEmbedCaption(rawDisplay);
    return {
      index,
      startLine: 0,
      source: trimmed,
      sourceKind: 'markdownImage',
      provider: parsed.provider,
      itemId: parsed.itemId,
      resourceKind: parsed.resourceKind,
      url: parsed.canonicalUrl,
      embedUrl: parsed.embedUrl,
      ...(caption ? { caption } : {}),
      ...(parsed.startSeconds !== undefined ? { startSeconds: parsed.startSeconds } : {}),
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
  const parsed = parseMediaEmbedUrl(rawUrl);
  if (!parsed) return null;
  const caption = cleanEmbedCaption(alt);

  return {
    index,
    startLine: 0,
    source: trimmed,
    sourceKind: 'markdownImage',
    provider: parsed.provider,
    itemId: parsed.itemId,
    resourceKind: parsed.resourceKind,
    url: parsed.canonicalUrl,
    embedUrl: parsed.embedUrl,
    ...(caption ? { caption } : {}),
    ...(parsed.startSeconds !== undefined ? { startSeconds: parsed.startSeconds } : {}),
  };
}

function parseMediaMacroFallback(trimmed: string, index: number): RichMediaEmbedBlock | null {
  if (!trimmed || trimmed.includes('\n') || trimmed.length > MAX_OPEN_TAG_BYTES) return null;
  if (!trimmed.startsWith('{{') || !trimmed.endsWith('}}') || trimmed.length <= 4) return null;
  const inner = trimmed.slice(2, -2).trim();
  const afterHead = stripAsciiPrefixIgnoreCase(inner, 'video');
  if (afterHead === null || afterHead.length === 0 || !/\s/.test(afterHead[0]!)) return null;
  const rawUrl = afterHead.trim();
  if (!rawUrl || /\s/.test(rawUrl)) return null;
  const parsed = parseMediaEmbedUrl(rawUrl);
  // Logseq `{{video url}}` macro is only valid for video providers (Vimeo and Loom).
  if (!parsed || (parsed.provider !== 'vimeo' && parsed.provider !== 'loom')) return null;
  return {
    index,
    startLine: 0,
    source: trimmed,
    sourceKind: 'macro',
    provider: parsed.provider,
    itemId: parsed.itemId,
    resourceKind: parsed.resourceKind,
    url: parsed.canonicalUrl,
    embedUrl: parsed.embedUrl,
    ...(parsed.startSeconds !== undefined ? { startSeconds: parsed.startSeconds } : {}),
  };
}

/**
 * Parses a Vimeo, Spotify, SoundCloud, or Loom embed from official `<iframe>` HTML, Obsidian
 * Markdown/wiki embed, or Logseq `{{video url}}` syntax (Vimeo/Loom only) without executing HTML
 * or making network requests.
 */
export function parseMediaEmbedFallback(rawText: string, index = 0): RichMediaEmbedBlock | null {
  const trimmed = rawText.replace(/\r\n?/g, '\n').trim();
  if (!trimmed) return null;
  if (trimmed.startsWith('<')) return parseMediaHtmlFallback(trimmed, index);
  if (trimmed.startsWith('![')) return parseMediaMarkdownFallback(trimmed, index);
  if (trimmed.startsWith('{{')) return parseMediaMacroFallback(trimmed, index);
  return null;
}

function escapeMarkdownAlt(text: string): string {
  return text.replace(/[\r\n]+/g, ' ').replace(/([[\]])/g, '\\$1').trim();
}

/**
 * Converts user input from the `/media` slash picker (URL or official `<iframe>` snippet) +
 * optional caption into clean Obsidian-compatible Markdown.
 */
export function buildMediaMarkdownSnippet(
  rawInput: string,
  customCaption?: string,
): { markdown: string; parsed: ParsedMediaEmbedUrl; caption?: string } | null {
  const trimmed = rawInput.trim();
  if (!trimmed) return null;

  let parsed = parseMediaEmbedUrl(trimmed);
  let fallbackCaption: string | undefined;

  if (!parsed) {
    const embed = parseMediaEmbedFallback(trimmed, 0);
    if (!embed) return null;
    parsed = parseMediaEmbedUrl(embed.url);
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
