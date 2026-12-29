/**
 * Helpers for pictures from the internet in notes (`docs/SYNTAX.md` §2 "Pictures from the
 * internet"), mirroring `rust/crates/brulion-webpicture/src/picture.rs`.
 */

const PRIVATE_SUFFIXES = [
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
] as const;

/**
 * Parses `target` as an `http:` or `https:` URL with a non-empty host.
 * Other schemes (`mailto:`, `ftp:`, `data:`, `file:`, `javascript:`, relative paths) return `null`.
 */
export function parseWebPictureUrl(target: string): URL | null {
  const trimmed = target.trim();
  if (!/^https?:\/\//i.test(trimmed)) return null;
  try {
    const url = new URL(trimmed);
    if ((url.protocol !== 'http:' && url.protocol !== 'https:') || !url.hostname) {
      return null;
    }
    return url;
  } catch {
    return null;
  }
}

/** True when `target` is an `http:` or `https:` URL with a host. */
export function isWebPictureUrl(target: string): boolean {
  return parseWebPictureUrl(target) !== null;
}

/**
 * Display name for a remote media embed (`![[https://…/clip.mp3?token=…|Alias]]`):
 * prefers an explicit alias, else the decoded last path segment (query/fragment dropped so
 * secret query tokens are never shown before consent), else the host.
 */
export function remoteMediaDisplayName(url: URL, explicitLabel?: string): string {
  const label = explicitLabel?.trim();
  if (label) return label;
  const lastSegment = url.pathname.split('/').filter(Boolean).pop();
  if (!lastSegment) return url.host;
  try {
    return decodeURIComponent(lastSegment);
  } catch {
    return lastSegment;
  }
}

/** Parses a strict dotted-quad IPv4 address (`a.b.c.d`) into an unsigned 32-bit integer. */
function parseIpv4(input: string): number | null {
  const parts = input.split('.');
  if (parts.length !== 4) return null;
  let value = 0;
  for (const part of parts) {
    if (!/^\d{1,3}$/.test(part)) return null;
    const n = Number(part);
    if (n > 255) return null;
    value = ((value << 8) | n) >>> 0;
  }
  return value;
}

/** Parses an IPv6 literal (without brackets; supports `::` and trailing dotted-quad IPv4) into 16 bytes. */
function parseIpv6Bytes(input: string): Uint8Array | null {
  if (!input.includes(':')) return null;
  // Strip optional zone ID (e.g. `fe80::1%eth0` or URL-encoded `%25eth0`).
  const zoneIdx = input.indexOf('%');
  const addr = zoneIdx >= 0 ? input.slice(0, zoneIdx) : input;

  const halves = addr.split('::');
  if (halves.length > 2) return null;

  const parseGroups = (side: string): number[] | null => {
    if (!side) return [];
    const tokens = side.split(':');
    const out: number[] = [];
    for (let i = 0; i < tokens.length; i += 1) {
      const tok = tokens[i]!;
      if (tok.includes('.')) {
        if (i !== tokens.length - 1) return null;
        const v4 = parseIpv4(tok);
        if (v4 === null) return null;
        out.push((v4 >>> 16) & 0xffff, v4 & 0xffff);
      } else {
        if (!/^[0-9a-f]{1,4}$/.test(tok)) return null;
        out.push(Number.parseInt(tok, 16));
      }
    }
    return out;
  };

  const left = parseGroups(halves[0]!);
  if (!left) return null;
  const right = halves.length === 2 ? parseGroups(halves[1]!) : [];
  if (!right) return null;

  let groups: number[];
  if (halves.length === 2) {
    const missing = 8 - (left.length + right.length);
    if (missing < 1) return null;
    groups = [...left, ...Array.from({ length: missing }, () => 0), ...right];
  } else {
    if (left.length !== 8) return null;
    groups = left;
  }

  const bytes = new Uint8Array(16);
  for (let i = 0; i < 8; i += 1) {
    bytes[i * 2] = (groups[i]! >>> 8) & 0xff;
    bytes[i * 2 + 1] = groups[i]! & 0xff;
  }
  return bytes;
}

/** Extracts an IPv4 address from a direct IPv4 value or an IPv4-mapped / unspecified IPv6 address. */
function ipv4FromIpv6(b: Uint8Array): number | null {
  for (let i = 0; i < 10; i += 1) {
    if (b[i] !== 0) return null;
  }
  const low = ((b[12]! << 24) | (b[13]! << 16) | (b[14]! << 8) | b[15]!) >>> 0;
  if (b[10] === 0xff && b[11] === 0xff) return low;
  if (b[10] === 0 && b[11] === 0 && low === 0) return 0;
  return null;
}

function isPrivateIpv4(v4: number): boolean {
  return (
    v4 >>> 24 === 0 || // 0.0.0.0/8, "this host"
    ((v4 & 0xffc0_0000) >>> 0) === 0x6440_0000 || // 100.64.0.0/10, shared address space (Tailscale/CGNAT)
    v4 >>> 24 === 127 || // 127.0.0.0/8, loopback
    v4 >>> 24 === 10 || // 10.0.0.0/8, private use
    ((v4 & 0xfff0_0000) >>> 0) === 0xac10_0000 || // 172.16.0.0/12, private use
    ((v4 & 0xffff_0000) >>> 0) === 0xc0a8_0000 || // 192.168.0.0/16, private use
    ((v4 & 0xffff_0000) >>> 0) === 0xa9fe_0000 // 169.254.0.0/16, link-local
  );
}

/**
 * True when `host` (typically `URL.hostname`) names this device or a private network:
 * loopback, private-use (10/8, 172.16/12, 192.168/16, fc00::/7), shared (100.64/10: CGNAT,
 * Tailscale), link-local (169.254/16, fe80::/10), site-local (fec0::/10), unspecified
 * (0.0.0.0/8, ::), IPv4-mapped forms thereof, single-label names (`localhost`, `nas`), or
 * home/private suffixes (`.localhost`, `.local`, `.lan`, `.home`, `.home.arpa`, `.internal`,
 * `.intranet`, `.corp`, `.private`, `.localdomain`, `.fritz.box`). Names are never resolved.
 */
export function isPrivateHost(host: string): boolean {
  let name = host.trim().toLowerCase();
  if (name.startsWith('[') && name.endsWith(']')) {
    name = name.slice(1, -1);
  }
  if (name.endsWith('.')) {
    name = name.slice(0, -1);
  }
  if (!name) return false;

  const v4 = parseIpv4(name);
  if (v4 !== null) {
    return isPrivateIpv4(v4);
  }

  const v6 = parseIpv6Bytes(name);
  if (v6 !== null) {
    const mapped = ipv4FromIpv6(v6);
    if (mapped !== null) {
      return isPrivateIpv4(mapped);
    }
    const isLoopback =
      v6.slice(0, 15).every((byte) => byte === 0) && v6[15] === 1; // ::1
    const isSiteLocal = v6[0] === 0xfe && (v6[1]! & 0xc0) === 0xc0; // fec0::/10
    const isLinkLocal = v6[0] === 0xfe && (v6[1]! & 0xc0) === 0x80; // fe80::/10
    const isUniqueLocal = (v6[0]! & 0xfe) === 0xfc; // fc00::/7
    return isLoopback || isSiteLocal || isLinkLocal || isUniqueLocal;
  }

  if (!name.includes('.')) {
    return true;
  }
  const dotted = `.${name}`;
  return PRIVATE_SUFFIXES.some((suffix) => dotted.endsWith(suffix));
}
