/**
 * Scale token invariants and per-file ratchets over web/src/styles/*.css and views/*.css.
 *
 * Known limits:
 * - A media width that is already recorded in `mediaWidths` can be reused in a new place.
 * - Inline styles in TSX are not scanned (only stylesheet CSS rules).
 * - A raw value hidden behind a component-local custom property is not detected.
 */
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { parseStylesheet } from '@/test/cssRules';
import { ratchetProblems, readBaseline, type Counts } from '@/test/ratchet';
import { listStylesheets, readRawStylesheet } from '@/test/stylesheets';

const STYLES_DIR = dirname(fileURLToPath(import.meta.url));
const BASELINE_PATH = resolve(STYLES_DIR, 'scaleRatchet.baseline.json');
const BASELINE_NAME = 'web/src/styles/scaleRatchet.baseline.json';
const METRICS = ['fontSizePx', 'zIndex', 'touchTargetPx'] as const;

const BAND_WIDTHS = new Set([
  'max-width: 599px',
  'min-width: 600px',
  'max-width: 899px',
  'min-width: 900px',
]);

const VAR_RE = /var\(\s*--[a-z0-9-]+\s*(?:,[^()]*(?:\([^()]*\)[^()]*)*)?\)/g;
const PX_RE = /(?<![\w.-])\d*\.?\d+px\b/;
const Z_KEYWORDS = new Set(['auto', 'inherit', 'initial', 'unset', 'revert', 'revert-layer']);
const Z_TOKEN_RE = /^var\(\s*--brulion-z-[a-z0-9-]+\s*\)$/;
const SIZE_PROPS = new Set(['width', 'height', 'min-width', 'min-height']);

const EXPECTED_Z_TOKENS: ReadonlyArray<[string, number]> = [
  ['--brulion-z-raised', 1],
  ['--brulion-z-sticky', 20],
  ['--brulion-z-floating', 40],
  ['--brulion-z-popover', 60],
  ['--brulion-z-overlay', 85],
  ['--brulion-z-modal', 90],
  ['--brulion-z-toast', 95],
  ['--brulion-z-lock', 120],
  ['--brulion-z-system', 2000],
];

const EXPECTED_TOUCH_TOKENS: ReadonlyArray<[string, string]> = [
  ['--brulion-touch-target', '44px'],
  ['--brulion-touch-target-comfortable', '48px'],
];

export function countScaleInCss(css: string): { counts: Counts; mediaWidths: Set<string> } {
  const { rules, mediaQueries } = parseStylesheet(css);
  let fontSizePx = 0;
  let zIndex = 0;
  let touchTargetPx = 0;

  for (const rule of rules) {
    for (const decl of rule.declarations) {
      const bare = decl.value.trim();
      if (decl.property === 'font-size') {
        if (PX_RE.test(bare.replace(VAR_RE, ''))) {
          fontSizePx += 1;
        }
      } else if (decl.property === 'font') {
        const beforeSlash = bare.replace(VAR_RE, '').split('/')[0] ?? '';
        if (PX_RE.test(beforeSlash)) {
          fontSizePx += 1;
        }
      } else if (decl.property === 'z-index') {
        if (!Z_KEYWORDS.has(bare) && !Z_TOKEN_RE.test(bare)) {
          zIndex += 1;
        }
      }
      if (SIZE_PROPS.has(decl.property) && (bare === '44px' || bare === '48px')) {
        touchTargetPx += 1;
      }
    }
  }

  const mediaWidths = new Set<string>();
  for (const prelude of mediaQueries) {
    for (const match of prelude.matchAll(
      /\(\s*((?:min|max)-(?:device-)?width)\s*:\s*([^)]+?)\s*\)/g,
    )) {
      mediaWidths.add(`${match[1]}: ${match[2]}`);
    }
    for (const match of prelude.matchAll(/\(\s*([^()]*?\bwidth\b[^()]*?)\s*\)/g)) {
      const cond = match[1]!.replace(/\s+/g, ' ').trim();
      if (!/^(?:min|max)-(?:device-)?width\s*:\s*.+$/.test(cond)) {
        mediaWidths.add(cond);
      }
    }
  }

  return { counts: { fontSizePx, zIndex, touchTargetPx }, mediaWidths };
}

