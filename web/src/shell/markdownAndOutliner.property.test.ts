import * as fc from 'fast-check';
import { describe, expect, it } from 'vitest';
import type { TreeListResult, TreePageRef } from '@/rpc';
import { clozeAnswersText, curlyCloze, parseClozeInner } from './clozeText';
import { foldText, fuzzyScore, resolvePageByWikilink } from './fuzzy';
import { foldLookupKey, getPageLookup } from './pageLookup';
import { isFlashcardDeckTags, markdownToPreviewText, textHasFlashcardTag } from './plainText';
import {
  applyTextOp,
  asNoteReads,
  extractSplitChangeOps,
  mergedOver,
  placeInReading,
  type TextSpot,
} from './splitKeystrokeBuffer';
import { offsetToVimPosition, vimPositionToOffset } from './vimHelpers';
import { diffVimLines } from './vimLineDiff';

const NUM_RUNS = Number(process.env.BRULION_FC_RUNS ?? 60);
const SEED = Number(process.env.BRULION_FC_SEED ?? 0x4252554c);
const FC_PARAMS = { numRuns: NUM_RUNS, seed: SEED } as const;

const POLISH_CHARS = 'ąćęłńóśźżĄĆĘŁŃÓŚŹŻ';
const MD_PUNCT = '#*_`[]\\|~^{}<>()"\'=-+!@$%&:;,.?/';
const LINE_BREAKS = '\n\r';
const SAMPLE_EMOJI = ['🧪', '🗂', '🚀', '😀', '🇵🇱'];

const mdTokenArb = fc.oneof(
  fc.constantFrom(
    ...'abcxyz0123 \t'.split(''),
    ...POLISH_CHARS.split(''),
    ...MD_PUNCT.split(''),
    ...LINE_BREAKS.split(''),
  ),
  fc.constantFrom('[[', ']]', '**', '__', '~~', '==', '```', '{{', '}}', '\r\n', '::', ';;'),
  fc.constantFrom(...SAMPLE_EMOJI),
);

const richMarkdownArb = (maxLength = 24) =>
  fc.array(mdTokenArb, { minLength: 0, maxLength }).map((parts) => parts.join(''));

const polishWordArb = fc.string({
  unit: fc.constantFrom(...`abcdefghijklmnoprstuwz0123456789-${POLISH_CHARS}`.split('')),
  minLength: 1,
  maxLength: 14,
});

const safeInlineTextArb = fc.string({
  unit: fc.constantFrom(...`abcdefg 012345-${POLISH_CHARS}`.split('')),
  minLength: 0,
  maxLength: 18,
});

function hasUnpairedSurrogate(text: string): boolean {
  for (let i = 0; i < text.length; i += 1) {
    const code = text.charCodeAt(i);
    if (code >= 0xd800 && code <= 0xdbff) {
      const next = i + 1 < text.length ? text.charCodeAt(i + 1) : 0;
      if (next < 0xdc00 || next > 0xdfff) return true;
      i += 1;
    } else if (code >= 0xdc00 && code <= 0xdfff) {
      return true;
    }
  }
  return false;
}

function isOnSurrogateBoundary(text: string, offset: number): boolean {
  if (offset <= 0 || offset >= text.length) return true;
  const prev = text.charCodeAt(offset - 1);
  const curr = text.charCodeAt(offset);
  return !(prev >= 0xd800 && prev <= 0xdbff && curr >= 0xdc00 && curr <= 0xdfff);
}

