import { isPrivatePreviewHost } from './webLinkPreview';

const DIRECT_BINARY_EXT_RE =
  /\.(?:png|jpe?g|jpe|gif|webp|avif|svg|bmp|ico|mp3|wav|ogg|m4a|flac|aac|opus|mp4|webm|mov|ogv|m4v|mkv|pdf|zip|gz|tar|7z|rar|dmg|exe|apk|aab|wasm|bin|iso)$/i;

const BARE_URL_RE = /^<?(https?:\/\/[^\s<>]+)>?$/i;
const MD_EMBED_RE = /^!\[[^\]\n]*\]\(\s*<?(https?:\/\/[^\s<>)]+)>?\s*\)$/i;
const WIKI_EMBED_RE = /^!\[\[\s*(https?:\/\/[^\]|\s]+)(?:\|[^\]]*)?\s*\]\]$/i;
const VIDEO_MACRO_RE = /^\{\{video\s+(https?:\/\/[^\s}]+)\s*\}\}$/i;

/**
 * Extracts a single standalone public `http(s)` URL suitable for offline archiving from raw text
 * or URL-form embed syntax (`https://...`, `<https://...>`, `![](url)`, `![[url|Caption]]`,
 * `{{video url}}`).
 *
 * Returns `null` for already-archived `<blockquote>` HTML, multi-line text, non-`http(s)` schemes,
 * URLs with userinfo credentials, private/loopback/local-DNS hosts, and direct binary files.
 */
export function extractArchivableStandaloneUrl(rawText: string): string | null {
  const trimmed = rawText.trim();
  if (!trimmed || trimmed.includes('\n')) return null;
  if (trimmed.toLowerCase().startsWith('<blockquote')) return null;

  const candidate =
    BARE_URL_RE.exec(trimmed)?.[1] ??
    MD_EMBED_RE.exec(trimmed)?.[1] ??
    WIKI_EMBED_RE.exec(trimmed)?.[1] ??
    VIDEO_MACRO_RE.exec(trimmed)?.[1];
  if (!candidate || candidate.length > 2048) return null;

  for (let i = 0; i < candidate.length; i += 1) {
    const code = candidate.charCodeAt(i);
    if (code < 0x20 || code === 0x7f) return null;
  }

  let parsed: URL;
  try {
    parsed = new URL(candidate);
  } catch {
    return null;
  }
  if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') return null;
  if (parsed.username || parsed.password) return null;
  if (!parsed.hostname || isPrivatePreviewHost(parsed.hostname)) return null;
  if (DIRECT_BINARY_EXT_RE.test(parsed.pathname)) return null;

  return parsed.href;
}
