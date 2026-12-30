import { parseMediaEmbedUrl } from './mediaEmbedFallback';
import { parseSocialEmbedUrl } from './socialEmbedFallback';
import { parseXPostUrl } from './xEmbedFallback';
import { parseYouTubeUrl } from './youtubeEmbedFallback';

export interface StandaloneWebBookmark {
  /** Normalized `http://` or `https://` URL. */
  url: string;
  /** Optional explicit Markdown link label (`[label](url)`). */
  label?: string;
  /** Parsed hostname (lowercased, brackets stripped for IPv6). */
  hostname: string;
  /** True when the host is loopback, RFC1918, link-local, CGNAT, ULA, local DNS, or obfuscated IP. */
  isPrivateHost: boolean;
}

const DIRECT_MEDIA_EXT_RE =
  /\.(?:png|jpe?g|jpe|gif|webp|avif|svg|bmp|ico|mp3|wav|ogg|m4a|flac|aac|opus|mp4|webm|mov|ogv|m4v|mkv|pdf)$/i;

const PRIVATE_DNS_SUFFIXES = [
  '.localhost',
  '.local',
  '.lan',
  '.home',
  '.home.arpa',
  '.internal',
  '.intranet',
  '.corp',
  '.private',
  '.localdomain',
  '.fritz.box',
];