describe('splitKeystrokeBuffer invariants (fast-check)', () => {
  it('extractSplitChangeOps reconstructs next from prev without splitting UTF-16 surrogate pairs', async () => {
    await fc.assert(
      fc.property(richMarkdownArb(16), richMarkdownArb(16), (prev, next) => {
        const ops = extractSplitChangeOps(prev, next);
        if (prev === next) {
          expect(ops).toEqual([]);
          return;
        }
        // Determine the exact common-suffix end (where the extracted backspace run begins).
        let tail = 0;
        const maxTail = Math.min(prev.length, next.length);
        while (
          tail < maxTail &&
          prev.charCodeAt(prev.length - 1 - tail) === next.charCodeAt(next.length - 1 - tail)
        ) {
          tail += 1;
        }
        // Never start inside a surrogate pair that spans the suffix boundary.
        const prevTailStart = prev.length - tail;
        if (
          tail > 0 &&
          !isOnSurrogateBoundary(prev, prevTailStart)
        ) {
          tail -= 1;
        }
        // Align start to the longest common prefix so the cursor matches where extractSplitChangeOps edits.
        const start = prev.length - tail;
        let spot: TextSpot = { text: prev, start, end: start };
        for (const op of ops) {
          spot = applyTextOp(spot, op);
          expect(spot.start).toBeGreaterThanOrEqual(0);
          expect(spot.end).toBeGreaterThanOrEqual(spot.start);
          expect(spot.end).toBeLessThanOrEqual(spot.text.length);
        }
        // If inputs are valid UTF-16, output must never contain unpaired surrogates.
        if (!hasUnpairedSurrogate(prev) && !hasUnpairedSurrogate(next)) {
          expect(hasUnpairedSurrogate(spot.text)).toBe(false);
        }
        expect(spot.text).toBe(next);
      }),
      FC_PARAMS,
    );
  });

  it('applyTextOp preserves selection bounds and surrogate-pair boundaries for valid inputs', async () => {
    await fc.assert(
      fc.property(
        richMarkdownArb(16),
        fc.integer({ min: 0, max: 40 }),
        fc.constantFrom(
          { type: 'move' as const, direction: 'left' as const },
          { type: 'move' as const, direction: 'right' as const },
          { type: 'move' as const, direction: 'home' as const },
          { type: 'move' as const, direction: 'end' as const },
          { type: 'move' as const, direction: 'up' as const },
          { type: 'move' as const, direction: 'down' as const },
          { type: 'backspace' as const, word: false },
          { type: 'backspace' as const, word: true },
          { type: 'delete' as const, word: false },
          { type: 'delete' as const, word: true },
          { type: 'selectAll' as const },
          { type: 'unselect' as const },
          { type: 'caret' as const, to: 'wordLeft' as const, selects: true },
          { type: 'caret' as const, to: 'wordRight' as const, selects: false },
        ),
        (text, rawOffset, op) => {
          const offset = Math.min(text.length, rawOffset);
          // Snap start offset onto a valid surrogate boundary.
          const start = isOnSurrogateBoundary(text, offset) ? offset : Math.max(0, offset - 1);
          const next = applyTextOp({ text, start, end: start }, op);
          expect(next.start).toBeGreaterThanOrEqual(0);
          expect(next.end).toBeGreaterThanOrEqual(next.start);
          expect(next.end).toBeLessThanOrEqual(next.text.length);
          expect(isOnSurrogateBoundary(next.text, next.start)).toBe(true);
          expect(isOnSurrogateBoundary(next.text, next.end)).toBe(true);
          expect(hasUnpairedSurrogate(next.text)).toBe(false);
        },
      ),
      FC_PARAMS,
    );
  });

  it('placeInReading, asNoteReads, and mergedOver uphold bounds and identity laws', async () => {
    await fc.assert(
      fc.property(
        richMarkdownArb(14),
        richMarkdownArb(14),
        fc.integer({ min: 0, max: 30 }),
        (from, to, rawOffset) => {
          const at = Math.min(from.length, rawOffset);
          const mapped = placeInReading(from, at, to);
          expect(mapped).toBeGreaterThanOrEqual(0);
          expect(mapped).toBeLessThanOrEqual(to.length);

          const unchanged = asNoteReads(from, { text: from, start: at, end: at }, from);
          expect(unchanged).toEqual({ text: from, start: at, end: at });

          const mergedLeft = mergedOver(from, { text: from, start: at, end: at }, to);
          expect(mergedLeft?.text).toBe(to);

          const mergedRight = mergedOver(from, { text: to, start: 0, end: 0 }, from);
          expect(mergedRight?.text).toBe(to);
        },
      ),
      FC_PARAMS,
    );
  });
});