function measureAllStylesheets(): {
  measured: Record<string, Counts>;
  offBandWidths: string[];
} {
  const measured: Record<string, Counts> = {};
  const allWidths = new Set<string>();

  for (const sheet of listStylesheets()) {
    const { counts, mediaWidths } = countScaleInCss(readRawStylesheet(sheet));
    measured[sheet] = counts;
    for (const w of mediaWidths) {
      allWidths.add(w);
    }
  }

  const offBandWidths = [...allWidths]
    .filter((w) => !BAND_WIDTHS.has(w))
    .sort((a, b) => {
      const [aKey = '', aRest = ''] = a.split(':');
      const [bKey = '', bRest = ''] = b.split(':');
      if (aKey !== bKey) return aKey.localeCompare(bKey);
      const aNum = Number.parseFloat(aRest.match(/[\d.]+/)?.[0] ?? '0');
      const bNum = Number.parseFloat(bRest.match(/[\d.]+/)?.[0] ?? '0');
      return aNum - bNum;
    });

  return { measured, offBandWidths };
}

/** The level a `z-index` gives, or null where it gives none of its own (`auto`, `inherit`). */
function levelOf(value: string): number | null {
  const bare = value.trim();
  if (Z_KEYWORDS.has(bare)) return null;
  const token = /^var\(\s*(--brulion-z-[a-z0-9-]+)\s*\)$/.exec(bare)?.[1];
  const level = token === undefined ? Number(bare) : new Map(EXPECTED_Z_TOKENS).get(token);
  // (A sum or a variable of a component's own could hide a level above the lock.)
  return level !== undefined && Number.isFinite(level) ? level : Number.POSITIVE_INFINITY;
}

/** What stands above the dialogs in `css`, or beside them by a number: `selector: z-index`. */
function aboveTheDialogs(css: string): string[] {
  const dialogs = new Map(EXPECTED_Z_TOKENS).get('--brulion-z-modal')!;
  return parseStylesheet(css).rules.flatMap(({ selector, declarations }) =>
    declarations
      .filter(({ property }) => property === 'z-index')
      .map(({ value }) => value.trim())
      .filter((value) => (levelOf(value) ?? 0) >= dialogs && value !== 'var(--brulion-z-modal)')
      .map((value) => `${selector}: ${value}`),
  );
}