const STANDALONE_BARE_URL_RE = /^<?(https?:\/\/[^\s<>]+)>?$/i;
const STANDALONE_MD_LINK_RE = /^\[([^\]\n]+)\]\(\s*<?(https?:\/\/[^\s<>)]+)>?(?:\s+(?:"[^"\n]*"|'[^'\n]*'))?\s*\)$/i;

function parseIpv4Int(raw: string): number | null {
  const parts = raw.split('.');
  if (parts.length === 1) {
    if (!/^(?:0x[0-9a-f]+|0[0-7]*|[1-9][0-9]*)$/i.test(parts[0]!)) return null;
    const n = parseInetPart(parts[0]!);
    return n !== null && n >= 0 && n <= 0xffff_ffff ? n >>> 0 : null;
  }
  if (parts.length !== 4) return null;
  const nums: number[] = [];
  for (const part of parts) {
    if (!part || !/^(?:0x[0-9a-f]+|0[0-7]*|[1-9][0-9]*)$/i.test(part)) return null;
    const n = parseInetPart(part);
    if (n === null || n < 0 || n > 255) return null;
    nums.push(n);
  }
  return (((nums[0]! << 24) | (nums[1]! << 16) | (nums[2]! << 8) | nums[3]!) >>> 0);
}

function parseInetPart(part: string): number | null {
  if (/^0x/i.test(part)) {
    const n = Number.parseInt(part.slice(2), 16);
    return Number.isFinite(n) ? n : null;
  }
  if (part.length > 1 && part.startsWith('0')) {
    const n = Number.parseInt(part, 8);
    return Number.isFinite(n) ? n : null;
  }
  const n = Number.parseInt(part, 10);
  return Number.isFinite(n) ? n : null;
}

function isPrivateIpv4(v4: number): boolean {
  return (
    v4 >>> 24 === 0 || // 0.0.0.0/8
    (v4 & 0xffc0_0000) >>> 0 === 0x6440_0000 || // 100.64.0.0/10 CGNAT
    v4 >>> 24 === 127 || // 127.0.0.0/8 loopback
    v4 >>> 24 === 10 || // 10.0.0.0/8 private
    (v4 & 0xfff0_0000) >>> 0 === 0xac10_0000 || // 172.16.0.0/12 private
    (v4 & 0xffff_0000) >>> 0 === 0xc0a8_0000 || // 192.168.0.0/16 private
    (v4 & 0xffff_0000) >>> 0 === 0xa9fe_0000 // 169.254.0.0/16 link-local
  );
}

function isPrivateIpv6(addr: string): boolean {
  const withoutZone = addr.split('%')[0]!.toLowerCase();
  if (withoutZone === '::' || withoutZone === '::1') return true;
  if (withoutZone.startsWith('fc') || withoutZone.startsWith('fd')) return true; // ULA fc00::/7
  if (/^fe[89ab]/.test(withoutZone)) return true; // link-local fe80::/10
  // IPv4-mapped IPv6: ::ffff:a.b.c.d or ::ffff:xxxx:yyyy
  const mappedDotted = /^::ffff:(\d{1,3}(?:\.\d{1,3}){3})$/.exec(withoutZone);
  if (mappedDotted) {
    const v4 = parseIpv4Int(mappedDotted[1]!);
    return v4 !== null ? isPrivateIpv4(v4) : true;
  }
  const mappedHex = /^::ffff:([0-9a-f]{1,4}):([0-9a-f]{1,4})$/.exec(withoutZone);
  if (mappedHex) {
    const hi = Number.parseInt(mappedHex[1]!, 16);
    const lo = Number.parseInt(mappedHex[2]!, 16);
    return isPrivateIpv4((((hi << 16) | lo) >>> 0));
  }
  return false;
}

/**
 * Mirrors `brulion-webpicture::is_private_host` on the client so private/loopback/local-network
 * bookmarks are surfaced immediately as refused without issuing any request.
 * The Rust backend ALWAYS re-validates independently (including DNS resolution and redirects).
 */
export function isPrivatePreviewHost(rawHost: string): boolean {
  let name = rawHost.trim().toLowerCase();
  if (name.startsWith('[') && name.endsWith(']')) {
    name = name.slice(1, -1);
  }
  while (name.endsWith('.')) {
    name = name.slice(0, -1);
  }
  if (!name) return true;
  if (name.includes(':')) {
    return isPrivateIpv6(name);
  }
  const ipv4 = parseIpv4Int(name);
  if (ipv4 !== null) {
    return isPrivateIpv4(ipv4);
  }
  // Single-label hosts (e.g. `localhost`, `intranet`, `router`) are local-only.
  if (!name.includes('.')) {
    return true;
  }
  const dotted = `.${name}`;
  return PRIVATE_DNS_SUFFIXES.some((suffix) => dotted.endsWith(suffix));
}

function isDedicatedEmbedProvider(url: string): boolean {
  return (
    parseXPostUrl(url) !== null ||
    parseYouTubeUrl(url) !== null ||
    parseMediaEmbedUrl(url) !== null ||
    parseSocialEmbedUrl(url) !== null
  );
}

/**
 * Detects a standalone external web bookmark URL on its own line (`https://example.com`,
 * `<https://example.com>`, or `[Title](https://example.com)`), excluding dedicated embed
 * providers (X, YouTube, Vimeo, Spotify, SoundCloud, Loom, Bluesky, Reddit, CodePen, Figma),
 * direct media/image/PDF URLs, non-http(s) schemes, and URLs with userinfo credentials.
 */
export function parseStandaloneWebBookmark(rawText: string): StandaloneWebBookmark | null {
  const trimmed = rawText.trim();
  if (!trimmed || trimmed.includes('\n')) return null;

  let rawUrl: string | undefined;
  let label: string | undefined;

  const bareMatch = STANDALONE_BARE_URL_RE.exec(trimmed);
  if (bareMatch) {
    rawUrl = bareMatch[1];
  } else {
    const mdMatch = STANDALONE_MD_LINK_RE.exec(trimmed);
    if (mdMatch) {
      label = mdMatch[1]?.trim() || undefined;
      rawUrl = mdMatch[2];
    }
  }

  if (!rawUrl || rawUrl.length > 2048) return null;
  for (let i = 0; i < rawUrl.length; i += 1) {
    const code = rawUrl.charCodeAt(i);
    if (code < 0x20 || code === 0x7f) return null;
  }

  let parsed: URL;
  try {
    parsed = new URL(rawUrl);
  } catch {
    return null;
  }

  if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') return null;
  if (parsed.username || parsed.password) return null;

  const hostname = parsed.hostname.toLowerCase();
  if (!hostname) return null;

  if (DIRECT_MEDIA_EXT_RE.test(parsed.pathname)) return null;
  if (isDedicatedEmbedProvider(parsed.href)) return null;

  const hostWithoutBrackets =
    hostname.startsWith('[') && hostname.endsWith(']') ? hostname.slice(1, -1) : hostname;

  return {
    url: parsed.href,
    label,
    hostname: hostWithoutBrackets,
    isPrivateHost: isPrivatePreviewHost(hostname),
  };
}
