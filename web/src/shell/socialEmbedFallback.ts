import type {
  RichSocialEmbedBlock,
  RichSocialEmbedProvider,
  RichSocialEmbedRun,
} from '@/rpc/protocol';
import { decodeHtmlEntities, extractAuthorMonogram } from './xEmbedFallback';

export interface ParsedSocialEmbedUrl {
  provider: RichSocialEmbedProvider;
  itemId: string;
  resourceKind: string;
  authorHandle?: string;
  community?: string;
  canonicalUrl: string;
  embedUrl: string;
}

const MAX_OPEN_TAG_BYTES = 4096;
const MAX_IFRAME_EMBED_BYTES = 8192;
const MAX_BLOCKQUOTE_EMBED_BYTES = 65_536;
const MAX_SLUG_LEN = 128;

const BLUESKY_WEB_HOSTS = new Set(['bsky.app', 'www.bsky.app']);
const REDDIT_WEB_HOSTS = new Set(['reddit.com', 'www.reddit.com', 'old.reddit.com']);
const REDDIT_ALL_HOSTS = new Set([
  'reddit.com',
  'www.reddit.com',
  'old.reddit.com',
  'embed.reddit.com',
]);
const CODEPEN_HOSTS = new Set(['codepen.io', 'www.codepen.io']);
const FIGMA_WEB_HOSTS = new Set(['figma.com', 'www.figma.com']);

const CODEPEN_RESERVED_USERS = new Set([
  'trending',
  'search',
  'challenges',
  'assets',
  'cdn',
  'api',
  'login',
  'signup',
  'settings',
  'about',
  'docs',
  'support',
  'spark',
  'picks',
  'popular',
  'pen',
  'embed',
]);

const GENERIC_IFRAME_TITLES = new Set([
  'codepen',
  'codepen embed',
  'figma',
  'figma embed',
  'bluesky',
  'reddit',
  'iframe',
]);

const BLUESKY_SCRIPT_SRCS = new Set([
  'https://embed.bsky.app/static/embed.js',
  'http://embed.bsky.app/static/embed.js',
  '//embed.bsky.app/static/embed.js',
]);

const REDDIT_SCRIPT_SRCS = new Set([
  'https://embed.reddit.com/widgets.js',
  'http://embed.reddit.com/widgets.js',
  '//embed.reddit.com/widgets.js',
]);

