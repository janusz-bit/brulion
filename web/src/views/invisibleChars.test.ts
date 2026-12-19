import { describe, expect, it } from 'vitest';
import {
  detectInvisibleChars,
  detectInvisibleCharsInMany,
  formatInvisibleCodeList,
  splitInvisibleChars,
} from './invisibleChars';

describe('invisibleChars — Unicode BiDi & zero-width Trojan-Source detection', () => {
  it('returns zero findings on plain ASCII, Polish diacritics, German umlauts, emojis, and normal whitespace', () => {
    const cleanSamples = [
      '',
      'git status --short',
      'Zażółć gęślą jaźń ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ',
      'Prüfung: äöüß ÄÖÜ Straße — „Brulion“',
      'Line 1\n\tIndented line 2\r\n   spaces  ',
      'Emoji check: 🚀 ✅ 🎉 🦀 📝 🔒 😀',
      'Compound ZWJ emoji: 👩‍💻 👨‍👩‍👧 🏳️‍🌈',
      'const path = "Notatki/Żółw/2026-12-19.md";',
    ];

    for (const sample of cleanSamples) {
      const result = detectInvisibleChars(sample);
      expect(result.total, `false positive on: ${sample}`).toBe(0);
      expect(result.bidiCount).toBe(0);
      expect(result.zeroWidthCount).toBe(0);
      expect(result.hasBidi).toBe(false);
      expect(result.matches).toEqual([]);
      expect(result.uniqueCodes).toEqual([]);
      expect(formatInvisibleCodeList(result)).toBe('');
    }
  });

  it('detects every Unicode BiDi override, embedding, isolate, and directional mark with exact code and name', () => {
    const bidiCases: Array<[number, string, string, string]> = [
      [0x061c, 'U+061C', 'ARABIC LETTER MARK', 'ALM'],
      [0x200e, 'U+200E', 'LEFT-TO-RIGHT MARK', 'LRM'],
      [0x200f, 'U+200F', 'RIGHT-TO-LEFT MARK', 'RLM'],
      [0x202a, 'U+202A', 'LEFT-TO-RIGHT EMBEDDING', 'LRE'],
      [0x202b, 'U+202B', 'RIGHT-TO-LEFT EMBEDDING', 'RLE'],
      [0x202c, 'U+202C', 'POP DIRECTIONAL FORMATTING', 'PDF'],
      [0x202d, 'U+202D', 'LEFT-TO-RIGHT OVERRIDE', 'LRO'],
      [0x202e, 'U+202E', 'RIGHT-TO-LEFT OVERRIDE', 'RLO'],
      [0x2066, 'U+2066', 'LEFT-TO-RIGHT ISOLATE', 'LRI'],
      [0x2067, 'U+2067', 'RIGHT-TO-LEFT ISOLATE', 'RLI'],
      [0x2068, 'U+2068', 'FIRST STRONG ISOLATE', 'FSI'],
      [0x2069, 'U+2069', 'POP DIRECTIONAL ISOLATE', 'PDI'],
    ];

    for (const [cp, code, name, shortName] of bidiCases) {
      const ch = String.fromCodePoint(cp);
      const summary = detectInvisibleChars(`echo ${ch}zażółć`);
      expect(summary.total, code).toBe(1);
      expect(summary.bidiCount, code).toBe(1);
      expect(summary.zeroWidthCount, code).toBe(0);
      expect(summary.hasBidi, code).toBe(true);
      expect(summary.matches[0]).toMatchObject({
        index: 5,
        codePoint: cp,
        code,
        name,
        shortName,
        category: 'bidi',
      });
    }
  });

  it('detects every zero-width and invisible format character with exact code and name', () => {
    const zwCases: Array<[number, string, string, string]> = [
      [0x00ad, 'U+00AD', 'SOFT HYPHEN', 'SHY'],
      [0x200b, 'U+200B', 'ZERO WIDTH SPACE', 'ZWSP'],
      [0x200c, 'U+200C', 'ZERO WIDTH NON-JOINER', 'ZWNJ'],
      [0x200d, 'U+200D', 'ZERO WIDTH JOINER', 'ZWJ'],
      [0x2060, 'U+2060', 'WORD JOINER', 'WJ'],
      [0x2061, 'U+2061', 'FUNCTION APPLICATION', 'FA'],
      [0x2062, 'U+2062', 'INVISIBLE TIMES', 'IT'],
      [0x2063, 'U+2063', 'INVISIBLE SEPARATOR', 'IS'],
      [0x2064, 'U+2064', 'INVISIBLE PLUS', 'IP'],
      [0xfeff, 'U+FEFF', 'ZERO WIDTH NO-BREAK SPACE (BOM)', 'BOM'],
    ];

    for (const [cp, code, name, shortName] of zwCases) {
      const ch = String.fromCodePoint(cp);
      const summary = detectInvisibleChars(`rm${ch}-rf /tmp/test`);
      expect(summary.total, code).toBe(1);
      expect(summary.bidiCount, code).toBe(0);
      expect(summary.zeroWidthCount, code).toBe(1);
      expect(summary.hasBidi, code).toBe(false);
      expect(summary.matches[0]).toMatchObject({
        index: 2,
        codePoint: cp,
        code,
        name,
        shortName,
        category: 'zero-width',
      });
    }
  });

  it('detects classic Trojan Source commented-out access check payload and formats summary counts', () => {
    // Classic CVE-2021-42574 pattern using RLI, LRI, PDI
    const trojan = 'if (access_level != "user\u202E \u2066// Check if admin\u2069 \u2066") {';
    const summary = detectInvisibleChars(trojan);

    expect(summary.total).toBe(4);
    expect(summary.bidiCount).toBe(4);
    expect(summary.hasBidi).toBe(true);
    expect(formatInvisibleCodeList(summary)).toBe(
      'U+202E (RLO), U+2066 (LRI) ×2, U+2069 (PDI)',
    );
  });

  it('truncates formatted code list cleanly when more than maxCodes distinct invisible codes appear', () => {
    const mixed = '\u202E\u200B\u200C\uFEFF\u00AD\u2060';
    const summary = detectInvisibleChars(mixed);
    expect(summary.total).toBe(6);
    expect(summary.uniqueCodes).toHaveLength(6);
    expect(formatInvisibleCodeList(summary, 3)).toBe(
      'U+202E (RLO), U+200B (ZWSP), U+200C (ZWNJ), +3',
    );
  });

  it('aggregates across multiple fields in detectInvisibleCharsInMany while ignoring null/undefined', () => {
    const summary = detectInvisibleCharsInMany([
      'Uruchom polecenie żółwia',
      undefined,
      'powód\u200B ukryty',
      null,
      'curl https://example.com/\u202Efdp.exe',
    ]);
    expect(summary.total).toBe(2);
    expect(summary.bidiCount).toBe(1);
    expect(summary.zeroWidthCount).toBe(1);
    expect(summary.hasBidi).toBe(true);
    expect(summary.uniqueCodes.map((u) => u.code)).toEqual(['U+200B', 'U+202E']);
  });

  it('splits text into ordinary segments and invisible character tokens for inline highlighting', () => {
    const segments = splitInvisibleChars('echo "zażółć\u202Etxt\u200B"');
    expect(segments).toHaveLength(5);
    expect(segments[0]).toEqual({ kind: 'text', text: 'echo "zażółć' });
    expect(segments[1]).toMatchObject({ kind: 'invisible', match: { code: 'U+202E', shortName: 'RLO' } });
    expect(segments[2]).toEqual({ kind: 'text', text: 'txt' });
    expect(segments[3]).toMatchObject({ kind: 'invisible', match: { code: 'U+200B', shortName: 'ZWSP' } });
    expect(segments[4]).toEqual({ kind: 'text', text: '"' });

    // Clean text yields a single text segment (or empty array for empty string).
    expect(splitInvisibleChars('Zażółć gęślą jaźń')).toEqual([
      { kind: 'text', text: 'Zażółć gęślą jaźń' },
    ]);
    expect(splitInvisibleChars('')).toEqual([]);
  });
});
