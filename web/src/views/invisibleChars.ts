/*
 * Detection and visualization helpers for hidden Unicode bidirectional (BiDi / Trojan Source,
 * CVE-2021-42574) and zero-width / invisible format characters in ACP tool approvals and code diffs.
 *
 * Intentionally produces zero false positives on ordinary Latin, Polish (`ąćęłńóśźżĄĆĘŁŃÓŚŹŻ`),
 * German (`äöüßÄÖÜ`), emoji (including compound ZWJ emoji sequences), and standard whitespace
 * (` `, `\t`, `\r`, `\n`).
 */

export type InvisibleCharCategory = 'bidi' | 'zero-width';

export interface InvisibleCharSpec {
  codePoint: number;
  code: string;
  name: string;
  shortName: string;
  category: InvisibleCharCategory;
}

export interface InvisibleCharMatch extends InvisibleCharSpec {
  /** UTF-16 code-unit index within the scanned string (or concatenated offset for multi-string scans). */
  index: number;
}

export interface InvisibleCharCount {
  code: string;
  name: string;
  shortName: string;
  category: InvisibleCharCategory;
  count: number;
}

export interface InvisibleCharSummary {
  total: number;
  bidiCount: number;
  zeroWidthCount: number;
  hasBidi: boolean;
  matches: InvisibleCharMatch[];
  uniqueCodes: InvisibleCharCount[];
}

export type InvisibleTextSegment =
  | { kind: 'text'; text: string }
  | { kind: 'invisible'; match: InvisibleCharMatch };

const SPEC_ENTRIES: readonly InvisibleCharSpec[] = [
  // BiDi overrides, embeddings, isolates, and directional marks (Trojan Source)
  { codePoint: 0x061c, code: 'U+061C', name: 'ARABIC LETTER MARK', shortName: 'ALM', category: 'bidi' },
  { codePoint: 0x200e, code: 'U+200E', name: 'LEFT-TO-RIGHT MARK', shortName: 'LRM', category: 'bidi' },
  { codePoint: 0x200f, code: 'U+200F', name: 'RIGHT-TO-LEFT MARK', shortName: 'RLM', category: 'bidi' },
  { codePoint: 0x202a, code: 'U+202A', name: 'LEFT-TO-RIGHT EMBEDDING', shortName: 'LRE', category: 'bidi' },
  { codePoint: 0x202b, code: 'U+202B', name: 'RIGHT-TO-LEFT EMBEDDING', shortName: 'RLE', category: 'bidi' },
  { codePoint: 0x202c, code: 'U+202C', name: 'POP DIRECTIONAL FORMATTING', shortName: 'PDF', category: 'bidi' },
  { codePoint: 0x202d, code: 'U+202D', name: 'LEFT-TO-RIGHT OVERRIDE', shortName: 'LRO', category: 'bidi' },
  { codePoint: 0x202e, code: 'U+202E', name: 'RIGHT-TO-LEFT OVERRIDE', shortName: 'RLO', category: 'bidi' },
  { codePoint: 0x2066, code: 'U+2066', name: 'LEFT-TO-RIGHT ISOLATE', shortName: 'LRI', category: 'bidi' },
  { codePoint: 0x2067, code: 'U+2067', name: 'RIGHT-TO-LEFT ISOLATE', shortName: 'RLI', category: 'bidi' },
  { codePoint: 0x2068, code: 'U+2068', name: 'FIRST STRONG ISOLATE', shortName: 'FSI', category: 'bidi' },
  { codePoint: 0x2069, code: 'U+2069', name: 'POP DIRECTIONAL ISOLATE', shortName: 'PDI', category: 'bidi' },
  // Zero-width and invisible format characters
  { codePoint: 0x00ad, code: 'U+00AD', name: 'SOFT HYPHEN', shortName: 'SHY', category: 'zero-width' },
  { codePoint: 0x200b, code: 'U+200B', name: 'ZERO WIDTH SPACE', shortName: 'ZWSP', category: 'zero-width' },
  { codePoint: 0x200c, code: 'U+200C', name: 'ZERO WIDTH NON-JOINER', shortName: 'ZWNJ', category: 'zero-width' },
  { codePoint: 0x200d, code: 'U+200D', name: 'ZERO WIDTH JOINER', shortName: 'ZWJ', category: 'zero-width' },
  { codePoint: 0x2060, code: 'U+2060', name: 'WORD JOINER', shortName: 'WJ', category: 'zero-width' },
  { codePoint: 0x2061, code: 'U+2061', name: 'FUNCTION APPLICATION', shortName: 'FA', category: 'zero-width' },
  { codePoint: 0x2062, code: 'U+2062', name: 'INVISIBLE TIMES', shortName: 'IT', category: 'zero-width' },
  { codePoint: 0x2063, code: 'U+2063', name: 'INVISIBLE SEPARATOR', shortName: 'IS', category: 'zero-width' },
  { codePoint: 0x2064, code: 'U+2064', name: 'INVISIBLE PLUS', shortName: 'IP', category: 'zero-width' },
  { codePoint: 0xfeff, code: 'U+FEFF', name: 'ZERO WIDTH NO-BREAK SPACE (BOM)', shortName: 'BOM', category: 'zero-width' },
];

const INVISIBLE_SPEC_MAP = new Map<number, InvisibleCharSpec>(
  SPEC_ENTRIES.map((spec) => [spec.codePoint, spec]),
);