const ASCII_ALNUM_DASH_UNDER_RE = /^[A-Za-z0-9_-]+$/;
const BLUESKY_DID_PLC_RE = /^did:plc:[a-z0-9]{16,64}$/;
const BLUESKY_HANDLE_LABEL_RE = /^[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?$/;
const REDDIT_SUB_RE = /^[A-Za-z0-9][A-Za-z0-9_]{1,31}$/;
const REDDIT_ID_RE = /^[A-Za-z0-9]{1,16}$/;
const REDDIT_USER_RE = /^[A-Za-z0-9_-]{3,24}$/;
const FIGMA_KEY_RE = /^[A-Za-z0-9_-]{8,64}$/;
const FIGMA_NODE_ID_RE = /^[A-Za-z0-9_:-]{1,64}$/;
const LANG_RE = /^[A-Za-z0-9-]{2,16}$/;

function stripAsciiPrefixIgnoreCase(s: string, prefix: string): string | null {
  if (s.length < prefix.length) return null;
  if (s.slice(0, prefix.length).toLowerCase() === prefix.toLowerCase()) {
    return s.slice(prefix.length);
  }
  return null;
}

function hasControlChar(s: string): boolean {
  for (let i = 0; i < s.length; i += 1) {
    const code = s.charCodeAt(i);
    if (code < 0x20 || code === 0x7f) return true;
  }
  return false;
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

function percentDecodeStrict(input: string): string | null {
  const bytes: number[] = [];
  for (let i = 0; i < input.length; i += 1) {
    const ch = input.charCodeAt(i);
    if (ch === 0x25) {
      if (i + 2 >= input.length) return null;
      const hex = input.slice(i + 1, i + 3);
      if (!/^[0-9A-Fa-f]{2}$/.test(hex)) return null;
      const val = Number.parseInt(hex, 16);
      if (val < 0x20 || val === 0x7f) return null;
      bytes.push(val);
      i += 2;
    } else if (ch >= 0x20 && ch <= 0x7e) {
      bytes.push(ch);
    } else {
      return null;
    }
  }
  try {
    return new TextDecoder('utf-8', { fatal: true }).decode(new Uint8Array(bytes));
  } catch {
    return null;
  }
}

function percentEncodeComponent(input: string): string {
  return encodeURIComponent(input).replace(
    /[!'()*]/g,
    (c) => `%${c.charCodeAt(0).toString(16).toUpperCase()}`,
  );
}

interface SplitUrl {
  host: string;
  segments: string[];
  query?: string;
}

function splitHttpUrl(raw: string): SplitUrl | null {
  const trimmed = raw.trim();
  if (
    !trimmed ||
    trimmed.length > MAX_OPEN_TAG_BYTES ||
    /\s/.test(trimmed) ||
    hasControlChar(trimmed) ||
    trimmed.includes('\\')
  ) {
    return null;
  }
  const afterScheme =
    stripAsciiPrefixIgnoreCase(trimmed, 'https://') ??
    stripAsciiPrefixIgnoreCase(trimmed, 'http://');
  if (afterScheme === null) return null;

  const hashIdx = afterScheme.indexOf('#');
  const noFrag = hashIdx >= 0 ? afterScheme.slice(0, hashIdx) : afterScheme;
  const qIdx = noFrag.indexOf('?');
  const pathPart = qIdx >= 0 ? noFrag.slice(0, qIdx) : noFrag;
  const query = qIdx >= 0 ? noFrag.slice(qIdx + 1) : undefined;

  const slashIdx = pathPart.indexOf('/');
  const authority = slashIdx >= 0 ? pathPart.slice(0, slashIdx) : pathPart;
  const rawPath = slashIdx >= 0 ? pathPart.slice(slashIdx) : '/';

  if (
    !authority ||
    authority.includes('@') ||
    authority.includes(':') ||
    authority.includes('[') ||
    authority.includes(']')
  ) {
    return null;
  }
  const host = authority.toLowerCase();
  const segments = rawPath.split('/').filter((s) => s.length > 0);
  if (segments.some((seg) => seg === '.' || seg === '..')) return null;
  return { host, segments, query };
}

function isSafeExternalHttpHref(raw: string): boolean {
  const trimmed = raw.trim();
  if (!trimmed || trimmed.length > MAX_OPEN_TAG_BYTES || /\s/.test(trimmed) || hasControlChar(trimmed)) {
    return false;
  }
  const after =
    stripAsciiPrefixIgnoreCase(trimmed, 'https://') ??
    stripAsciiPrefixIgnoreCase(trimmed, 'http://');
  if (!after || after.includes('\\')) return false;
  const slashIdx = after.search(/[/?#]/);
  const authority = slashIdx >= 0 ? after.slice(0, slashIdx) : after;
  return authority.length > 0 && !authority.includes('@');
}

// ---- Bluesky ----------------------------------------------------------------

function isValidBlueskyHandle(s: string): boolean {
  if (s.length < 3 || s.length > 253) return false;
  const labels = s.split('.');
  if (labels.length < 2) return false;
  for (const label of labels) {
    if (!BLUESKY_HANDLE_LABEL_RE.test(label)) return false;
  }
  const tld = labels[labels.length - 1]!;
  return /^[A-Za-z]/.test(tld);
}

function isValidBlueskyDid(s: string): boolean {
  if (BLUESKY_DID_PLC_RE.test(s)) return true;
  if (s.startsWith('did:web:')) {
    return isValidBlueskyHandle(s.slice('did:web:'.length));
  }
  return false;
}

function isValidBlueskyActor(s: string): boolean {
  return isValidBlueskyDid(s) || isValidBlueskyHandle(s);
}

function isValidBlueskyRkey(s: string): boolean {
  return s.length >= 1 && s.length <= 64 && ASCII_ALNUM_DASH_UNDER_RE.test(s);
}

function parseBlueskyAtUri(raw: string): { actor: string; rkey: string } | null {
  const trimmed = raw.trim();
  if (!trimmed || trimmed.length > 512 || /\s/.test(trimmed) || hasControlChar(trimmed)) {
    return null;
  }
  const rest = stripAsciiPrefixIgnoreCase(trimmed, 'at://');
  if (!rest) return null;
  const parts = rest.split('/');
  if (parts.length !== 3) return null;
  const [actorRaw, collection, rkey] = parts as [string, string, string];
  if (collection !== 'app.bsky.feed.post') return null;
  if (!isValidBlueskyActor(actorRaw) || !isValidBlueskyRkey(rkey)) return null;
  return { actor: actorRaw.toLowerCase(), rkey };
}

export function parseBlueskyUrl(raw: string): ParsedSocialEmbedUrl | null {
  const url = splitHttpUrl(raw);
  if (!url) return null;
  let actorRaw: string;
  let rkey: string;
  if (BLUESKY_WEB_HOSTS.has(url.host)) {
    if (url.segments.length !== 4) return null;
    const [p, a, post, r] = url.segments as [string, string, string, string];
    if (p.toLowerCase() !== 'profile' || post.toLowerCase() !== 'post') return null;
    actorRaw = a;
    rkey = r;
  } else if (url.host === 'embed.bsky.app') {
    if (url.segments.length !== 4) return null;
    const [e, a, col, r] = url.segments as [string, string, string, string];
    if (e.toLowerCase() !== 'embed' || col !== 'app.bsky.feed.post') return null;
    actorRaw = a;
    rkey = r;
  } else {
    return null;
  }

  if (!isValidBlueskyActor(actorRaw) || !isValidBlueskyRkey(rkey)) return null;
  const actor = actorRaw.toLowerCase();
  const authorHandle = isValidBlueskyDid(actor) ? undefined : actor;
  return {
    provider: 'bluesky',
    itemId: `${actor}/${rkey}`,
    resourceKind: 'post',
    ...(authorHandle ? { authorHandle } : {}),
    canonicalUrl: `https://bsky.app/profile/${actor}/post/${rkey}`,
    embedUrl: `https://embed.bsky.app/embed/${actor}/app.bsky.feed.post/${rkey}`,
  };
}

export function isBlueskyUrl(raw: string): boolean {
  return parseBlueskyUrl(raw) !== null;
}

// ---- Reddit -----------------------------------------------------------------

function classifyRedditSlug(slug: string): boolean | null {
  if (!slug || slug.length > MAX_SLUG_LEN * 3 || slug === '.' || slug === '..') return null;
  const decoded = percentDecodeStrict(slug);
  if (decoded === null || !decoded || decoded.length > MAX_SLUG_LEN * 2) return null;
  if (/[\\/<>"']/.test(decoded)) return null;
  return /^[A-Za-z0-9_-]+$/.test(slug);
}

export function parseRedditUrl(raw: string): ParsedSocialEmbedUrl | null {
  const url = splitHttpUrl(raw);
  if (!url || !REDDIT_ALL_HOSTS.has(url.host)) return null;
  const seg = url.segments;
  if (seg.length < 4 || seg[0]!.toLowerCase() !== 'r' || seg[2]!.toLowerCase() !== 'comments') {
    return null;
  }
  const sub = seg[1]!;
  const postId = seg[3]!;
  let slug: string | undefined;
  let commentId: string | undefined;

  if (seg.length === 4) {
    // /r/<sub>/comments/<id>
  } else if (seg.length === 5) {
    const keep = classifyRedditSlug(seg[4]!);
    if (keep === null) return null;
    if (keep) slug = seg[4]!;
  } else if (seg.length === 6) {
    if (seg[4]!.toLowerCase() === 'comment') {
      commentId = seg[5]!;
    } else {
      const keep = classifyRedditSlug(seg[4]!);
      if (keep === null) return null;
      if (keep) slug = seg[4]!;
      commentId = seg[5]!;
    }
  } else {
    return null;
  }

  if (!REDDIT_SUB_RE.test(sub) || !REDDIT_ID_RE.test(postId)) return null;
  if (commentId !== undefined && !REDDIT_ID_RE.test(commentId)) return null;

  const community = `r/${sub}`;
  let suffix = '';
  let resourceKind = 'post';
  let itemId = `${sub}/${postId}`;
  if (commentId) {
    resourceKind = 'comment';
    itemId = `${sub}/${postId}/${commentId}`;
    suffix = slug ? `${slug}/${commentId}/` : `comment/${commentId}/`;
  } else if (slug) {
    suffix = `${slug}/`;
  }
  return {
    provider: 'reddit',
    itemId,
    resourceKind,
    community,
    canonicalUrl: `https://www.reddit.com/r/${sub}/comments/${postId}/${suffix}`,
    embedUrl: `https://embed.reddit.com/r/${sub}/comments/${postId}/${suffix}`,
  };
}

export function isRedditUrl(raw: string): boolean {
  return parseRedditUrl(raw) !== null;
}

function parseRedditUserHandle(urlOrLabel: string): string | undefined {
  const url = splitHttpUrl(urlOrLabel);
  if (url && REDDIT_WEB_HOSTS.has(url.host) && url.segments.length === 2) {
    const [seg, user] = url.segments as [string, string];
    if (
      (seg.toLowerCase() === 'user' || seg.toLowerCase() === 'u') &&
      REDDIT_USER_RE.test(user)
    ) {
      return user;
    }
    return undefined;
  }
  const trimmed = urlOrLabel.trim();
  const after =
    stripAsciiPrefixIgnoreCase(trimmed, 'u/') ?? stripAsciiPrefixIgnoreCase(trimmed, '/u/');
  if (after && REDDIT_USER_RE.test(after)) {
    return after;
  }
  return undefined;
}

// ---- CodePen ----------------------------------------------------------------

function isValidCodePenUser(s: string): boolean {
  return (
    s.length >= 1 &&
    s.length <= 64 &&
    ASCII_ALNUM_DASH_UNDER_RE.test(s) &&
    /[A-Za-z0-9]/.test(s) &&
    !CODEPEN_RESERVED_USERS.has(s.toLowerCase())
  );
}

function isValidCodePenSlug(s: string): boolean {
  return (
    s.length >= 1 &&
    s.length <= 32 &&
    ASCII_ALNUM_DASH_UNDER_RE.test(s) &&
    /[A-Za-z0-9]/.test(s)
  );
}

export function parseCodePenUrl(raw: string): ParsedSocialEmbedUrl | null {
  const url = splitHttpUrl(raw);
  if (!url || !CODEPEN_HOSTS.has(url.host)) return null;
  let user: string;
  let slug: string;
  if (
    url.segments.length === 3 &&
    (url.segments[1]!.toLowerCase() === 'pen' || url.segments[1]!.toLowerCase() === 'embed')
  ) {
    user = url.segments[0]!;
    slug = url.segments[2]!;
  } else if (
    url.segments.length === 4 &&
    url.segments[1]!.toLowerCase() === 'embed' &&
    url.segments[2]!.toLowerCase() === 'preview'
  ) {
    user = url.segments[0]!;
    slug = url.segments[3]!;
  } else {
    return null;
  }
  if (!isValidCodePenUser(user) || !isValidCodePenSlug(slug)) return null;
  return {
    provider: 'codepen',
    itemId: `${user}/${slug}`,
    resourceKind: 'pen',
    authorHandle: user,
    canonicalUrl: `https://codepen.io/${user}/pen/${slug}`,
    embedUrl: `https://codepen.io/${user}/embed/${slug}?default-tab=result`,
  };
}

export function isCodePenUrl(raw: string): boolean {
  return parseCodePenUrl(raw) !== null;
}

// ---- Figma ------------------------------------------------------------------

function isValidFigmaSlug(slug: string): boolean {
  if (!slug || slug.length > MAX_SLUG_LEN * 3 || slug === '.' || slug === '..') return false;
  const decoded = percentDecodeStrict(slug);
  return (
    decoded !== null &&
    decoded.length > 0 &&
    decoded.length <= MAX_SLUG_LEN * 2 &&
    !/[\\/<>"']/.test(decoded)
  );
}

function parseFigmaNodeId(query?: string): string | undefined {
  if (!query) return undefined;
  const raw = findQueryParam(query, 'node-id');
  if (!raw) return undefined;
  const decoded = percentDecodeStrict(raw);
  if (decoded && FIGMA_NODE_ID_RE.test(decoded) && /[0-9]/.test(decoded)) {
    return decoded;
  }
  return undefined;
}

function parseFigmaDirect(url: SplitUrl): ParsedSocialEmbedUrl | null {
  if (url.segments.length < 2 || url.segments.length > 3) return null;
  const kind = url.segments[0]!.toLowerCase();
  const key = url.segments[1]!;
  if (url.segments.length === 3 && !isValidFigmaSlug(url.segments[2]!)) return null;
  if (kind !== 'file' && kind !== 'design' && kind !== 'board' && kind !== 'proto') return null;
  if (!FIGMA_KEY_RE.test(key) || !/[A-Za-z0-9]/.test(key)) return null;

  const nodeId = parseFigmaNodeId(url.query);
  let canonicalUrl = `https://www.figma.com/${kind}/${key}`;
  let embedUrl = `https://embed.figma.com/${kind}/${key}?embed-host=share`;
  if (nodeId) {
    const encoded = percentEncodeComponent(nodeId);
    canonicalUrl += `?node-id=${encoded}`;
    embedUrl += `&node-id=${encoded}`;
  }
  return {
    provider: 'figma',
    itemId: `${kind}/${key}`,
    resourceKind: kind,
    canonicalUrl,
    embedUrl,
  };
}

export function parseFigmaUrl(raw: string): ParsedSocialEmbedUrl | null {
  const url = splitHttpUrl(raw);
  if (!url) return null;
  if (url.host === 'embed.figma.com') {
    return parseFigmaDirect(url);
  }
  if (!FIGMA_WEB_HOSTS.has(url.host)) return null;
  if (url.segments.length === 1 && url.segments[0]!.toLowerCase() === 'embed') {
    const encodedTarget = url.query ? findQueryParam(url.query, 'url') : undefined;
    if (!encodedTarget) return null;
    const decodedTarget = percentDecodeStrict(encodedTarget);
    if (!decodedTarget) return null;
    const inner = splitHttpUrl(decodedTarget);
    if (!inner || !FIGMA_WEB_HOSTS.has(inner.host)) return null;
    return parseFigmaDirect(inner);
  }
  return parseFigmaDirect(url);
}

export function isFigmaUrl(raw: string): boolean {
  return parseFigmaUrl(raw) !== null;
}

export function parseSocialEmbedUrl(raw: string): ParsedSocialEmbedUrl | null {
  return (
    parseBlueskyUrl(raw) ??
    parseRedditUrl(raw) ??
    parseCodePenUrl(raw) ??
    parseFigmaUrl(raw)
  );
}

export function isSocialEmbedUrl(raw: string): boolean {
  return parseSocialEmbedUrl(raw) !== null;
}

// ---- Display helpers --------------------------------------------------------

export function getSocialProviderDisplayName(provider: RichSocialEmbedProvider): string {
  switch (provider) {
    case 'bluesky':
      return 'Bluesky';
    case 'reddit':
      return 'Reddit';
    case 'codepen':
      return 'CodePen';
    case 'figma':
      return 'Figma';
  }
}

export function getSocialProviderHost(provider: RichSocialEmbedProvider): string {
  switch (provider) {
    case 'bluesky':
      return 'bsky.app';
    case 'reddit':
      return 'reddit.com';
    case 'codepen':
      return 'codepen.io';
    case 'figma':
      return 'figma.com';
  }
}

export function getSocialProviderEmbedOrigin(provider: RichSocialEmbedProvider): string {
  switch (provider) {
    case 'bluesky':
      return 'https://embed.bsky.app';
    case 'reddit':
      return 'https://embed.reddit.com';
    case 'codepen':
      return 'https://codepen.io';
    case 'figma':
      return 'https://embed.figma.com';
  }
}

export function isSocialProviderInteractive(provider: RichSocialEmbedProvider): boolean {
  return provider === 'codepen' || provider === 'figma';
}

export function getSocialAvatarMonogram(embed: RichSocialEmbedBlock): string {
  if (embed.provider === 'reddit' && embed.community) {
    const clean = embed.community.replace(/^r\//i, '').trim();
    if (clean) return clean.slice(0, 2).toUpperCase();
  }
  return extractAuthorMonogram(
    embed.authorName ?? getSocialProviderDisplayName(embed.provider),
    embed.authorHandle,
  );
}

// ---- HTML tokenizer helpers -------------------------------------------------

interface OpeningTag {
  attrs: Array<[string, string]>;
  end: number;
  selfClosing: boolean;
}

function isAttrNameChar(code: number): boolean {
  return (
    (code >= 0x41 && code <= 0x5a) ||
    (code >= 0x61 && code <= 0x7a) ||
    (code >= 0x30 && code <= 0x39) ||
    code === 0x2d ||
    code === 0x5f ||
    code === 0x3a
  );
}

function parseOpeningTagAt(input: string, start: number, tagName: string): OpeningTag | null {
  if (input.charCodeAt(start) !== 0x3c) return null;
  const nameStart = start + 1;
  const nameEnd = nameStart + tagName.length;
  if (nameEnd > input.length) return null;
  if (input.slice(nameStart, nameEnd).toLowerCase() !== tagName.toLowerCase()) return null;

  const limit = Math.min(input.length, start + MAX_OPEN_TAG_BYTES);
  let i = nameEnd;
  if (i < limit) {
    const next = input.charCodeAt(i);
    if (next !== 0x20 && next !== 0x09 && next !== 0x0a && next !== 0x0d && next !== 0x3e && next !== 0x2f) {
      return null;
    }
  }

  const attrs: Array<[string, string]> = [];
  while (i < limit) {
    while (i < limit && /\s/.test(input[i]!)) i += 1;
    if (i >= limit) return null;
    if (input[i] === '>') {
      return { attrs, end: i + 1, selfClosing: false };
    }
    if (input[i] === '/' && input[i + 1] === '>') {
      return { attrs, end: i + 2, selfClosing: true };
    }
    const keyStart = i;
    while (i < limit && isAttrNameChar(input.charCodeAt(i))) i += 1;
    if (i === keyStart) return null;
    const key = input.slice(keyStart, i).toLowerCase();
    while (i < limit && /\s/.test(input[i]!)) i += 1;
    let value = '';
    if (input[i] === '=') {
      i += 1;
      while (i < limit && /\s/.test(input[i]!)) i += 1;
      if (i >= limit) return null;
      const q = input[i]!;
      if (q === '"' || q === "'") {
        i += 1;
        const valStart = i;
        while (i < limit && input[i] !== q) i += 1;
        if (i >= limit) return null;
        value = decodeHtmlEntities(input.slice(valStart, i));
        i += 1;
      } else {
        const valStart = i;
        while (i < limit && !/[\s>]/.test(input[i]!)) i += 1;
        value = decodeHtmlEntities(input.slice(valStart, i));
      }
    }
    attrs.push([key, value]);
  }
  return null;
}

function attrValue(attrs: Array<[string, string]>, key: string): string | undefined {
  const lower = key.toLowerCase();
  for (const [k, v] of attrs) {
    if (k === lower) return v;
  }
  return undefined;
}

function hasClassToken(attrs: Array<[string, string]>, token: string): boolean {
  const cls = attrValue(attrs, 'class');
  if (!cls) return false;
  const lower = token.toLowerCase();
  return cls.split(/\s+/).some((tok) => tok.toLowerCase() === lower);
}

function containsScriptTagMarker(value: string): boolean {
  return value.toLowerCase().includes('<script');
}

function findClosingTag(input: string, from: number, tagName: string): { start: number; end: number } | null {
  const needle = `</${tagName.toLowerCase()}`;
  const lower = input.toLowerCase();
  let cursor = from;
  while (cursor < lower.length) {
    const idx = lower.indexOf(needle, cursor);
    if (idx < 0) return null;
    let i = idx + needle.length;
    while (i < lower.length && /\s/.test(lower[i]!)) i += 1;
    if (lower[i] === '>') {
      return { start: idx, end: i + 1 };
    }
    cursor = idx + needle.length;
  }
  return null;
}

function trimUpTo3Spaces(line: string): string {
  let i = 0;
  while (i < 3 && line.charCodeAt(i) === 0x20) i += 1;
  return line.slice(i);
}

export function isBlueskyEmbedBlockquoteOpen(line: string): boolean {
  const trimmed = trimUpTo3Spaces(line);
  const open = parseOpeningTagAt(trimmed, 0, 'blockquote');
  return open !== null && hasClassToken(open.attrs, 'bluesky-embed');
}

export function isRedditEmbedBlockquoteOpen(line: string): boolean {
  const trimmed = trimUpTo3Spaces(line);
  const open = parseOpeningTagAt(trimmed, 0, 'blockquote');
  return open !== null && hasClassToken(open.attrs, 'reddit-embed-bq');
}

function isCompanionScriptLine(line: string, allowed: Set<string>): boolean {
  const trimmed = line.trim();
  if (!trimmed || trimmed.length > MAX_OPEN_TAG_BYTES) return false;
  const open = parseOpeningTagAt(trimmed, 0, 'script');
  if (!open) return false;
  const srcCount = open.attrs.filter(([k]) => k === 'src').length;
  if (srcCount !== 1) return false;
  const src = (attrValue(open.attrs, 'src') ?? '').trim().toLowerCase();
  if (!allowed.has(src)) return false;
  const rest = trimmed.slice(open.end).trimStart();
  return /^<\/script\s*>$/i.test(rest);
}

export function isBlueskyEmbedScriptLine(line: string): boolean {
  return isCompanionScriptLine(line, BLUESKY_SCRIPT_SRCS);
}

export function isRedditEmbedScriptLine(line: string): boolean {
  return isCompanionScriptLine(line, REDDIT_SCRIPT_SRCS);
}

function skipElementWithBody(input: string, pos: number, tagName: string): number | null {
  const open = parseOpeningTagAt(input, pos, tagName);
  if (!open) return null;
  const close = findClosingTag(input, open.end, tagName);
  return close ? close.end : input.length;
}

function matchAnyTagAt(input: string, pos: number): number | null {
  if (input.startsWith('<!--', pos)) {
    const end = input.indexOf('-->', pos + 4);
    return end >= 0 ? end + 3 : null;
  }
  if (input.charCodeAt(pos) !== 0x3c) return null;
  let i = pos + 1;
  if (input[i] === '/') i += 1;
  if (i >= input.length || !/[A-Za-z]/.test(input[i]!)) return null;
  const limit = Math.min(input.length, pos + MAX_OPEN_TAG_BYTES);
  let quote: string | null = null;
  while (i < limit) {
    const ch = input[i]!;
    if (quote) {
      if (ch === quote) quote = null;
    } else if (ch === '"' || ch === "'") {
      quote = ch;
    } else if (ch === '>') {
      return i + 1;
    }
    i += 1;
  }
  return null;
}

function stripTagsAndDecode(html: string): string {
  let raw = '';
  let i = 0;
  while (i < html.length) {
    if (html.charCodeAt(i) === 0x3c) {
      const skip =
        skipElementWithBody(html, i, 'script') ?? skipElementWithBody(html, i, 'style');
      if (skip !== null) {
        i = skip;
        continue;
      }
      const tagEnd = matchAnyTagAt(html, i);
      if (tagEnd !== null) {
        i = tagEnd;
        continue;
      }
    }
    raw += html[i]!;
    i += 1;
  }
  return decodeHtmlEntities(raw);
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
    const pos = html.indexOf('<', cursor);
    if (pos < 0) break;
    const skip =
      skipElementWithBody(html, pos, 'script') ?? skipElementWithBody(html, pos, 'style');
    if (skip !== null) {
      cursor = skip;
      continue;
    }
    const open = parseOpeningTagAt(html, pos, 'a');
    if (open) {
      const close = findClosingTag(html, open.end, 'a');
      if (!close) {
        cursor = open.end;
        continue;
      }
      const href = (attrValue(open.attrs, 'href') ?? '').trim();
      const label = stripTagsAndDecode(html.slice(open.end, close.start));
      out.push({ start: pos, href, label });
      cursor = close.end;
      continue;
    }
    cursor = pos + 1;
  }
  return out;
}

function pushTextRun(runs: RichSocialEmbedRun[], text: string): void {
  if (!text) return;
  const last = runs[runs.length - 1];
  if (last && last.kind === 'text') {
    last.text += text;
  } else {
    runs.push({ kind: 'text', text });
  }
}

function pushBreakRun(runs: RichSocialEmbedRun[]): void {
  if (runs.length > 0 && runs[runs.length - 1]!.kind !== 'break') {
    runs.push({ kind: 'break' });
  }
}

function trimRuns(runs: RichSocialEmbedRun[]): RichSocialEmbedRun[] {
  while (runs.length > 0 && runs[0]!.kind === 'break') runs.shift();
  while (runs.length > 0 && runs[runs.length - 1]!.kind === 'break') runs.pop();
  if (runs[0]?.kind === 'text') {
    runs[0].text = runs[0].text.trimStart();
    if (!runs[0].text) runs.shift();
  }
  const last = runs[runs.length - 1];
  if (last?.kind === 'text') {
    last.text = last.text.trimEnd();
    if (!last.text) runs.pop();
  }
  return runs;
}

function parseParagraphRuns(html: string): RichSocialEmbedRun[] {
  const runs: RichSocialEmbedRun[] = [];
  let i = 0;
  let textBuf = '';
  const flush = () => {
    if (!textBuf) return;
    const decoded = decodeHtmlEntities(textBuf).replace(/\r\n?/g, '\n');
    const lines = decoded.split('\n');
    lines.forEach((line, idx) => {
      if (idx > 0) pushBreakRun(runs);
      const collapsed = line.replace(/[ \t]+/g, ' ');
      pushTextRun(runs, collapsed);
    });
    textBuf = '';
  };

  while (i < html.length) {
    if (html.charCodeAt(i) === 0x3c) {
      const skip =
        skipElementWithBody(html, i, 'script') ?? skipElementWithBody(html, i, 'style');
      if (skip !== null) {
        i = skip;
        continue;
      }
      const brMatch = /^<br\s*\/?>/i.exec(html.slice(i, i + 16));
      if (brMatch) {
        flush();
        pushBreakRun(runs);
        i += brMatch[0].length;
        continue;
      }
      const aOpen = parseOpeningTagAt(html, i, 'a');
      if (aOpen) {
        const aClose = findClosingTag(html, aOpen.end, 'a');
        if (aClose) {
          flush();
          const href = (attrValue(aOpen.attrs, 'href') ?? '').trim();
          const label = stripTagsAndDecode(html.slice(aOpen.end, aClose.start)).trim();
          if (isSafeExternalHttpHref(href)) {
            runs.push({ kind: 'link', label: label || href, href });
          } else if (label) {
            pushTextRun(runs, label);
          }
          i = aClose.end;
          continue;
        }
      }
      const tagEnd = matchAnyTagAt(html, i);
      if (tagEnd !== null) {
        i = tagEnd;
        continue;
      }
    }
    textBuf += html[i]!;
    i += 1;
  }
  flush();
  return trimRuns(runs);
}

function sanitizeLang(raw?: string): string | undefined {
  if (!raw) return undefined;
  const trimmed = raw.trim();
  return LANG_RE.test(trimmed) ? trimmed : undefined;
}

function sanitizeDir(raw?: string): string | undefined {
  if (!raw) return undefined;
  const lower = raw.trim().toLowerCase();
  return lower === 'ltr' || lower === 'rtl' || lower === 'auto' ? lower : undefined;
}

function extractParagraphsAndTail(
  inner: string,
  bqAttrs: Array<[string, string]>,
): {
  paragraphs: RichSocialEmbedRun[][];
  tailHtml: string;
  lang?: string;
  dir?: string;
} {
  let lang =
    sanitizeLang(attrValue(bqAttrs, 'data-lang')) ?? sanitizeLang(attrValue(bqAttrs, 'lang'));
  let dir = sanitizeDir(attrValue(bqAttrs, 'dir'));
  const paragraphs: RichSocialEmbedRun[][] = [];
  let tailHtml = '';
  let cursor = 0;

  while (cursor < inner.length) {
    const pos = inner.indexOf('<', cursor);
    if (pos < 0) {
      tailHtml += inner.slice(cursor);
      break;
    }
    const skip =
      skipElementWithBody(inner, pos, 'script') ?? skipElementWithBody(inner, pos, 'style');
    if (skip !== null) {
      tailHtml += inner.slice(cursor, pos);
      cursor = skip;
      continue;
    }
    const pOpen = parseOpeningTagAt(inner, pos, 'p');
    if (pOpen) {
      tailHtml += inner.slice(cursor, pos);
      if (!lang) lang = sanitizeLang(attrValue(pOpen.attrs, 'lang'));
      if (!dir) dir = sanitizeDir(attrValue(pOpen.attrs, 'dir'));
      const pClose = findClosingTag(inner, pOpen.end, 'p');
      if (!pClose) {
        const runs = parseParagraphRuns(inner.slice(pOpen.end));
        if (runs.length > 0) paragraphs.push(runs);
        cursor = inner.length;
        break;
      }
      const runs = parseParagraphRuns(inner.slice(pOpen.end, pClose.start));
      if (runs.length > 0) paragraphs.push(runs);
      cursor = pClose.end;
      continue;
    }
    tailHtml += inner.slice(cursor, pos + 1);
    cursor = pos + 1;
  }

  if (paragraphs.length === 0) {
    const fallbackRuns = parseParagraphRuns(inner);
    if (fallbackRuns.length > 0) paragraphs.push(fallbackRuns);
  }

  return { paragraphs, tailHtml, lang, dir };
}

function cleanCaption(raw: string): string | undefined {
  const trimmed = raw.trim().replace(/\s+/g, ' ');
  return trimmed ? trimmed.slice(0, 512) : undefined;
}

function parseBlueskyAttribution(prefix: string): { authorName?: string; authorHandle?: string } {
  const cleaned = prefix
    .replace(/^[\s\u2014\u2013-]+/, '')
    .trim();
  if (!cleaned) return {};
  const match = /^(.*?)\s*\(@([A-Za-z0-9.-]{3,253})\)\s*$/.exec(cleaned);
  if (match) {
    const name = match[1]!.trim();
    const handle = match[2]!.toLowerCase();
    return {
      ...(name ? { authorName: name } : {}),
      ...(isValidBlueskyHandle(handle) ? { authorHandle: handle } : {}),
    };
  }
  return { authorName: cleaned };
}

// ---- Top-level parsers ------------------------------------------------------

function parseBlueskyBlockquote(input: string, index: number): RichSocialEmbedBlock | null {
  const trimmed = input.trim();
  if (!trimmed || trimmed.length > MAX_BLOCKQUOTE_EMBED_BYTES) return null;
  const open = parseOpeningTagAt(trimmed, 0, 'blockquote');
  if (!open || !hasClassToken(open.attrs, 'bluesky-embed')) return null;
  if (open.attrs.some(([, v]) => containsScriptTagMarker(v))) return null;
  const close = findClosingTag(trimmed, open.end, 'blockquote');
  if (!close) return null;
  const inner = trimmed.slice(open.end, close.start);
  const trailing = trimmed.slice(close.end).trim();
  if (trailing && !isBlueskyEmbedScriptLine(trailing)) return null;

  const rawUri = attrValue(open.attrs, 'data-bluesky-uri');
  const atUri = rawUri !== undefined ? parseBlueskyAtUri(rawUri) : null;
  if (rawUri !== undefined && !atUri) return null;

  const { paragraphs, tailHtml, lang, dir } = extractParagraphsAndTail(inner, open.attrs);
  const tailLinks = collectAnchorLinks(tailHtml);
  let linkUrl: ParsedSocialEmbedUrl | null = null;
  let dateLabel: string | undefined;
  let attributionPrefix = stripTagsAndDecode(tailHtml);

  for (let i = tailLinks.length - 1; i >= 0; i -= 1) {
    const parsed = parseBlueskyUrl(tailLinks[i]!.href);
    if (parsed) {
      linkUrl = parsed;
      const lbl = tailLinks[i]!.label.trim();
      dateLabel = lbl && !parseBlueskyUrl(lbl) ? lbl : undefined;
      attributionPrefix = stripTagsAndDecode(tailHtml.slice(0, tailLinks[i]!.start));
      break;
    }
  }
  if (!linkUrl) {
    const allLinks = collectAnchorLinks(inner);
    for (let i = allLinks.length - 1; i >= 0; i -= 1) {
      const parsed = parseBlueskyUrl(allLinks[i]!.href);
      if (parsed) {
        linkUrl = parsed;
        const lbl = allLinks[i]!.label.trim();
        dateLabel = lbl && !parseBlueskyUrl(lbl) ? lbl : undefined;
        break;
      }
    }
  }

  let itemId: string;
  let canonicalUrl: string;
  let embedUrl: string;
  let urlHandle: string | undefined;

  if (atUri && linkUrl) {
    const linkRkey = linkUrl.itemId.split('/').pop();
    if (linkRkey !== atUri.rkey) return null;
    itemId = linkUrl.itemId;
    canonicalUrl = linkUrl.canonicalUrl;
    embedUrl = `https://embed.bsky.app/embed/${atUri.actor}/app.bsky.feed.post/${atUri.rkey}`;
    urlHandle = linkUrl.authorHandle ?? (isValidBlueskyDid(atUri.actor) ? undefined : atUri.actor);
  } else if (atUri) {
    itemId = `${atUri.actor}/${atUri.rkey}`;
    canonicalUrl = `https://bsky.app/profile/${atUri.actor}/post/${atUri.rkey}`;
    embedUrl = `https://embed.bsky.app/embed/${atUri.actor}/app.bsky.feed.post/${atUri.rkey}`;
    urlHandle = isValidBlueskyDid(atUri.actor) ? undefined : atUri.actor;
  } else if (linkUrl) {
    itemId = linkUrl.itemId;
    canonicalUrl = linkUrl.canonicalUrl;
    embedUrl = linkUrl.embedUrl;
    urlHandle = linkUrl.authorHandle;
  } else {
    return null;
  }

  const attr = parseBlueskyAttribution(attributionPrefix);
  const authorHandle = attr.authorHandle ?? urlHandle;

  return {
    index,
    startLine: 1,
    source: trimmed,
    sourceKind: 'html',
    provider: 'bluesky',
    itemId,
    resourceKind: 'post',
    url: canonicalUrl,
    embedUrl,
    ...(attr.authorName ? { authorName: attr.authorName } : {}),
    ...(authorHandle ? { authorHandle } : {}),
    ...(dateLabel ? { dateLabel } : {}),
    ...(lang ? { lang } : {}),
    ...(dir ? { dir } : {}),
    ...(paragraphs.length > 0 ? { paragraphs } : {}),
  };
}

function parseRedditBlockquote(input: string, index: number): RichSocialEmbedBlock | null {
  const trimmed = input.trim();
  if (!trimmed || trimmed.length > MAX_BLOCKQUOTE_EMBED_BYTES) return null;
  const open = parseOpeningTagAt(trimmed, 0, 'blockquote');
  if (!open || !hasClassToken(open.attrs, 'reddit-embed-bq')) return null;
  if (open.attrs.some(([, v]) => containsScriptTagMarker(v))) return null;
  const close = findClosingTag(trimmed, open.end, 'blockquote');
  if (!close) return null;
  const inner = trimmed.slice(open.end, close.start);
  const trailing = trimmed.slice(close.end).trim();
  if (trailing && !isRedditEmbedScriptLine(trailing)) return null;

  const { paragraphs, lang, dir } = extractParagraphsAndTail(inner, open.attrs);
  const links = collectAnchorLinks(inner);

  let primary: { parsed: ParsedSocialEmbedUrl; label: string } | null = null;
  let discussionTitle: string | undefined;
  let authorHandle: string | undefined;

  for (const link of links) {
    const parsed = parseRedditUrl(link.href);
    if (parsed) {
      const label = link.label.trim().replace(/\s+/g, ' ');
      if (!primary) {
        primary = { parsed, label };
      } else if (!discussionTitle && label && !parseRedditUrl(label)) {
        discussionTitle = label;
      }
      continue;
    }
    if (!authorHandle) {
      authorHandle = parseRedditUserHandle(link.href) ?? parseRedditUserHandle(link.label);
    }
  }
  if (!primary) return null;
  const title =
    primary.label &&
    !parseRedditUrl(primary.label) &&
    !(primary.parsed.resourceKind === 'comment' && primary.label.toLowerCase() === 'comment')
      ? primary.label
      : discussionTitle;

  return {
    index,
    startLine: 1,
    source: trimmed,
    sourceKind: 'html',
    provider: 'reddit',
    itemId: primary.parsed.itemId,
    resourceKind: primary.parsed.resourceKind,
    url: primary.parsed.canonicalUrl,
    embedUrl: primary.parsed.embedUrl,
    ...(title ? { title } : {}),
    ...(authorHandle ? { authorHandle } : {}),
    ...(primary.parsed.community ? { community: primary.parsed.community } : {}),
    ...(lang ? { lang } : {}),
    ...(dir ? { dir } : {}),
    ...(paragraphs.length > 0 ? { paragraphs } : {}),
  };
}

function parseIframeEmbed(input: string, index: number): RichSocialEmbedBlock | null {
  const trimmed = input.trim();
  if (!trimmed || trimmed.length > MAX_IFRAME_EMBED_BYTES) return null;
  const open = parseOpeningTagAt(trimmed, 0, 'iframe');
  if (!open) return null;
  if (open.attrs.filter(([k]) => k === 'src').length !== 1) return null;
  if (open.attrs.some(([, v]) => containsScriptTagMarker(v))) return null;

  const tail = trimmed.slice(open.end).trim();
  if (!tail) {
    if (!open.selfClosing) return null;
  } else {
    if (open.selfClosing) return null;
    const close = findClosingTag(tail, 0, 'iframe');
    if (!close) return null;
    if (tail.slice(0, close.start).includes('<') || tail.slice(close.end).trim().length > 0) {
      return null;
    }
  }

  const rawSrc = (attrValue(open.attrs, 'src') ?? '').trim();
  const normalizedSrc = rawSrc.startsWith('//') ? `https:${rawSrc}` : rawSrc;
  const parsed = parseSocialEmbedUrl(normalizedSrc);
  if (!parsed) return null;

  const rawTitle = (attrValue(open.attrs, 'title') ?? '').trim();
  const caption =
    rawTitle && !GENERIC_IFRAME_TITLES.has(rawTitle.toLowerCase()) ? rawTitle : undefined;

  return {
    index,
    startLine: 1,
    source: trimmed,
    sourceKind: 'html',
    provider: parsed.provider,
    itemId: parsed.itemId,
    resourceKind: parsed.resourceKind,
    url: parsed.canonicalUrl,
    embedUrl: parsed.embedUrl,
    ...(parsed.authorHandle ? { authorHandle: parsed.authorHandle } : {}),
    ...(parsed.community ? { community: parsed.community } : {}),
    ...(caption ? { caption } : {}),
  };
}

function extractMdImageUrl(destInner: string): string | null {
  const trimmed = destInner.trim();
  if (trimmed.startsWith('<')) {
    const end = trimmed.indexOf('>');
    if (end <= 1) return null;
    return trimmed.slice(1, end).trim();
  }
  const spaceIdx = trimmed.search(/\s/);
  return spaceIdx >= 0 ? trimmed.slice(0, spaceIdx) : trimmed;
}

function parseMarkdownImageEmbed(input: string, index: number): RichSocialEmbedBlock | null {
  const trimmed = input.trim();
  if (!trimmed || trimmed.includes('\n') || trimmed.length > MAX_OPEN_TAG_BYTES) return null;

  if (trimmed.startsWith('![[') && trimmed.endsWith(']]')) {
    const inner = trimmed.slice(3, -2);
    if (inner.includes(']]') || inner.includes('[[')) return null;
    const pipeIdx = inner.indexOf('|');
    const rawUrl = (pipeIdx >= 0 ? inner.slice(0, pipeIdx) : inner).trim();
    const rawDisplay = pipeIdx >= 0 ? inner.slice(pipeIdx + 1).trim() : '';
    const parsed = parseSocialEmbedUrl(rawUrl);
    if (!parsed) return null;
    const caption = cleanCaption(rawDisplay);
    return {
      index,
      startLine: 1,
      source: trimmed,
      sourceKind: 'markdownImage',
      provider: parsed.provider,
      itemId: parsed.itemId,
      resourceKind: parsed.resourceKind,
      url: parsed.canonicalUrl,
      embedUrl: parsed.embedUrl,
      ...(parsed.authorHandle ? { authorHandle: parsed.authorHandle } : {}),
      ...(parsed.community ? { community: parsed.community } : {}),
      ...(caption ? { caption } : {}),
    };
  }

  if (!trimmed.startsWith('![') || !trimmed.endsWith(')')) return null;
  let closeBracket = -1;
  for (let i = 2; i < trimmed.length; i += 1) {
    if (trimmed[i] === '\\' && i + 1 < trimmed.length) {
      i += 1;
      continue;
    }
    if (trimmed[i] === ']') {
      closeBracket = i;
      break;
    }
  }
  if (closeBracket < 0 || trimmed[closeBracket + 1] !== '(') return null;
  const alt = trimmed.slice(2, closeBracket);
  const destInner = trimmed.slice(closeBracket + 2, -1).trim();
  const rawUrl = extractMdImageUrl(destInner);
  if (!rawUrl) return null;
  const parsed = parseSocialEmbedUrl(rawUrl);
  if (!parsed) return null;
  const caption = cleanCaption(alt);

  return {
    index,
    startLine: 1,
    source: trimmed,
    sourceKind: 'markdownImage',
    provider: parsed.provider,
    itemId: parsed.itemId,
    resourceKind: parsed.resourceKind,
    url: parsed.canonicalUrl,
    embedUrl: parsed.embedUrl,
    ...(parsed.authorHandle ? { authorHandle: parsed.authorHandle } : {}),
    ...(parsed.community ? { community: parsed.community } : {}),
    ...(caption ? { caption } : {}),
  };
}

/**
 * Pure TypeScript fallback mirroring `brulion-markdown::socialembed::parse_social_embed`.
 * Never executes scripts or accesses the network.
 */
export function parseSocialEmbedFallback(
  rawText: string,
  index = 0,
): RichSocialEmbedBlock | null {
  return (
    parseBlueskyBlockquote(rawText, index) ??
    parseRedditBlockquote(rawText, index) ??
    parseIframeEmbed(rawText, index) ??
    parseMarkdownImageEmbed(rawText, index)
  );
}

/**
 * Builds canonical Markdown snippet for insertion from the `/` Slash Menu picker.
 */
export function buildSocialMarkdownSnippet(
  rawInput: string,
  captionInput = '',
): { parsed: ParsedSocialEmbedUrl; markdown: string; caption?: string } | null {
  const trimmed = rawInput.trim();
  if (!trimmed) return null;
  const direct = parseSocialEmbedUrl(trimmed);
  const fromHtml = !direct ? parseSocialEmbedFallback(trimmed) : null;
  const parsed =
    direct ??
    (fromHtml
      ? {
          provider: fromHtml.provider,
          itemId: fromHtml.itemId,
          resourceKind: fromHtml.resourceKind,
          ...(fromHtml.authorHandle ? { authorHandle: fromHtml.authorHandle } : {}),
          ...(fromHtml.community ? { community: fromHtml.community } : {}),
          canonicalUrl: fromHtml.url,
          embedUrl: fromHtml.embedUrl,
        }
      : null);
  if (!parsed) return null;

  const caption = cleanCaption(captionInput) ?? fromHtml?.caption;
  if (fromHtml && fromHtml.paragraphs && fromHtml.paragraphs.length > 0 && !captionInput.trim()) {
    return { parsed, markdown: fromHtml.source };
  }
  const safeAlt = (caption ?? '').replace(/[[\]\r\n]/g, ' ').trim();
  const markdown = safeAlt
    ? `![${safeAlt}](${parsed.canonicalUrl})`
    : `![](${parsed.canonicalUrl})`;
  return { parsed, markdown, ...(safeAlt ? { caption: safeAlt } : {}) };
}