describe('vimHelpers and vimLineDiff invariants (fast-check)', () => {
  it('offsetToVimPosition <-> vimPositionToOffset round-trips every offset across CRLF and Polish text', async () => {
    await fc.assert(
      fc.property(richMarkdownArb(20), fc.integer({ min: 0, max: 40 }), (text, rawOffset) => {
        const clamped = Math.max(0, Math.min(text.length, rawOffset));
        const pos = offsetToVimPosition(text, clamped);
        expect(pos.line).toBeGreaterThanOrEqual(0);
        expect(pos.column).toBeGreaterThanOrEqual(0);
        expect(vimPositionToOffset(text, pos)).toBe(clamped);

        // Out-of-bounds positions clamp safely into [0, text.length].
        const hugeOffset = vimPositionToOffset(text, { line: 9999, column: 9999 });
        expect(hugeOffset).toBe(text.length);
        const negOffset = vimPositionToOffset(text, { line: -5, column: -5 });
        expect(negOffset).toBe(0);
      }),
      FC_PARAMS,
    );
  });

  it('diffVimLines produces a patch that transforms prev into next identically', async () => {
    const lineArb = fc.string({
      unit: fc.constantFrom(...`abc012 -*[]${POLISH_CHARS}`.split('')),
      minLength: 0,
      maxLength: 10,
    });
    await fc.assert(
      fc.property(
        fc.array(lineArb, { minLength: 0, maxLength: 8 }),
        fc.array(lineArb, { minLength: 0, maxLength: 8 }),
        fc.integer({ min: 0, max: 8 }),
        (prev, next, cursorRow) => {
          const diff = diffVimLines(prev, next, cursorRow);
          expect(diff.start).toBeGreaterThanOrEqual(0);
          expect(diff.inserted).toBeGreaterThanOrEqual(0);
          expect(diff.deleted).toBeGreaterThanOrEqual(0);

          const reconstructed = [...prev];
          for (const rw of diff.rewrites) {
            expect(rw.row).toBeGreaterThanOrEqual(0);
            expect(rw.row).toBeLessThan(reconstructed.length);
            reconstructed[rw.row] = rw.text;
          }
          const insertedLines = next.slice(diff.start, diff.start + diff.inserted);
          reconstructed.splice(diff.start, diff.deleted, ...insertedLines);
          expect(reconstructed).toEqual(next);
        },
      ),
      FC_PARAMS,
    );
  });
});