describe('Design-system scale tokens and CSS ratchets', () => {
  it('declares the stacking and touch-target tokens once, in ascending order', () => {
    const tokensParsed = parseStylesheet(readRawStylesheet('tokens.css'));
    const baseRule = tokensParsed.rules.find(
      (r) => r.atRules.length === 0 && r.selector === ":root, :root[data-theme='dark']",
    );
    expect(baseRule).toBeDefined();

    const zDecls = baseRule!.declarations.filter((d) => d.property.startsWith('--brulion-z-'));
    const touchDecls = baseRule!.declarations.filter((d) =>
      d.property.startsWith('--brulion-touch-target'),
    );

    expect(zDecls.map((d) => [d.property, Number(d.value)])).toEqual(EXPECTED_Z_TOKENS);
    for (let i = 1; i < zDecls.length; i += 1) {
      expect(Number(zDecls[i]!.value)).toBeGreaterThan(Number(zDecls[i - 1]!.value));
    }
    expect(touchDecls.map((d) => [d.property, d.value])).toEqual(EXPECTED_TOUCH_TOKENS);

    const extraDecls: string[] = [];
    for (const sheet of listStylesheets()) {
      const parsed = parseStylesheet(readRawStylesheet(sheet));
      for (const rule of parsed.rules) {
        const isBaseTokens =
          sheet === 'tokens.css' &&
          rule.atRules.length === 0 &&
          rule.selector === ":root, :root[data-theme='dark']";
        if (isBaseTokens) continue;
        for (const decl of rule.declarations) {
          if (
            decl.property.startsWith('--brulion-z-') ||
            decl.property.startsWith('--brulion-touch-target')
          ) {
            extraDecls.push(`${sheet} (${rule.selector}): ${decl.property}`);
          }
        }
      }
    }
    expect(extraDecls).toEqual([]);
  });

  // A question behind the drawing board cannot be answered, and a presentation or a picture over the
  // lock screen shows what the lock is there to hide.
  it('lets nothing stand above the dialogs but the toasts, the lock screen and the recovery screen', () => {
    const above = listStylesheets().flatMap((sheet) =>
      aboveTheDialogs(readRawStylesheet(sheet)).map((found) => `${sheet} ${found}`),
    );
    expect(above).toEqual([
      'app.css .b-toast-stack: var(--brulion-z-toast)',
      'app.css .lock-overlay: var(--brulion-z-lock)',
      'app.css .recovery-screen: var(--brulion-z-system)',
    ]);
  });

  it('finds a level above the dialogs in every form it can be written in', () => {
    const fixture = `
      .raised { z-index: 91; }
      .top { z-index: 9999 !important; }
      .token { z-index: var(--brulion-z-lock); }
      .sum { z-index: calc(var(--brulion-z-modal) + 1); }
      .own { z-index: var(--my-level); }
      .dialog { z-index: var(--brulion-z-modal); }
      .number { z-index: 90; }
      .behind { z-index: -1; }
      .none { z-index: auto; }
      @media (max-width: 599px) { .phone { z-index: 110; } }
    `;
    expect(aboveTheDialogs(fixture)).toEqual([
      '.raised: 91',
      '.top: 9999',
      '.token: var(--brulion-z-lock)',
      '.sum: calc(var(--brulion-z-modal) + 1)',
      '.own: var(--my-level)',
      '.number: 90',
      '.phone: 110',
    ]);
  });

  it('keeps the baseline well-formed and its rule in the header', () => {
    const baseline = readBaseline(BASELINE_PATH, METRICS);
    expect(baseline._rule).toContain('never raise');
    expect(Array.isArray(baseline.mediaWidths)).toBe(true);
  });

  it('holds every stylesheet at its baseline of raw px font sizes', () => {
    const baseline = readBaseline(BASELINE_PATH, METRICS);
    const { measured } = measureAllStylesheets();
    const problems = ratchetProblems({
      baselineName: BASELINE_NAME,
      metric: 'fontSizePx',
      what: 'raw px font sizes',
      advice: 'Use a `--brulion-text-*` token (rem).',
      measured,
      baseline: baseline.files,
    });
    expect(problems).toEqual([]);
  });

  it('holds every stylesheet at its baseline of raw z-index values', () => {
    const baseline = readBaseline(BASELINE_PATH, METRICS);
    const { measured } = measureAllStylesheets();
    const problems = ratchetProblems({
      baselineName: BASELINE_NAME,
      metric: 'zIndex',
      what: 'raw z-index values',
      advice: 'Use a level of the stacking scale, `var(--brulion-z-…)` (DESIGN.md, Stacking).',
      measured,
      baseline: baseline.files,
    });
    expect(problems).toEqual([]);
  });

  it('keeps the baseline raw z-index total at 0 across all stylesheets', () => {
    const baseline = readBaseline(BASELINE_PATH, METRICS);
    const totalZIndex = Object.values(baseline.files).reduce(
      (sum, entry) => sum + (entry.zIndex ?? 0),
      0,
    );
    expect(totalZIndex).toBe(0);
  });

  it('holds every stylesheet at its baseline of hard-coded 44 px and 48 px sizes', () => {
    const baseline = readBaseline(BASELINE_PATH, METRICS);
    const { measured } = measureAllStylesheets();
    const problems = ratchetProblems({
      baselineName: BASELINE_NAME,
      metric: 'touchTargetPx',
      what: 'hard-coded 44 px and 48 px sizes',
      advice: 'Use `var(--brulion-touch-target)` or `var(--brulion-touch-target-comfortable)`.',
      measured,
      baseline: baseline.files,
    });
    expect(problems).toEqual([]);
  });

  it('allows only the three layout bands and the recorded widths in @media queries', () => {
    const baseline = readBaseline(BASELINE_PATH, METRICS);
    const recorded = new Set(baseline.mediaWidths as string[]);
    const { offBandWidths } = measureAllStylesheets();
    const found = new Set(offBandWidths);

    const problems: string[] = [];
    for (const width of offBandWidths) {
      if (!recorded.has(width)) {
        problems.push(
          `New off-band @media width "${width}". Use one of the three DESIGN.md layout bands (max-width: 599px, min-width: 600px / max-width: 899px, min-width: 900px) or :root[data-mobile-shell='true'].`,
        );
      }
    }
    for (const width of recorded) {
      if (!found.has(width)) {
        problems.push(
          `Recorded @media width "${width}" is no longer used: remove it from mediaWidths in ${BASELINE_NAME}.`,
        );
      }
    }
    expect(problems).toEqual([]);
  });

  it('counts raw and non-raw forms accurately on fixture CSS', () => {
    const fixture = `
      .raw {
        font-size: 13px;
        font-size: calc(1rem + 2px);
        font: 600 15px/1.4 sans-serif;
        z-index: 42;
        z-index: calc(var(--brulion-z-modal) + 1);
        min-height: 44px;
        width: 48px !important;
      }
      .clean {
        font-size: var(--brulion-text-body);
        font-size: var(--brulion-text-body, 14px);
        font: 500 var(--brulion-text-label) / 16px sans-serif;
        z-index: var(--brulion-z-modal);
        z-index: auto;
        z-index: inherit;
        min-height: var(--brulion-touch-target);
        height: calc(44px + 2px);
        max-height: 44px;
        width: 144px;
      }
      @container (max-width: 420px) {
        .card { width: 100%; }
      }
      @media (max-width: 599px) { .phone { display: block; } }
      @media (max-width: 720px) { .legacy { display: block; } }
    `;
    const { counts, mediaWidths } = countScaleInCss(fixture);
    expect(counts).toEqual({ fontSizePx: 3, zIndex: 2, touchTargetPx: 2 });
    expect([...mediaWidths].sort()).toEqual(['max-width: 599px', 'max-width: 720px']);
  });

  it('reports a raised count, a lowered count and a missing file with the entry to write', () => {
    const problems = ratchetProblems({
      baselineName: BASELINE_NAME,
      metric: 'zIndex',
      what: 'raw z-index values',
      advice: 'Use `var(--brulion-z-…)`.',
      measured: {
        'raised.css': { fontSizePx: 0, zIndex: 3, touchTargetPx: 0 },
        'lowered.css': { fontSizePx: 27, zIndex: 1, touchTargetPx: 3 },
        'cleared.css': { fontSizePx: 0, zIndex: 0, touchTargetPx: 0 },
      },
      baseline: {
        'raised.css': { fontSizePx: 0, zIndex: 2, touchTargetPx: 0 },
        'lowered.css': { fontSizePx: 27, zIndex: 2, touchTargetPx: 3 },
        'cleared.css': { fontSizePx: 0, zIndex: 1, touchTargetPx: 0 },
        'gone.css': { fontSizePx: 1, zIndex: 1, touchTargetPx: 0 },
      },
    });
    expect(problems).toEqual([
      `gone.css is in ${BASELINE_NAME} but the file is gone: remove its entry.`,
      'cleared.css: 0 raw z-index values, the baseline says 1. Remove the entry "cleared.css": its counts are all 0.',
      'lowered.css: 1 raw z-index values, the baseline says 2. Lower the entry in this change: "lowered.css": {"fontSizePx": 27, "zIndex": 1, "touchTargetPx": 3}',
      `raised.css: 3 raw z-index values, the baseline allows 2. Use \`var(--brulion-z-…)\`. An entry of ${BASELINE_NAME} is never raised.`,
    ]);
  });
});