const EXTENDED_PICTOGRAPHIC_RE = /\p{Extended_Pictographic}/u;

function isEmojiModifierOrVs16(glyph: string): boolean {
  const cp = glyph.codePointAt(0);
  if (cp === undefined) return false;
  return cp === 0xfe0f || (cp >= 0x1f3fb && cp <= 0x1f3ff);
}

function codePointBefore(text: string, index: number): string | null {
  if (index <= 0) return null;
  const low = text.charCodeAt(index - 1);
  if (low >= 0xdc00 && low <= 0xdfff && index >= 2) {
    const high = text.charCodeAt(index - 2);
    if (high >= 0xd800 && high <= 0xdbff) {
      return text.slice(index - 2, index);
    }
  }
  return text.slice(index - 1, index);
}

function codePointAtSlice(text: string, index: number): string | null {
  if (index < 0 || index >= text.length) return null;
  const cp = text.codePointAt(index);
  if (cp === undefined) return null;
  return cp > 0xffff ? text.slice(index, index + 2) : text.slice(index, index + 1);
}

/**
 * Returns true when `U+200D` (ZWJ) sits strictly inside a legitimate emoji ZWJ sequence
 * (e.g. `👩‍💻`, `👨‍👩‍👧`), avoiding false positives on normal emoji while still flagging
 * standalone or identifier-embedded `U+200D`.
 */
function isEmojiZwj(text: string, index: number): boolean {
  const prev = codePointBefore(text, index);
  const next = codePointAtSlice(text, index + 1);
  if (!prev || !next) return false;
  const prevIsEmojiPart = EXTENDED_PICTOGRAPHIC_RE.test(prev) || isEmojiModifierOrVs16(prev);
  return prevIsEmojiPart && EXTENDED_PICTOGRAPHIC_RE.test(next);
}

function summarizeMatches(matches: InvisibleCharMatch[]): InvisibleCharSummary {
  let bidiCount = 0;
  let zeroWidthCount = 0;
  const counts = new Map<string, InvisibleCharCount>();

  for (const m of matches) {
    if (m.category === 'bidi') {
      bidiCount += 1;
    } else {
      zeroWidthCount += 1;
    }
    const existing = counts.get(m.code);
    if (existing) {
      existing.count += 1;
    } else {
      counts.set(m.code, {
        code: m.code,
        name: m.name,
        shortName: m.shortName,
        category: m.category,
        count: 1,
      });
    }
  }

  return {
    total: matches.length,
    bidiCount,
    zeroWidthCount,
    hasBidi: bidiCount > 0,
    matches,
    uniqueCodes: [...counts.values()],
  };
}

/** Scans a single string for hidden Unicode BiDi and zero-width / format characters. */
export function detectInvisibleChars(text: string): InvisibleCharSummary {
  if (!text) {
    return {
      total: 0,
      bidiCount: 0,
      zeroWidthCount: 0,
      hasBidi: false,
      matches: [],
      uniqueCodes: [],
    };
  }

  const matches: InvisibleCharMatch[] = [];
  for (let i = 0; i < text.length; i += 1) {
    const codeUnit = text.charCodeAt(i);
    const spec = INVISIBLE_SPEC_MAP.get(codeUnit);
    if (!spec) continue;
    if (codeUnit === 0x200d && isEmojiZwj(text, i)) continue;
    matches.push({ ...spec, index: i });
  }

  return summarizeMatches(matches);
}

/** Scans multiple optional text fields (e.g. approval summary + reason + command, or diff lines). */
export function detectInvisibleCharsInMany(
  texts: ReadonlyArray<string | null | undefined>,
): InvisibleCharSummary {
  const matches: InvisibleCharMatch[] = [];
  let offset = 0;
  for (const part of texts) {
    if (!part) continue;
    const found = detectInvisibleChars(part);
    for (const m of found.matches) {
      matches.push({ ...m, index: offset + m.index });
    }
    offset += part.length + 1;
  }
  return summarizeMatches(matches);
}

/** Splits `text` into ordinary text runs and detected invisible-character tokens for inline highlighting. */
export function splitInvisibleChars(text: string): InvisibleTextSegment[] {
  const summary = detectInvisibleChars(text);
  if (summary.total === 0) {
    return text ? [{ kind: 'text', text }] : [];
  }

  const segments: InvisibleTextSegment[] = [];
  let cursor = 0;
  for (const match of summary.matches) {
    if (match.index > cursor) {
      segments.push({ kind: 'text', text: text.slice(cursor, match.index) });
    }
    segments.push({ kind: 'invisible', match });
    cursor = match.index + 1;
  }
  if (cursor < text.length) {
    segments.push({ kind: 'text', text: text.slice(cursor) });
  }
  return segments;
}

/** Formats unique detected codes for warning badges, e.g. `U+202E (RLO) ×2, U+200B (ZWSP)`. */
export function formatInvisibleCodeList(summary: InvisibleCharSummary, maxCodes = 4): string {
  if (summary.uniqueCodes.length === 0) return '';
  const visible = summary.uniqueCodes
    .slice(0, maxCodes)
    .map((entry) =>
      entry.count > 1
        ? `${entry.code} (${entry.shortName}) ×${entry.count}`
        : `${entry.code} (${entry.shortName})`,
    );
  const extra = summary.uniqueCodes.length - visible.length;
  if (extra > 0) {
    visible.push(`+${extra}`);
  }
  return visible.join(', ');
}