describe('plainText, clozeText, fuzzy & pageLookup invariants (fast-check)', () => {
  it('markdownToPreviewText preserves inline code spans and Polish aliases without crashing on hostile punctuation', async () => {
    await fc.assert(
      fc.property(richMarkdownArb(24), (text) => {
        const preview = markdownToPreviewText(text);
        expect(typeof preview).toBe('string');
      }),
      FC_PARAMS,
    );

    await fc.assert(
      fc.property(polishWordArb, polishWordArb, safeInlineTextArb, (target, alias, codeBody) => {
        const safeCode = codeBody.replace(/[`\n]/g, '');
        const md = `[[${target}|${alias}]] **${alias}** \`${safeCode}\` ^blk12`;
        const preview = markdownToPreviewText(md);
        expect(preview).toContain(alias);
        expect(preview).toContain(safeCode);
        expect(preview).not.toContain('[[');
        expect(preview).not.toContain(']]');
        expect(preview).not.toContain('^blk12');
      }),
      FC_PARAMS,
    );
  });

  it('flashcard deck tags handle Polish subtags and case variations', async () => {
    await fc.assert(
      fc.property(
        fc.constantFrom('flashcards', 'fiszki', 'FISZKI', 'Lernkarten', 'card', 'CARDS'),
        polishWordArb,
        (deck, subtag) => {
          expect(isFlashcardDeckTags([`#${deck}/${subtag}`])).toBe(true);
          expect(isFlashcardDeckTags([`[[${deck}]]`])).toBe(true);
          expect(textHasFlashcardTag(`Notatka #${deck}/${subtag} dalej`)).toBe(true);
        },
      ),
      FC_PARAMS,
    );
  });

  it('clozeText preserves Polish answers, rejects empty answers, and leaves code spans untouched', async () => {
    await fc.assert(
      fc.property(
        fc.integer({ min: 1, max: 9 }),
        polishWordArb,
        polishWordArb,
        (num, answer, hint) => {
          const parsedAnki = parseClozeInner(`c${num}::${answer}::${hint}`, true);
          expect(parsedAnki).toEqual({ answer, number: num, hint });
          expect(parseClozeInner(`c${num}::::${hint}`, true)).toBeNull();
          expect(curlyCloze(`cloze ${answer}`, true)).toBeNull();

          const line = `Pytanie {{c${num}::${answer}::${hint}}} oraz \`{{c1::NIE}}\``;
          const out = clozeAnswersText(line, { highlights: true, bold: false, curly: false });
          expect(out).toBe(`Pytanie ${answer} oraz \`{{c1::NIE}}\``);
        },
      ),
      FC_PARAMS,
    );

    await fc.assert(
      fc.property(richMarkdownArb(24), fc.boolean(), fc.boolean(), fc.boolean(), (text, highlights, bold, curly) => {
        expect(typeof clozeAnswersText(text, { highlights, bold, curly })).toBe('string');
      }),
      FC_PARAMS,
    );
  });

  it('foldText / foldLookupKey are idempotent and fold Polish diacritics identically across NFC/NFD', async () => {
    await fc.assert(
      fc.property(richMarkdownArb(20), (raw) => {
        const folded = foldText(raw);
        expect(foldText(folded)).toBe(folded);
        expect(foldLookupKey(raw.normalize('NFC'))).toBe(foldLookupKey(raw.normalize('NFD')));
        expect(folded).not.toMatch(/[łŁ]/);
      }),
      FC_PARAMS,
    );

    await fc.assert(
      fc.property(safeInlineTextArb, safeInlineTextArb, (query, candidate) => {
        const score = fuzzyScore(query, candidate);
        expect(score).toBeGreaterThanOrEqual(0);
        expect(score).toBeLessThanOrEqual(100);
        expect(fuzzyScore(query, candidate)).toBe(fuzzyScore(foldText(query), foldText(candidate)));
        if (query.trim().length === 0) {
          expect(score).toBe(1);
        }
        if (foldText(query.trim()).length > 0 && foldText(query.trim()) === foldText(candidate)) {
          expect(score).toBe(100);
        }
      }),
      FC_PARAMS,
    );
  });

  it('getPageLookup.resolveWikilink matches resolvePageByWikilink parity for unique Polish pages', async () => {
    await fc.assert(
      fc.property(
        fc.uniqueArray(polishWordArb, {
          minLength: 1,
          maxLength: 8,
          selector: (w) => foldLookupKey(w),
        }),
        fc.integer({ min: 0, max: 20 }),
        fc.constantFrom('', '#Nagłówek', '#^blk1', '.md'),
        (names, pickIdx, suffix) => {
          const pages: TreePageRef[] = names.map((name, i) => ({
            id: `Folder${i % 2}/${name}.md`,
            title: name,
            folderId: `f${i % 2}`,
            folderName: `Folder${i % 2}`,
            updatedAt: '2026-12-30T05:00:00Z',
            favorite: false,
            openTasks: 0,
            overdueTasks: 0,
          }));
          const tree: TreeListResult = {
            folders: [
              { id: 'f0', name: 'Folder0', pageCount: pages.length, pages },
            ],
            favorites: [],
            openTasks: 0,
            overdueTasks: 0,
            recent: [],
            totalPages: pages.length,
          };
          const lookup = getPageLookup(tree);
          const chosen = names[pickIdx % names.length]!;
          const target = `${chosen}${suffix}`;
          const viaIndex = lookup.resolveWikilink(target);
          const viaLinear = resolvePageByWikilink(pages, target);
          expect(viaIndex?.id).toBe(viaLinear?.id);
          expect(lookup.resolveWikilink(chosen.normalize('NFD'))?.id).toBe(
            lookup.resolveWikilink(chosen.normalize('NFC'))?.id,
          );
        },
      ),
      FC_PARAMS,
    );
  });
});
